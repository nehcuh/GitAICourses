use async_trait::async_trait;
use gitai_github::RepoRef;
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::HashMap;

use crate::{
    error::{McpError, Result},
    tool::{CallToolResult, InputSchema, Tool, ToolContent, ToolInfo},
};

pub struct GitHubIssueContextTool;

impl GitHubIssueContextTool {
    pub fn new() -> Self {
        Self
    }
}

impl Default for GitHubIssueContextTool {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Deserialize)]
struct Request {
    api_base: Option<String>,
    repo: Option<String>,
    issue: Option<u64>,
}

#[async_trait]
impl Tool for GitHubIssueContextTool {
    fn info(&self) -> ToolInfo {
        let mut props = HashMap::new();
        props.insert(
            "api_base".into(),
            json!({
                "type":"string",
                "description":"Optional GitHub API base URL (default https://api.github.com). Useful for tests or GHES."
            }),
        );
        props.insert(
            "repo".into(),
            json!({
                "type":"string",
                "description":"GitHub repository in owner/repo form. If omitted, uses env GITHUB_REPOSITORY."
            }),
        );
        props.insert(
            "issue".into(),
            json!({
                "type":"integer",
                "description":"GitHub issue number (e.g. 123 for #123)."
            }),
        );

        ToolInfo::new(
            "github_issue_context",
            "Fetch GitHub Issue and extract acceptance criteria (AC/checklist) for requirement alignment.",
            InputSchema::new("object")
                .with_required(vec!["issue".into()])
                .with_properties(props),
        )
    }

    async fn call(&self, arguments: Option<Value>) -> Result<CallToolResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let req: Request =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        let issue = req
            .issue
            .ok_or_else(|| McpError::InvalidParams("issue is required".to_string()))?;

        let repo = req
            .repo
            .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
            .ok_or_else(|| {
                McpError::InvalidParams(
                    "repo missing; provide repo or set GITHUB_REPOSITORY".to_string(),
                )
            })?;
        let repo_ref = RepoRef::parse(&repo).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        let api_base = req
            .api_base
            .or_else(|| std::env::var("GITHUB_API_BASE").ok())
            .unwrap_or_else(|| "https://api.github.com".to_string());
        let token = std::env::var("GITHUB_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty());
        let user_agent = std::env::var("GITAI_GITHUB_USER_AGENT")
            .ok()
            .filter(|ua| !ua.trim().is_empty());
        let api_version = std::env::var("GITHUB_API_VERSION")
            .ok()
            .filter(|v| !v.trim().is_empty());

        let mut client = gitai_github::GitHubClient::new(api_base)
            .map_err(|e| McpError::InternalError(e.to_string()))?
            .with_token(token);
        if let Some(ua) = user_agent {
            client = client.with_user_agent(ua);
        }
        if let Some(api_version) = api_version {
            client = client.with_api_version(api_version);
        }

        let ctx = client
            .get_issue(&repo_ref, issue)
            .await
            .map_err(|e| McpError::InternalError(e.to_string()))?;

        let mut lines = Vec::new();
        lines.push("GitHub Issue Context（github_issue_context）".to_string());
        lines.push(format!("repo: {}", ctx.repo));
        lines.push(format!("issue: #{} {}", ctx.number, ctx.title));
        lines.push(format!("url: {}", ctx.url));
        lines.push(format!("acceptance_criteria: {}", ctx.acceptance_criteria.len()));
        if ctx.acceptance_criteria.is_empty() {
            lines.push("提示: 未在 Issue 正文中提取到验收标准（AC/checklist）。".to_string());
        }

        let summary = lines.join("\n");
        let payload = serde_json::to_string_pretty(&ctx)
            .unwrap_or_else(|_| serde_json::to_string(&ctx).unwrap_or_else(|_| "{}".to_string()));

        Ok(CallToolResult::success(vec![ToolContent::text(summary), ToolContent::text(payload)]))
    }
}
