//! Built-in MCP prompts (templates) for external LLM clients.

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

        let mut text = String::new();
        text.push_str("You are implementing a change for a requirement.\n\n");
        text.push_str("Goals:\n");
        text.push_str("1) Match the acceptance criteria (AC) precisely.\n");
        text.push_str("2) Avoid scope creep.\n");
        text.push_str("3) If AC is missing/ambiguous, ask clarifying questions.\n\n");
        text.push_str("Process:\n");
        text.push_str("- If `RequirementContext` is not provided, fetch it first via `github_issue_context`.\n");
        text.push_str("- Convert AC items into a checklist.\n");
        text.push_str(
            "- For each checklist item: point to the exact code change that satisfies it.\n",
        );
        text.push_str("- If something cannot be satisfied with the current diff, explain and propose next steps.\n\n");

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

        let mut text = String::new();
        text.push_str("You are a secure coding assistant.\n\n");
        text.push_str("Rules:\n");
        text.push_str("- Do not assume missing context.\n");
        text.push_str("- Prefer minimal, targeted changes.\n");
        text.push_str("- Preserve behavior unless the requirement says otherwise.\n");
        text.push_str("- Add tests when appropriate.\n\n");
        text.push_str("Suggested workflow (using GitAI tools):\n");
        text.push_str(
            "1) If findings are missing: call `scan_opengrep` on the changed files/snippet.\n",
        );
        text.push_str("2) Call `architecture_summary` to understand blast radius.\n");
        text.push_str("3) If requirements are missing: call `github_issue_context`.\n");
        text.push_str(
            "4) Call `suggest_fix` with vulnerabilities + requirements + architecture summary.\n",
        );
        text.push_str("5) Produce a patch and explain how it fixes each finding.\n\n");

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
