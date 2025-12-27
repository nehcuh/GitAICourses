use serde::{Deserialize, Serialize};
use std::time::Duration;

const DEFAULT_MAX_FILE_BYTES: u64 = 512 * 1024;
const DEFAULT_MAX_TOTAL_BYTES: u64 = 16 * 1024 * 1024;
const DEFAULT_MAX_PARSE_MS: u64 = 5_000;

pub fn parse_git_status_porcelain(out: &str) -> Vec<String> {
    let mut files = Vec::new();
    for line in out.lines() {
        let raw = line.trim_end();
        if raw.len() < 4 {
            continue;
        }
        let status = &raw[..2];
        // Ignore deleted files (D) or unexpected states if needed, but allow untracked (??) and modified.
        // We match gitai's guard logic: ignore if starts or ends with D (deleted).
        // Standard porcelain v1: XY PATH.
        if status.starts_with('D') || status.ends_with('D') {
            continue;
        }

        let mut path = raw[3..].trim();
        // Handle renames: R  from -> to
        if let Some((_, to)) = path.split_once(" -> ") {
            path = to.trim();
        }
        if !path.is_empty() {
            files.push(path.to_string());
        }
    }
    files
}

#[derive(Serialize, Clone, Default)]
pub struct DiscoverySummary {
    pub total_files: usize,
    pub truncated: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub truncated_reason: Option<String>,
    pub limit: usize,
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_parse_ms: u64,
    pub parsed_files: usize,
    pub skipped_large_files: usize,
    pub total_bytes: u64,
    pub elapsed_ms: u64,
    pub ignored_dirs: Vec<String>,
    pub languages: Vec<LangCount>,
    pub top_directories: Vec<DirCount>,
}

#[derive(Serialize, Clone, Default)]
pub struct DirCount {
    pub name: String,
    pub count: usize,
}

#[derive(Serialize, Clone, Default)]
pub struct LangCount {
    pub language: String,
    pub count: usize,
}

#[derive(Clone)]
pub struct DiscoveryResult {
    pub files: Vec<FileDeps>,
    pub summary: DiscoverySummary,
}

impl DiscoveryResult {
    pub fn empty_with_summary(summary: DiscoverySummary) -> Self {
        Self { files: Vec::new(), summary }
    }
}

#[derive(Serialize, Deserialize, Clone)]
pub struct FileDeps {
    pub file: String,
    pub deps: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct AutoDiscoveryGuardrails {
    pub max_file_bytes: u64,
    pub max_total_bytes: u64,
    pub max_parse: Duration,
}

impl Default for AutoDiscoveryGuardrails {
    fn default() -> Self {
        Self {
            max_file_bytes: DEFAULT_MAX_FILE_BYTES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
            max_parse: Duration::from_millis(DEFAULT_MAX_PARSE_MS),
        }
    }
}
