//! Mock DevOps Story Server
//!
//! 提供一个用于测试的 Mock DevOps Story HTTP Server,支持 GET/POST 端点。

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::RwLock;

/// Mock Story 数据结构
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct DevOpsStory {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: String,
    pub priority: String,
    pub acceptance_criteria: Vec<String>,
    pub story_points: Option<u32>,
    pub assignee: Option<String>,
}

/// Mock Story 存储 (内存数据库)
pub struct StoryStore {
    stories: RwLock<HashMap<String, DevOpsStory>>,
}

impl StoryStore {
    fn new() -> Self {
        let mut stories = HashMap::new();

        // 预置一些测试 Story
        stories.insert(
            "DEV-123".to_string(),
            DevOpsStory {
                id: "DEV-123".to_string(),
                title: "Implement authentication flow".to_string(),
                description: "Add OAuth2 login support with Google and GitHub providers"
                    .to_string(),
                status: "In Progress".to_string(),
                priority: "High".to_string(),
                acceptance_criteria: vec![
                    "User can login with Google".to_string(),
                    "User can login with GitHub".to_string(),
                    "Token refresh works correctly".to_string(),
                    "Logout functionality works".to_string(),
                ],
                story_points: Some(5),
                assignee: Some("alice".to_string()),
            },
        );

        stories.insert(
            "DEV-456".to_string(),
            DevOpsStory {
                id: "DEV-456".to_string(),
                title: "Fix password validation".to_string(),
                description: "Password should meet security requirements".to_string(),
                status: "Open".to_string(),
                priority: "Critical".to_string(),
                acceptance_criteria: vec![
                    "Password min length: 8 chars".to_string(),
                    "Password must contain special chars".to_string(),
                    "Password must contain numbers".to_string(),
                ],
                story_points: Some(3),
                assignee: Some("bob".to_string()),
            },
        );

        stories.insert(
            "DEV-789".to_string(),
            DevOpsStory {
                id: "DEV-789".to_string(),
                title: "Add API rate limiting".to_string(),
                description: "Implement rate limiting to prevent abuse".to_string(),
                status: "Todo".to_string(),
                priority: "Medium".to_string(),
                acceptance_criteria: vec![
                    "Rate limit: 100 requests/min".to_string(),
                    "Return 429 when limit exceeded".to_string(),
                    "Include Retry-After header".to_string(),
                ],
                story_points: Some(8),
                assignee: None,
            },
        );

        Self { stories: RwLock::new(stories) }
    }

    pub fn get(&self, id: &str) -> Option<DevOpsStory> {
        self.stories.read().unwrap().get(id).cloned()
    }

    pub fn upsert(&self, story: DevOpsStory) {
        let mut stories = self.stories.write().unwrap();
        stories.insert(story.id.clone(), story);
    }

    pub fn list(&self) -> Vec<DevOpsStory> {
        self.stories.read().unwrap().values().cloned().collect()
    }
}

// 全局 Story Store (lazy_static)
lazy_static::lazy_static! {
    pub static ref STORY_STORE: StoryStore = StoryStore::new();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_story_store_get() {
        let story = STORY_STORE.get("DEV-123");
        assert!(story.is_some());
        assert_eq!(story.unwrap().title, "Implement authentication flow");
    }

    #[test]
    fn test_story_store_upsert() {
        let new_story = DevOpsStory {
            id: "TEST-001".to_string(),
            title: "Test Story".to_string(),
            description: "Test".to_string(),
            status: "Open".to_string(),
            priority: "Low".to_string(),
            acceptance_criteria: vec!["AC 1".to_string()],
            story_points: Some(1),
            assignee: None,
        };

        STORY_STORE.upsert(new_story.clone());

        let retrieved = STORY_STORE.get("TEST-001");
        assert!(retrieved.is_some());
        assert_eq!(retrieved.unwrap().title, "Test Story");
    }
}
