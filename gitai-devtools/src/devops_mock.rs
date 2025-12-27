//! DevOps Mock Provider
//!
//! 实现 RequirementProvider trait,连接到 Mock DevOps Story Server。

use gitai_core::{ProviderError, RequirementContext, RequirementProvider, StoryMeta};
use reqwest::Client;
use serde::Deserialize;

use crate::story::DevOpsStory;

/// DevOps Mock Provider (连接到 Mock Story Server)
#[derive(Debug, Clone)]
pub struct DevOpsMockProvider {
    base_url: String,
    client: Client,
}

#[derive(Debug, Deserialize)]
struct StoryResponse {
    story: DevOpsStory,
}

impl DevOpsMockProvider {
    pub fn new(base_url: String) -> Self {
        let base_url = base_url.trim_end_matches('/').to_string();
        // reqwest's Client::builder().build() may panic on some macOS environments when probing
        // system proxy settings (system-configuration). Avoid crashing by catching panics and
        // forcing "no proxy" (we don't need OS proxy auto-detection for a local devtools mock).
        let client = std::panic::catch_unwind(|| {
            Client::builder()
                .timeout(std::time::Duration::from_secs(10))
                .no_proxy()
                .build()
        })
        .ok()
        .and_then(Result::ok)
        .unwrap_or_else(Client::new);

        Self { base_url, client }
    }

    fn story_to_context(story: DevOpsStory) -> RequirementContext {
        RequirementContext {
            source: "devops_mock".to_string(),
            kind: "story".to_string(),
            number: 0, // Mock stories don't have numbers
            repo: "mock".to_string(),
            title: story.title,
            url: format!("/story/{}", story.id),
            labels: vec![story.status, story.priority],
            assignees: story.assignee.into_iter().collect(),
            body_excerpt: story.description,
            acceptance_criteria: story.acceptance_criteria,
            truncated: false,
            truncated_reason: None,
        }
    }
}

#[async_trait::async_trait]
impl RequirementProvider for DevOpsMockProvider {
    async fn fetch_story(&self, id: &str) -> Result<RequirementContext, ProviderError> {
        let url = format!("{}/story/{}", self.base_url, id);

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;

        if resp.status().is_success() {
            let story_resp: StoryResponse = resp
                .json()
                .await
                .map_err(|e| ProviderError::Parse(e.to_string()))?;

            Ok(Self::story_to_context(story_resp.story))
        } else if resp.status() == 404 {
            Err(ProviderError::NotFound(id.to_string()))
        } else {
            Err(ProviderError::Unknown(format!(
                "HTTP {}: {}",
                resp.status(),
                resp.status().canonical_reason().unwrap_or("unknown")
            )))
        }
    }

    async fn search_stories(
        &self,
        _query: &str,
        _limit: usize,
    ) -> Result<Vec<StoryMeta>, ProviderError> {
        let url = format!("{}/story", self.base_url);

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| ProviderError::Network(e.to_string()))?;

        if resp.status().is_success() {
            #[derive(Deserialize)]
            struct ListResponse {
                stories: Vec<DevOpsStory>,
            }

            let list_resp: ListResponse = resp
                .json()
                .await
                .map_err(|e| ProviderError::Parse(e.to_string()))?;

            Ok(list_resp
                .stories
                .into_iter()
                .map(|s| {
                    let id = s.id.clone();
                    StoryMeta {
                        id: id.clone(),
                        title: s.title,
                        status: s.status,
                        url: format!("/story/{}", id),
                    }
                })
                .collect())
        } else {
            Ok(Vec::new())
        }
    }

    fn name(&self) -> &str {
        "devops_mock"
    }

    fn is_available(&self) -> bool {
        true // 总是可用 (Mock)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_provider_creation() {
        let provider = DevOpsMockProvider::new("http://127.0.0.1:9091".to_string());
        assert_eq!(provider.name(), "devops_mock");
        assert!(provider.is_available());
    }
}
