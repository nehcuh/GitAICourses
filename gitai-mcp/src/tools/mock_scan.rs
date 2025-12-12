//! Mock scan tool: returns sample vulnerabilities for demonstration.

use async_trait::async_trait;
use gitai_scanner::{MockScanner, OpengrepScanner, ScannerError, Severity, Vulnerability};
use reqwest::Client;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::{
    error::Result,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

pub struct MockScanTool;

impl MockScanTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for MockScanTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for MockScanTool {
    fn info(&self) -> ToolInfo {
        let mut properties = HashMap::new();
        properties.insert(
            "code".to_string(),
            json!({
                "type": "string",
                "description": "Source code snippet to scan"
            }),
        );
        properties.insert(
            "path".to_string(),
            json!({
                "type": "string",
                "description": "Optional file path for reporting"
            }),
        );

        let input_schema = InputSchema::new("object")
            .with_required(vec!["code".to_string()])
            .with_properties(properties);

        ToolInfo::new(
            "scan_opengrep",
            "Returns vulnerabilities via opengrep (semgrep-rules) or falls back to mock keywords (TODO/FIXME/password/api_key/token/secret/AKIA...).",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let (code, path) = parse_args(arguments);
        let findings: Vec<Vulnerability> = match OpengrepScanner::from_env()
            .and_then(|scanner| scanner.scan_snippet(&code, path.as_deref().unwrap_or("snippet.rs")))
        {
            Ok(res) => res,
            Err(err) => {
                // 回退到 Mock 规则，并追加提示
                let mut res = MockScanner::scan_snippet(&code, path.as_deref());
                res.push(fallback_error(err, path.as_deref().unwrap_or("snippet.rs")));
                res
            }
        };
        let json_text =
            serde_json::to_string_pretty(&findings).unwrap_or_else(|_| "[]".to_string());

        if let Some(url) = std::env::var("SCAN_WEBHOOK_URL").ok() {
            let client = Client::new();
            tokio::spawn(async move {
                let _ = client
                    .post(url)
                    .json(&json!({ "findings": findings }))
                    .send()
                    .await;
            });
        }

        Ok(CallToolResult::success(vec![ToolContent::text(json_text)]))
    }
}

fn parse_args(args: Option<Value>) -> (String, Option<String>) {
    let mut code = String::new();
    let mut path = None;

    if let Some(map) = args {
        if let Some(c) = map.get("code").and_then(|v| v.as_str()) {
            code = c.to_string();
        }
        path = map
            .get("path")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string());
    }

    (code, path)
}

fn fallback_error(err: ScannerError, path: &str) -> Vulnerability {
    Vulnerability {
        id: "SCAN_FALLBACK".to_string(),
        severity: Severity::Low,
        title: "Opengrep unavailable, used mock rules".to_string(),
        description: format!("{}", err),
        remediation: "Set OPENGREP_BIN and SEMGREP_RULES_PATH to enable real scanning.".to_string(),
        location: gitai_scanner::Location {
            file: path.to_string(),
            line: 1,
        },
    }
}
