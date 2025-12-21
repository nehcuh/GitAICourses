use async_trait::async_trait;
use gitai_core::graph::ast_parser::AstParser;
use gitai_core::graph::discovery::{DiscoveryEngine, AutoDiscoveryGuardrails};
use gitai_core::graph::parser::{BasicRegexParser, LanguageParser};
use gitai_core::graph::{SourceGraph, build_analyzer};
use gitai_core::RequirementContext;
use gitai_scanner::Vulnerability;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const MAX_VULNS: usize = 50;
const MAX_SNIPPET_LEN: usize = 4_096;

pub struct SuggestFixTool;

impl SuggestFixTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for SuggestFixTool {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Deserialize)]
struct SuggestRequest {
    vulnerabilities: Vec<Vulnerability>,
    code_snippets: Option<HashMap<String, String>>,
    dependencies: Option<HashMap<String, DepContext>>,
    requirements: Option<RequirementContext>,
    language: Option<String>,
    mode: Option<String>,
    resolve_downstream: Option<bool>,
    root: Option<String>,
}

#[derive(Deserialize, Serialize, Clone)]
struct DepContext {
    upstream: Option<Vec<String>>,
    downstream: Option<Vec<String>>,
}

#[async_trait]
impl Tool for SuggestFixTool {
    fn info(&self) -> ToolInfo {
        let mut props = HashMap::new();
        props.insert(
            "vulnerabilities".into(),
            json!({
                "type": "array",
                "description": "Scan findings to remediate; each item must include id/title/description/severity/location{file,line}.",
                "items": { "type": "object" }
            }),
        );
        props.insert(
            "code_snippets".into(),
            json!({
                "type": "object",
                "description": "Optional map of file -> code snippet (will be truncated).",
                "additionalProperties": { "type": "string" }
            }),
        );
        props.insert(
            "dependencies".into(),
            json!({
                "type": "object",
                "description": "Optional map of file -> {upstream, downstream} from architecture summary.",
                "additionalProperties": {
                    "type": "object",
                    "properties": {
                        "upstream": { "type": "array", "items": { "type": "string" } },
                        "downstream": { "type": "array", "items": { "type": "string" } }
                    }
                }
            }),
        );
        props.insert(
            "requirements".into(),
            json!({
                "type": "object",
                "description": "Optional requirement context (e.g. from github_issue_context): includes acceptance criteria to align fixes.",
            }),
        );
        props.insert(
            "language".into(),
            json!({"type":"string","description":"Optional language/framework hint."}),
        );
        props.insert(
            "mode".into(),
            json!({"type":"string","enum":["text","json","both"],"description":"Output preference (default both)."}),
        );
        props.insert(
            "resolve_downstream".into(),
            json!({"type":"boolean","description":"If true, performs full project scan to find downstream dependencies (slower)."}),
        );
        props.insert(
            "root".into(),
            json!({"type":"string","description":"Optional project root path (default: auto-detect)."}),
        );

        ToolInfo::new(
            "suggest_fix",
            "Assemble LLM-ready remediation prompt from vulnerabilities and optional code/dep context.",
            InputSchema::new("object")
                .with_required(vec!["vulnerabilities".into()])
                .with_properties(props),
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let mut req: SuggestRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        if req.vulnerabilities.is_empty() {
            return Err(McpError::InvalidParams(
                "vulnerabilities must be a non-empty array".to_string(),
            ));
        }
        if req.vulnerabilities.len() > MAX_VULNS {
            return Err(McpError::InvalidParams(format!(
                "vulnerabilities exceed limit {MAX_VULNS}"
            )));
        }

        let lang = req.language.take();
        let mode = req.mode.take().unwrap_or_else(|| "both".to_string());
        let resolve_down = req.resolve_downstream.unwrap_or(false);
        let mut snippets = sanitize_snippets(req.code_snippets.take());
        let mut dependencies = req.dependencies.take().unwrap_or_default();

        // Prepare downstream analyzer if requested
        let impact_analyzer = if resolve_down {
            let root = if let Some(ref r) = req.root {
                PathBuf::from(r)
            } else {
                find_project_root().unwrap_or_else(|| PathBuf::from("."))
            };
            
            let mut engine = DiscoveryEngine::new(1000, AutoDiscoveryGuardrails::default());
            // Register parsers
            engine.register_parser(Arc::new(AstParser::new()));
            engine.register_parser(Arc::new(BasicRegexParser::new()));
            
            let result = engine.discover(root.to_str().unwrap_or("."));
            let mut graph = SourceGraph::new();
            for f in result.files {
                for dep in f.deps {
                    graph.add_edge(f.file.clone(), dep);
                }
            }
            Some(build_analyzer(&graph))
        } else {
            None
        };

        // Automatic context gathering
        for v in &req.vulnerabilities {
            let file_path = &v.location.file;
            
            // 1. Gather code snippet if missing
            let has_snippet = snippets.as_ref().map_or(false, |m| m.contains_key(file_path));
            if !has_snippet {
                if let Some(snip) = read_snippet(file_path, v.location.line) {
                    let map = snippets.get_or_insert_with(HashMap::new);
                    map.insert(file_path.clone(), snip);
                }
            }

            // 2. Gather dependencies (Upstream & Downstream)
            // Ensure entry exists
            let entry = dependencies.entry(file_path.clone()).or_insert_with(|| DepContext {
                upstream: None,
                downstream: None,
            });

            // Upstream
            if entry.upstream.is_none() {
                if let Some(deps) = get_imports(file_path) {
                    entry.upstream = Some(deps);
                }
            }
            
            // Downstream
            if let Some(analyzer) = &impact_analyzer {
                if entry.downstream.is_none() {
                     // The file path in vulnerability might need normalization to match discovery result
                     // Discovery uses relative paths from root.
                     // Vulnerability path might be relative or absolute.
                     // Try to normalize to relative path from root if possible.
                     // For simplicity, we assume paths are somewhat consistent or we try heuristic.
                     
                     // We try exact match first
                     if let Some(impact) = analyzer.impact(file_path) {
                         entry.downstream = Some(impact.downstream);
                     } else {
                         // Try relative version if file_path is absolute or vice versa?
                         // DiscoveryEngine produces relative paths (e.g., "src/main.rs").
                         // If file_path is "src/main.rs", it matches.
                         // If file_path is absolute, we should strip root.
                         let root = if let Some(r) = &req.root {
                             PathBuf::from(r)
                         } else {
                             find_project_root().unwrap_or_else(|| PathBuf::from("."))
                         };
                         let p = Path::new(file_path);
                         if p.is_absolute() {
                             if let Ok(rel) = p.strip_prefix(&root) {
                                 let rel_str = rel.to_string_lossy().replace('\\', "/");
                                 if let Some(impact) = analyzer.impact(&rel_str) {
                                     entry.downstream = Some(impact.downstream);
                                 }
                             }
                         }
                     }
                }
            }
        }

        let dependencies = if dependencies.is_empty() { None } else { Some(dependencies) };

        let summary = render_summary(&req.vulnerabilities, lang.as_deref());
        let prompt = render_prompt(
            &req.vulnerabilities,
            &snippets,
            &dependencies,
            &req.requirements,
            lang.as_deref(),
        );

        let mut contents = Vec::new();
        if mode == "text" || mode == "both" {
            contents.push(ToolContent::text(summary));
        }
        if mode == "json" || mode == "both" {
            let payload = json!({
                "prompt": prompt,
                "vulnerabilities": req.vulnerabilities,
                "code_snippets": snippets,
                "dependencies": dependencies,
                "requirements": req.requirements,
                "language": lang,
            });
            let json_text =
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
            contents.push(ToolContent::text(json_text));
        }

        Ok(CallToolResult::success(contents))
    }
}

fn read_snippet(path_str: &str, line: u32) -> Option<String> {
    let path = Path::new(path_str);
    if !path.exists() {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();
    if total_lines == 0 {
        return None;
    }

    // line is 1-based
    let target_idx = (line as usize).saturating_sub(1);
    let start = target_idx.saturating_sub(20);
    let end = (target_idx + 20).min(total_lines);

    if start >= end {
        return None;
    }

    let snippet_lines = &lines[start..end];
    let snippet = snippet_lines.join("\n");
    Some(format!("// ... lines {}-{} ...\n{}", start + 1, end, snippet))
}

fn get_imports(path_str: &str) -> Option<Vec<String>> {
    let path = Path::new(path_str);
    if !path.exists() {
        return None;
    }
    let content = fs::read_to_string(path).ok()?;
    let current_dir = std::env::current_dir().ok().unwrap_or_else(|| Path::new(".").to_path_buf());
    
    // Determine which parser to use
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let ast_parser = AstParser::new();
    
    let parser: Box<dyn LanguageParser> = if ast_parser.extensions().contains(&ext) {
        Box::new(ast_parser)
    } else {
        let regex_parser = BasicRegexParser::new();
        if regex_parser.extensions().contains(&ext) {
            Box::new(regex_parser)
        } else {
            return None;
        }
    };

    if let Ok(rel) = path.strip_prefix(&current_dir) {
        let known = HashSet::new(); 
        return Some(parser.parse_imports(&current_dir, rel, &content, &known));
    }
    
    // Fallback: use parent dir as root
    if let Some(parent) = path.parent() {
        if let Some(filename) = path.file_name() {
             let known = HashSet::new();
             return Some(parser.parse_imports(parent, Path::new(filename), &content, &known));
        }
    }
    
    None
}

fn find_project_root() -> Option<PathBuf> {
    let mut current = std::env::current_dir().ok()?;
    loop {
        if current.join(".git").exists() {
            return Some(current);
        }
        if !current.pop() {
            break;
        }
    }
    std::env::current_dir().ok()
}

fn sanitize_snippets(snippets: Option<HashMap<String, String>>) -> Option<HashMap<String, String>> {
    snippets.map(|mut m| {
        for v in m.values_mut() {
            if v.len() > MAX_SNIPPET_LEN {
                v.truncate(MAX_SNIPPET_LEN);
            }
        }
        m
    })
}

fn render_summary(vulns: &[Vulnerability], lang: Option<&str>) -> String {
    let mut crit = 0;
    let mut high = 0;
    let mut med = 0;
    let mut low = 0;
    for v in vulns {
        match v.severity {
            gitai_scanner::Severity::Critical => crit += 1,
            gitai_scanner::Severity::High => high += 1,
            gitai_scanner::Severity::Medium => med += 1,
            gitai_scanner::Severity::Low => low += 1,
        }
    }
    let mut lines = Vec::new();
    lines.push("修复建议生成（suggest_fix）".to_string());
    if let Some(lang) = lang {
        lines.push(format!("语言/框架: {lang}"));
    }
    lines.push(format!(
        "发现: {}（Critical {crit} / High {high} / Medium {med} / Low {low}）",
        vulns.len()
    ));
    lines.push("待生成：LLM 提示与上下文 JSON。".to_string());
    lines.join("\n")
}

fn render_prompt(
    vulns: &[Vulnerability],
    snippets: &Option<HashMap<String, String>>,
    deps: &Option<HashMap<String, DepContext>>,
    reqs: &Option<RequirementContext>,
    lang: Option<&str>,
) -> String {
    let mut prompt = String::new();
    prompt.push_str(
        "You are a senior application security engineer. Produce targeted fix guidance.\n",
    );
    prompt.push_str("- For each finding: explain root cause, propose fix steps, and show minimal code change or pseudo-diff.\n");
    prompt.push_str("- Do not invent code beyond provided snippets. If insufficient context, state what is missing.\n");
    prompt.push_str("- Keep output concise, structured per finding.\n\n");

    if let Some(lang) = lang {
        prompt.push_str(&format!("Language/framework hint: {lang}\n\n"));
    }

    if let Some(req) = reqs {
        prompt.push_str("Requirement context:\n");
        prompt.push_str(&format!("- repo: {repo}\n", repo = req.repo));
        prompt.push_str(&format!("- issue: #{n} {t}\n", n = req.number, t = req.title));
        prompt.push_str(&format!("- url: {u}\n", u = req.url));
        if !req.acceptance_criteria.is_empty() {
            prompt.push_str("- acceptance criteria:\n");
            for item in &req.acceptance_criteria {
                prompt.push_str(&format!("  - {item}\n"));
            }
        } else {
            prompt.push_str("- acceptance criteria: (missing)\n");
        }
        prompt.push('\n');
    }

    prompt.push_str("Findings:\n");
    for v in vulns {
        prompt.push_str(&format!(
            "- [{}] {} @ {}:{} :: {}\n",
            format_sev(&v.severity),
            v.id,
            v.location.file,
            v.location.line,
            v.title
        ));
        if !v.description.is_empty() {
            prompt.push_str(&format!("  desc: {}\n", v.description));
        }
        if !v.remediation.is_empty() {
            prompt.push_str(&format!("  hint: {}\n", v.remediation));
        }
    }

    if let Some(snips) = snippets {
        prompt.push_str("\nCode snippets (truncated):\n");
        for (file, snippet) in snips {
            prompt.push_str(&format!("--- {file} ---\n"));
            prompt.push_str(snippet);
            prompt.push('\n');
        }
    }

    if let Some(dep_map) = deps {
        prompt.push_str("\nDependency context:\n");
        for (file, dep) in dep_map {
            prompt.push_str(&format!("* {file}\n"));
            if let Some(up) = &dep.upstream
                && !up.is_empty()
            {
                prompt.push_str(&format!("  upstream: {}\n", up.join(", ")));
            }
            if let Some(down) = &dep.downstream
                && !down.is_empty()
            {
                prompt.push_str(&format!("  downstream: {}\n", down.join(", ")));
            }
        }
    }

    prompt.push_str("\nOutput format: list findings with fix summary and code suggestions (text or pseudo-diff). If unsure, ask for more context.");
    prompt
}

fn format_sev(sev: &gitai_scanner::Severity) -> &'static str {
    match sev {
        gitai_scanner::Severity::Critical => "Critical",
        gitai_scanner::Severity::High => "High",
        gitai_scanner::Severity::Medium => "Medium",
        gitai_scanner::Severity::Low => "Low",
    }
}
