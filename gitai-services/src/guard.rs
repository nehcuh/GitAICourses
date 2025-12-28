use gitai_core::{
    ArchitectureReport, DecisionStatus, FailOn, FindingStats, GuardDecision, GuardReport,
    ProviderError, RequirementContext, RequirementProvider, ScanReport, StoryMeta,
    SuggestFixReport,
};
use gitai_devtools::devops_mock::DevOpsMockProvider;
use gitai_github::{GitHubClient, RepoRef};
use gitai_scanner::{
    PipelineConfig, RemoteScanMode, ScanInputs, Severity, remote_sast::SastClient,
};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use crate::architecture::{Granularity, run_architecture_summary};
use crate::snippets::snippets_for_findings_under_root;
use crate::suggest_fix::{DepContext, SuggestFixInput, SuggestFixMode, suggest_fix};

const DEFAULT_MAX_FINDINGS: usize = 50;
const DEFAULT_SNIPPET_CONTEXT_LINES: usize = 3;
const MAX_CHANGED_FILES: usize = 300;

const REMOTE_SAST_URL_ENV: &str = "GITAI_REMOTE_SAST_URL";
const REMOTE_SAST_TOKEN_ENV: &str = "GITAI_REMOTE_SAST_TOKEN";
const REMOTE_SAST_TIMEOUT_MS_ENV: &str = "GITAI_REMOTE_SAST_TIMEOUT_MS";
const DEFAULT_REMOTE_SAST_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IssueAutoStrategy {
    First,
    Fail,
}

#[derive(Debug, Clone)]
pub struct GuardParams {
    pub root: PathBuf,
    pub changed: Vec<String>,
    pub no_git_auto: bool,

    pub github_repo: Option<String>,
    pub github_issue: Option<String>,
    pub github_issue_auto: bool,
    pub github_issue_strategy: IssueAutoStrategy,
    pub story: Option<String>,
    pub story_provider: String,
    pub github_api_base: Option<String>,
    pub github_pr: Option<u64>,

    pub fail_on: FailOn,
    pub max_findings: usize,
    pub snippet_context: usize,
    pub resolve_downstream: bool,

    pub remote_sast: RemoteScanMode,
    pub remote_sast_url: Option<String>,
    pub remote_sast_token: Option<String>,
}

impl Default for GuardParams {
    fn default() -> Self {
        Self {
            root: PathBuf::from("."),
            changed: Vec::new(),
            no_git_auto: false,
            github_repo: None,
            github_issue: None,
            github_issue_auto: false,
            github_issue_strategy: IssueAutoStrategy::First,
            story: None,
            story_provider: "auto".to_string(),
            github_api_base: None,
            github_pr: None,
            fail_on: FailOn::High,
            max_findings: DEFAULT_MAX_FINDINGS,
            snippet_context: DEFAULT_SNIPPET_CONTEXT_LINES,
            resolve_downstream: false,
            remote_sast: RemoteScanMode::Auto,
            remote_sast_url: None,
            remote_sast_token: None,
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum GuardError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error(transparent)]
    GitAi(#[from] gitai_core::GitAiError),
}

pub struct GuardOutcome {
    pub report: GuardReport,
    pub exit_code: i32,
}

pub async fn run_guard(params: GuardParams) -> Result<GuardOutcome, GuardError> {
    let root = params.root.clone();
    let root_display = root.to_string_lossy().to_string();

    if !root.is_dir() {
        return Err(GuardError::InvalidParams(format!(
            "root must be an existing directory: {root_display}"
        )));
    }

    let mut warnings = Vec::new();
    let changed_files = discover_changed_files(&params, &root, &mut warnings).await?;

    let scanned_files = changed_files
        .iter()
        .filter(|p| is_scannable_path(p))
        .cloned()
        .collect::<Vec<_>>();

    let scan = scan_files(&root, &scanned_files, &mut warnings, &params).await?;

    let requirements = fetch_requirements_unified(&params, &root, &mut warnings).await?;

    let architecture = if scanned_files.is_empty() {
        None
    } else {
        match run_architecture(&root, &scanned_files).await {
            Ok(r) => Some(r),
            Err(err) => {
                warnings.push(format!("architecture_summary failed: {err}"));
                None
            }
        }
    };

    let decision = decide(&scan.stats, params.fail_on, requirements.as_ref());
    let exit_code = if decision.status == DecisionStatus::Block { 1 } else { 0 };

    let suggest_fix = if scan.findings.is_empty() {
        None
    } else {
        match run_suggest_fix(&scan, architecture.as_ref(), requirements.as_ref(), &params).await {
            Ok(r) => Some(r),
            Err(err) => {
                warnings.push(format!("suggest_fix failed: {err}"));
                None
            }
        }
    };

    let report = GuardReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        root: root_display,
        changed_files,
        scanned_files,
        scan,
        architecture,
        requirements,
        suggest_fix,
        decision,
        warnings,
    };

    Ok(GuardOutcome { report, exit_code })
}

fn normalize_paths(paths: &[String]) -> Vec<String> {
    paths
        .iter()
        .map(|p| p.trim().to_string())
        .filter(|p| !p.is_empty())
        .collect()
}

fn is_scannable_path(path: &str) -> bool {
    let path_norm = path.replace('\\', "/");
    for ignored in gitai_core::config::DEFAULT_IGNORED_DIRS {
        if path_norm.starts_with(&format!("{}/", ignored))
            || path_norm.contains(&format!("/{}/", ignored))
        {
            return false;
        }
    }
    Path::new(&path_norm)
        .extension()
        .and_then(|ext| ext.to_str())
        .map(gitai_core::config::is_scannable_ext)
        .unwrap_or(false)
}

async fn discover_git_changes(root: &Path) -> Result<Vec<String>, GuardError> {
    Ok(gitai_io::git::discover_git_changes(root.to_string_lossy().as_ref()).await?)
}

async fn discover_changed_files(
    params: &GuardParams,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Vec<String>, GuardError> {
    if !params.changed.is_empty() {
        return Ok(normalize_paths(&params.changed));
    }
    if params.no_git_auto {
        return Ok(Vec::new());
    }

    let mut changed_files = discover_git_changes(root).await?;
    if !changed_files.is_empty() {
        return Ok(changed_files);
    }

    if let Some(pr_number) = infer_pr_number(params.github_pr) {
        match fetch_pr_changed_files(params, root, pr_number).await {
            Ok(files) => {
                if !files.is_empty() {
                    warnings.push(format!(
                        "changed_files inferred from GitHub PR files API: {count} files",
                        count = files.len()
                    ));
                    changed_files = files;
                }
            }
            Err(err) => {
                warnings.push(format!("failed to infer changed files from PR #{pr_number}: {err}"));
            }
        }
    }

    Ok(changed_files)
}

fn infer_pr_number(explicit: Option<u64>) -> Option<u64> {
    if explicit.is_some() {
        return explicit;
    }
    if let Ok(path) = std::env::var("GITHUB_EVENT_PATH")
        && let Some(n) = pr_number_from_event_path(path.trim())
    {
        return Some(n);
    }
    if let Ok(r) = std::env::var("GITHUB_REF")
        && let Some(n) = pr_number_from_github_ref(r.trim())
    {
        return Some(n);
    }
    None
}

fn pr_number_from_event_path(path: &str) -> Option<u64> {
    if path.is_empty() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&content).ok()?;
    v.get("pull_request")?.get("number")?.as_u64()
}

fn pr_number_from_github_ref(r: &str) -> Option<u64> {
    let parts: Vec<&str> = r.split('/').collect();
    if parts.len() >= 4 && parts[0] == "refs" && parts[1] == "pull" {
        return parts[2].parse::<u64>().ok();
    }
    None
}

async fn fetch_pr_changed_files(
    params: &GuardParams,
    root: &Path,
    pr_number: u64,
) -> Result<Vec<String>, GuardError> {
    let repo = params
        .github_repo
        .clone()
        .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
        .or_else(|| infer_repo_from_git_remote(root).ok().flatten())
        .ok_or_else(|| {
            GuardError::InvalidParams(
                "repo missing; provide github_repo or set GITHUB_REPOSITORY".to_string(),
            )
        })?;

    let repo_ref = RepoRef::parse(&repo).map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    let api_base = params
        .github_api_base
        .clone()
        .or_else(|| std::env::var("GITHUB_API_BASE").ok())
        .unwrap_or_else(|| "https://api.github.com".to_string());
    let token = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty());

    let client = GitHubClient::new(api_base)
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?
        .with_token(token);

    let files = client
        .list_pull_request_files(&repo_ref, pr_number)
        .await
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for f in files {
        if f.status == "removed" {
            continue;
        }
        if seen.insert(f.filename.clone()) {
            out.push(f.filename);
        }
        if out.len() >= MAX_CHANGED_FILES {
            break;
        }
    }
    Ok(out)
}

async fn scan_files(
    root: &Path,
    files: &[String],
    warnings: &mut Vec<String>,
    params: &GuardParams,
) -> Result<ScanReport, GuardError> {
    use gitai_scanner::scan_pipeline;

    let mut file_inputs = Vec::new();
    let mut readable_files = Vec::new();

    for rel in files {
        let path = root.join(rel);
        let content = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(err) => {
                warnings.push(format!("skip unreadable file {rel}: {err}"));
                continue;
            }
        };
        if content.trim().is_empty() {
            continue;
        }
        readable_files.push(rel.clone());
        file_inputs.push((rel.clone(), content));
    }

    let remote_client = build_remote_sast_client(params, warnings);

    let config = PipelineConfig {
        remote_mode: params.remote_sast,
        remote_client,
        ignore_root: Some(root.to_path_buf()),
    };

    let result = scan_pipeline(ScanInputs::Files(file_inputs), config)
        .await
        .map_err(|e| GuardError::InvalidParams(format!("scan_pipeline failed: {e}")))?;

    warnings.extend(result.envelope.warnings.clone());

    Ok(ScanReport {
        engine: result.envelope.engine,
        used_fallback: result.envelope.used_fallback,
        fallback_reason: result.envelope.fallback_reason,
        files: readable_files,
        findings: result.envelope.findings,
        suppressed: result.envelope.suppressed,
        stats: result.envelope.stats,
    })
}

fn build_remote_sast_client(
    params: &GuardParams,
    warnings: &mut Vec<String>,
) -> Option<SastClient> {
    if params.remote_sast == RemoteScanMode::Off {
        return None;
    }

    let url = params
        .remote_sast_url
        .clone()
        .or_else(|| std::env::var(REMOTE_SAST_URL_ENV).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())?;

    let token = params
        .remote_sast_token
        .clone()
        .or_else(|| std::env::var(REMOTE_SAST_TOKEN_ENV).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty());

    let timeout_ms = std::env::var(REMOTE_SAST_TIMEOUT_MS_ENV)
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|&v| v > 0)
        .unwrap_or(DEFAULT_REMOTE_SAST_TIMEOUT_MS);

    match SastClient::new(url, Duration::from_millis(timeout_ms)) {
        Ok(c) => Some(c.with_token(token)),
        Err(err) => {
            warnings.push(format!("remote_sast disabled: {err}"));
            None
        }
    }
}

fn decide(
    stats: &FindingStats,
    fail_on: FailOn,
    requirements: Option<&RequirementContext>,
) -> GuardDecision {
    let req_suffix = requirements
        .map(|r| format!("; requirements=#{} ac={}", r.number, r.acceptance_criteria.len()))
        .unwrap_or_default();

    if stats.total == 0 {
        return GuardDecision {
            status: DecisionStatus::Allow,
            fail_on,
            stats: stats.clone(),
            reason: format!("no findings{req_suffix}"),
        };
    }

    let threshold = fail_on_threshold_rank(fail_on);
    if let Some(threshold_rank) = threshold {
        let highest_rank = highest_severity_rank(stats);
        if highest_rank <= threshold_rank {
            return GuardDecision {
                status: DecisionStatus::Block,
                fail_on,
                stats: stats.clone(),
                reason: format!("highest severity reaches fail_on={fail_on:?}{req_suffix}"),
            };
        }
    }

    GuardDecision {
        status: DecisionStatus::Warn,
        fail_on,
        stats: stats.clone(),
        reason: format!("findings present but below fail threshold{req_suffix}"),
    }
}

fn fail_on_threshold_rank(fail_on: FailOn) -> Option<u8> {
    match fail_on {
        FailOn::None => None,
        FailOn::Low => Some(severity_rank(&Severity::Low)),
        FailOn::Medium => Some(severity_rank(&Severity::Medium)),
        FailOn::High => Some(severity_rank(&Severity::High)),
        FailOn::Critical => Some(severity_rank(&Severity::Critical)),
    }
}

fn highest_severity_rank(stats: &FindingStats) -> u8 {
    if stats.critical > 0 {
        return severity_rank(&Severity::Critical);
    }
    if stats.high > 0 {
        return severity_rank(&Severity::High);
    }
    if stats.medium > 0 {
        return severity_rank(&Severity::Medium);
    }
    severity_rank(&Severity::Low)
}

fn severity_rank(sev: &Severity) -> u8 {
    match sev {
        Severity::Critical => 0,
        Severity::High => 1,
        Severity::Medium => 2,
        Severity::Low => 3,
    }
}

async fn run_architecture(
    root: &Path,
    changed_files: &[String],
) -> Result<ArchitectureReport, GuardError> {
    let target = changed_files
        .first()
        .cloned()
        .ok_or_else(|| GuardError::InvalidParams("changed_files is empty".to_string()))?;

    let out = run_architecture_summary(root, &target, changed_files, false, Granularity::Symbol)
        .await
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    Ok(ArchitectureReport { summary: out.summary, payload: out.payload })
}

async fn run_suggest_fix(
    scan: &ScanReport,
    arch: Option<&ArchitectureReport>,
    reqs: Option<&RequirementContext>,
    params: &GuardParams,
) -> Result<SuggestFixReport, GuardError> {
    let mut findings = scan.findings.clone();
    if findings.len() > params.max_findings {
        findings.sort_by(|a, b| {
            (severity_rank(&a.severity), &a.location.file, a.location.line, &a.id).cmp(&(
                severity_rank(&b.severity),
                &b.location.file,
                b.location.line,
                &b.id,
            ))
        });
        findings.truncate(params.max_findings);
    }

    let snippets = if scan.files.is_empty() {
        HashMap::new()
    } else {
        snippets_for_findings_under_root(&params.root, &findings, params.snippet_context)
    };

    let dependencies = arch.and_then(|a| deps_from_arch_payload(&a.payload));

    let out = suggest_fix(SuggestFixInput {
        vulnerabilities: findings,
        code_snippets: if snippets.is_empty() { None } else { Some(snippets) },
        dependencies,
        requirements: reqs.cloned(),
        language: None,
        mode: SuggestFixMode::Both,
        resolve_downstream: params.resolve_downstream,
        root: Some(params.root.clone()),
    })
    .map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    Ok(SuggestFixReport { summary: out.summary, payload: out.payload_json })
}

fn deps_from_arch_payload(payload: &Value) -> Option<HashMap<String, DepContext>> {
    let impacts = payload.get("impacts")?.as_array()?;
    let mut out: HashMap<String, DepContext> = HashMap::new();
    for impact in impacts {
        let target = impact.get("target")?.as_str()?.to_string();
        let upstream = impact.get("upstream").and_then(|v| v.as_array()).map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(|s| s.to_string()))
                .collect::<Vec<_>>()
        });
        let downstream = impact
            .get("downstream")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|x| x.as_str().map(|s| s.to_string()))
                    .collect::<Vec<_>>()
            });

        out.insert(target, DepContext { upstream, downstream });
    }
    if out.is_empty() { None } else { Some(out) }
}

// ============================================================================
// Requirements: GitHub issue + DevOps story (provider interface)
// ============================================================================

async fn fetch_requirements_unified(
    params: &GuardParams,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<RequirementContext>, GuardError> {
    if let Some(story_id) = params.story.as_ref().filter(|s| !s.is_empty()) {
        let providers = create_providers(params, root);

        if providers.is_empty() {
            warnings.push(
                "No available providers. Configure GITHUB_TOKEN/GITHUB_REPOSITORY or DEVOPS_MOCK_URL"
                    .to_string(),
            );
            return Ok(None);
        }

        let provider = if params.story_provider == "auto" {
            providers.iter().find(|p| p.is_available()).cloned()
        } else {
            providers
                .iter()
                .find(|p| p.name() == params.story_provider)
                .cloned()
        };

        let provider = match provider {
            Some(p) => p,
            None => {
                warnings.push(format!(
                    "Provider '{}' not found or unavailable. Available: {}",
                    params.story_provider,
                    providers
                        .iter()
                        .map(|p| p.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                return Ok(None);
            }
        };

        match provider.fetch_story(story_id).await {
            Ok(ctx) => return Ok(Some(ctx)),
            Err(ProviderError::NotFound(id)) => {
                warnings.push(format!("Story '{}' not found", id));
                return Ok(None);
            }
            Err(ProviderError::Network(msg)) => {
                warnings.push(format!("Network error fetching story: {}", msg));
                return Ok(None);
            }
            Err(ProviderError::Parse(msg)) => {
                warnings.push(format!("Parse error: {}", msg));
                return Ok(None);
            }
            Err(e) => {
                warnings.push(format!("Failed to fetch story: {:?}", e));
                return Ok(None);
            }
        }
    }

    if params.github_issue.is_some() || params.github_issue_auto {
        return fetch_requirements_github(params, root, warnings).await;
    }

    Ok(None)
}

async fn fetch_requirements_github(
    params: &GuardParams,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<RequirementContext>, GuardError> {
    let issue_raw = if let Some(issue) = params
        .github_issue
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(issue)
    } else if params.github_issue_auto {
        infer_issue_ref(params, root, warnings)?
    } else {
        None
    };

    let Some(issue_raw) = issue_raw else {
        return Ok(None);
    };

    let (repo_from_ref, issue_number) = match parse_issue_ref(&issue_raw) {
        Ok(v) => v,
        Err(err) => {
            warnings.push(format!("invalid github_issue '{issue_raw}': {err}"));
            return Ok(None);
        }
    };

    let repo = params
        .github_repo
        .clone()
        .or(repo_from_ref)
        .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
        .or_else(|| infer_repo_from_git_remote(root).ok().flatten());

    let Some(repo) = repo else {
        warnings.push("repo missing; provide github_repo or set GITHUB_REPOSITORY".to_string());
        return Ok(None);
    };

    let repo_ref = match RepoRef::parse(&repo) {
        Ok(r) => r,
        Err(err) => {
            warnings.push(format!("invalid repo '{repo}': {err}"));
            return Ok(None);
        }
    };

    let api_base = params
        .github_api_base
        .clone()
        .or_else(|| std::env::var("GITHUB_API_BASE").ok())
        .unwrap_or_else(|| "https://api.github.com".to_string());

    let client = match GitHubClient::new(api_base) {
        Ok(c) => c,
        Err(err) => {
            warnings.push(format!("failed to create GitHub client: {err}"));
            return Ok(None);
        }
    };

    match client.get_issue(&repo_ref, issue_number).await {
        Ok(ctx) => Ok(Some(ctx)),
        Err(err) => {
            warnings.push(format!("failed to fetch issue {issue_number}: {err}"));
            Ok(None)
        }
    }
}

fn parse_issue_ref(input: &str) -> Result<(Option<String>, u64), GuardError> {
    let raw = input.trim();

    if let Some((repo, num)) = raw.split_once('#') {
        let repo = repo.trim();
        let num = num.trim();
        let n = parse_issue_number(num)?;
        let repo = if repo.is_empty() { None } else { Some(repo.to_string()) };
        return Ok((repo, n));
    }

    Ok((None, parse_issue_number(raw)?))
}

fn parse_issue_number(input: &str) -> Result<u64, GuardError> {
    let raw = input.trim().trim_start_matches('#');
    if raw.is_empty() {
        return Err(GuardError::InvalidParams("empty issue number".to_string()));
    }
    raw.parse::<u64>()
        .map_err(|e| GuardError::InvalidParams(e.to_string()))
}

fn infer_issue_ref(
    params: &GuardParams,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<String>, GuardError> {
    let pr_text = pr_text_from_event_path().unwrap_or_default();
    let commit_message = git_last_commit_message(root).unwrap_or_default();
    let branch = git_branch_name(root).unwrap_or_default();

    for (source, text) in [("pr", pr_text), ("commit", commit_message), ("branch", branch)] {
        let candidates = extract_issue_numbers(&text);
        if candidates.is_empty() {
            continue;
        }

        if candidates.len() == 1 {
            warnings.push(format!(
                "github_issue_auto: inferred issue #{n} from {source}",
                n = candidates[0]
            ));
            return Ok(Some(format!("#{}", candidates[0])));
        }

        match params.github_issue_strategy {
            IssueAutoStrategy::First => {
                warnings.push(format!(
                    "github_issue_auto: multiple candidates found in {source} {:?}; selected #{}",
                    candidates, candidates[0]
                ));
                return Ok(Some(format!("#{}", candidates[0])));
            }
            IssueAutoStrategy::Fail => {
                return Err(GuardError::InvalidParams(format!(
                    "github_issue_auto: multiple candidates found in {source} {:?}; pass github_issue or use github_issue_strategy=first",
                    candidates
                )));
            }
        }
    }

    Ok(None)
}

fn extract_issue_numbers(text: &str) -> Vec<u64> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'#' {
            let mut j = i + 1;
            while j < bytes.len() && bytes[j].is_ascii_digit() {
                j += 1;
            }
            if j > i + 1 {
                if let Ok(n) = text[i + 1..j].parse::<u64>()
                    && seen.insert(n)
                {
                    out.push(n);
                }
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn pr_text_from_event_path() -> Option<String> {
    let path = std::env::var("GITHUB_EVENT_PATH").ok()?;
    pr_text_from_file(Path::new(path.trim()))
}

fn pr_text_from_file(path: &Path) -> Option<String> {
    if path.as_os_str().is_empty() {
        return None;
    }
    let content = std::fs::read_to_string(path).ok()?;
    let v: Value = serde_json::from_str(&content).ok()?;
    let pr = v.get("pull_request")?;
    let title = pr.get("title").and_then(|v| v.as_str()).unwrap_or_default();
    let body = pr.get("body").and_then(|v| v.as_str()).unwrap_or_default();

    let mut out = String::new();
    if !title.trim().is_empty() {
        out.push_str(title);
        out.push('\n');
    }
    if !body.trim().is_empty() {
        out.push_str(body);
        out.push('\n');
    }

    if out.trim().is_empty() { None } else { Some(out) }
}

fn git_branch_name(root: &Path) -> Option<String> {
    if let Ok(name) = std::env::var("GITHUB_HEAD_REF") {
        let name = name.trim().to_string();
        if !name.is_empty() {
            return Some(name);
        }
    }

    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "--abbrev-ref", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let name = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if name.is_empty() || name == "HEAD" { None } else { Some(name) }
}

fn git_last_commit_message(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["log", "-1", "--pretty=%B"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let msg = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if msg.is_empty() { None } else { Some(msg) }
}

fn infer_repo_from_git_remote(root: &Path) -> Result<Option<String>, GuardError> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["remote", "get-url", "origin"])
        .output()
        .map_err(gitai_core::GitAiError::Io)?;
    if !output.status.success() {
        return Ok(None);
    }
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if url.is_empty() {
        return Ok(None);
    }
    Ok(gitai_github::extract_owner_repo_from_remote_url(&url))
}

struct GitHubIssueProvider {
    client: GitHubClient,
    repo: RepoRef,
}

impl GitHubIssueProvider {
    fn new(client: GitHubClient, repo: RepoRef) -> Self {
        Self { client, repo }
    }
}

#[async_trait::async_trait]
impl RequirementProvider for GitHubIssueProvider {
    async fn fetch_story(
        &self,
        id: &str,
    ) -> std::result::Result<RequirementContext, ProviderError> {
        let issue_number: u64 = id
            .trim_start_matches('#')
            .parse()
            .map_err(|_| ProviderError::Parse(format!("Invalid GitHub Issue number: {}", id)))?;

        self.client
            .get_issue(&self.repo, issue_number)
            .await
            .map_err(|e| {
                if matches!(e, gitai_github::GitHubError::Http { status: 404, .. }) {
                    ProviderError::NotFound(id.to_string())
                } else {
                    ProviderError::Network(e.to_string())
                }
            })
    }

    async fn search_stories(
        &self,
        _query: &str,
        _limit: usize,
    ) -> std::result::Result<Vec<StoryMeta>, ProviderError> {
        Ok(Vec::new())
    }

    fn name(&self) -> &str {
        "github"
    }

    fn is_available(&self) -> bool {
        std::env::var("GITHUB_TOKEN").is_ok()
    }
}

fn create_providers(params: &GuardParams, root: &Path) -> Vec<Arc<dyn RequirementProvider>> {
    let mut providers: Vec<Arc<dyn RequirementProvider>> = Vec::new();

    if std::env::var("GITHUB_TOKEN").is_ok() {
        let repo = params
            .github_repo
            .clone()
            .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
            .or_else(|| infer_repo_from_git_remote(root).ok().flatten());

        if let Some(repo_str) = repo
            && let Ok(repo_ref) = RepoRef::parse(&repo_str)
        {
            let api_base = params
                .github_api_base
                .clone()
                .or_else(|| std::env::var("GITHUB_API_BASE").ok())
                .unwrap_or_else(|| "https://api.github.com".to_string());

            if let Ok(client) = GitHubClient::new(api_base) {
                providers.push(Arc::new(GitHubIssueProvider::new(client, repo_ref)));
            }
        }
    }

    if let Ok(url) = std::env::var("DEVOPS_MOCK_URL") {
        let url = url.trim().to_string();
        if !url.is_empty() {
            providers.push(Arc::new(DevOpsMockProvider::new(url)));
        }
    }

    providers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_issue_ref_variants() {
        assert_eq!(parse_issue_ref("123").unwrap(), (None, 123));
        assert_eq!(parse_issue_ref("#123").unwrap(), (None, 123));
        assert_eq!(
            parse_issue_ref("owner/repo#123").unwrap(),
            (Some("owner/repo".to_string()), 123)
        );
    }

    #[test]
    fn extracts_issue_numbers_from_text() {
        assert_eq!(extract_issue_numbers("closes #123"), vec![123]);
        assert_eq!(extract_issue_numbers("no issue here"), Vec::<u64>::new());
        assert_eq!(extract_issue_numbers("refs #1 and owner/repo#2 and #1"), vec![1, 2]);
    }
}
