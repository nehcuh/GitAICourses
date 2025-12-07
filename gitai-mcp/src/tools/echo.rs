//! Echo 工具实现
//!
//! 简单的回显工具，用于测试和演示。

use async_trait::async_trait;
use serde_json::{json, Value};
use std::collections::HashMap;

use crate::{
    error::Result,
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
        // 解析参数
        let message = match arguments {
            Some(args) => {
                // 尝试从参数中提取 message 字段
                if let Some(msg) = args.get("message") {
                    if let Some(text) = msg.as_str() {
                        text.to_string()
                    } else {
                        // 如果 message 不是字符串，序列化整个值
                        msg.to_string()
                    }
                } else {
                    // 如果没有 message 字段，使用整个参数
                    args.to_string()
                }
            }
            None => {
                // 没有参数时返回默认消息
                "No message provided".to_string()
            }
        };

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
        let result = tool.call(None).await.unwrap();

        assert!(result.is_error.is_none());
        assert_eq!(result.content.len(), 1);

        match &result.content[0] {
            ToolContent::Text { text } => {
                assert_eq!(text, "No message provided");
            }
            _ => panic!("Expected Text content"),
        }
    }

    #[tokio::test]
    async fn test_echo_with_non_string_message() {
        let tool = EchoTool::new();
        let args = json!({
            "message": 12345
        });

        let result = tool.call(Some(args)).await.unwrap();
        assert!(result.is_error.is_none());
        assert_eq!(result.content.len(), 1);

        match &result.content[0] {
            ToolContent::Text { text } => {
                assert_eq!(text, "12345");
            }
            _ => panic!("Expected Text content"),
        }
    }

    #[tokio::test]
    async fn test_echo_with_full_args() {
        let tool = EchoTool::new();
        let args = json!({
            "data": "test",
            "value": 123
        });

        let result = tool.call(Some(args)).await.unwrap();
        assert!(result.is_error.is_none());
        assert_eq!(result.content.len(), 1);

        match &result.content[0] {
            ToolContent::Text { text } => {
                // 当没有 message 字段时，应该回显整个 JSON
                assert!(text.contains("data"));
                assert!(text.contains("test"));
            }
            _ => panic!("Expected Text content"),
        }
    }

    #[test]
    fn test_echo_tool_default() {
        let tool = EchoTool::default();
        assert_eq!(tool.info().name, "echo");
    }
}
