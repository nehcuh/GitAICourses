//! Fetch DevOps Story Tool
//!
//! MCP 工具用于从 DevOps Story 系统 (Jira, Azure DevOps, Mock) 获取需求上下文。

use async_trait::async_trait;
use gitai_core::{RequirementContext, RequirementProvider, StoryMeta};
use gitai_devtools::devops_mock::DevOpsMockProvider;
use gitai_github::{GitHubClient, RepoRef};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Arc;

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

/// Fetch DevOps Story 输入参数
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FetchDevOpsStoryInput {
    /// Story ID (如 "DEV-123", "PROJ-456", "123")
    pub id: String,

    /// Provider 名称 (devops_mock, github, auto)
    #[serde(default = "default_provider")]
    pub provider: String,
}

fn default_provider() -> String {
    "auto".to_string()
}

/// Fetch DevOps Story Tool
pub struct FetchDevOpsStoryTool {
    providers: Vec<Arc<dyn RequirementProvider>>,
}

impl FetchDevOpsStoryTool {
    pub fn new(providers: Vec<Arc<dyn RequirementProvider>>) -> Self {
        Self { providers }
    }

    /// 从环境变量创建 Providers
    pub fn from_env() -> Self {
        let mut providers: Vec<Arc<dyn RequirementProvider>> = Vec::new();

        // GitHub Provider (如果配置了 GITHUB_TOKEN 和 GITHUB_REPOSITORY)
        if std::env::var("GITHUB_TOKEN").is_ok() {
            if let Ok(repo_str) = std::env::var("GITHUB_REPOSITORY") {
                if let Ok(repo) = RepoRef::parse(&repo_str) {
                    if let Ok(client) = GitHubClient::from_env() {
                        providers.push(Arc::new(GitHubIssueProvider::new(client, repo)));
                    }
                }
            }
        }

        // Mock DevOps Provider (如果配置了 DEVOPS_MOCK_URL)
        if let Ok(url) = std::env::var("DEVOPS_MOCK_URL") {
            let url = url.trim().to_string();
            if !url.is_empty() {
                providers.push(Arc::new(DevOpsMockProvider::new(url)));
            }
        }

        Self { providers }
    }

    /// 选择 Provider
    fn select_provider(
        &self,
        provider_name: &str,
    ) -> std::result::Result<Arc<dyn RequirementProvider>, McpError> {
        if provider_name == "auto" {
            // 自动选择第一个可用的 Provider
            self.providers
                .iter()
                .find(|p| p.is_available())
                .cloned()
                .ok_or_else(|| McpError::InvalidParams(
                    "No available provider found. Configure GITHUB_TOKEN/GITHUB_REPOSITORY or DEVOPS_MOCK_URL".to_string(),
                ))
        } else {
            // 显式指定 Provider
            self.providers
                .iter()
                .find(|p| p.name() == provider_name)
                .cloned()
                .ok_or_else(|| {
                    McpError::InvalidParams(format!(
                        "Provider '{}' not found. Available: {}",
                        provider_name,
                        self.providers
                            .iter()
                            .map(|p| p.name())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ))
                })
        }
    }
}

impl Default for FetchDevOpsStoryTool {
    fn default() -> Self {
        Self::from_env()
    }
}

#[async_trait]
impl Tool for FetchDevOpsStoryTool {
    fn info(&self) -> ToolInfo {
        let mut properties = HashMap::new();
        properties.insert(
            "id".to_string(),
            serde_json::json!({
                "type": "string",
                "description": "Story ID (e.g., DEV-123 for Mock, 123 for GitHub Issues)"
            }),
        );
        properties.insert(
            "provider".to_string(),
            serde_json::json!({
                "type": "string",
                "description": "Provider name (devops_mock, github, auto)",
                "default": "auto"
            }),
        );

        let input_schema = InputSchema::new("object")
            .with_required(vec!["id".to_string()])
            .with_properties(properties);

        ToolInfo::new(
            "fetch_devops_story",
            "Fetch requirement context from DevOps Story systems (Jira, Azure DevOps, Mock Server, GitHub Issues)",
            input_schema,
        )
    }

    async fn call(&self, arguments: Option<serde_json::Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| serde_json::json!({}));
        let input: FetchDevOpsStoryInput = serde_json::from_value(args)
            .map_err(|e| McpError::InvalidParams(format!("Invalid input JSON: {}", e)))?;

        // 选择 Provider
        let provider = self.select_provider(&input.provider)?;

        // 获取 Story
        let context = provider.fetch_story(&input.id).await.map_err(|e| match e {
            gitai_core::ProviderError::NotFound(id) => {
                McpError::InvalidParams(format!("Story '{}' not found", id))
            }
            gitai_core::ProviderError::Network(msg) => {
                McpError::InternalError(format!("Network error: {}", msg))
            }
            gitai_core::ProviderError::Parse(msg) => {
                McpError::InvalidParams(format!("Parse error: {}", msg))
            }
            _ => McpError::InternalError(format!("Failed to fetch story: {:?}", e)),
        })?;

        // 格式化输出
        let output = serde_json::to_string_pretty(&context)
            .map_err(|e| McpError::InternalError(format!("Failed to serialize context: {}", e)))?;

        Ok(CallToolResult::success(vec![ToolContent::text(output)]))
    }
}

// ============================================================================
// GitHub Issue Provider
// ============================================================================

/// GitHub Issue Provider (适配 RequirementProvider)
struct GitHubIssueProvider {
    client: GitHubClient,
    repo: RepoRef,
}

impl GitHubIssueProvider {
    fn new(client: GitHubClient, repo: RepoRef) -> Self {
        Self { client, repo }
    }
}

#[async_trait::async_trait]
impl RequirementProvider for GitHubIssueProvider {
    async fn fetch_story(
        &self,
        id: &str,
    ) -> std::result::Result<RequirementContext, gitai_core::ProviderError> {
        // 解析 Issue ID (可能是 "123" 或 "#123")
        let issue_number: u64 = id.trim_start_matches('#').parse().map_err(|_| {
            gitai_core::ProviderError::Parse(format!("Invalid GitHub Issue number: {}", id))
        })?;

        // 获取 Issue
        self.client
            .get_issue(&self.repo, issue_number)
            .await
            .map_err(|e| {
                if matches!(e, gitai_github::GitHubError::Http { status: 404, .. }) {
                    gitai_core::ProviderError::NotFound(id.to_string())
                } else {
                    gitai_core::ProviderError::Network(e.to_string())
                }
            })
    }

    async fn search_stories(
        &self,
        _query: &str,
        _limit: usize,
    ) -> std::result::Result<Vec<StoryMeta>, gitai_core::ProviderError> {
        // 简化实现: 返回空列表
        // 实际可以调用 GitHub search API
        Ok(Vec::new())
    }

    fn name(&self) -> &str {
        "github"
    }

    fn is_available(&self) -> bool {
        // 检查是否配置了 token
        std::env::var("GITHUB_TOKEN").is_ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_default_provider() {
        assert_eq!(default_provider(), "auto");
    }

    #[test]
    fn test_input_deserialize() {
        let json = r#"{"id": "DEV-123", "provider": "devops_mock"}"#;
        let input: FetchDevOpsStoryInput = serde_json::from_str(json).unwrap();
        assert_eq!(input.id, "DEV-123");
        assert_eq!(input.provider, "devops_mock");
    }

    #[test]
    fn test_input_with_auto_provider() {
        let json = r#"{"id": "DEV-123"}"#;
        let input: FetchDevOpsStoryInput = serde_json::from_str(json).unwrap();
        assert_eq!(input.id, "DEV-123");
        assert_eq!(input.provider, "auto");
    }
}
