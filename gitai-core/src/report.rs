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

impl FindingStats {
    pub fn from_findings(findings: &[Vulnerability]) -> Self {
        let mut stats = FindingStats::default();
        for f in findings {
            stats.total += 1;
            match f.severity {
                crate::Severity::Critical => stats.critical += 1,
                crate::Severity::High => stats.high += 1,
                crate::Severity::Medium => stats.medium += 1,
                crate::Severity::Low => stats.low += 1,
            }
        }
        stats
    }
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

pub const SCAN_ENVELOPE_VERSION_V1: &str = "scan_envelope_v1";

/// 统一、版本化的扫描输出格式，跨 CLI/MCP/Web 一致。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ScanEnvelopeV1 {
    pub version: String,
    pub engine: String,
    pub used_fallback: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_reason: Option<String>,
    #[serde(default)]
    pub remote_used: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub suppressed: Vec<SuppressedFinding>,
    pub stats: FindingStats,
    pub findings: Vec<Vulnerability>,
}

impl ScanEnvelopeV1 {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        engine: String,
        used_fallback: bool,
        fallback_reason: Option<String>,
        remote_used: bool,
        warnings: Vec<String>,
        suppressed: Vec<SuppressedFinding>,
        findings: Vec<Vulnerability>,
    ) -> Self {
        let stats = FindingStats::from_findings(&findings);
        Self {
            version: SCAN_ENVELOPE_VERSION_V1.to_string(),
            engine,
            used_fallback,
            fallback_reason,
            remote_used,
            warnings,
            suppressed,
            stats,
            findings,
        }
    }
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
