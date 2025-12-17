//! Echo 工具实现
//!
//! 简单的回显工具，用于测试和演示。

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

/// Echo 工具
///
/// 将输入的文本原样返回，用于测试工具调用流程。
pub struct EchoTool;

impl EchoTool {
    /// 创建新的 Echo 工具实例
    pub fn new() -> Self {
        Self
    }
}

impl Default for EchoTool {
    fn default() -> Self {
        Self::new()
    }
}

#[async_trait]
impl Tool for EchoTool {
    fn info(&self) -> ToolInfo {
        // 定义输入参数的 JSON Schema
        let mut properties = HashMap::new();
        properties.insert(
            "message".to_string(),
            json!({
                "type": "string",
                "description": "The message to echo back"
            }),
        );

        let input_schema = InputSchema::new("object")
            .with_required(vec!["message".to_string()])
            .with_properties(properties);

        ToolInfo::new(
            "echo",
            "Echoes back the provided message. Useful for testing tool calls.",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        #[derive(Deserialize)]
        struct EchoRequest {
            message: String,
        }

        let args = arguments.unwrap_or_else(|| json!({}));
        let req: EchoRequest =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;
        let message = req.message;
        if message.trim().is_empty() {
            return Err(McpError::InvalidParams("message must be a non-empty string".to_string()));
        }

        // 返回回显结果
        Ok(CallToolResult::success(vec![ToolContent::text(message)]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_echo_tool_info() {
        let tool = EchoTool::new();
        let info = tool.info();

        assert_eq!(info.name, "echo");
        assert!(info.description.to_lowercase().contains("echo"));
        assert_eq!(info.input_schema.schema_type, "object");
        assert_eq!(info.input_schema.required, Some(vec!["message".to_string()]));
    }

    #[tokio::test]
    async fn test_echo_with_message() {
        let tool = EchoTool::new();
        let args = json!({
            "message": "Hello, MCP!"
        });

        let result = tool.call(Some(args)).await.unwrap();
        assert!(result.is_error.is_none());
        assert_eq!(result.content.len(), 1);

        match &result.content[0] {
            ToolContent::Text { text } => {
                assert_eq!(text, "Hello, MCP!");
            }
            _ => panic!("Expected Text content"),
        }
    }

    #[tokio::test]
    async fn test_echo_without_message() {
        let tool = EchoTool::new();
        let err = tool.call(None).await.unwrap_err();
        assert!(matches!(err, McpError::InvalidParams(_)));
    }

    #[tokio::test]
    async fn test_echo_with_non_string_message() {
        let tool = EchoTool::new();
        let args = json!({
            "message": 12345
        });
        let err = tool.call(Some(args)).await.unwrap_err();
        assert!(matches!(err, McpError::InvalidParams(_)));
    }

    #[tokio::test]
    async fn test_echo_with_full_args() {
        let tool = EchoTool::new();
        let args = json!({
            "data": "test",
            "value": 123
        });
        let err = tool.call(Some(args)).await.unwrap_err();
        assert!(matches!(err, McpError::InvalidParams(_)));
    }

    #[test]
    fn test_echo_tool_default() {
        let tool = EchoTool;
        assert_eq!(tool.info().name, "echo");
    }
}
