use async_trait::async_trait;
use gitai_core::RequirementContext;
use gitai_scanner::Vulnerability;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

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
        let snippets = sanitize_snippets(req.code_snippets.take());

        let summary = render_summary(&req.vulnerabilities, lang.as_deref());
        let prompt = render_prompt(
            &req.vulnerabilities,
            &snippets,
            &req.dependencies,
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
                "dependencies": req.dependencies,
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
