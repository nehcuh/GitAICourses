use gitai_core::{DecisionStatus, FailOn, GuardReport};
use gitai_github::{
    CheckRun, CheckRunOutput, CreateCheckRunRequest, GitHubClient, GitHubError, IssueComment,
    RepoRef, UpdateCheckRunRequest, extract_owner_repo_from_remote_url,
};
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

pub const GUARD_COMMENT_MARKER_PREFIX: &str = "<!-- gitai:guard";
pub const GUARD_CHECK_NAME: &str = "GitAI Guard";

#[derive(Debug, Clone)]
pub struct GuardCommentMeta {
    pub repo: String,
    pub pr: u64,
    pub sha: String,
    pub issue: Option<u64>,
}

#[derive(Debug, Clone)]
pub struct GuardCheckMeta {
    pub repo: String,
    pub sha: String,
    pub issue: Option<u64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CommentWriteAction {
    Created,
    Updated,
}

#[derive(Debug, Clone)]
pub struct CommentWriteResult {
    pub action: CommentWriteAction,
    pub comment: IssueComment,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CheckRunWriteAction {
    Created,
    Updated,
}

#[derive(Debug, Clone)]
pub struct CheckRunWriteResult {
    pub action: CheckRunWriteAction,
    pub check_run: CheckRun,
}

#[derive(Debug, Clone)]
pub struct GuardCheckRunWriteRequest {
    pub head_sha: String,
    pub check_name: String,
    pub output: CheckRunOutput,
    pub details_url: Option<String>,
    pub external_id: Option<String>,
    pub conclusion: String,
}

pub fn infer_repo(root: &Path, explicit_repo: Option<&str>) -> Option<String> {
    if let Some(repo) = explicit_repo.map(str::trim).filter(|s| !s.is_empty()) {
        return Some(repo.to_string());
    }
    if let Ok(repo) = std::env::var("GITHUB_REPOSITORY") {
        let repo = repo.trim().to_string();
        if !repo.is_empty() {
            return Some(repo);
        }
    }
    repo_from_git_remote(root)
}

pub fn infer_pr_number(explicit: Option<u64>) -> Option<u64> {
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

pub fn infer_sha(root: &Path) -> Option<String> {
    if let Ok(sha) = std::env::var("GITHUB_SHA") {
        let sha = sha.trim().to_string();
        if !sha.is_empty() {
            return Some(sha);
        }
    }

    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["rev-parse", "HEAD"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if sha.is_empty() { None } else { Some(sha) }
}

pub fn marker_line(meta: &GuardCommentMeta) -> String {
    let mut line = format!(
        "{prefix} sha={sha} repo={repo} pr={pr}",
        prefix = GUARD_COMMENT_MARKER_PREFIX,
        sha = meta.sha,
        repo = meta.repo,
        pr = meta.pr
    );
    if let Some(issue) = meta.issue {
        line.push_str(&format!(" issue=#{issue}"));
    }
    line.push_str(" -->");
    line
}

pub fn infer_github_server_url() -> String {
    std::env::var("GITHUB_SERVER_URL")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "https://github.com".to_string())
}

pub fn sanitize_report_for_comment(report: &GuardReport) -> Value {
    let mut v = serde_json::to_value(report).unwrap_or_else(|_| json!({}));
    let Some(root) = v.as_object_mut() else {
        return v;
    };

    // Avoid leaking code snippets/prompt in PR comment by default.
    root.remove("suggest_fix");

    if let Some(scan) = root.get_mut("scan").and_then(|v| v.as_object_mut())
        && let Some(findings) = scan.get_mut("findings").and_then(|v| v.as_array_mut())
    {
        const MAX_FINDINGS_IN_COMMENT: usize = 50;
        for item in findings.iter_mut() {
            let Some(obj) = item.as_object_mut() else {
                continue;
            };
            let id = obj.remove("id");
            let severity = obj.remove("severity");
            let title = obj.remove("title");
            let location = obj.remove("location");

            obj.clear();
            if let Some(v) = id {
                obj.insert("id".to_string(), v);
            }
            if let Some(v) = severity {
                obj.insert("severity".to_string(), v);
            }
            if let Some(v) = title {
                obj.insert("title".to_string(), v);
            }
            if let Some(v) = location {
                obj.insert("location".to_string(), v);
            }
        }
        if findings.len() > MAX_FINDINGS_IN_COMMENT {
            findings.truncate(MAX_FINDINGS_IN_COMMENT);
        }
    }

    v
}

pub fn render_guard_pr_comment_markdown(report: &GuardReport, meta: &GuardCommentMeta) -> String {
    let mut md = String::new();
    md.push_str(&marker_line(meta));
    md.push_str("\n\n");
    md.push_str("## GitAI Guard Report\n\n");
    md.push_str(&format!(
        "- Repo: `{}`\n- PR: #{}\n- Commit: `{}`\n\n",
        meta.repo, meta.pr, meta.sha
    ));

    md.push_str("### Summary\n");
    md.push_str(&format!(
        "- Decision: **{}** (fail_on=`{}`)\n",
        decision_label(report.decision.status),
        fail_on_label(report.decision.fail_on)
    ));
    md.push_str(&format!(
        "- Scan: {} findings (Critical {} / High {} / Medium {} / Low {})\n",
        report.scan.stats.total,
        report.scan.stats.critical,
        report.scan.stats.high,
        report.scan.stats.medium,
        report.scan.stats.low
    ));
    if !report.scan.suppressed.is_empty() {
        md.push_str(&format!(
            "- Suppressed: {} (via `.gitaiignore`)\n",
            report.scan.suppressed.len()
        ));
    }
    md.push_str(&format!(
        "- Engine: `{}`{}\n",
        report.scan.engine,
        if report.scan.used_fallback { " (fallback)" } else { "" }
    ));
    md.push_str(&format!(
        "- Architecture: {}\n",
        if report.architecture.is_some() { "available" } else { "skipped" }
    ));
    md.push('\n');

    if let Some(req) = &report.requirements {
        md.push_str("### Requirement\n");
        md.push_str(&format!(
            "- Issue: [#{n} {t}]({u})\n",
            n = req.number,
            t = req.title,
            u = req.url
        ));
        if !req.acceptance_criteria.is_empty() {
            md.push_str("- Acceptance criteria:\n");
            for item in req.acceptance_criteria.iter().take(10) {
                md.push_str(&format!("  - {item}\n"));
            }
            if req.acceptance_criteria.len() > 10 {
                md.push_str(&format!("  … omitted {}\n", req.acceptance_criteria.len() - 10));
            }
        } else {
            md.push_str("- Acceptance criteria: (missing)\n");
        }
        md.push('\n');
    }

    if let Some(arch) = &report.architecture {
        md.push_str("<details>\n<summary>Architecture summary</summary>\n\n```text\n");
        md.push_str(arch.summary.trim());
        md.push_str("\n```\n</details>\n\n");
    }

    if !report.warnings.is_empty() {
        md.push_str("<details>\n<summary>Warnings</summary>\n\n");
        for w in &report.warnings {
            md.push_str(&format!("- {w}\n"));
        }
        md.push_str("\n</details>\n\n");
    }

    let payload = sanitize_report_for_comment(report);
    let json_text = serde_json::to_string_pretty(&payload).unwrap_or_else(|_| "{}".to_string());
    md.push_str("<details>\n<summary>Raw JSON (redacted)</summary>\n\n```json\n");
    md.push_str(&json_text);
    md.push_str("\n```\n</details>\n");
    md
}

pub fn select_guard_comment_to_update(
    comments: &[IssueComment],
    prefer_sha: Option<&str>,
) -> Option<u64> {
    let sha = prefer_sha.unwrap_or_default();

    let mut best_sha: Option<u64> = None;
    let mut best_any: Option<u64> = None;

    for c in comments {
        if !c.body.contains(GUARD_COMMENT_MARKER_PREFIX) {
            continue;
        }
        best_any = Some(best_any.map(|id| id.max(c.id)).unwrap_or(c.id));
        if !sha.is_empty() && c.body.contains(&format!("sha={sha}")) {
            best_sha = Some(best_sha.map(|id| id.max(c.id)).unwrap_or(c.id));
        }
    }

    best_sha.or(best_any)
}

pub async fn upsert_guard_pr_comment(
    client: &GitHubClient,
    repo: &RepoRef,
    pr_number: u64,
    prefer_sha: Option<&str>,
    body: &str,
) -> Result<CommentWriteResult, GitHubError> {
    let comments = client.list_issue_comments(repo, pr_number).await?;
    if let Some(comment_id) = select_guard_comment_to_update(&comments, prefer_sha) {
        let comment = client.update_issue_comment(repo, comment_id, body).await?;
        return Ok(CommentWriteResult { action: CommentWriteAction::Updated, comment });
    }
    let comment = client.create_issue_comment(repo, pr_number, body).await?;
    Ok(CommentWriteResult { action: CommentWriteAction::Created, comment })
}

pub fn render_guard_check_run_output(
    report: &GuardReport,
    meta: &GuardCheckMeta,
) -> CheckRunOutput {
    let title = format!(
        "GitAI Guard: {}",
        match report.decision.status {
            DecisionStatus::Allow => "ALLOW",
            DecisionStatus::Warn => "WARN",
            DecisionStatus::Block => "BLOCK",
        }
    );

    let mut summary_lines = Vec::new();
    summary_lines.push(format!(
        "Decision: {} (fail_on={})",
        match report.decision.status {
            DecisionStatus::Allow => "ALLOW",
            DecisionStatus::Warn => "WARN",
            DecisionStatus::Block => "BLOCK",
        },
        fail_on_label(report.decision.fail_on)
    ));
    summary_lines.push(format!(
        "Scan: {} findings (Critical {} / High {} / Medium {} / Low {})",
        report.scan.stats.total,
        report.scan.stats.critical,
        report.scan.stats.high,
        report.scan.stats.medium,
        report.scan.stats.low
    ));
    if !report.scan.suppressed.is_empty() {
        summary_lines
            .push(format!("Suppressed: {} (via .gitaiignore)", report.scan.suppressed.len()));
    }
    summary_lines.push(format!(
        "Engine: {}{}",
        report.scan.engine,
        if report.scan.used_fallback { " (fallback)" } else { "" }
    ));
    summary_lines.push(format!(
        "Architecture: {}",
        if report.architecture.is_some() { "available" } else { "skipped" }
    ));
    if let Some(req) = &report.requirements {
        summary_lines.push(format!(
            "Requirement: #{} (ac={})",
            req.number,
            req.acceptance_criteria.len()
        ));
    }
    let summary = summary_lines.join("\n");

    let mut text_lines = Vec::new();
    text_lines.push(format!("Repo: {}", meta.repo));
    text_lines.push(format!("Commit: {}", meta.sha));
    if let Some(issue) = meta.issue {
        text_lines.push(format!("Issue: #{issue}"));
    }
    if let Some(req) = &report.requirements {
        text_lines.push(format!("Issue URL: {}", req.url));
        if !req.acceptance_criteria.is_empty() {
            text_lines.push("Acceptance criteria:".to_string());
            for item in req.acceptance_criteria.iter().take(10) {
                text_lines.push(format!("- {item}"));
            }
            if req.acceptance_criteria.len() > 10 {
                text_lines.push(format!("… omitted {}", req.acceptance_criteria.len() - 10));
            }
        } else {
            text_lines.push("Acceptance criteria: (missing)".to_string());
        }
    }
    if !report.warnings.is_empty() {
        text_lines.push(String::new());
        text_lines.push("Warnings:".to_string());
        for w in &report.warnings {
            text_lines.push(format!("- {w}"));
        }
    }

    CheckRunOutput { title, summary, text: Some(text_lines.join("\n")) }
}

pub fn check_run_conclusion(status: DecisionStatus) -> &'static str {
    match status {
        DecisionStatus::Allow | DecisionStatus::Warn => "success",
        DecisionStatus::Block => "failure",
    }
}

pub fn select_guard_check_run_to_update(check_runs: &[CheckRun]) -> Option<u64> {
    check_runs.iter().map(|r| r.id).max()
}

pub async fn upsert_guard_check_run(
    client: &GitHubClient,
    repo: &RepoRef,
    req: GuardCheckRunWriteRequest,
) -> Result<CheckRunWriteResult, GitHubError> {
    let existing = client
        .list_check_runs_for_ref(repo, &req.head_sha, Some(&req.check_name))
        .await?;

    if let Some(check_run_id) = select_guard_check_run_to_update(&existing) {
        let req = UpdateCheckRunRequest {
            name: None,
            status: Some("completed".to_string()),
            conclusion: Some(req.conclusion),
            output: Some(req.output),
            details_url: req.details_url,
            external_id: req.external_id,
        };
        let check_run = client.update_check_run(repo, check_run_id, &req).await?;
        return Ok(CheckRunWriteResult { action: CheckRunWriteAction::Updated, check_run });
    }

    let req = CreateCheckRunRequest {
        name: req.check_name,
        head_sha: req.head_sha,
        status: Some("completed".to_string()),
        conclusion: Some(req.conclusion),
        output: Some(req.output),
        details_url: req.details_url,
        external_id: req.external_id,
    };
    let check_run = client.create_check_run(repo, &req).await?;
    Ok(CheckRunWriteResult { action: CheckRunWriteAction::Created, check_run })
}

fn repo_from_git_remote(root: &Path) -> Option<String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["remote", "get-url", "origin"])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let url = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if url.is_empty() {
        return None;
    }
    extract_owner_repo_from_remote_url(&url)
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

fn decision_label(status: DecisionStatus) -> &'static str {
    match status {
        DecisionStatus::Allow => "ALLOW",
        DecisionStatus::Warn => "WARN",
        DecisionStatus::Block => "BLOCK",
    }
}

fn fail_on_label(fail_on: FailOn) -> &'static str {
    match fail_on {
        FailOn::None => "none",
        FailOn::Low => "low",
        FailOn::Medium => "medium",
        FailOn::High => "high",
        FailOn::Critical => "critical",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gitai_core::{FindingStats, GuardDecision, ScanReport};

    fn mk_report() -> GuardReport {
        GuardReport {
            version: "0.1.0".to_string(),
            root: ".".to_string(),
            changed_files: vec!["a.rs".to_string()],
            scanned_files: vec!["a.rs".to_string()],
            scan: ScanReport {
                engine: "mock".to_string(),
                used_fallback: true,
                fallback_reason: Some("no opengrep".to_string()),
                files: vec!["a.rs".to_string()],
                findings: Vec::new(),
                suppressed: Vec::new(),
                stats: FindingStats::default(),
            },
            architecture: None,
            requirements: None,
            suggest_fix: None,
            decision: GuardDecision {
                status: DecisionStatus::Allow,
                fail_on: FailOn::High,
                stats: FindingStats::default(),
                reason: "no findings".to_string(),
            },
            warnings: Vec::new(),
        }
    }

    #[test]
    fn selects_comment_preferring_sha() {
        let comments = vec![
            IssueComment {
                id: 1,
                body: "<!-- gitai:guard sha=aaa repo=o/r pr=1 -->".into(),
                url: None,
                user: None,
                updated_at: None,
            },
            IssueComment {
                id: 2,
                body: "<!-- gitai:guard sha=bbb repo=o/r pr=1 -->".into(),
                url: None,
                user: None,
                updated_at: None,
            },
            IssueComment {
                id: 3,
                body: "<!-- gitai:guard sha=aaa repo=o/r pr=1 -->".into(),
                url: None,
                user: None,
                updated_at: None,
            },
        ];
        assert_eq!(select_guard_comment_to_update(&comments, Some("aaa")), Some(3));
        assert_eq!(select_guard_comment_to_update(&comments, Some("ccc")), Some(3));
    }

    #[test]
    fn renders_markdown_contains_marker_and_title() {
        let report = mk_report();
        let meta = GuardCommentMeta {
            repo: "o/r".to_string(),
            pr: 1,
            sha: "abc".to_string(),
            issue: None,
        };
        let md = render_guard_pr_comment_markdown(&report, &meta);
        assert!(md.contains("<!-- gitai:guard sha=abc repo=o/r pr=1 -->"));
        assert!(md.contains("## GitAI Guard Report"));
        assert!(md.contains("Raw JSON (redacted)"));
    }

    #[test]
    fn selects_latest_check_run_to_update() {
        let runs = vec![
            CheckRun {
                id: 1,
                name: "GitAI Guard".to_string(),
                head_sha: "abc".to_string(),
                status: "completed".to_string(),
                conclusion: Some("success".to_string()),
                html_url: None,
                details_url: None,
            },
            CheckRun {
                id: 3,
                name: "GitAI Guard".to_string(),
                head_sha: "abc".to_string(),
                status: "completed".to_string(),
                conclusion: Some("success".to_string()),
                html_url: None,
                details_url: None,
            },
            CheckRun {
                id: 2,
                name: "GitAI Guard".to_string(),
                head_sha: "abc".to_string(),
                status: "completed".to_string(),
                conclusion: Some("success".to_string()),
                html_url: None,
                details_url: None,
            },
        ];
        assert_eq!(select_guard_check_run_to_update(&runs), Some(3));
    }
}
