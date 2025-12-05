//! MCP 协议错误类型定义

use thiserror::Error;

/// MCP 协议错误
#[derive(Error, Debug, Clone, PartialEq)]
pub enum McpError {
    /// JSON-RPC 解析错误
    #[error("Parse error: {0}")]
    ParseError(String),

    /// 无效的请求
    #[error("Invalid request: {0}")]
    InvalidRequest(String),

    /// 方法未找到
    #[error("Method not found: {0}")]
    MethodNotFound(String),

    /// 无效的参数
    #[error("Invalid params: {0}")]
    InvalidParams(String),

    /// 内部错误
    #[error("Internal error: {0}")]
    InternalError(String),

    /// 服务器错误
    #[error("Server error: {0}")]
    ServerError(String),

    /// IO 错误
    #[error("IO error: {0}")]
    IoError(String),

    /// 序列化错误
    #[error("Serialization error: {0}")]
    SerializationError(String),
}

/// JSON-RPC 错误码
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorCode {
    /// 解析错误
    ParseError = -32700,
    /// 无效请求
    InvalidRequest = -32600,
    /// 方法未找到
    MethodNotFound = -32601,
    /// 无效参数
    InvalidParams = -32602,
    /// 内部错误
    InternalError = -32603,
    /// 服务器错误范围开始
    ServerErrorStart = -32099,
    /// 服务器错误范围结束
    ServerErrorEnd = -32000,
}

impl McpError {
    /// 获取错误对应的 JSON-RPC 错误码
    pub fn error_code(&self) -> i32 {
        match self {
            McpError::ParseError(_) => ErrorCode::ParseError as i32,
            McpError::InvalidRequest(_) => ErrorCode::InvalidRequest as i32,
            McpError::MethodNotFound(_) => ErrorCode::MethodNotFound as i32,
            McpError::InvalidParams(_) => ErrorCode::InvalidParams as i32,
            McpError::InternalError(_) => ErrorCode::InternalError as i32,
            McpError::ServerError(_) => ErrorCode::ServerErrorStart as i32,
            McpError::IoError(_) => ErrorCode::InternalError as i32,
            McpError::SerializationError(_) => ErrorCode::ParseError as i32,
        }
    }
}

impl From<std::io::Error> for McpError {
    fn from(err: std::io::Error) -> Self {
        McpError::IoError(err.to_string())
    }
}

impl From<serde_json::Error> for McpError {
    fn from(err: serde_json::Error) -> Self {
        McpError::SerializationError(err.to_string())
    }
}

/// MCP 协议结果类型
pub type Result<T> = std::result::Result<T, McpError>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_error_codes() {
        assert_eq!(
            McpError::ParseError("test".to_string()).error_code(),
            -32700
        );
        assert_eq!(
            McpError::InvalidRequest("test".to_string()).error_code(),
            -32600
        );
        assert_eq!(
            McpError::MethodNotFound("test".to_string()).error_code(),
            -32601
        );
    }

    #[test]
    fn test_error_display() {
        let err = McpError::MethodNotFound("scan_code".to_string());
        assert_eq!(err.to_string(), "Method not found: scan_code");
    }

    #[test]
    fn test_io_error_conversion() {
        let io_err = std::io::Error::new(std::io::ErrorKind::NotFound, "file not found");
        let mcp_err: McpError = io_err.into();
        assert!(matches!(mcp_err, McpError::IoError(_)));
    }
}
