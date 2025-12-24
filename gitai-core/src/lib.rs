pub mod config;
pub mod error;
pub mod graph;
pub mod process;

pub use error::{GitAiError, Result};
mod provider;
mod report;
mod security;

pub use graph::{ImpactAnalyzer, ImpactResult, NodeId, SourceEdge, SourceGraph, build_analyzer};
pub use provider::*;
pub use report::*;
pub use security::*;
use serde::{Deserialize, Serialize};

/// 需求上下文（v0.1：GitHub Issue 为主）。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RequirementContext {
    pub source: String,
    pub repo: String,
    pub kind: String,
    pub number: u64,
    pub title: String,
    pub url: String,
    pub labels: Vec<String>,
    pub assignees: Vec<String>,
    pub body_excerpt: String,
    pub acceptance_criteria: Vec<String>,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated_reason: Option<String>,
}
