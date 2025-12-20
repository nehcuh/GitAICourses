//! MCP prompts support (prompts/list, prompts/get).

use crate::error::{McpError, Result};
use crate::tool::ToolContent;
use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptArgument {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptInfo {
    pub name: String,
    pub description: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Vec<PromptArgument>>,
}

impl PromptInfo {
    pub fn new(
        name: impl Into<String>,
        description: impl Into<String>,
        arguments: Option<Vec<PromptArgument>>,
    ) -> Self {
        Self { name: name.into(), description: description.into(), arguments }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PromptMessage {
    pub role: String,
    pub content: Vec<ToolContent>,
}

impl PromptMessage {
    pub fn user_text(text: impl Into<String>) -> Self {
        Self { role: "user".to_string(), content: vec![ToolContent::text(text)] }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct ListPromptsParams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListPromptsResult {
    pub prompts: Vec<PromptInfo>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub next_cursor: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetPromptParams {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arguments: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GetPromptResult {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub messages: Vec<PromptMessage>,
}

#[async_trait]
pub trait Prompt: Send + Sync {
    fn info(&self) -> PromptInfo;
    async fn get(&self, arguments: Option<Value>) -> Result<GetPromptResult>;
}

pub struct PromptRegistry {
    prompts: HashMap<String, Arc<dyn Prompt>>,
}

impl PromptRegistry {
    pub fn new() -> Self {
        Self { prompts: HashMap::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.prompts.is_empty()
    }

    pub fn register(&mut self, prompt: Arc<dyn Prompt>) -> Result<()> {
        let info = prompt.info();
        if info.name.trim().is_empty() {
            return Err(McpError::InvalidParams("prompt name must be non-empty".to_string()));
        }
        if self.prompts.contains_key(&info.name) {
            return Err(McpError::InvalidRequest(format!(
                "Prompt '{}' already registered",
                info.name
            )));
        }
        self.prompts.insert(info.name.clone(), prompt);
        Ok(())
    }

    pub fn list(&self) -> Vec<PromptInfo> {
        let mut out: Vec<PromptInfo> = self.prompts.values().map(|p| p.info()).collect();
        out.sort_by(|a, b| a.name.cmp(&b.name));
        out
    }

    pub async fn get(&self, name: &str, arguments: Option<Value>) -> Result<GetPromptResult> {
        let name = name.trim();
        if name.is_empty() {
            return Err(McpError::InvalidParams("prompt name must be non-empty".to_string()));
        }
        let prompt = self
            .prompts
            .get(name)
            .ok_or_else(|| McpError::InvalidParams(format!("prompt not found: {name}")))?;
        prompt.get(arguments).await
    }
}

impl Default for PromptRegistry {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    struct EchoPrompt;

    #[async_trait]
    impl Prompt for EchoPrompt {
        fn info(&self) -> PromptInfo {
            PromptInfo::new("echo_prompt", "Echo prompt", None)
        }

        async fn get(&self, arguments: Option<Value>) -> Result<GetPromptResult> {
            let args = arguments.unwrap_or_else(|| json!({}));
            Ok(GetPromptResult {
                description: Some("Echo prompt".to_string()),
                messages: vec![PromptMessage::user_text(args.to_string())],
            })
        }
    }

    #[tokio::test]
    async fn registry_lists_and_gets_prompt() {
        let mut reg = PromptRegistry::new();
        reg.register(Arc::new(EchoPrompt)).unwrap();
        let list = reg.list();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "echo_prompt");

        let res = reg.get("echo_prompt", Some(json!({"x":1}))).await.unwrap();
        assert_eq!(res.messages.len(), 1);
        assert_eq!(res.messages[0].role, "user");
    }
}
