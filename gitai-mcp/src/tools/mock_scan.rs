//! Mock scan tool: returns sample vulnerabilities for demonstration.

use async_trait::async_trait;
use gitai_scanner::{MockScanner, Vulnerability};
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
            "scan_mock",
            "Returns mock vulnerabilities for a code snippet (keywords: TODO/FIXME/password/api_key/token/secret/AKIA...).",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let (code, path) = parse_args(arguments);
        let findings: Vec<Vulnerability> = MockScanner::scan_snippet(&code, path.as_deref());
        let json_text = serde_json::to_string_pretty(&findings)
            .unwrap_or_else(|_| "[]".to_string());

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
