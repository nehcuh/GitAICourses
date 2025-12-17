//! MCP 工具系统
//!
//! 定义工具接口、工具注册表和工具调用相关的数据结构。

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Instant;
use tracing::{info, warn};

use crate::error::{McpError, Result};

/// 工具输入参数的 JSON Schema
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InputSchema {
    /// Schema 类型（通常是 "object"）
    #[serde(rename = "type")]
    pub schema_type: String,
    /// 必需的参数列表
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<Vec<String>>,
    /// 属性定义
    #[serde(skip_serializing_if = "Option::is_none")]
    pub properties: Option<HashMap<String, Value>>,
}

impl InputSchema {
    /// 创建一个新的 InputSchema
    pub fn new(schema_type: impl Into<String>) -> Self {
        Self { schema_type: schema_type.into(), required: None, properties: None }
    }

    /// 设置必需的参数
    pub fn with_required(mut self, required: Vec<String>) -> Self {
        self.required = Some(required);
        self
    }

    /// 设置属性定义
    pub fn with_properties(mut self, properties: HashMap<String, Value>) -> Self {
        self.properties = Some(properties);
        self
    }
}

/// 工具描述信息
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ToolInfo {
    /// 工具名称
    pub name: String,
    /// 工具描述
    pub description: String,
    /// 输入参数的 JSON Schema
    pub input_schema: InputSchema,
}

impl ToolInfo {
    /// 创建新的工具描述信息
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        input_schema: InputSchema,
    ) -> Self {
        Self { name: name.into(), description: description.into(), input_schema }
    }
}

/// 工具调用请求参数
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct CallToolParams {
    /// 工具名称
    pub name: String,
    /// 工具参数
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
}

/// 工具调用结果
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CallToolResult {
    /// 工具输出内容
    pub content: Vec<ToolContent>,
    /// 是否是错误
    #[serde(skip_serializing_if = "Option::is_none")]
    pub is_error: Option<bool>,
}

impl CallToolResult {
    /// 创建成功的工具调用结果
    pub fn success(content: Vec<ToolContent>) -> Self {
        Self { content, is_error: None }
    }

    /// 创建错误的工具调用结果
    pub fn error(content: Vec<ToolContent>) -> Self {
        Self { content, is_error: Some(true) }
    }
}

/// 工具输出内容
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ToolContent {
    /// 文本内容
    Text {
        /// 文本内容
        text: String,
    },
    /// 图片内容
    Image {
        /// 图片数据（base64编码）
        data: String,
        /// MIME 类型
        #[serde(rename = "mimeType")]
        mime_type: String,
    },
    /// 资源内容
    Resource {
        /// 资源 URI
        uri: String,
        /// MIME 类型（可选）
        #[serde(skip_serializing_if = "Option::is_none")]
        #[serde(rename = "mimeType")]
        mime_type: Option<String>,
    },
}

impl ToolContent {
    /// 创建文本内容
    pub fn text(text: impl Into<String>) -> Self {
        ToolContent::Text { text: text.into() }
    }

    /// 创建图片内容
    pub fn image(data: impl Into<String>, mime_type: impl Into<String>) -> Self {
        ToolContent::Image { data: data.into(), mime_type: mime_type.into() }
    }

    /// 创建资源内容
    pub fn resource(uri: impl Into<String>) -> Self {
        ToolContent::Resource { uri: uri.into(), mime_type: None }
    }

    /// 为资源内容设置 MIME 类型
    pub fn with_mime_type(mut self, mime_type: impl Into<String>) -> Self {
        if let ToolContent::Resource { mime_type: ref mut mt, .. } = self {
            *mt = Some(mime_type.into());
        }
        self
    }
}

/// 工具列表请求的响应
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ListToolsResult {
    /// 工具列表
    pub tools: Vec<ToolInfo>,
}

/// 工具 trait
///
/// 所有 MCP 工具都需要实现此 trait
#[async_trait]
pub trait Tool: Send + Sync {
    /// 获取工具信息
    fn info(&self) -> ToolInfo;

    /// 执行工具调用
    ///
    /// # 参数
    ///
    /// * `arguments` - 工具参数（JSON 格式）
    ///
    /// # 返回
    ///
    /// 返回工具执行结果
    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult>;
}

/// 工具注册表
///
/// 管理所有已注册的工具
pub struct ToolRegistry {
    /// 工具映射表（工具名 -> 工具实例）
    tools: HashMap<String, Arc<dyn Tool>>,
}

impl ToolRegistry {
    /// 创建新的工具注册表
    pub fn new() -> Self {
        Self { tools: HashMap::new() }
    }

    /// 注册工具
    ///
    /// # 参数
    ///
    /// * `tool` - 工具实例
    ///
    /// # 错误
    ///
    /// 如果工具名称已存在，返回错误
    pub fn register(&mut self, tool: Arc<dyn Tool>) -> Result<()> {
        let info = tool.info();
        if self.tools.contains_key(&info.name) {
            return Err(McpError::InvalidRequest(format!(
                "Tool '{}' already registered",
                info.name
            )));
        }
        self.tools.insert(info.name.clone(), tool);
        Ok(())
    }

    /// 获取工具
    ///
    /// # 参数
    ///
    /// * `name` - 工具名称
    ///
    /// # 返回
    ///
    /// 如果工具存在，返回工具实例
    pub fn get(&self, name: &str) -> Option<Arc<dyn Tool>> {
        self.tools.get(name).cloned()
    }

    /// 列出所有工具
    pub fn list(&self) -> Vec<ToolInfo> {
        let mut tools: Vec<ToolInfo> = self.tools.values().map(|tool| tool.info()).collect();
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        tools
    }

    /// 调用工具
    ///
    /// # 参数
    ///
    /// * `name` - 工具名称
    /// * `arguments` - 工具参数
    ///
    /// # 返回
    ///
    /// 返回工具执行结果
    ///
    /// # 错误
    ///
    /// 如果工具不存在，返回错误
    pub async fn call(&self, name: &str, arguments: Option<Value>) -> Result<CallToolResult> {
        let tool = self
            .get(name)
            .ok_or_else(|| McpError::MethodNotFound(format!("Tool '{}' not found", name)))?;

        let started = Instant::now();
        let result = tool.call(arguments).await;
        let duration_ms = started.elapsed().as_millis();

        match &result {
            Ok(res) => {
                let (truncated_reason, used_fallback) = inspect_tool_payload(&res.content);
                info!(
                    tool_name = name,
                    duration_ms,
                    is_error = res.is_error.unwrap_or(false),
                    truncated_reason = truncated_reason.as_deref().unwrap_or(""),
                    used_fallback,
                    "tool call finished"
                );
            }
            Err(err) => {
                warn!(tool_name = name, duration_ms, error = %err, "tool call failed");
            }
        }

        result
    }

    /// 获取已注册工具的数量
    pub fn len(&self) -> usize {
        self.tools.len()
    }

    /// 检查是否为空
    pub fn is_empty(&self) -> bool {
        self.tools.is_empty()
    }
}

impl Default for ToolRegistry {
    fn default() -> Self {
        Self::new()
    }
}

fn inspect_tool_payload(contents: &[ToolContent]) -> (Option<String>, bool) {
    let mut truncated_reason = None;
    let mut used_fallback = false;

    for content in contents {
        let ToolContent::Text { text } = content else { continue };
        let Ok(json) = serde_json::from_str::<Value>(text) else { continue };
        if truncated_reason.is_none() {
            if let Some(reason) = json
                .pointer("/auto_summary/truncated_reason")
                .and_then(Value::as_str)
            {
                truncated_reason = Some(reason.to_string());
            } else if let Some(reason) = json.get("truncated_reason").and_then(Value::as_str) {
                truncated_reason = Some(reason.to_string());
            }
        }
        if !used_fallback && contains_fallback(&json) {
            used_fallback = true;
        }
        if truncated_reason.is_some() && used_fallback {
            break;
        }
    }

    (truncated_reason, used_fallback)
}

fn contains_fallback(value: &Value) -> bool {
    match value {
        Value::Array(arr) => arr.iter().any(contains_fallback),
        Value::Object(map) => {
            if map.get("id").and_then(Value::as_str) == Some("SCAN_FALLBACK") {
                return true;
            }
            map.values().any(contains_fallback)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    // 测试用的简单工具
    struct TestTool {
        name: String,
        description: String,
    }

    #[async_trait]
    impl Tool for TestTool {
        fn info(&self) -> ToolInfo {
            ToolInfo::new(&self.name, &self.description, InputSchema::new("object"))
        }

        async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
            let text = if let Some(args) = arguments {
                format!("{}: {}", self.name, args)
            } else {
                format!("{}: no arguments", self.name)
            };
            Ok(CallToolResult::success(vec![ToolContent::text(text)]))
        }
    }

    #[test]
    fn test_input_schema_creation() {
        let schema = InputSchema::new("object")
            .with_required(vec!["param1".to_string()])
            .with_properties({
                let mut props = HashMap::new();
                props.insert("param1".to_string(), json!({"type": "string"}));
                props
            });

        assert_eq!(schema.schema_type, "object");
        assert_eq!(schema.required, Some(vec!["param1".to_string()]));
        assert!(schema.properties.is_some());
    }

    #[test]
    fn test_tool_info_creation() {
        let info = ToolInfo::new("test_tool", "A test tool", InputSchema::new("object"));

        assert_eq!(info.name, "test_tool");
        assert_eq!(info.description, "A test tool");
        assert_eq!(info.input_schema.schema_type, "object");
    }

    #[test]
    fn test_tool_content_text() {
        let content = ToolContent::text("Hello, world!");
        match content {
            ToolContent::Text { text } => assert_eq!(text, "Hello, world!"),
            _ => panic!("Expected Text content"),
        }
    }

    #[test]
    fn test_tool_content_image() {
        let content = ToolContent::image("base64data", "image/png");
        match content {
            ToolContent::Image { data, mime_type } => {
                assert_eq!(data, "base64data");
                assert_eq!(mime_type, "image/png");
            }
            _ => panic!("Expected Image content"),
        }
    }

    #[test]
    fn test_tool_content_resource() {
        let content = ToolContent::resource("file:///test.txt").with_mime_type("text/plain");

        match content {
            ToolContent::Resource { uri, mime_type } => {
                assert_eq!(uri, "file:///test.txt");
                assert_eq!(mime_type, Some("text/plain".to_string()));
            }
            _ => panic!("Expected Resource content"),
        }
    }

    #[test]
    fn test_call_tool_result_success() {
        let result = CallToolResult::success(vec![ToolContent::text("success")]);
        assert!(result.is_error.is_none());
        assert_eq!(result.content.len(), 1);
    }

    #[test]
    fn test_call_tool_result_error() {
        let result = CallToolResult::error(vec![ToolContent::text("error")]);
        assert_eq!(result.is_error, Some(true));
    }

    #[test]
    fn test_registry_creation() {
        let registry = ToolRegistry::new();
        assert!(registry.is_empty());
        assert_eq!(registry.len(), 0);
    }

    #[test]
    fn test_registry_register() {
        let mut registry = ToolRegistry::new();
        let tool =
            Arc::new(TestTool { name: "test".to_string(), description: "Test tool".to_string() });

        assert!(registry.register(tool).is_ok());
        assert_eq!(registry.len(), 1);
        assert!(!registry.is_empty());
    }

    #[test]
    fn test_registry_register_duplicate() {
        let mut registry = ToolRegistry::new();
        let tool1 =
            Arc::new(TestTool { name: "test".to_string(), description: "Test tool 1".to_string() });
        let tool2 =
            Arc::new(TestTool { name: "test".to_string(), description: "Test tool 2".to_string() });

        registry.register(tool1).unwrap();
        let result = registry.register(tool2);
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), McpError::InvalidRequest(_)));
    }

    #[test]
    fn test_registry_get() {
        let mut registry = ToolRegistry::new();
        let tool =
            Arc::new(TestTool { name: "test".to_string(), description: "Test tool".to_string() });

        registry.register(tool).unwrap();

        let retrieved = registry.get("test");
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().info().name, "test");

        let not_found = registry.get("nonexistent");
        assert!(not_found.is_none());
    }

    #[test]
    fn test_registry_list() {
        let mut registry = ToolRegistry::new();
        let tool1 =
            Arc::new(TestTool { name: "tool1".to_string(), description: "Tool 1".to_string() });
        let tool2 =
            Arc::new(TestTool { name: "tool2".to_string(), description: "Tool 2".to_string() });

        registry.register(tool1).unwrap();
        registry.register(tool2).unwrap();

        let list = registry.list();
        assert_eq!(list.len(), 2);

        let names: Vec<&str> = list.iter().map(|info| info.name.as_str()).collect();
        assert!(names.contains(&"tool1"));
        assert!(names.contains(&"tool2"));
    }

    #[tokio::test]
    async fn test_registry_call() {
        let mut registry = ToolRegistry::new();
        let tool =
            Arc::new(TestTool { name: "echo".to_string(), description: "Echo tool".to_string() });

        registry.register(tool).unwrap();

        let result = registry.call("echo", Some(json!({"text": "hello"}))).await;
        assert!(result.is_ok());

        let call_result = result.unwrap();
        assert_eq!(call_result.content.len(), 1);
    }

    #[tokio::test]
    async fn test_registry_call_not_found() {
        let registry = ToolRegistry::new();
        let result = registry.call("nonexistent", None).await;
        assert!(result.is_err());
        assert!(matches!(result.unwrap_err(), McpError::MethodNotFound(_)));
    }

    #[test]
    fn test_inspect_tool_payload_extracts_truncated_and_fallback() {
        let contents = vec![
            ToolContent::text(r#"{"auto_summary":{"truncated_reason":"time_budget"},"ok":true}"#),
            ToolContent::text(
                r#"[{"id":"SCAN_FALLBACK","title":"fallback","severity":"Low","location":{"file":"a","line":1}}]"#,
            ),
        ];
        let (reason, used_fallback) = inspect_tool_payload(&contents);
        assert_eq!(reason.as_deref(), Some("time_budget"));
        assert!(used_fallback);
    }

    #[test]
    fn test_tool_info_serialization() {
        let info = ToolInfo::new("test", "Test tool", InputSchema::new("object"));

        let json = serde_json::to_value(&info).unwrap();
        assert_eq!(json["name"], "test");
        assert_eq!(json["description"], "Test tool");
        assert_eq!(json["inputSchema"]["type"], "object");
    }

    #[test]
    fn test_call_tool_params_serialization() {
        let params =
            CallToolParams { name: "echo".to_string(), arguments: Some(json!({"text": "hello"})) };

        let json = serde_json::to_value(&params).unwrap();
        assert_eq!(json["name"], "echo");
        assert_eq!(json["arguments"]["text"], "hello");
    }
}
