//! Built-in MCP prompts (templates) for external LLM clients.

use crate::config::PromptsConfig;
use crate::error::{McpError, Result};
use crate::prompt::{GetPromptResult, Prompt, PromptArgument, PromptInfo, PromptMessage};
use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{Value, json};

pub struct RequirementAlignmentPrompt;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct RequirementAlignmentArgs {
    issue_ref: Option<String>,
    requirement_context_json: Option<String>,
}

#[async_trait]
impl Prompt for RequirementAlignmentPrompt {
    fn info(&self) -> PromptInfo {
        PromptInfo::new(
            "requirements_alignment",
            "Align code changes to a requirement (GitHub Issue) acceptance criteria.",
            Some(vec![
                PromptArgument {
                    name: "issueRef".to_string(),
                    description: Some(
                        "Issue ref like #123 or owner/repo#123 (optional)".to_string(),
                    ),
                    required: Some(false),
                },
                PromptArgument {
                    name: "requirementContextJson".to_string(),
                    description: Some("RequirementContext JSON (optional)".to_string()),
                    required: Some(false),
                },
            ]),
        )
    }

    async fn get(&self, arguments: Option<Value>) -> Result<GetPromptResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let args: RequirementAlignmentArgs =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        let config = PromptsConfig::load();
        let cfg = &config.requirements_alignment;

        let mut text = String::new();
        text.push_str(&cfg.header);
        text.push_str("\n\n");

        if let Some(issue_ref) = args.issue_ref.as_deref().filter(|s| !s.trim().is_empty()) {
            text.push_str("Issue:\n");
            text.push_str(&format!("- issue_ref: {issue_ref}\n\n"));
        }

        if let Some(rc) = args
            .requirement_context_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            text.push_str("RequirementContext (JSON):\n```json\n");
            text.push_str(rc.trim());
            text.push_str("\n```\n");
        } else {
            text.push_str(
                "RequirementContext (missing): call `github_issue_context` to fetch it.\n",
            );
        }

        Ok(GetPromptResult {
            description: Some("Requirement alignment template".to_string()),
            messages: vec![PromptMessage::user_text(text)],
        })
    }
}

pub struct SecureFixPrompt;

#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct SecureFixArgs {
    findings_json: Option<String>,
    requirement_context_json: Option<String>,
}

#[async_trait]
impl Prompt for SecureFixPrompt {
    fn info(&self) -> PromptInfo {
        PromptInfo::new(
            "secure_fix",
            "Fix security findings safely (use GitAI tools for scan/context/requirements).",
            Some(vec![
                PromptArgument {
                    name: "findingsJson".to_string(),
                    description: Some("Scan findings JSON (optional)".to_string()),
                    required: Some(false),
                },
                PromptArgument {
                    name: "requirementContextJson".to_string(),
                    description: Some("RequirementContext JSON (optional)".to_string()),
                    required: Some(false),
                },
            ]),
        )
    }

    async fn get(&self, arguments: Option<Value>) -> Result<GetPromptResult> {
        let args = arguments.unwrap_or_else(|| json!({}));
        let args: SecureFixArgs =
            serde_json::from_value(args).map_err(|e| McpError::InvalidParams(e.to_string()))?;

        let config = PromptsConfig::load();
        let cfg = &config.secure_fix;

        let mut text = String::new();
        text.push_str(&cfg.role);
        text.push_str("\n\n");
        text.push_str(&cfg.rules);
        text.push_str("\n\n");
        text.push_str(&cfg.workflow);
        text.push_str("\n\n");

        if let Some(rc) = args
            .requirement_context_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            text.push_str("RequirementContext (JSON):\n```json\n");
            text.push_str(rc.trim());
            text.push_str("\n```\n\n");
        }

        if let Some(findings) = args
            .findings_json
            .as_deref()
            .filter(|s| !s.trim().is_empty())
        {
            text.push_str("Findings (JSON):\n```json\n");
            text.push_str(findings.trim());
            text.push_str("\n```\n");
        } else {
            text.push_str("Findings (missing): call `scan_opengrep` or run `gitai-cli guard`.\n");
        }

        Ok(GetPromptResult {
            description: Some("Secure fix template".to_string()),
            messages: vec![PromptMessage::user_text(text)],
        })
    }
}
