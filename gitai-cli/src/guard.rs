use clap::{Args, ValueEnum};
use gitai_core::{
    ArchitectureReport, DecisionStatus, FailOn, FindingStats, GuardDecision, GuardReport,
    ProviderError, RequirementContext, RequirementProvider, ScanReport, StoryMeta,
    SuggestFixReport,
};
use gitai_devtools::devops_mock::DevOpsMockProvider;
use gitai_devtools::sast::SastClient;
use gitai_github::{GitHubClient, RepoRef};
use gitai_mcp::{ArchitectureTool, SuggestFixTool, tool::Tool};
use gitai_scanner::{PipelineConfig, ScanInputs, Severity, Vulnerability};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;
use tracing::info;

const DEFAULT_MAX_FINDINGS: usize = 50;
const DEFAULT_SNIPPET_CONTEXT_LINES: usize = 3;
const MAX_HUMAN_FINDINGS: usize = 20;
const MAX_CHANGED_FILES: usize = 300;

const REMOTE_SAST_URL_ENV: &str = "GITAI_REMOTE_SAST_URL";
const REMOTE_SAST_TOKEN_ENV: &str = "GITAI_REMOTE_SAST_TOKEN";
const REMOTE_SAST_TIMEOUT_MS_ENV: &str = "GITAI_REMOTE_SAST_TIMEOUT_MS";
const DEFAULT_REMOTE_SAST_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Clone, Args)]
pub struct GuardCmd {
    /// Repository root (default: current directory).
    #[arg(long, default_value = ".")]
    pub root: String,

    /// Changed file paths (repeatable). If omitted, auto-detect via `git status`.
    #[arg(long, value_name = "PATH")]
    pub changed: Vec<String>,

    /// Disable auto-detection of changed files from git.
    #[arg(long)]
    pub no_git_auto: bool,

    /// GitHub repository in owner/repo form (optional; falls back to env or git remote).
    #[arg(long)]
    pub github_repo: Option<String>,

    /// Requirement Issue reference (e.g. 123, #123, owner/repo#123).
    #[arg(long)]
    pub github_issue: Option<String>,

    /// Auto infer requirement Issue reference from PR body / commit message / branch name.
    #[arg(long)]
    pub github_issue_auto: bool,

    /// Strategy when multiple issue candidates are found during auto inference.
    #[arg(long, value_enum, default_value_t = IssueAutoStrategy::First)]
    pub github_issue_strategy: IssueAutoStrategy,

    /// DevOps Story ID (e.g., DEV-123, PROJ-456) for fetching requirements from DevOps systems.
    #[arg(long, value_name = "ID")]
    pub story: Option<String>,

    /// Story provider (auto, github, devops_mock). Defaults to auto.
    #[arg(long, default_value = "auto")]
    pub story_provider: String,

    /// GitHub API base URL (default: env GITHUB_API_BASE or https://api.github.com).
    #[arg(long)]
    pub github_api_base: Option<String>,

    /// Pull request number (required for PR comment writeback unless inferable in GitHub Actions).
    #[arg(long)]
    pub github_pr: Option<u64>,

    /// Write guard report back to PR comment (best-effort by default).
    #[arg(long)]
    pub github_comment: bool,

    /// Treat PR comment writeback failure as fatal.
    #[arg(long)]
    pub github_comment_strict: bool,

    /// Write guard decision back as a GitHub Check Run (best-effort by default).
    #[arg(long)]
    pub github_check: bool,

    /// Treat GitHub Check Run writeback failure as fatal.
    #[arg(long)]
    pub github_check_strict: bool,

    /// When to fail (non-zero exit code) based on highest severity.
    #[arg(long, value_enum, default_value_t = FailOnArg::High)]
    pub fail_on: FailOnArg,

    /// Output format.
    #[arg(long, value_enum, default_value_t = OutputFormat::Both)]
    pub format: OutputFormat,

    /// Write report JSON to a file (optional).
    #[arg(long, value_name = "PATH")]
    pub output_json: Option<PathBuf>,

    /// Max findings included in the report/prompt (default: 50).
    #[arg(long, default_value_t = DEFAULT_MAX_FINDINGS)]
    pub max_findings: usize,

    /// Lines of context around each finding (default: 3).
    #[arg(long, default_value_t = DEFAULT_SNIPPET_CONTEXT_LINES)]
    pub snippet_context: usize,

    /// Enable deep downstream dependency analysis for fix suggestions (slower).
    #[arg(long)]
    pub resolve_downstream: bool,

    /// Remote SAST fallback mode (off/auto/always).
    #[arg(long, value_enum, default_value_t = RemoteSastMode::Auto)]
    pub remote_sast: RemoteSastMode,

    /// Remote SAST base URL (or full endpoint). Defaults to env GITAI_REMOTE_SAST_URL.
    #[arg(long)]
    pub remote_sast_url: Option<String>,

    /// Remote SAST token (optional). Defaults to env GITAI_REMOTE_SAST_TOKEN.
    #[arg(long)]
    pub remote_sast_token: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum FailOnArg {
    None,
    Low,
    Medium,
    High,
    Critical,
}

impl FailOnArg {
    fn to_core(self) -> FailOn {
        match self {
            Self::None => FailOn::None,
            Self::Low => FailOn::Low,
            Self::Medium => FailOn::Medium,
            Self::High => FailOn::High,
            Self::Critical => FailOn::Critical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    Human,
    Json,
    Both,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum RemoteSastMode {
    Off,
    Auto,
    Always,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, ValueEnum)]
pub enum IssueAutoStrategy {
    First,
    Fail,
}

#[derive(Debug, thiserror::Error)]
pub enum GuardError {
    #[error("invalid params: {0}")]
    InvalidParams(String),
    #[error("io error: {0}")]
    Io(String),
    #[error(transparent)]
    GitAi(#[from] gitai_core::GitAiError),
    #[error("json error: {0}")]
    Json(String),
    // Legacy variants kept if needed, but Git(String) replaced by transparent GitAi
}

pub struct GuardOutcome {
    pub report: GuardReport,
    pub exit_code: i32,
}

pub async fn execute_guard(cmd: &GuardCmd) -> Result<GuardOutcome, GuardError> {
    let root = PathBuf::from(cmd.root.trim());
    let root_display = root.to_string_lossy().to_string();

    let mut warnings = Vec::new();
    let changed_files = discover_changed_files(cmd, &root, &mut warnings).await?;

    let scanned_files = changed_files
        .iter()
        .filter(|p| is_scannable_path(p))
        .cloned()
        .collect::<Vec<_>>();

    let scan = scan_files(&root, &scanned_files, &mut warnings, cmd).await?;

    let requirements = fetch_requirements_unified(cmd, &root, &mut warnings).await?;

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

    let decision = decide(&scan.stats, cmd.fail_on.to_core(), requirements.as_ref());
    let exit_code = if decision.status == DecisionStatus::Block { 1 } else { 0 };

    let suggest_fix = if scan.findings.is_empty() {
        None
    } else {
        match run_suggest_fix(&scan, architecture.as_ref(), requirements.as_ref(), cmd).await {
            Ok(r) => Some(r),
            Err(err) => {
                warnings.push(format!("suggest_fix failed: {err}"));
                None
            }
        }
    };

    let mut report = GuardReport {
        version: env!("CARGO_PKG_VERSION").to_string(),
        root: root_display,
        changed_files,
        scanned_files: scanned_files.clone(),
        scan,
        architecture,
        requirements,
        suggest_fix,
        decision,
        warnings,
    };

    if cmd.github_comment {
        match write_pr_comment(&root, &report, cmd).await {
            Ok(()) => {}
            Err(err) => {
                if cmd.github_comment_strict {
                    return Err(err);
                }
                report
                    .warnings
                    .push(format!("github_comment failed: {err}"));
            }
        }
    }

    if cmd.github_check {
        match write_check_run(&root, &report, cmd).await {
            Ok(()) => {}
            Err(err) => {
                if cmd.github_check_strict {
                    return Err(err);
                }
                report.warnings.push(format!("github_check failed: {err}"));
            }
        }
    }

    if let Ok(url) = std::env::var("GUARD_WEBHOOK_URL") {
        let token = std::env::var("GUARD_INGEST_TOKEN")
            .ok()
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty());

        if let Err(err) = post_guard_webhook(url.trim(), token.as_deref(), &report).await {
            report.warnings.push(format!("guard_webhook failed: {err}"));
        }
    }

    Ok(GuardOutcome { report, exit_code })
}

async fn post_guard_webhook(
    url: &str,
    token: Option<&str>,
    report: &GuardReport,
) -> std::result::Result<(), String> {
    if url.trim().is_empty() {
        return Err("GUARD_WEBHOOK_URL is empty".to_string());
    }

    let client = reqwest::Client::new();
    let mut req = client.post(url).json(report);
    if let Some(token) = token {
        req = req.bearer_auth(token);
    }
    let resp = tokio::time::timeout(Duration::from_secs(2), req.send())
        .await
        .map_err(|_| "timeout".to_string())?
        .map_err(|e| e.to_string())?;

    if !resp.status().is_success() {
        return Err(format!("status {}", resp.status()));
    }

    Ok(())
}

async fn discover_changed_files(
    cmd: &GuardCmd,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Vec<String>, GuardError> {
    if !cmd.changed.is_empty() {
        return Ok(normalize_paths(&cmd.changed));
    }
    if cmd.no_git_auto {
        return Ok(Vec::new());
    }

    let mut changed_files = discover_git_changes(root).await?;
    if !changed_files.is_empty() {
        return Ok(changed_files);
    }

    if let Some(pr_number) = crate::github_writeback::infer_pr_number(cmd.github_pr) {
        match fetch_pr_changed_files(cmd, root, pr_number).await {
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

async fn fetch_pr_changed_files(
    cmd: &GuardCmd,
    root: &Path,
    pr_number: u64,
) -> Result<Vec<String>, GuardError> {
    let repo = cmd
        .github_repo
        .clone()
        .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
        .or_else(|| infer_repo_from_git_remote(root).ok().flatten())
        .ok_or_else(|| {
            GuardError::InvalidParams(
                "repo missing; provide --github-repo or set GITHUB_REPOSITORY".to_string(),
            )
        })?;

    let repo_ref = RepoRef::parse(&repo).map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    let api_base = cmd
        .github_api_base
        .clone()
        .or_else(|| std::env::var("GITHUB_API_BASE").ok())
        .unwrap_or_else(|| "https://api.github.com".to_string());
    let token = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty());

    let client = gitai_github::GitHubClient::new(api_base)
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

async fn write_pr_comment(
    root: &Path,
    report: &GuardReport,
    cmd: &GuardCmd,
) -> Result<(), GuardError> {
    let repo = crate::github_writeback::infer_repo(root, cmd.github_repo.as_deref()).ok_or_else(|| {
        GuardError::InvalidParams(
            "github_comment enabled but repo is missing; provide --github-repo or set GITHUB_REPOSITORY".to_string(),
        )
    })?;
    let pr_number = crate::github_writeback::infer_pr_number(cmd.github_pr).ok_or_else(|| {
        GuardError::InvalidParams(
            "github_comment enabled but pr number is missing; provide --github-pr or run in GitHub Actions".to_string(),
        )
    })?;
    let sha = crate::github_writeback::infer_sha(root).unwrap_or_else(|| "unknown".to_string());

    let api_base = cmd
        .github_api_base
        .clone()
        .or_else(|| std::env::var("GITHUB_API_BASE").ok())
        .unwrap_or_else(|| "https://api.github.com".to_string());
    let token = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| {
            GuardError::InvalidParams(
                "GITHUB_TOKEN is required for PR comment writeback".to_string(),
            )
        })?;

    let repo_ref = RepoRef::parse(&repo).map_err(|e| GuardError::InvalidParams(e.to_string()))?;
    let issue = report.requirements.as_ref().map(|r| r.number);
    let meta = crate::github_writeback::GuardCommentMeta {
        repo: repo.clone(),
        pr: pr_number,
        sha: sha.clone(),
        issue,
    };
    let body = crate::github_writeback::render_guard_pr_comment_markdown(report, &meta);

    let client = gitai_github::GitHubClient::new(api_base)
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?
        .with_token(Some(token));

    let res = crate::github_writeback::upsert_guard_pr_comment(
        &client,
        &repo_ref,
        pr_number,
        Some(&sha),
        &body,
    )
    .await
    .map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    info!(
        action = ?res.action,
        repo = %repo,
        pr = pr_number,
        comment_id = res.comment.id,
        "wrote GitHub PR comment"
    );
    Ok(())
}

async fn write_check_run(
    root: &Path,
    report: &GuardReport,
    cmd: &GuardCmd,
) -> Result<(), GuardError> {
    let repo = crate::github_writeback::infer_repo(root, cmd.github_repo.as_deref()).ok_or_else(|| {
        GuardError::InvalidParams(
            "github_check enabled but repo is missing; provide --github-repo or set GITHUB_REPOSITORY"
                .to_string(),
        )
    })?;
    let sha = crate::github_writeback::infer_sha(root).ok_or_else(|| {
        GuardError::InvalidParams(
            "github_check enabled but sha is missing; set GITHUB_SHA or ensure git is available"
                .to_string(),
        )
    })?;

    let api_base = cmd
        .github_api_base
        .clone()
        .or_else(|| std::env::var("GITHUB_API_BASE").ok())
        .unwrap_or_else(|| "https://api.github.com".to_string());
    let token = std::env::var("GITHUB_TOKEN")
        .ok()
        .filter(|t| !t.trim().is_empty())
        .ok_or_else(|| {
            GuardError::InvalidParams("GITHUB_TOKEN is required for Check Runs".to_string())
        })?;

    let repo_ref = RepoRef::parse(&repo).map_err(|e| GuardError::InvalidParams(e.to_string()))?;
    let issue = report.requirements.as_ref().map(|r| r.number);
    let meta =
        crate::github_writeback::GuardCheckMeta { repo: repo.clone(), sha: sha.clone(), issue };
    let output = crate::github_writeback::render_guard_check_run_output(report, &meta);

    let details_url = crate::github_writeback::infer_pr_number(cmd.github_pr).map(|pr| {
        let base = crate::github_writeback::infer_github_server_url();
        format!("{base}/{repo}/pull/{pr}", base = base.trim_end_matches('/'))
    });
    let external_id = Some(format!("gitai:guard sha={sha}", sha = sha.clone()));
    let conclusion = crate::github_writeback::check_run_conclusion(report.decision.status);

    let client = gitai_github::GitHubClient::new(api_base)
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?
        .with_token(Some(token));

    let req = crate::github_writeback::GuardCheckRunWriteRequest {
        head_sha: sha.clone(),
        check_name: crate::github_writeback::GUARD_CHECK_NAME.to_string(),
        output,
        details_url,
        external_id,
        conclusion: conclusion.to_string(),
    };

    let res = crate::github_writeback::upsert_guard_check_run(&client, &repo_ref, req)
        .await
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    info!(
        action = ?res.action,
        repo = %repo,
        sha = %sha,
        check_run_id = res.check_run.id,
        conclusion = conclusion,
        "wrote GitHub check run"
    );

    Ok(())
}

pub fn render_human(report: &GuardReport) -> String {
    let mut lines = Vec::new();
    lines.push("GitAI Guard Report".to_string());
    lines.push(format!("root: {}", report.root));
    lines.push(format!(
        "changed_files: {}  scanned_files: {}",
        report.changed_files.len(),
        report.scanned_files.len()
    ));
    lines.push(String::new());

    if let Some(req) = &report.requirements {
        lines.push("Requirement (GitHub Issue):".to_string());
        lines.push(format!("- repo: {}", req.repo));
        lines.push(format!("- issue: #{} {}", req.number, req.title));
        lines.push(format!("- url: {}", req.url));
        if !req.acceptance_criteria.is_empty() {
            lines.push(format!("- acceptance_criteria: {}", req.acceptance_criteria.len()));
            for item in req.acceptance_criteria.iter().take(10) {
                lines.push(format!("  - {item}"));
            }
            if req.acceptance_criteria.len() > 10 {
                lines.push(format!("  … omitted {}", req.acceptance_criteria.len() - 10));
            }
        } else {
            lines.push("- acceptance_criteria: (missing)".to_string());
        }
        lines.push(String::new());
    }

    lines.push("Scan:".to_string());
    lines.push(format!(
        "- engine: {}{}",
        report.scan.engine,
        if report.scan.used_fallback { " (fallback)" } else { "" }
    ));
    lines.push(format!(
        "- findings: {} (Critical {} / High {} / Medium {} / Low {})",
        report.scan.stats.total,
        report.scan.stats.critical,
        report.scan.stats.high,
        report.scan.stats.medium,
        report.scan.stats.low
    ));
    if !report.scan.suppressed.is_empty() {
        lines.push(format!("- suppressed: {} (via .gitaiignore)", report.scan.suppressed.len()));
    }
    if report.scan.stats.total > 0 {
        let mut idx: Vec<usize> = (0..report.scan.findings.len()).collect();
        idx.sort_by(|&a, &b| {
            let fa = &report.scan.findings[a];
            let fb = &report.scan.findings[b];
            (severity_rank(&fa.severity), &fa.location.file, fa.location.line, &fa.id).cmp(&(
                severity_rank(&fb.severity),
                &fb.location.file,
                fb.location.line,
                &fb.id,
            ))
        });
        lines.push("- top findings:".to_string());
        for &i in idx.iter().take(MAX_HUMAN_FINDINGS) {
            let f = &report.scan.findings[i];
            lines.push(format!(
                "  - [{}] {} {} @ {}:{}",
                severity_label(&f.severity),
                f.id,
                f.title,
                f.location.file,
                f.location.line
            ));
        }
        if report.scan.findings.len() > MAX_HUMAN_FINDINGS {
            lines.push(format!("  … omitted {}", report.scan.findings.len() - MAX_HUMAN_FINDINGS));
        }
    }
    lines.push(String::new());

    if let Some(arch) = &report.architecture {
        lines.push("Architecture:".to_string());
        lines.push(arch.summary.trim().to_string());
        lines.push(String::new());
    }

    lines.push("Decision:".to_string());
    lines.push(format!(
        "- status: {:?} (fail_on={:?})",
        report.decision.status, report.decision.fail_on
    ));
    lines.push(format!("- reason: {}", report.decision.reason));

    if !report.warnings.is_empty() {
        lines.push(String::new());
        lines.push("Warnings:".to_string());
        for w in &report.warnings {
            lines.push(format!("- {w}"));
        }
    }

    lines.join("\n")
}

pub fn render_json(report: &GuardReport) -> Result<String, GuardError> {
    serde_json::to_string_pretty(report).map_err(|e| GuardError::Json(e.to_string()))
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
        .map(|ext| gitai_core::config::is_scannable_ext(ext))
        .unwrap_or(false)
}

async fn discover_git_changes(root: &Path) -> Result<Vec<String>, GuardError> {
    Ok(gitai_core::graph::discovery::discover_git_changes(root.to_string_lossy().as_ref()).await?)
}

async fn scan_files(
    root: &Path,
    files: &[String],
    warnings: &mut Vec<String>,
    cmd: &GuardCmd,
) -> Result<ScanReport, GuardError> {
    use gitai_scanner::scan_pipeline;

    // Prepare file inputs for the unified pipeline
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

    // Build remote SAST client if configured
    let remote_client = build_remote_sast_client(cmd, warnings);

    // Configure the unified pipeline
    let config = PipelineConfig {
        remote_mode: match cmd.remote_sast {
            RemoteSastMode::Off => gitai_scanner::RemoteScanMode::Off,
            RemoteSastMode::Auto => gitai_scanner::RemoteScanMode::Auto,
            RemoteSastMode::Always => gitai_scanner::RemoteScanMode::Always,
        },
        remote_client,
        ignore_root: Some(root.to_path_buf()),
    };

    // Execute the unified scan pipeline
    let result = match scan_pipeline(ScanInputs::Files(file_inputs), config).await {
        Ok(r) => r,
        Err(err) => {
            // Convert pipeline error to guard error
            return Err(GuardError::InvalidParams(format!("scan_pipeline failed: {err}")));
        }
    };

    // Add pipeline warnings to guard warnings
    warnings.extend(result.envelope.warnings);

    // Convert ScanEnvelopeV1 to ScanReport for backward compatibility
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

fn build_remote_sast_client(cmd: &GuardCmd, warnings: &mut Vec<String>) -> Option<SastClient> {
    if cmd.remote_sast == RemoteSastMode::Off {
        return None;
    }

    let url = cmd
        .remote_sast_url
        .clone()
        .or_else(|| std::env::var(REMOTE_SAST_URL_ENV).ok())
        .map(|v| v.trim().to_string())
        .filter(|v| !v.is_empty())?;

    let token = cmd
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

fn severity_label(sev: &Severity) -> &'static str {
    match sev {
        Severity::Critical => "Critical",
        Severity::High => "High",
        Severity::Medium => "Medium",
        Severity::Low => "Low",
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

    let mut tool = ArchitectureTool::new();
    tool.set_include_git_changes(false);

    let args = json!({
        "target": target,
        "auto": true,
        "granularity": "symbol",
        "root": root.to_string_lossy(),
        "changed_files": changed_files,
        "include_git_changes": false,
    });

    let res = tool
        .call(Some(args))
        .await
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?;

    let (summary, payload) = extract_two_texts(res.content).ok_or_else(|| {
        GuardError::Json("architecture_summary returned unexpected content".into())
    })?;
    let payload: Value =
        serde_json::from_str(&payload).map_err(|e| GuardError::Json(e.to_string()))?;

    Ok(ArchitectureReport { summary, payload })
}

async fn run_suggest_fix(
    scan: &ScanReport,
    arch: Option<&ArchitectureReport>,
    reqs: Option<&RequirementContext>,
    cmd: &GuardCmd,
) -> Result<SuggestFixReport, GuardError> {
    let mut findings = scan.findings.clone();
    if findings.len() > cmd.max_findings {
        findings.sort_by(|a, b| {
            (severity_rank(&a.severity), &a.location.file, a.location.line, &a.id).cmp(&(
                severity_rank(&b.severity),
                &b.location.file,
                b.location.line,
                &b.id,
            ))
        });
        findings.truncate(cmd.max_findings);
    }

    let mut snippets = HashMap::new();
    if !scan.files.is_empty()
        && let Ok(s) = build_snippets(Path::new(&cmd.root), &findings, cmd.snippet_context)
    {
        snippets = s;
    }

    let dependencies = arch.and_then(|a| deps_from_arch_payload(&a.payload));

    let tool = SuggestFixTool::new();
    let args = json!({
        "vulnerabilities": findings,
        "code_snippets": if snippets.is_empty() { None::<HashMap<String, String>> } else { Some(snippets) },
        "dependencies": dependencies,
        "requirements": reqs,
        "mode": "both",
        "resolve_downstream": cmd.resolve_downstream,
        "root": cmd.root, // Pass root to help tool find project root if needed
    });

    let res = tool
        .call(Some(args))
        .await
        .map_err(|e| GuardError::InvalidParams(e.to_string()))?;
    let (summary, payload) = extract_two_texts(res.content)
        .ok_or_else(|| GuardError::Json("suggest_fix returned unexpected content".into()))?;
    let payload: Value =
        serde_json::from_str(&payload).map_err(|e| GuardError::Json(e.to_string()))?;

    Ok(SuggestFixReport { summary, payload })
}

fn deps_from_arch_payload(payload: &Value) -> Option<Value> {
    let impacts = payload.get("impacts")?.as_array()?;
    let mut out = serde_json::Map::new();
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

        out.insert(target, json!({ "upstream": upstream, "downstream": downstream }));
    }
    Some(Value::Object(out))
}

fn build_snippets(
    root: &Path,
    findings: &[Vulnerability],
    context_lines: usize,
) -> Result<HashMap<String, String>, GuardError> {
    let mut by_file: BTreeMap<String, Vec<u32>> = BTreeMap::new();
    for f in findings {
        by_file
            .entry(f.location.file.clone())
            .or_default()
            .push(f.location.line);
    }

    let mut out = HashMap::new();
    for (file, lines) in by_file {
        let path = root.join(&file);
        let src = std::fs::read_to_string(&path).map_err(|e| GuardError::Io(e.to_string()))?;
        let mut wanted: HashSet<u32> = HashSet::new();
        for line in lines {
            let start = line.saturating_sub(context_lines as u32);
            let end = line.saturating_add(context_lines as u32);
            for ln in start..=end {
                wanted.insert(ln);
            }
        }

        let mut buf = String::new();
        for (idx, text) in src.lines().enumerate() {
            let ln = (idx + 1) as u32;
            if wanted.contains(&ln) {
                buf.push_str(&format!("{ln:>4} | {text}\n"));
            }
        }
        if !buf.trim().is_empty() {
            out.insert(file, buf);
        }
    }
    Ok(out)
}

fn extract_two_texts(content: Vec<gitai_mcp::tool::ToolContent>) -> Option<(String, String)> {
    let mut texts = Vec::new();
    for c in content {
        if let gitai_mcp::tool::ToolContent::Text { text } = c {
            texts.push(text);
        }
    }
    if texts.len() >= 2 { Some((texts[0].clone(), texts[1].clone())) } else { None }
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
    cmd: &GuardCmd,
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

        match cmd.github_issue_strategy {
            IssueAutoStrategy::First => {
                warnings.push(format!(
                    "github_issue_auto: multiple candidates found in {source} {:?}; selected #{}",
                    candidates, candidates[0]
                ));
                return Ok(Some(format!("#{}", candidates[0])));
            }
            IssueAutoStrategy::Fail => {
                return Err(GuardError::InvalidParams(format!(
                    "github_issue_auto: multiple candidates found in {source} {:?}; pass --github-issue or use --github-issue-strategy first",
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
        .map_err(|e| gitai_core::GitAiError::Io(e))?;
    if !output.status.success() {
        return Ok(None);
    }
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if url.is_empty() {
        return Ok(None);
    }
    Ok(gitai_github::extract_owner_repo_from_remote_url(&url))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_git_status_porcelain_basic() {
        let out = " M gitai-cli/src/main.rs\n?? new.txt\nD  old.rs\nR  a.rs -> b.rs\n";
        let files = gitai_core::graph::discovery::parse_git_status_porcelain(out);
        assert!(files.contains(&"gitai-cli/src/main.rs".to_string()));
        assert!(files.contains(&"new.txt".to_string()));
        assert!(files.contains(&"b.rs".to_string()));
        assert!(!files.contains(&"old.rs".to_string()));
    }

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

// ============================================================================
// Provider Factory & GitHub Issue Provider
// ============================================================================

/// GitHub Issue Provider (CLI 版本，适配 RequirementProvider)
struct GitHubIssueProviderForCLI {
    client: GitHubClient,
    repo: RepoRef,
}

impl GitHubIssueProviderForCLI {
    fn new(client: GitHubClient, repo: RepoRef) -> Self {
        Self { client, repo }
    }
}

#[async_trait::async_trait]
impl RequirementProvider for GitHubIssueProviderForCLI {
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

/// 从环境变量和命令创建 Providers
fn create_providers(cmd: &GuardCmd, root: &Path) -> Vec<Arc<dyn RequirementProvider>> {
    let mut providers: Vec<Arc<dyn RequirementProvider>> = Vec::new();

    // 1. GitHub Provider (如果配置了 GITHUB_TOKEN 和 repo)
    if std::env::var("GITHUB_TOKEN").is_ok() {
        let repo = cmd
            .github_repo
            .clone()
            .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
            .or_else(|| infer_repo_from_git_remote(root).ok().flatten());

        if let Some(repo_str) = repo {
            if let Ok(repo_ref) = RepoRef::parse(&repo_str) {
                let api_base = cmd
                    .github_api_base
                    .clone()
                    .or_else(|| std::env::var("GITHUB_API_BASE").ok())
                    .unwrap_or_else(|| "https://api.github.com".to_string());

                if let Ok(client) = GitHubClient::new(api_base) {
                    providers.push(Arc::new(GitHubIssueProviderForCLI::new(client, repo_ref)));
                }
            }
        }
    }

    // 2. Mock DevOps Provider (如果配置了 DEVOPS_MOCK_URL)
    if let Ok(url) = std::env::var("DEVOPS_MOCK_URL") {
        let url = url.trim().to_string();
        if !url.is_empty() {
            providers.push(Arc::new(DevOpsMockProvider::new(url)));
        }
    }

    providers
}

/// 统一的需求获取函数 (支持 GitHub Issue 和 DevOps Story)
async fn fetch_requirements_unified(
    cmd: &GuardCmd,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<RequirementContext>, GuardError> {
    // 优先级 1: --story 参数 (新的 DevOps Story 集成)
    if let Some(story_id) = cmd.story.as_ref().filter(|s| !s.is_empty()) {
        let providers = create_providers(cmd, root);

        if providers.is_empty() {
            warnings.push(
                "No available providers. Configure GITHUB_TOKEN/GITHUB_REPOSITORY or DEVOPS_MOCK_URL".to_string()
            );
            return Ok(None);
        }

        // 选择 Provider
        let provider = if cmd.story_provider == "auto" {
            providers.iter().find(|p| p.is_available()).cloned()
        } else {
            providers
                .iter()
                .find(|p| p.name() == cmd.story_provider)
                .cloned()
        };

        let provider = match provider {
            Some(p) => p,
            None => {
                warnings.push(format!(
                    "Provider '{}' not found or unavailable. Available: {}",
                    cmd.story_provider,
                    providers
                        .iter()
                        .map(|p| p.name())
                        .collect::<Vec<_>>()
                        .join(", ")
                ));
                return Ok(None);
            }
        };

        // 获取 Story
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

    // 优先级 2: --github-issue 参数 (原有 GitHub 集成)
    if cmd.github_issue.is_some() || cmd.github_issue_auto {
        return fetch_requirements_legacy(cmd, root, warnings).await;
    }

    Ok(None)
}

/// 原有的 GitHub Issue 需求获取逻辑 (保持向后兼容)
async fn fetch_requirements_legacy(
    cmd: &GuardCmd,
    root: &Path,
    warnings: &mut Vec<String>,
) -> Result<Option<RequirementContext>, GuardError> {
    let issue_raw = if let Some(issue) = cmd
        .github_issue
        .as_ref()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
    {
        Some(issue)
    } else if cmd.github_issue_auto {
        infer_issue_ref(cmd, root, warnings)?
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

    let repo = cmd
        .github_repo
        .clone()
        .or(repo_from_ref)
        .or_else(|| std::env::var("GITHUB_REPOSITORY").ok())
        .or_else(|| infer_repo_from_git_remote(root).ok().flatten());

    let Some(repo) = repo else {
        warnings.push("repo missing; provide --github-repo or set GITHUB_REPOSITORY".to_string());
        return Ok(None);
    };

    let repo_ref = match RepoRef::parse(&repo) {
        Ok(r) => r,
        Err(err) => {
            warnings.push(format!("invalid repo '{repo}': {err}"));
            return Ok(None);
        }
    };

    let api_base = cmd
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
