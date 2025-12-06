//! MCP 协议握手相关数据结构
//!
//! 定义 initialize/initialized 流程中使用的数据类型。

use serde::{Deserialize, Serialize};

/// 客户端信息
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ClientInfo {
    /// 客户端名称
    pub name: String,
    /// 客户端版本（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
}

impl ClientInfo {
    /// 创建新的客户端信息
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: None,
        }
    }

    /// 设置版本
    pub fn with_version(mut self, version: impl Into<String>) -> Self {
        self.version = Some(version.into());
        self
    }
}

/// Initialize 请求参数
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeParams {
    /// 协议版本
    pub protocol_version: String,
    /// 客户端信息
    pub client_info: ClientInfo,
    /// 客户端能力（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<ClientCapabilities>,
}

impl InitializeParams {
    /// 创建新的初始化参数
    pub fn new(protocol_version: impl Into<String>, client_info: ClientInfo) -> Self {
        Self {
            protocol_version: protocol_version.into(),
            client_info,
            capabilities: None,
        }
    }

    /// 设置客户端能力
    pub fn with_capabilities(mut self, capabilities: ClientCapabilities) -> Self {
        self.capabilities = Some(capabilities);
        self
    }
}

/// 客户端能力
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ClientCapabilities {
    /// 是否支持实验性功能
    #[serde(skip_serializing_if = "Option::is_none")]
    pub experimental: Option<bool>,
}

/// 服务器信息
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ServerInfo {
    /// 服务器名称
    pub name: String,
    /// 服务器版本
    pub version: String,
}

impl ServerInfo {
    /// 创建新的服务器信息
    pub fn new(name: impl Into<String>, version: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            version: version.into(),
        }
    }
}

/// 服务器能力
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ServerCapabilities {
    /// 是否支持工具调用
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tools: Option<ToolsCapability>,
    /// 是否支持资源访问
    #[serde(skip_serializing_if = "Option::is_none")]
    pub resources: Option<ResourcesCapability>,
    /// 是否支持提示词
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prompts: Option<PromptsCapability>,
}

/// 工具能力
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ToolsCapability {
    /// 支持的工具列表（可选）
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

/// 资源能力
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ResourcesCapability {
    /// 是否支持资源列表变更通知
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

/// 提示词能力
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PromptsCapability {
    /// 是否支持提示词列表变更通知
    #[serde(skip_serializing_if = "Option::is_none")]
    pub list_changed: Option<bool>,
}

/// Initialize 响应结果
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InitializeResult {
    /// 协议版本
    pub protocol_version: String,
    /// 服务器信息
    pub server_info: ServerInfo,
    /// 服务器能力
    pub capabilities: ServerCapabilities,
}

impl InitializeResult {
    /// 创建新的初始化结果
    pub fn new(
        protocol_version: impl Into<String>,
        server_info: ServerInfo,
        capabilities: ServerCapabilities,
    ) -> Self {
        Self {
            protocol_version: protocol_version.into(),
            server_info,
            capabilities,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn test_client_info_creation() {
        let info = ClientInfo::new("test-client").with_version("1.0.0");
        assert_eq!(info.name, "test-client");
        assert_eq!(info.version, Some("1.0.0".to_string()));
    }

    #[test]
    fn test_initialize_params_serialization() {
        let client_info = ClientInfo::new("GitAI").with_version("0.1.0");
        let params = InitializeParams::new("2024-11-05", client_info);

        let json = serde_json::to_value(&params).unwrap();
        assert_eq!(json["protocolVersion"], "2024-11-05");
        assert_eq!(json["clientInfo"]["name"], "GitAI");
        assert_eq!(json["clientInfo"]["version"], "0.1.0");
    }

    #[test]
    fn test_initialize_params_deserialization() {
        let json = json!({
            "protocolVersion": "2024-11-05",
            "clientInfo": {
                "name": "TestClient",
                "version": "1.0.0"
            }
        });

        let params: InitializeParams = serde_json::from_value(json).unwrap();
        assert_eq!(params.protocol_version, "2024-11-05");
        assert_eq!(params.client_info.name, "TestClient");
    }

    #[test]
    fn test_server_capabilities_default() {
        let caps = ServerCapabilities::default();
        assert!(caps.tools.is_none());
        assert!(caps.resources.is_none());
        assert!(caps.prompts.is_none());
    }

    #[test]
    fn test_initialize_result_serialization() {
        let server_info = ServerInfo::new("GitAI-Server", "0.1.0");
        let mut capabilities = ServerCapabilities::default();
        capabilities.tools = Some(ToolsCapability::default());

        let result = InitializeResult::new("2024-11-05", server_info, capabilities);

        let json = serde_json::to_value(&result).unwrap();
        assert_eq!(json["protocolVersion"], "2024-11-05");
        assert_eq!(json["serverInfo"]["name"], "GitAI-Server");
        assert!(json["capabilities"]["tools"].is_object());
    }

    #[test]
    fn test_capabilities_with_tools() {
        let mut caps = ServerCapabilities::default();
        caps.tools = Some(ToolsCapability {
            list_changed: Some(true),
        });

        let json = serde_json::to_value(&caps).unwrap();
        // 调试：打印 JSON 看实际结构
        let json_str = serde_json::to_string_pretty(&json).unwrap();
        eprintln!("Serialized JSON:\n{}", json_str);

        // tools 字段应该存在
        assert!(json["tools"].is_object());
        // listChanged 应该存在且为 true
        if let Some(list_changed) = json["tools"]["listChanged"].as_bool() {
            assert_eq!(list_changed, true);
        } else {
            panic!("listChanged field is missing or not a boolean: {:?}", json["tools"]);
        }
    }

    #[test]
    fn test_client_capabilities_optional() {
        let caps = ClientCapabilities::default();
        let json = serde_json::to_value(&caps).unwrap();
        // 默认情况下，optional 字段不应该出现在 JSON 中
        assert!(!json.as_object().unwrap().contains_key("experimental"));
    }
}
