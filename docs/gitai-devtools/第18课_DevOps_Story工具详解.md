# 第18课: DevOps Story 工具详解

> **目标**：深入理解 DevOps Story 工具的实现，掌握需求管理和故事驱动开发

---

## 📋 本课目标

完成本课后，你将能够：
- ✅ 理解 DevOps Story 的概念和设计
- ✅ 掌握 RequirementProvider trait 的实现
- ✅ 掌握 Story 的结构和管理
- ✅ 掌握 Mock DevOps Story 服务器的使用
- ✅ 能够在 GitAI 中集成 DevOps Story 工具

---

## 📚 DevOps Story 概念

### 什么是 Story？

**Story** 是用户故事（User Story）在 DevOps 中的体现，描述了：
- **目标**: 要实现什么功能
- **上下文**: 背景和环境
- **验收标准**: 什么情况下认为完成

### Story 的组成

```rust
pub struct DevOpsStory {
    pub id: String,
    pub title: String,
    pub description: String,
    pub status: StoryStatus,
    pub priority: StoryPriority,
    pub assignee: Option<String>,
    pub acceptance_criteria: Vec<String>,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoryStatus {
    #[serde(rename = "backlog")]
    Backlog,
    #[serde(rename = "in_progress")]
    InProgress,
    #[serde(rename = "review")]
    Review,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "blocked")]
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum StoryPriority {
    #[serde(rename = "low")]
    Low,
    #[serde(rename = "medium")]
    Medium,
    #[serde(rename = "high")]
    High,
    #[serde(rename = "critical")]
    Critical,
}
```

---

## 🏗️ RequirementProvider Trait

### Trait 定义

```rust
use gitai_core::{RequirementContext, RequirementError, RequirementProvider, StoryMeta};

#[async_trait]
pub trait RequirementProvider: Send + Sync {
    /// 获取需求列表
    async fn get_requirements(&self, context: &RequirementContext) -> Result<Vec<StoryMeta>, RequirementError>;
    
    /// 获取单个需求
    async fn get_requirement(&self, id: &str) -> Result<StoryMeta, RequirementError>;
}
```

### DevOps Story Provider 实现

```rust
use gitai_core::{RequirementContext, RequirementError, RequirementProvider, StoryMeta};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone)]
pub struct DevOpsStoryProvider {
    base_url: String,
    client: reqwest::Client,
    api_key: Option<String>,
}

#[derive(Debug, Deserialize)]
struct StoryResponse {
    story: DevOpsStory,
}

impl DevOpsStoryProvider {
    pub fn new(base_url: String) -> Self {
        let base_url = base_url.trim_end_matches('/');
        let client = reqwest::Client::builder()
            .timeout(std::time::Duration::from_secs(10))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        
        Self {
            base_url,
            client,
            api_key: None,
        }
    }

    pub fn with_api_key(mut self, api_key: String) -> Self {
        self.api_key = Some(api_key);
        self
    }
}

#[async_trait]
impl RequirementProvider for DevOpsStoryProvider {
    async fn get_requirements(&self, context: &RequirementContext) -> Result<Vec<StoryMeta>, RequirementError> {
        let url = format!("{}/stories", self.base_url);
        
        let mut request = self.client.get(&url);
        
        if let Some(ref api_key) = self.api_key {
            request = request.header("Authorization", format!("Bearer {}", api_key));
        }

        let response = request
            .query(&[
                ("repo", &context.repo),
                ("limit", &context.limit.unwrap_or("50").to_string()),
            ])
            .send()
            .await
            .map_err(|e| RequirementError::ApiError(e.to_string()))?;

        if !response.status().is_success() {
            return Err(RequirementError::NotFound("Failed to fetch stories".to_string()));
        }

        let story_response: Vec<StoryResponse> = response
            .json()
            .await
            .map_err(|e| RequirementError::ParseError(e.to_string()))?;

        let stories: Vec<StoryMeta> = story_response.into_iter()
            .map(|sr| sr.story.to_meta())
            .collect();

        Ok(stories)
    }

    async fn get_requirement(&self, id: &str) -> Result<StoryMeta, RequirementError> {
        let url = format!("{}/stories/{}", self.base_url, id);
        
        let mut request = self.client.get(&url);
        
        if let Some(ref api_key) = self.api_key {
            request = request.header("Authorization", format!("Bearer {}", api_key));
        }

        let response = request
            .send()
            .await
            .map_err(|e| RequirementError::ApiError(e.to_string()))?;

        if !response.status().is_success() {
            return Err(RequirementError::NotFound(format!("Story not found: {}", id)));
        }

        let story_response: StoryResponse = response
            .json()
            .await
            .map_err(|e| RequirementError::ParseError(e.to_string()))?;

        Ok(story_response.story.to_meta())
    }
}

impl DevOpsStory {
    fn to_meta(&self) -> StoryMeta {
        StoryMeta {
            source: "devops_story".to_string(),
            kind: "story".to_string(),
            number: 0, // Mock stories don't have numbers
            title: self.title.clone(),
            url: self.description.clone(), // Using description as URL
            labels: vec![self.status.to_string(), self.priority.to_string()],
            assignees: self.assignee.clone().map(|a| vec![a]).unwrap_or_default(),
            body_excerpt: self.description.clone(),
            acceptance_criteria: self.acceptance_criteria.clone(),
            truncated: false,
            truncated_reason: None,
        }
    }

    impl DevOpsStory {
        fn to_status(&self) -> String {
            match self.status {
                StoryStatus::Backlog => "backlog".to_string(),
                StoryStatus::InProgress => "in_progress".to_string(),
                StoryStatus::Review => "review".to_string(),
                StoryStatus::Done => "done".to_string(),
                StoryStatus::Blocked => "blocked".to_string(),
            }
        }

        fn to_priority(&self) -> String {
            match self.priority {
                StoryPriority::Low => "low".to_string(),
                StoryPriority::Medium => "medium".to_string(),
                StoryPriority::High => "high".to_string(),
                StoryPriority::Critical => "critical".to_string(),
            }
        }
    }
}
```

---

## 🎯 MCP Tool 实现

### devops_story Tool

```rust
use gitai_mcp::tool::{Tool, ToolError};
use gitai_devtools::devops_mock::DevOpsMockProvider;
use gitai_core::{RequirementContext, RequirementError, RequirementProvider};
use serde_json::Value;

#[derive(Clone)]
pub struct DevOpsStoryTool {
    provider: Option<DevOpsMockProvider>,
}

impl DevOpsStoryTool {
    pub fn new() -> Self {
        Self {
            provider: None,
        }
    }

    pub async fn with_provider(mut self, url: String) -> Result<Self, Box<dyn std::error::Error>> {
        let provider = DevOpsMockProvider::new(url).await?;
        self.provider = Some(provider);
        Ok(self)
    }
}

#[async_trait]
impl Tool for DevOpsStoryTool {
    fn name(&self) -> &str {
        "devops_story"
    }

    fn description(&self) -> &str {
        "Retrieves requirements/stories from DevOps Story Server (GitHub, Jira, etc.)"
    }

    fn input_schema(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "url": {
                    "type": "string",
                    "description": "URL of DevOps Story Server (optional, uses ENV: DEVOPS_STORY_URL)"
                },
                "repo": {
                    "type": "string",
                    "description": "Repository name"
                },
                "limit": {
                    "type": "integer",
                    "description": "Maximum number of stories to return"
                }
            },
            "required": ["repo"]
        })
    }

    async fn execute(&self, input: Value) -> Result<Value, ToolError> {
        // 1. 获取 Provider
        let provider = self.provider.as_ref()
            .ok_or_else(|| ToolError::ExecutionFailed("Provider not initialized".to_string()))?;

        // 2. 反序列化参数
        let repo = input.get("repo")
            .and_then(|v| v.as_str())
            .ok_or_else(|| ToolError::InvalidInput("repo is required".to_string()))?;
        
        let limit = input.get("limit")
            .and_then(|v| v.as_u64())
            .unwrap_or(50) as usize;

        // 3. 获取 DevOps Story URL
        let url = input.get("url")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| std::env::var("DEVOPS_STORY_URL").ok())
            .unwrap_or_else(|| "http://localhost:8080".to_string());

        // 4. 获取 API Key
        let api_key = std::env::var("DEVOPS_STORY_API_KEY").ok();

        // 5. 构建 RequirementContext
        let context = RequirementContext {
            repo: repo.to_string(),
            limit: Some(limit.to_string()),
            kind: Some("story".to_string()),
            labels: None,
            assignee: None,
            state: None,
        };

        // 6. 获取需求列表
        match provider.get_requirements(&context).await {
            Ok(stories) => {
                // 7. 构建输出
                let json_text = serde_json::to_string_pretty(&stories)
                    .unwrap_or_else(|_| "[]".to_string());

                // 8. 格式化总结
                let summary = format!(
                    "DevOps Story 查询结果（devops_story）\n\
                    \n\
                    检索条件:\n\
                    • Repository: {}\n\
                    • Limit: {}\n\
                    • URL: {}\n\
                    \n\
                    查询结果:\n\
                    • 总数: {} 个\n\
                    • 状态分布:\n\
                      - Backlog: {}\n\
                      - In Progress: {}\n\
                      - Review: {}\n\
                      - Done: {}\n\
                      - Blocked: {}\n\
                    \n\
                    Top 5 个 Story:\n\
                      {}",
                    repo,
                    limit,
                    url,
                    stories.len(),
                    stories.iter().filter(|s| s.labels.contains(&"backlog".to_string())).count(),
                    stories.iter().filter(|s| s.labels.contains(&"in_progress".to_string())).count(),
                    stories.iter().filter(|s| s.labels.contains(&"review".to_string())).count(),
                    stories.iter().filter(|s| s.labels.contains(&"done".to_string())).count(),
                    stories.iter().filter(|s| s.labels.contains(&"blocked".to_string())).count(),
                    stories.iter().take(5)
                        .map(|s| format!("• {}", s.title))
                        .collect::<Vec<_>>()
                        .join("\n")
                );

                // 9. 返回 JSON 结果
                Ok(json!({
                    "summary": summary,
                    "stories": stories,
                    "total": stories.len(),
                    "url": url,
                }))
            },
            Err(e) => {
                // 10. 处理错误
                let error_msg = match e {
                    RequirementError::ApiError(msg) => format!("API Error: {}", msg),
                    RequirementError::NotFound(msg) => format!("Not Found: {}", msg),
                    RequirementError::ParseError(msg) => format!("Parse Error: {}", msg),
                    _ => format!("Unknown error: {:?}", e),
                };

                let summary = format!(
                    "DevOps Story 查询失败\n\
                    \n\
                    错误信息:\n\
                    • {}",
                    error_msg
                );

                Ok(json!({
                    "summary": summary,
                    "error": error_msg,
                    "url": url,
                }))
            },
        }
    }
}
```

---

## 🧪 测试 DevOps Story Tool

### 单元测试

```rust
#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_devops_story_provider() {
        let provider = DevOpsStoryProvider::new("http://localhost:8080".to_string());
        
        let context = RequirementContext {
            repo: "test-repo".to_string(),
            limit: Some("10".to_string()),
            kind: None,
            labels: None,
            assignee: None,
            state: None,
        };

        // 这个测试需要 Mock Server 运行
        // let stories = provider.get_requirements(&context).await;
    }

    #[test]
    fn test_story_status_conversion() {
        let status = StoryStatus::Done;
        assert_eq!(status.to_status(), "done");
    }

    #[test]
    fn test_story_priority_conversion() {
        let priority = StoryPriority::Critical;
        assert_eq!(priority.to_priority(), "critical");
    }
}
```

---

## 🎓 本课知识点总结

### DevOps Story 概念
- ✅ Story 的定义和组成
- ✅ Story 的使用场景
- ✅ 故事驱动开发 (Story Driven Development)

### RequirementProvider Trait
- ✅ Trait 的定义和使用
- ✅ Provider 的实现模式

### DevOps Story Provider
- ✅ Provider 的实现
- ✅ API 调用和错误处理
- ✅ 数据转换

### MCP Tool 集成
- ✅ Tool 接口的实现
- ✅ 参数验证
- ✅ 错误处理和恢复

### 测试策略
- ✅ 单元测试
- ✅ Provider 测试

---

## 🚀 下一步

在下一课中，我们将学习：
- **测试和 DevOps 教程**
  - 集成测试策略
  - E2E 测试实现
  - Docker 和容器化
  - CI/CD 配置

---

**继续学习！** 🎉
