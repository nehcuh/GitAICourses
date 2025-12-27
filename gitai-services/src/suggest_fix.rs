use gitai_core::RequirementContext;
use gitai_core::graph::ast_parser::AstParser;
use gitai_core::graph::discovery::AutoDiscoveryGuardrails;
use gitai_core::graph::parser::{BasicRegexParser, LanguageParser};
use gitai_core::graph::{SourceGraph, build_analyzer};
use gitai_io::discovery::DiscoveryEngine;
use gitai_io::queries::FsQuerySource;
use gitai_scanner::Vulnerability;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tracing::{info, warn};

const MAX_VULNS: usize = 50;
const MAX_SNIPPET_LEN: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuggestFixMode {
    Text,
    Json,
    Both,
}

impl SuggestFixMode {
    pub fn parse(raw: Option<&str>) -> Self {
        match raw.unwrap_or("both").trim().to_ascii_lowercase().as_str() {
            "text" => Self::Text,
            "json" => Self::Json,
            _ => Self::Both,
        }
    }
}

#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct DepContext {
    pub upstream: Option<Vec<String>>,
    pub downstream: Option<Vec<String>>,
}

#[derive(Debug, Clone)]
pub struct SuggestFixInput {
    pub vulnerabilities: Vec<Vulnerability>,
    pub code_snippets: Option<HashMap<String, String>>,
    pub dependencies: Option<HashMap<String, DepContext>>,
    pub requirements: Option<RequirementContext>,
    pub language: Option<String>,
    pub mode: SuggestFixMode,
    pub resolve_downstream: bool,
    pub root: Option<PathBuf>,
}

#[derive(Debug, Clone)]
pub struct SuggestFixOutput {
    pub summary: String,
    pub payload_json: Value,
}

#[derive(Debug, thiserror::Error)]
pub enum SuggestFixError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("internal error: {0}")]
    Internal(String),
}

pub fn suggest_fix(input: SuggestFixInput) -> Result<SuggestFixOutput, SuggestFixError> {
    if input.vulnerabilities.is_empty() {
        return Err(SuggestFixError::InvalidParams(
            "vulnerabilities must be a non-empty array".to_string(),
        ));
    }
    if input.vulnerabilities.len() > MAX_VULNS {
        return Err(SuggestFixError::InvalidParams(format!(
            "vulnerabilities exceed limit {MAX_VULNS}"
        )));
    }

    let lang = input.language.as_deref();
    let mut snippets = sanitize_snippets(input.code_snippets);
    let mut dependencies = input.dependencies.unwrap_or_default();

    let impact_analyzer = if input.resolve_downstream {
        let root = input
            .root
            .clone()
            .or_else(find_project_root)
            .unwrap_or_else(|| PathBuf::from("."));

        let mut engine = DiscoveryEngine::new(1000, AutoDiscoveryGuardrails::default());
        engine.register_parser(Arc::new(BasicRegexParser::new()));
        engine.register_parser(Arc::new(AstParser::with_query_source(Arc::new(
            FsQuerySource::new(),
        ))));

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

    for v in &input.vulnerabilities {
        let file_path = &v.location.file;

        let has_snippet = snippets.as_ref().is_some_and(|m| m.contains_key(file_path));
        if !has_snippet && let Some(snip) = read_snippet(file_path, v.location.line) {
            let map = snippets.get_or_insert_with(HashMap::new);
            map.insert(file_path.clone(), snip);
        }

        let entry = dependencies
            .entry(file_path.clone())
            .or_insert_with(|| DepContext { upstream: None, downstream: None });

        if entry.upstream.is_none()
            && let Some(deps) = get_imports(file_path)
        {
            entry.upstream = Some(deps);
        }

        if let Some(analyzer) = &impact_analyzer
            && entry.downstream.is_none()
        {
            if let Some(impact) = analyzer.impact(file_path) {
                entry.downstream = Some(impact.upstream);
            } else {
                let root = input
                    .root
                    .clone()
                    .or_else(find_project_root)
                    .unwrap_or_else(|| PathBuf::from("."));
                let p = Path::new(file_path);
                if p.is_absolute()
                    && let Ok(rel) = p.strip_prefix(&root)
                {
                    let rel_str = rel.to_string_lossy().replace('\\', "/");
                    if let Some(impact) = analyzer.impact(&rel_str) {
                        entry.downstream = Some(impact.upstream);
                    }
                }
            }
        }
    }

    let dependencies = if dependencies.is_empty() { None } else { Some(dependencies) };
    let summary = render_summary(&input.vulnerabilities, lang);
    let prompt =
        render_prompt(&input.vulnerabilities, &snippets, &dependencies, &input.requirements, lang);

    let payload_json = json!({
        "prompt": prompt,
        "vulnerabilities": input.vulnerabilities,
        "code_snippets": snippets,
        "dependencies": dependencies,
        "requirements": input.requirements,
        "language": input.language,
    });

    Ok(SuggestFixOutput { summary, payload_json })
}

fn read_snippet(path_str: &str, line: u32) -> Option<String> {
    let path = Path::new(path_str);
    if !path.exists() {
        warn!("read_snippet: file not found: {:?}", path);
        return None;
    }
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) => {
            warn!("read_snippet: error reading file {:?}: {}", path, e);
            return None;
        }
    };
    let lines: Vec<&str> = content.lines().collect();
    let total_lines = lines.len();
    if total_lines == 0 {
        warn!("read_snippet: empty file: {:?}", path);
        return None;
    }

    let target_idx = (line as usize).saturating_sub(1);
    let start = target_idx.saturating_sub(20);
    let end = (target_idx + 20).min(total_lines);

    if start >= end {
        warn!("read_snippet: range error {:?} line={} start={} end={}", path, line, start, end);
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
    let current_dir = std::env::current_dir()
        .ok()
        .unwrap_or_else(|| PathBuf::from("."));

    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    let ast_parser = AstParser::with_query_source(Arc::new(FsQuerySource::new()));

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

    if let Some(parent) = path.parent()
        && let Some(filename) = path.file_name()
    {
        let known = HashSet::new();
        return Some(parser.parse_imports(parent, Path::new(filename), &content, &known));
    }

    None
}

fn find_project_root() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("GITAI_ROOT") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }

    let mut current = std::env::current_dir().ok()?;
    loop {
        if current.join(".git").exists() || current.join(".gitai").exists() {
            return Some(current);
        }
        if !current.pop() {
            break;
        }
    }
    std::env::current_dir().ok()
}

fn sanitize_snippets(
    mut snippets: Option<HashMap<String, String>>,
) -> Option<HashMap<String, String>> {
    if let Some(map) = snippets.as_mut() {
        for v in map.values_mut() {
            if v.len() > MAX_SNIPPET_LEN {
                v.truncate(MAX_SNIPPET_LEN);
            }
        }
    }
    snippets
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
    let config = PromptsConfig::load();
    let cfg = &config.suggest_fix;

    let mut prompt = String::new();
    prompt.push_str(&cfg.role);
    prompt.push('\n');
    prompt.push_str(&cfg.instructions);
    prompt.push_str("\n\n");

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

    prompt.push('\n');
    prompt.push_str(&cfg.output_format);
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

#[derive(Deserialize, Debug, Clone, Default)]
struct PromptsConfig {
    #[serde(default)]
    suggest_fix: SuggestFixConfig,
}

#[derive(Deserialize, Debug, Clone)]
struct SuggestFixConfig {
    role: String,
    instructions: String,
    output_format: String,
}

impl Default for SuggestFixConfig {
    fn default() -> Self {
        Self {
            role: "You are a senior application security engineer. Produce targeted fix guidance."
                .to_string(),
            instructions: r#"- For each finding: explain root cause, propose fix steps, and show minimal code change or pseudo-diff.
- Do not invent code beyond provided snippets. If insufficient context, state what is missing.
- Keep output concise, structured per finding."#
                .to_string(),
            output_format: "Output format: list findings with fix summary and code suggestions (text or pseudo-diff). If unsure, ask for more context.".to_string(),
        }
    }
}

impl PromptsConfig {
    fn load() -> Self {
        if let Some(root) = find_project_root() {
            let path = root.join(".gitai").join("prompts.toml");
            if path.exists()
                && let Some(cfg) = Self::load_from_path(&path)
            {
                info!("Loaded project-level prompt config from {}", path.display());
                return cfg;
            }
        }

        if let Some(home) = home_dir() {
            let path = home.join(".config").join("gitai").join("prompts.toml");
            if path.exists()
                && let Some(cfg) = Self::load_from_path(&path)
            {
                info!("Loaded user-level prompt config from {}", path.display());
                return cfg;
            }
        }

        Self::default()
    }

    fn load_from_path(path: &Path) -> Option<Self> {
        match fs::read_to_string(path) {
            Ok(content) => match toml::from_str(&content) {
                Ok(config) => Some(config),
                Err(e) => {
                    warn!("Failed to parse prompt config at {}: {}", path.display(), e);
                    None
                }
            },
            Err(e) => {
                warn!("Failed to read prompt config at {}: {}", path.display(), e);
                None
            }
        }
    }
}

fn home_dir() -> Option<PathBuf> {
    std::env::var("HOME").ok().map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitai_scanner::{Location, Severity};

    #[test]
    fn suggest_fix_returns_prompt_payload() {
        let vuln = Vulnerability {
            id: "RULE001".to_string(),
            severity: Severity::High,
            title: "Hardcoded password".to_string(),
            description: "Hardcoded secret detected".to_string(),
            remediation: "Move to secrets manager".to_string(),
            location: Location { file: "src/main.rs".to_string(), line: 10 },
        };

        let out = suggest_fix(SuggestFixInput {
            vulnerabilities: vec![vuln],
            code_snippets: None,
            dependencies: None,
            requirements: None,
            language: Some("rust".to_string()),
            mode: SuggestFixMode::Both,
            resolve_downstream: false,
            root: None,
        })
        .unwrap();

        assert!(!out.summary.is_empty());
        assert!(
            out.payload_json
                .get("prompt")
                .and_then(Value::as_str)
                .is_some()
        );
    }
}
