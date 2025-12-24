//! Requirement Provider 抽象层
//!
//! 本模块定义了需求管理系统的统一抽象接口,支持多种需求来源 (GitHub Issues, Jira, Azure DevOps, Custom)。

use crate::RequirementContext;
use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Story 元数据 (用于搜索结果)
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StoryMeta {
    pub id: String,
    pub title: String,
    pub status: String,
    pub url: String,
}

/// Provider 错误类型
#[derive(Debug, Error)]
pub enum ProviderError {
    #[error("not configured: {0}")]
    NotConfigured(String),

    #[error("network error: {0}")]
    Network(String),

    #[error("not found: {0}")]
    NotFound(String),

    #[error("parse error: {0}")]
    Parse(String),

    #[error("authentication failed")]
    Authentication,

    #[error("unknown error: {0}")]
    Unknown(String),
}

/// 需求 Provider Trait
#[async_trait::async_trait]
pub trait RequirementProvider: Send + Sync {
    /// 获取单个 Story
    async fn fetch_story(&self, id: &str) -> Result<RequirementContext, ProviderError>;

    /// 搜索 Stories (可选)
    async fn search_stories(
        &self,
        query: &str,
        limit: usize,
    ) -> Result<Vec<StoryMeta>, ProviderError>;

    /// Provider 名称 (如 "github", "jira", "devops_mock")
    fn name(&self) -> &str;

    /// Provider 是否可用
    fn is_available(&self) -> bool;
}

// 重新导出常用类型
pub use async_trait::async_trait;
