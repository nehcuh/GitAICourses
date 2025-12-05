//! MCP 协议消息定义（基于 JSON-RPC 2.0）

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// JSON-RPC 版本
pub const JSONRPC_VERSION: &str = "2.0";

/// 请求 ID（可以是数字或字符串）
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum RequestId {
    /// 数字 ID
    Number(i64),
    /// 字符串 ID
    String(String),
}

impl From<i64> for RequestId {
    fn from(id: i64) -> Self {
        RequestId::Number(id)
    }
}

impl From<String> for RequestId {
    fn from(id: String) -> Self {
        RequestId::String(id)
    }
}

/// JSON-RPC 请求
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Request {
    /// JSON-RPC 版本（必须是 "2.0"）
    pub jsonrpc: String,
    /// 请求 ID
    pub id: RequestId,
    /// 方法名
    pub method: String,
    /// 参数（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl Request {
    /// 创建新请求
    pub fn new(id: impl Into<RequestId>, method: impl Into<String>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: id.into(),
            method: method.into(),
            params: None,
        }
    }

    /// 设置参数
    pub fn with_params(mut self, params: Value) -> Self {
        self.params = Some(params);
        self
    }
}

/// JSON-RPC 错误对象
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ErrorObject {
    /// 错误码
    pub code: i32,
    /// 错误消息
    pub message: String,
    /// 额外的错误数据（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl ErrorObject {
    /// 创建新错误对象
    pub fn new(code: i32, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            data: None,
        }
    }

    /// 设置错误数据
    pub fn with_data(mut self, data: Value) -> Self {
        self.data = Some(data);
        self
    }
}

/// JSON-RPC 响应
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Response {
    /// JSON-RPC 版本（必须是 "2.0"）
    pub jsonrpc: String,
    /// 请求 ID
    pub id: RequestId,
    /// 成功结果（与 error 互斥）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    /// 错误对象（与 result 互斥）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<ErrorObject>,
}

impl Response {
    /// 创建成功响应
    pub fn success(id: impl Into<RequestId>, result: Value) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: id.into(),
            result: Some(result),
            error: None,
        }
    }

    /// 创建错误响应
    pub fn error(id: impl Into<RequestId>, error: ErrorObject) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            id: id.into(),
            result: None,
            error: Some(error),
        }
    }

    /// 检查是否为成功响应
    pub fn is_success(&self) -> bool {
        self.result.is_some()
    }

    /// 检查是否为错误响应
    pub fn is_error(&self) -> bool {
        self.error.is_some()
    }
}

/// JSON-RPC 通知（没有 ID，不需要响应）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Notification {
    /// JSON-RPC 版本（必须是 "2.0"）
    pub jsonrpc: String,
    /// 方法名
    pub method: String,
    /// 参数（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub params: Option<Value>,
}

impl Notification {
    /// 创建新通知
    pub fn new(method: impl Into<String>) -> Self {
        Self {
            jsonrpc: JSONRPC_VERSION.to_string(),
            method: method.into(),
            params: None,
        }
    }

    /// 设置参数
    pub fn with_params(mut self, params: Value) -> Self {
        self.params = Some(params);
        self
    }
}

/// JSON-RPC 消息（Request、Response 或 Notification）
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum Message {
    /// 请求消息
    Request(Request),
    /// 响应消息
    Response(Response),
    /// 通知消息
    Notification(Notification),
}

impl Message {
    /// 判断是否为请求
    pub fn is_request(&self) -> bool {
        matches!(self, Message::Request(_))
    }

    /// 判断是否为响应
    pub fn is_response(&self) -> bool {
        matches!(self, Message::Response(_))
    }

    /// 判断是否为通知
    pub fn is_notification(&self) -> bool {
        matches!(self, Message::Notification(_))
    }

    /// 获取方法名（如果是 Request 或 Notification）
    pub fn method(&self) -> Option<&str> {
        match self {
            Message::Request(req) => Some(&req.method),
            Message::Notification(notif) => Some(&notif.method),
            Message::Response(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_request_serialization() {
        let request = Request::new(1, "initialize")
            .with_params(json!({"clientInfo": {"name": "test"}}));

        let json_str = serde_json::to_string(&request).unwrap();
        assert!(json_str.contains("\"jsonrpc\":\"2.0\""));
        assert!(json_str.contains("\"method\":\"initialize\""));
        assert!(json_str.contains("\"id\":1"));
    }

    #[test]
    fn test_response_success() {
        let response = Response::success(1, json!({"status": "ok"}));
        assert!(response.is_success());
        assert!(!response.is_error());
        assert_eq!(response.result, Some(json!({"status": "ok"})));
    }

    #[test]
    fn test_response_error() {
        let error = ErrorObject::new(-32601, "Method not found");
        let response = Response::error(1, error);
        assert!(!response.is_success());
        assert!(response.is_error());
    }

    #[test]
    fn test_notification() {
        let notification = Notification::new("progress")
            .with_params(json!({"percentage": 50}));

        let json_str = serde_json::to_string(&notification).unwrap();
        assert!(json_str.contains("\"method\":\"progress\""));
        assert!(!json_str.contains("\"id\""));
    }

    #[test]
    fn test_message_deserialization() {
        // 测试请求
        let request_json = r#"{"jsonrpc":"2.0","id":1,"method":"test"}"#;
        let msg: Message = serde_json::from_str(request_json).unwrap();
        assert!(msg.is_request());
        assert_eq!(msg.method(), Some("test"));

        // 测试响应
        let response_json = r#"{"jsonrpc":"2.0","id":1,"result":{"ok":true}}"#;
        let msg: Message = serde_json::from_str(response_json).unwrap();
        assert!(msg.is_response());

        // 测试通知
        let notif_json = r#"{"jsonrpc":"2.0","method":"notify"}"#;
        let msg: Message = serde_json::from_str(notif_json).unwrap();
        assert!(msg.is_notification());
    }

    #[test]
    fn test_request_id_types() {
        // 数字 ID
        let req1 = Request::new(42, "test");
        assert_eq!(req1.id, RequestId::Number(42));

        // 字符串 ID
        let req2 = Request::new("req-123".to_string(), "test");
        assert_eq!(req2.id, RequestId::String("req-123".to_string()));
    }
}
