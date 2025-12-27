use async_trait::async_trait;
use gitai_core::RequirementContext;
use gitai_scanner::Vulnerability;
use gitai_services::suggest_fix::{DepContext, SuggestFixInput, SuggestFixMode, suggest_fix};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::PathBuf;

use crate::{
    error::{McpError, Result},
    path_input::normalize_path_input,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

const MAX_VULNS: usize = 50;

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

        let mode = SuggestFixMode::parse(req.mode.as_deref());
        let out = suggest_fix(SuggestFixInput {
            vulnerabilities: req.vulnerabilities,
            code_snippets: req.code_snippets,
            dependencies: req.dependencies,
            requirements: req.requirements,
            language: req.language,
            mode,
            resolve_downstream: req.resolve_downstream.unwrap_or(false),
            root: req
                .root
                .take()
                .map(|r| PathBuf::from(normalize_path_input(&r))),
        })
        .map_err(|e| McpError::InvalidParams(e.to_string()))?;

        let mut contents = Vec::new();
        if mode == SuggestFixMode::Text || mode == SuggestFixMode::Both {
            contents.push(ToolContent::text(out.summary));
        }
        if mode == SuggestFixMode::Json || mode == SuggestFixMode::Both {
            let json_text = serde_json::to_string_pretty(&out.payload_json)
                .unwrap_or_else(|_| out.payload_json.to_string());
            contents.push(ToolContent::text(json_text));
        }

        Ok(CallToolResult::success(contents))
    }
}
