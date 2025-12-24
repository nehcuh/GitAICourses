use async_trait::async_trait;
use gitai_core::graph::symbol_graph::SymbolGraphV1;
use gitai_core::{GuardReport, ScanEnvelopeV1, SourceEdge};
use gitai_scanner::Vulnerability;
use serde::Deserialize;
use serde_json::{Value, json};
use std::path::Path;

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

pub struct JsonlValidateTool;

impl JsonlValidateTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for JsonlValidateTool {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Deserialize)]
struct ValidateRequest {
    path: String,
    kind: Option<String>, // scan | scan_envelope | arch | guard | symbol_graph | any
}

#[async_trait]
impl Tool for JsonlValidateTool {
    fn info(&self) -> ToolInfo {
        let input_schema = InputSchema::new("object")
            .with_required(vec!["path".into()])
            .with_properties({
                let mut props = std::collections::HashMap::new();
                props.insert(
                    "path".into(),
                    json!({"type":"string","description":"Path to JSONL file to validate"}),
                );
                props.insert(
                    "kind".into(),
                    json!({"type":"string","enum":["scan","scan_envelope","arch","guard","symbol_graph","any"],"description":"Optional schema hint: scan (Vulnerability), scan_envelope (ScanEnvelopeV1), arch (SourceEdge[] or SourceEdge), guard (GuardReport), symbol_graph (SymbolGraphV1), any (just JSON)"}),
                );
                props
            });

        ToolInfo::new(
            "validate_jsonl",
            "Validate a JSONL file for well-formed entries (scan results, scan envelopes, arch edges, guard reports, or symbol graphs).",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let mut req: ValidateRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        req.path = req.path.trim().to_string();
        if req.path.is_empty() {
            return Err(McpError::InvalidParams("path must be a non-empty string".to_string()));
        }
        if req.path.ends_with(std::path::MAIN_SEPARATOR) {
            return Err(McpError::InvalidParams("path must be a file path".to_string()));
        }

        let kind = req
            .kind
            .take()
            .unwrap_or_else(|| "any".into())
            .trim()
            .to_ascii_lowercase();
        match kind.as_str() {
            "scan" | "scan_envelope" | "arch" | "guard" | "symbol_graph" | "any" => {}
            _ => {
                return Err(McpError::InvalidParams(
                    "kind must be one of: scan | scan_envelope | arch | guard | symbol_graph | any"
                        .to_string(),
                ));
            }
        }

        let path = req.path.clone();

        let (summary, payload) = tokio::task::spawn_blocking(move || {
            if !Path::new(&path).exists() {
                return Err(McpError::InvalidParams("path does not exist".to_string()));
            }
            let content = std::fs::read_to_string(&path)
                .map_err(|e| McpError::InvalidParams(format!("read error: {e}")))?;

            let mut total = 0usize;
            let mut ok = 0usize;
            let mut errors = Vec::new();

            for (idx, line) in content.lines().enumerate() {
                let line_no = idx + 1;
                let trimmed = line.trim();
                if trimmed.is_empty() {
                    continue;
                }
                total += 1;
                let res = match kind.as_str() {
                    "scan" => serde_json::from_str::<Vulnerability>(trimmed).map(|_| ()),
                    "scan_envelope" => serde_json::from_str::<ScanEnvelopeV1>(trimmed).map(|_| ()),
                    "arch" => {
                        if serde_json::from_str::<SourceEdge>(trimmed).is_ok() {
                            Ok(())
                        } else {
                            serde_json::from_str::<Vec<SourceEdge>>(trimmed).map(|_| ())
                        }
                    }
                    "guard" => serde_json::from_str::<GuardReport>(trimmed).map(|_| ()),
                    "symbol_graph" => serde_json::from_str::<SymbolGraphV1>(trimmed).map(|_| ()),
                    _ => serde_json::from_str::<Value>(trimmed).map(|_| ()),
                };
                if res.is_ok() {
                    ok += 1;
                } else if let Err(e) = res {
                    errors.push(json!({"line": line_no, "error": e.to_string()}));
                }
            }

            let payload = json!({
                "path": path,
                "kind": kind,
                "total": total,
                "parsed": ok,
                "errors": errors
            });

            let json_text =
                serde_json::to_string_pretty(&payload).unwrap_or_else(|_| payload.to_string());
            let summary_text = format_jsonl_summary(&payload);
            Ok::<(String, String), McpError>((summary_text, json_text))
        })
        .await
        .map_err(|e| McpError::InternalError(e.to_string()))??;

        Ok(CallToolResult::success(vec![
            ToolContent::text(format!("{summary}\n\n原始 JSON 已作为第二段输出。")),
            ToolContent::text(payload),
        ]))
    }
}

fn format_jsonl_summary(payload: &Value) -> String {
    let path = payload
        .get("path")
        .and_then(Value::as_str)
        .unwrap_or("<unknown>");
    let kind = payload
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("<unknown>");
    let total = payload
        .get("total")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let parsed = payload
        .get("parsed")
        .and_then(Value::as_u64)
        .unwrap_or_default();
    let errors = payload
        .get("errors")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);

    let mut lines = Vec::new();
    lines.push("JSONL 校验（validate_jsonl）".to_string());
    lines.push(format!("文件: {path}"));
    lines.push(format!("类型: {kind}"));
    lines.push(format!("结果: {parsed}/{total}（错误 {errors}）"));

    // 添加类型特定的说明
    match kind {
        "scan" => {
            lines.push("说明: 每行应为 Vulnerability 对象".to_string());
        }
        "scan_envelope" => {
            lines.push(
                "说明: 每行应为 ScanEnvelopeV1 对象（包含 version, engine, findings 等）"
                    .to_string(),
            );
        }
        "arch" => {
            lines.push("说明: 每行应为 SourceEdge 对象或 SourceEdge 数组".to_string());
        }
        "guard" => {
            lines.push("说明: 每行应为 GuardReport 对象".to_string());
        }
        "symbol_graph" => {
            lines.push("说明: 每行应为 SymbolGraphV1 对象".to_string());
        }
        _ => {
            lines.push("说明: 仅验证 JSON 格式，不检查 schema".to_string());
        }
    }

    if let Some(errs) = payload.get("errors").and_then(Value::as_array) {
        if !errs.is_empty() {
            lines.push(String::new());
            lines.push("错误详情（最多显示 5 条）：".to_string());
            for e in errs.iter().take(5) {
                let line = e.get("line").and_then(Value::as_u64).unwrap_or(0);
                let msg = e.get("error").and_then(Value::as_str).unwrap_or("");
                if line > 0 && !msg.is_empty() {
                    lines.push(format!("- Line {line}: {msg}"));
                }
            }
            if errs.len() > 5 {
                lines.push(format!("… 省略 {} 条错误。", errs.len() - 5));
            }
        }
    }

    lines.join("\n")
}
