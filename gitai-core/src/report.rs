use crate::{RequirementContext, SuppressedFinding, Vulnerability};
use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailOn {
    None,
    Low,
    Medium,
    High,
    Critical,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DecisionStatus {
    Allow,
    Warn,
    Block,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct FindingStats {
    pub critical: usize,
    pub high: usize,
    pub medium: usize,
    pub low: usize,
    pub total: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GuardDecision {
    pub status: DecisionStatus,
    pub fail_on: FailOn,
    pub stats: FindingStats,
    pub reason: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanReport {
    pub engine: String,
    pub used_fallback: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    pub files: Vec<String>,
    pub findings: Vec<Vulnerability>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppressed: Vec<SuppressedFinding>,
    pub stats: FindingStats,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ArchitectureReport {
    pub summary: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SuggestFixReport {
    pub summary: String,
    pub payload: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GuardReport {
    pub version: String,
    pub root: String,
    pub changed_files: Vec<String>,
    pub scanned_files: Vec<String>,
    pub scan: ScanReport,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub architecture: Option<ArchitectureReport>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub requirements: Option<RequirementContext>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub suggest_fix: Option<SuggestFixReport>,
    pub decision: GuardDecision,
    pub warnings: Vec<String>,
}
