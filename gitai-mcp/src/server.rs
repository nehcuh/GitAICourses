//! MCP 服务器实现
//!
//! 处理协议握手和请求路由。

use crate::{
    error::{McpError, Result},
    handshake::{
        InitializeParams, InitializeResult, PromptsCapability, ResourcesCapability,
        ServerCapabilities, ServerInfo, ToolsCapability,
    },
    prompt::{GetPromptParams, ListPromptsParams, ListPromptsResult, PromptRegistry},
    protocol::{ErrorObject, Message, Notification, Request, RequestId, Response},
    resource::{ListResourcesParams, ListResourcesResult, ReadResourceParams, ResourceRegistry},
    tool::{CallToolParams, ListToolsResult, ToolRegistry},
    transport::StdioTransport,
};
use tracing::{info_span, warn};

/// MCP 服务器状态
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerState {
    /// 未初始化
    Uninitialized,
    /// 已初始化
    Initialized,
    /// 已关闭
    Shutdown,
}

/// MCP 服务器配置
#[derive(Debug, Clone)]
pub struct ServerConfig {
    /// 服务器名称
    pub name: String,
    /// 服务器版本
    pub version: String,
    /// 协议版本
    pub protocol_version: String,
    /// 服务器能力
    pub capabilities: ServerCapabilities,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            name: "GitAI-MCP-Server".to_string(),
            version: env!("CARGO_PKG_VERSION").to_string(),
            protocol_version: "2024-11-05".to_string(),
            capabilities: ServerCapabilities::default(),
        }
    }
}

/// MCP 服务器
pub struct McpServer {
    /// 服务器配置
    config: ServerConfig,
    /// 当前状态
    state: ServerState,
    /// 传输层
    transport: StdioTransport,
    /// 工具注册表
    tool_registry: ToolRegistry,
    /// 资源注册表
    resource_registry: ResourceRegistry,
    /// 提示词注册表
    prompt_registry: PromptRegistry,
}

impl McpServer {
    /// 创建新的 MCP 服务器
    pub fn new(config: ServerConfig) -> Self {
        Self {
            config,
            state: ServerState::Uninitialized,
            transport: StdioTransport::new(),
            tool_registry: ToolRegistry::new(),
            resource_registry: ResourceRegistry::new(),
            prompt_registry: PromptRegistry::new(),
        }
    }

    /// 使用默认配置创建服务器
    pub fn with_default_config() -> Self {
        Self::new(ServerConfig::default())
    }

    /// 获取当前状态
    pub fn state(&self) -> ServerState {
        self.state
    }

    /// 获取工具注册表的可变引用
    pub fn tool_registry_mut(&mut self) -> &mut ToolRegistry {
        &mut self.tool_registry
    }

    /// 获取资源注册表的可变引用
    pub fn resource_registry_mut(&mut self) -> &mut ResourceRegistry {
        &mut self.resource_registry
    }

    /// 获取资源注册表的引用
    pub fn resource_registry(&self) -> &ResourceRegistry {
        &self.resource_registry
    }

    /// 获取提示词注册表的可变引用
    pub fn prompt_registry_mut(&mut self) -> &mut PromptRegistry {
        &mut self.prompt_registry
    }

    /// 获取提示词注册表的引用
    pub fn prompt_registry(&self) -> &PromptRegistry {
        &self.prompt_registry
    }

    /// 获取工具注册表的引用
    pub fn tool_registry(&self) -> &ToolRegistry {
        &self.tool_registry
    }

    /// 处理 initialize 请求
    pub fn handle_initialize(&mut self, params: InitializeParams) -> Result<InitializeResult> {
        // 检查状态
        if self.state != ServerState::Uninitialized {
            return Err(McpError::InvalidRequest("Server already initialized".to_string()));
        }

        // 协议版本：允许兼容更高版本，返回自身版本
        if params.protocol_version != self.config.protocol_version {
            warn!(
                "Protocol mismatch: client={} server={}",
                params.protocol_version, self.config.protocol_version
            );
        }

        // 更新状态
        self.state = ServerState::Initialized;

        // 根据注册的工具数量更新 capabilities
        let mut capabilities = self.config.capabilities.clone();
        if !self.tool_registry.is_empty() {
            capabilities.tools = Some(ToolsCapability { list_changed: Some(false) });
        }
        if !self.resource_registry.is_empty() {
            capabilities.resources = Some(ResourcesCapability { list_changed: Some(false) });
        }
        if !self.prompt_registry.is_empty() {
            capabilities.prompts = Some(PromptsCapability { list_changed: Some(false) });
        }

        // 返回初始化结果
        Ok(InitializeResult::new(
            self.config.protocol_version.clone(),
            ServerInfo::new(self.config.name.clone(), self.config.version.clone()),
            capabilities,
        ))
    }

    /// 处理 initialized 通知
    pub fn handle_initialized(&mut self) -> Result<()> {
        // 验证状态
        if self.state != ServerState::Initialized {
            return Err(McpError::InvalidRequest("Server not initialized".to_string()));
        }

        // initialized 通知只是确认，不需要额外处理
        Ok(())
    }

    /// 处理请求消息
    pub async fn handle_request(&mut self, request: Request) -> Result<Response> {
        let response = match request.method.as_str() {
            "initialize" => {
                let params: InitializeParams = match request.params {
                    Some(ref value) => match serde_json::from_value(value.clone()) {
                        Ok(params) => params,
                        Err(e) => {
                            return Ok(Response::error(
                                request.id,
                                ErrorObject::new(-32602, e.to_string()),
                            ));
                        }
                    },
                    None => {
                        return Ok(Response::error(
                            request.id,
                            ErrorObject::new(-32602, "Missing params"),
                        ));
                    }
                };

                match self.handle_initialize(params) {
                    Ok(result) => match serde_json::to_value(result) {
                        Ok(result_value) => Response::success(request.id, result_value),
                        Err(e) => {
                            Response::error(request.id, ErrorObject::new(-32603, e.to_string()))
                        }
                    },
                    Err(e) => {
                        Response::error(request.id, ErrorObject::new(e.error_code(), e.to_string()))
                    }
                }
            }
            "tools/list" => {
                if self.state != ServerState::Initialized {
                    return Ok(Response::error(
                        request.id,
                        ErrorObject::new(-32002, "Server not initialized"),
                    ));
                }

                let tools = self.tool_registry.list();
                let result = ListToolsResult { tools };
                match serde_json::to_value(result) {
                    Ok(result_value) => Response::success(request.id, result_value),
                    Err(e) => Response::error(request.id, ErrorObject::new(-32603, e.to_string())),
                }
            }
            "tools/call" => {
                if self.state != ServerState::Initialized {
                    return Ok(Response::error(
                        request.id,
                        ErrorObject::new(-32002, "Server not initialized"),
                    ));
                }

                let params: CallToolParams = match request.params {
                    Some(ref value) => match serde_json::from_value(value.clone()) {
                        Ok(params) => params,
                        Err(e) => {
                            return Ok(Response::error(
                                request.id,
                                ErrorObject::new(-32602, e.to_string()),
                            ));
                        }
                    },
                    None => {
                        return Ok(Response::error(
                            request.id,
                            ErrorObject::new(-32602, "Missing params"),
                        ));
                    }
                };

                let request_id = Self::format_request_id(&request.id);
                let span =
                    info_span!("tools.call", tool = params.name.as_str(), request_id = %request_id);
                let _enter = span.enter();

                match self
                    .tool_registry
                    .call(&params.name, params.arguments)
                    .await
                {
                    Ok(result) => match serde_json::to_value(result) {
                        Ok(result_value) => Response::success(request.id, result_value),
                        Err(e) => {
                            Response::error(request.id, ErrorObject::new(-32603, e.to_string()))
                        }
                    },
                    Err(e) => {
                        Response::error(request.id, ErrorObject::new(e.error_code(), e.to_string()))
                    }
                }
            }
            "resources/list" => {
                if self.state != ServerState::Initialized {
                    return Ok(Response::error(
                        request.id,
                        ErrorObject::new(-32002, "Server not initialized"),
                    ));
                }

                let _params: ListResourcesParams = match request.params {
                    Some(ref value) => serde_json::from_value(value.clone()).unwrap_or_default(),
                    None => ListResourcesParams::default(),
                };

                let resources = self.resource_registry.list();
                let result = ListResourcesResult { resources, next_cursor: None };
                match serde_json::to_value(result) {
                    Ok(result_value) => Response::success(request.id, result_value),
                    Err(e) => Response::error(request.id, ErrorObject::new(-32603, e.to_string())),
                }
            }
            "resources/read" => {
                if self.state != ServerState::Initialized {
                    return Ok(Response::error(
                        request.id,
                        ErrorObject::new(-32002, "Server not initialized"),
                    ));
                }

                let params: ReadResourceParams = match request.params {
                    Some(ref value) => match serde_json::from_value(value.clone()) {
                        Ok(params) => params,
                        Err(e) => {
                            return Ok(Response::error(
                                request.id,
                                ErrorObject::new(-32602, e.to_string()),
                            ));
                        }
                    },
                    None => {
                        return Ok(Response::error(
                            request.id,
                            ErrorObject::new(-32602, "Missing params"),
                        ));
                    }
                };

                match self.resource_registry.read(&params.uri) {
                    Ok(result) => match serde_json::to_value(result) {
                        Ok(result_value) => Response::success(request.id, result_value),
                        Err(e) => {
                            Response::error(request.id, ErrorObject::new(-32603, e.to_string()))
                        }
                    },
                    Err(e) => {
                        Response::error(request.id, ErrorObject::new(e.error_code(), e.to_string()))
                    }
                }
            }
            "prompts/list" => {
                if self.state != ServerState::Initialized {
                    return Ok(Response::error(
                        request.id,
                        ErrorObject::new(-32002, "Server not initialized"),
                    ));
                }

                let _params: ListPromptsParams = match request.params {
                    Some(ref value) => serde_json::from_value(value.clone()).unwrap_or_default(),
                    None => ListPromptsParams::default(),
                };

                let prompts = self.prompt_registry.list();
                let result = ListPromptsResult { prompts, next_cursor: None };
                match serde_json::to_value(result) {
                    Ok(result_value) => Response::success(request.id, result_value),
                    Err(e) => Response::error(request.id, ErrorObject::new(-32603, e.to_string())),
                }
            }
            "prompts/get" => {
                if self.state != ServerState::Initialized {
                    return Ok(Response::error(
                        request.id,
                        ErrorObject::new(-32002, "Server not initialized"),
                    ));
                }

                let params: GetPromptParams = match request.params {
                    Some(ref value) => match serde_json::from_value(value.clone()) {
                        Ok(params) => params,
                        Err(e) => {
                            return Ok(Response::error(
                                request.id,
                                ErrorObject::new(-32602, e.to_string()),
                            ));
                        }
                    },
                    None => {
                        return Ok(Response::error(
                            request.id,
                            ErrorObject::new(-32602, "Missing params"),
                        ));
                    }
                };

                match self
                    .prompt_registry
                    .get(&params.name, params.arguments)
                    .await
                {
                    Ok(result) => match serde_json::to_value(result) {
                        Ok(result_value) => Response::success(request.id, result_value),
                        Err(e) => {
                            Response::error(request.id, ErrorObject::new(-32603, e.to_string()))
                        }
                    },
                    Err(e) => {
                        Response::error(request.id, ErrorObject::new(e.error_code(), e.to_string()))
                    }
                }
            }
            _ => Response::error(
                request.id,
                ErrorObject::new(-32601, format!("Method not found: {}", request.method)),
            ),
        };

        Ok(response)
    }

    fn format_request_id(id: &RequestId) -> String {
        match id {
            RequestId::Number(n) => n.to_string(),
            RequestId::String(s) => s.clone(),
        }
    }

    /// 处理通知消息
    pub fn handle_notification(&mut self, notification: Notification) -> Result<()> {
        match notification.method.as_str() {
            "initialized" => self.handle_initialized(),
            _ => {
                // 忽略未知通知（通知不需要响应）
                Ok(())
            }
        }
    }

    /// 读取消息
    pub async fn read_message(&mut self) -> Result<Message> {
        self.transport.read_message().await
    }

    /// 写入消息
    pub async fn write_message(&mut self, message: &Message) -> Result<()> {
        self.transport.write_message(message).await
    }

    /// 运行服务器主循环（简化版，用于演示）
    pub async fn run_once(&mut self) -> Result<()> {
        let message = match self.read_message().await {
            Ok(message) => message,
            Err(McpError::ParseError(err)) => {
                warn!(%err, "Failed to parse MCP message");
                return Ok(());
            }
            Err(err) => return Err(err),
        };

        match message {
            Message::Request(request) => {
                let response = self.handle_request(request).await?;
                self.write_message(&Message::Response(response)).await?;
            }
            Message::Notification(notification) => {
                if let Err(err) = self.handle_notification(notification) {
                    warn!(%err, "Failed to handle MCP notification");
                }
            }
            Message::Response(_) => {
                warn!("Ignoring unexpected response message");
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::handshake::ClientInfo;

    #[test]
    fn test_server_creation() {
        let server = McpServer::with_default_config();
        assert_eq!(server.state(), ServerState::Uninitialized);
    }

    #[test]
    fn test_initialize_success() {
        let mut server = McpServer::with_default_config();

        let client_info = ClientInfo::new("TestClient").with_version("1.0.0");
        let params = InitializeParams::new("2024-11-05", client_info);

        let result = server.handle_initialize(params);
        assert!(result.is_ok());
        assert_eq!(server.state(), ServerState::Initialized);

        let init_result = result.unwrap();
        assert_eq!(init_result.protocol_version, "2024-11-05");
        assert_eq!(init_result.server_info.name, "GitAI-MCP-Server");
    }

    #[test]
    fn test_initialize_wrong_version() {
        let mut server = McpServer::with_default_config();

        let client_info = ClientInfo::new("TestClient");
        let params = InitializeParams::new("1.0.0", client_info); // 错误的版本

        let result = server.handle_initialize(params);
        assert!(result.is_ok());
        assert_eq!(server.state(), ServerState::Initialized);

        let init_result = result.unwrap();
        assert_eq!(init_result.protocol_version, "2024-11-05");
    }

    #[test]
    fn test_initialize_twice() {
        let mut server = McpServer::with_default_config();

        let client_info = ClientInfo::new("TestClient");
        let params = InitializeParams::new("2024-11-05", client_info.clone());

        // 第一次初始化成功
        assert!(server.handle_initialize(params.clone()).is_ok());

        // 第二次初始化应该失败
        let result = server.handle_initialize(params);
        assert!(result.is_err());
    }

    #[test]
    fn test_initialized_before_initialize() {
        let mut server = McpServer::with_default_config();

        // 在 initialize 之前调用 initialized 应该失败
        let result = server.handle_initialized();
        assert!(result.is_err());
    }

    #[test]
    fn test_initialized_after_initialize() {
        let mut server = McpServer::with_default_config();

        let client_info = ClientInfo::new("TestClient");
        let params = InitializeParams::new("2024-11-05", client_info);

        // 先初始化
        server.handle_initialize(params).unwrap();

        // 然后发送 initialized 通知
        let result = server.handle_initialized();
        assert!(result.is_ok());
    }

    #[tokio::test]
    async fn test_handle_initialize_request() {
        let mut server = McpServer::with_default_config();

        let client_info = ClientInfo::new("TestClient");
        let params = InitializeParams::new("2024-11-05", client_info);
        let params_value = serde_json::to_value(params).unwrap();

        let request = Request::new(1, "initialize").with_params(params_value);

        let response = server.handle_request(request).await.unwrap();
        assert!(response.is_success());
        assert!(response.result.is_some());
    }

    #[tokio::test]
    async fn test_handle_unknown_method() {
        let mut server = McpServer::with_default_config();

        let request = Request::new(1, "unknown_method");
        let response = server.handle_request(request).await.unwrap();

        assert!(response.is_error());
        assert_eq!(
            response.error.as_ref().unwrap().code,
            -32601 // Method not found
        );
    }

    #[tokio::test]
    async fn test_tools_call_invalid_params_returns_error_response() {
        let mut server = McpServer::with_default_config();

        let client_info = ClientInfo::new("TestClient");
        let init_params = InitializeParams::new("2024-11-05", client_info);
        server.handle_initialize(init_params).unwrap();

        let request = Request::new(1, "tools/call").with_params(serde_json::json!({"oops": true}));
        let response = server.handle_request(request).await.unwrap();

        assert!(response.is_error());
        assert_eq!(response.error.as_ref().unwrap().code, -32602);
    }

    #[test]
    fn test_handle_initialized_notification() {
        let mut server = McpServer::with_default_config();

        // 先初始化
        let client_info = ClientInfo::new("TestClient");
        let params = InitializeParams::new("2024-11-05", client_info);
        server.handle_initialize(params).unwrap();

        // 处理 initialized 通知
        let notification = Notification::new("initialized");
        let result = server.handle_notification(notification);
        assert!(result.is_ok());
    }

    #[test]
    fn test_handle_unknown_notification() {
        let mut server = McpServer::with_default_config();

        // 未知通知应该被忽略
        let notification = Notification::new("unknown");
        let result = server.handle_notification(notification);
        assert!(result.is_ok());
    }
}
