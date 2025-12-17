//! GitAI MCP 协议实现
//!
//! 本 crate 实现了 Model Context Protocol (MCP) 协议，用于与 AI 助手进行通信。
//! MCP 基于 JSON-RPC 2.0 标准，通过 stdio 进行通信。
//!
//! # 主要模块
//!
//! - [`protocol`]: JSON-RPC 消息定义（Request、Response、Notification）
//! - [`error`]: MCP 协议错误类型
//! - [`transport`]: Stdio 传输层实现
//! - [`handshake`][]: 协议握手相关数据结构
//! - [`server`]: MCP 服务器实现
//! - [`tool`]: 工具系统（Tool trait、ToolRegistry）

pub mod error;
pub mod handshake;
pub mod protocol;
pub mod server;
pub mod tool;
pub mod tools;
pub mod transport;

// 重新导出常用类型
pub use error::{McpError, Result};
pub use handshake::{
    ClientInfo, InitializeParams, InitializeResult, ServerCapabilities, ServerInfo,
};
pub use protocol::{Message, Notification, Request, RequestId, Response};
pub use server::{McpServer, ServerConfig, ServerState};
pub use tool::{
    CallToolParams, CallToolResult, InputSchema, ListToolsResult, Tool, ToolContent, ToolInfo,
    ToolRegistry,
};
pub use tools::{
    ArchitectureGraphTool, ArchitectureTool, EchoTool, JsonlValidateTool, MockScanTool,
    SuggestFixTool,
};
pub use transport::StdioTransport;
