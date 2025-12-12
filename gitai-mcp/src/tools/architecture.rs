use async_trait::async_trait;
use gitai_core::{ImpactAnalyzer, ImpactResult};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::{
    error::Result,
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

#[derive(Deserialize)]
struct Edge {
    from: String,
    to: String,
}

#[derive(Deserialize)]
struct ImpactRequest {
    target: String,
    edges: Vec<Edge>,
}

pub struct ArchitectureTool;

impl ArchitectureTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for ArchitectureTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for ArchitectureTool {
    fn info(&self) -> ToolInfo {
        let input_schema = InputSchema::new("object")
            .with_required(vec!["target".to_string(), "edges".to_string()])
            .with_properties({
                let mut props = std::collections::HashMap::new();
                props.insert(
                    "target".into(),
                    json!({"type":"string","description":"Node to analyze"}),
                );
                props.insert(
                    "edges".into(),
                    json!({
                        "type": "array",
                        "items": {
                            "type": "object",
                            "properties": {
                                "from": {"type": "string"},
                                "to": {"type": "string"}
                            },
                            "required": ["from","to"]
                        }
                    }),
                );
                props
            });

        ToolInfo::new(
            "architecture_summary",
            "Analyzes dependency impact for a target node using provided edges.",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let req: ImpactRequest = serde_json::from_value(arguments.unwrap_or_default())
            .map_err(|e| crate::error::McpError::InvalidParams(e.to_string()))?;

        let mut analyzer = ImpactAnalyzer::new();
        for edge in &req.edges {
            analyzer.add_dependency(&edge.from, &edge.to);
        }

        let impact: ImpactResult = analyzer
            .impact(&req.target)
            .unwrap_or(ImpactResult {
                target: req.target.clone(),
                downstream: Vec::new(),
                upstream: Vec::new(),
            });

        let summary = format!(
            "Target: {}\nUpstream: {}\nDownstream: {}",
            impact.target,
            impact.upstream.join(", "),
            impact.downstream.join(", ")
        );

        let payload = json!({
            "target": impact.target,
            "upstream": impact.upstream,
            "downstream": impact.downstream,
            "summary": summary
        });

        Ok(CallToolResult::success(vec![ToolContent::text(
            serde_json::to_string_pretty(&payload).unwrap_or_else(|_| summary),
        )]))
    }
}
