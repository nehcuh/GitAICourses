use gitai_core::RequirementContext;
use reqwest::header::{HeaderMap, HeaderValue};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::time::Duration;
use thiserror::Error;
use tracing::info;

const DEFAULT_GITHUB_API_BASE: &str = "https://api.github.com";
const DEFAULT_GITHUB_API_VERSION: &str = "2022-11-28";
const DEFAULT_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Error)]
pub enum GitHubError {
    #[error("missing GitHub repository; provide repo (owner/repo) or set GITHUB_REPOSITORY")]
    MissingRepo,
    #[error(
        "missing GitHub token; set GITHUB_TOKEN (required for private repositories and write operations)"
    )]
    MissingToken,
    #[error("invalid repo format (expected owner/repo): {0}")]
    InvalidRepo(String),
    #[error("http error: {status} {message}")]
    Http { status: u16, message: String },
    #[error("rate limited: remaining={remaining} reset={reset}")]
    RateLimited { remaining: i64, reset: i64 },
    #[error("transport error: {0}")]
    Transport(String),
    #[error("json error: {0}")]
    Json(String),
}

pub type Result<T> = std::result::Result<T, GitHubError>;

#[derive(Clone, Debug)]
pub struct RepoRef {
    pub owner: String,
    pub repo: String,
}

impl RepoRef {
    pub fn parse(input: &str) -> Result<Self> {
        let raw = input.trim();
        let (owner, repo) = raw
            .split_once('/')
            .ok_or_else(|| GitHubError::InvalidRepo(raw.to_string()))?;
        let owner = owner.trim();
        let repo = repo.trim().trim_end_matches(".git");
        if owner.is_empty() || repo.is_empty() {
            return Err(GitHubError::InvalidRepo(raw.to_string()));
        }
        Ok(Self { owner: owner.to_string(), repo: repo.to_string() })
    }
}

/// Extract `owner/repo` from common GitHub.com git remote URL forms.
///
/// Examples:
/// - `https://github.com/OWNER/REPO.git`
/// - `git@github.com:OWNER/REPO.git`
/// - `ssh://git@github.com/OWNER/REPO`
pub fn extract_owner_repo_from_remote_url(url: &str) -> Option<String> {
    let mut raw = url.trim().trim_end_matches('/').to_string();
    if raw.ends_with(".git") {
        raw.truncate(raw.len().saturating_sub(4));
    }

    if let Some(rest) = raw.strip_prefix("git@github.com:") {
        return normalize_owner_repo(rest);
    }

    let idx = raw.find("github.com")?;
    let mut rest = &raw[idx + "github.com".len()..];
    rest = rest.trim_start_matches([':', '/']);
    normalize_owner_repo(rest)
}

fn normalize_owner_repo(input: &str) -> Option<String> {
    let mut parts = input.split('/').filter(|p| !p.is_empty());
    let owner = parts.next()?.trim();
    let repo = parts.next()?.trim();
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(format!("{owner}/{repo}"))
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IssueComment {
    pub id: u64,
    pub body: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub user: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PullRequestFile {
    pub filename: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub previous_filename: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRun {
    pub id: u64,
    pub name: String,
    pub head_sha: String,
    pub status: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub html_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_url: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CheckRunOutput {
    pub title: String,
    pub summary: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CreateCheckRunRequest {
    pub name: String,
    pub head_sha: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<CheckRunOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct UpdateCheckRunRequest {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conclusion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub output: Option<CheckRunOutput>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub details_url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub external_id: Option<String>,
}

#[derive(Clone)]
pub struct GitHubClient {
    client: reqwest::Client,
    base_url: String,
    token: Option<String>,
    api_version: String,
    user_agent: String,
}

impl GitHubClient {
    pub fn new(base_url: impl Into<String>) -> Result<Self> {
        let base_url = base_url.into();
        let api_version = DEFAULT_GITHUB_API_VERSION.to_string();
        let user_agent = format!("gitai/{version}", version = env!("CARGO_PKG_VERSION"));

        let client = reqwest::Client::builder()
            .timeout(Duration::from_millis(DEFAULT_TIMEOUT_MS))
            .build()
            .map_err(|e| GitHubError::Transport(e.to_string()))?;

        Ok(Self { client, base_url, token: None, api_version, user_agent })
    }

    pub fn from_env() -> Result<Self> {
        let base_url = std::env::var("GITHUB_API_BASE")
            .unwrap_or_else(|_| DEFAULT_GITHUB_API_BASE.to_string());
        let api_version = std::env::var("GITHUB_API_VERSION")
            .unwrap_or_else(|_| DEFAULT_GITHUB_API_VERSION.to_string());
        let user_agent = std::env::var("GITAI_GITHUB_USER_AGENT")
            .unwrap_or_else(|_| format!("gitai/{version}", version = env!("CARGO_PKG_VERSION")));
        let token = std::env::var("GITHUB_TOKEN")
            .ok()
            .filter(|t| !t.trim().is_empty());

        let timeout_ms = std::env::var("GITAI_GITHUB_TIMEOUT_MS")
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_TIMEOUT_MS);

        let mut this = Self::new(base_url)?;
        this.api_version = api_version;
        this.user_agent = user_agent;
        this.token = token;
        this.client = reqwest::Client::builder()
            .timeout(Duration::from_millis(timeout_ms))
            .build()
            .map_err(|e| GitHubError::Transport(e.to_string()))?;

        Ok(this)
    }

    pub fn with_base_url(mut self, base_url: impl Into<String>) -> Self {
        self.base_url = base_url.into();
        self
    }

    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.token = token;
        self
    }

    pub fn with_user_agent(mut self, user_agent: impl Into<String>) -> Self {
        self.user_agent = user_agent.into();
        self
    }

    pub fn with_api_version(mut self, api_version: impl Into<String>) -> Self {
        self.api_version = api_version.into();
        self
    }

    fn default_headers(&self) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            reqwest::header::ACCEPT,
            HeaderValue::from_static("application/vnd.github+json"),
        );
        headers.insert(
            reqwest::header::USER_AGENT,
            HeaderValue::from_str(&self.user_agent)
                .unwrap_or_else(|_| HeaderValue::from_static("gitai")),
        );
        headers.insert(
            "X-GitHub-Api-Version",
            HeaderValue::from_str(&self.api_version)
                .unwrap_or_else(|_| HeaderValue::from_static(DEFAULT_GITHUB_API_VERSION)),
        );
        headers
    }

    pub async fn get_issue(&self, repo: &RepoRef, number: u64) -> Result<RequirementContext> {
        let url = format!(
            "{}/repos/{}/{}/issues/{}",
            self.base_url.trim_end_matches('/'),
            repo.owner,
            repo.repo,
            number
        );

        let headers = self.default_headers();

        let mut req = self.client.get(url).headers(headers);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }

        let (status, headers, body) = send_request(req).await?;

        let ctx = parse_issue_response(repo, status, &headers, &body)?;
        let rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "GET /issues/{number}",
            status = status.as_u16(),
            rate_remaining,
            repo_full = %ctx.repo,
            issue = ctx.number,
            ac = ctx.acceptance_criteria.len(),
            "loaded github issue context"
        );
        Ok(ctx)
    }

    pub async fn list_issue_comments(
        &self,
        repo: &RepoRef,
        issue_number: u64,
    ) -> Result<Vec<IssueComment>> {
        let mut out = Vec::new();
        let mut page = 1u32;
        let mut last_status: reqwest::StatusCode;
        let mut last_rate_remaining: Option<i64>;
        loop {
            let url = format!(
                "{}/repos/{}/{}/issues/{}/comments?per_page=100&page={}",
                self.base_url.trim_end_matches('/'),
                repo.owner,
                repo.repo,
                issue_number,
                page
            );

            let headers = self.default_headers();
            let mut req = self.client.get(url).headers(headers);
            if let Some(token) = &self.token {
                req = req.bearer_auth(token);
            }

            let (status, headers, body) = send_request(req).await?;
            last_status = status;
            last_rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
            let page_items = parse_issue_comments_response(status, &headers, &body)?;
            let page_len = page_items.len();
            out.extend(page_items);

            if page_len < 100 {
                break;
            }
            page += 1;
            if page > 10 {
                break;
            }
        }
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "GET /issues/{issue_number}/comments",
            status = last_status.as_u16(),
            rate_remaining = last_rate_remaining,
            issue = issue_number,
            count = out.len(),
            "loaded github issue comments"
        );
        Ok(out)
    }

    pub async fn create_issue_comment(
        &self,
        repo: &RepoRef,
        issue_number: u64,
        body: &str,
    ) -> Result<IssueComment> {
        let token = self.token.as_deref().ok_or(GitHubError::MissingToken)?;
        let url = format!(
            "{}/repos/{}/{}/issues/{}/comments",
            self.base_url.trim_end_matches('/'),
            repo.owner,
            repo.repo,
            issue_number
        );

        let headers = self.default_headers();
        let req = self
            .client
            .post(url)
            .headers(headers)
            .bearer_auth(token)
            .json(&json!({ "body": body }));

        let (status, headers, body) = send_request(req).await?;
        let comment = parse_issue_comment_response(status, &headers, &body)?;
        let rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "POST /issues/{issue_number}/comments",
            status = status.as_u16(),
            rate_remaining,
            issue = issue_number,
            comment_id = comment.id,
            "created github issue comment"
        );
        Ok(comment)
    }

    pub async fn update_issue_comment(
        &self,
        repo: &RepoRef,
        comment_id: u64,
        body: &str,
    ) -> Result<IssueComment> {
        let token = self.token.as_deref().ok_or(GitHubError::MissingToken)?;
        let url = format!(
            "{}/repos/{}/{}/issues/comments/{}",
            self.base_url.trim_end_matches('/'),
            repo.owner,
            repo.repo,
            comment_id
        );

        let headers = self.default_headers();
        let req = self
            .client
            .patch(url)
            .headers(headers)
            .bearer_auth(token)
            .json(&json!({ "body": body }));

        let (status, headers, body) = send_request(req).await?;
        let comment = parse_issue_comment_response(status, &headers, &body)?;
        let rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "PATCH /issues/comments/{comment_id}",
            status = status.as_u16(),
            rate_remaining,
            comment_id = comment.id,
            "updated github issue comment"
        );
        Ok(comment)
    }

    pub async fn list_pull_request_files(
        &self,
        repo: &RepoRef,
        pr_number: u64,
    ) -> Result<Vec<PullRequestFile>> {
        let mut out = Vec::new();
        let mut page = 1u32;
        let mut last_status: reqwest::StatusCode;
        let mut last_rate_remaining: Option<i64>;

        loop {
            let url = format!(
                "{}/repos/{}/{}/pulls/{}/files?per_page=100&page={}",
                self.base_url.trim_end_matches('/'),
                repo.owner,
                repo.repo,
                pr_number,
                page
            );

            let headers = self.default_headers();
            let mut req = self.client.get(url).headers(headers);
            if let Some(token) = &self.token {
                req = req.bearer_auth(token);
            }

            let (status, headers, body) = send_request(req).await?;
            last_status = status;
            last_rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
            let page_items = parse_pull_request_files_response(status, &headers, &body)?;
            let page_len = page_items.len();
            out.extend(page_items);

            if page_len < 100 {
                break;
            }

            page += 1;
            if page > 10 {
                break;
            }
        }

        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "GET /pulls/{pr_number}/files",
            status = last_status.as_u16(),
            rate_remaining = last_rate_remaining,
            pr = pr_number,
            count = out.len(),
            "loaded github pull request files"
        );

        Ok(out)
    }

    pub async fn list_check_runs_for_ref(
        &self,
        repo: &RepoRef,
        head_sha: &str,
        check_name: Option<&str>,
    ) -> Result<Vec<CheckRun>> {
        let base = format!(
            "{}/repos/{}/{}/commits/{}/check-runs",
            self.base_url.trim_end_matches('/'),
            repo.owner,
            repo.repo,
            head_sha.trim()
        );
        let mut url =
            reqwest::Url::parse(&base).map_err(|e| GitHubError::Transport(e.to_string()))?;
        {
            let mut qp = url.query_pairs_mut();
            qp.append_pair("per_page", "100");
            if let Some(name) = check_name {
                qp.append_pair("check_name", name);
            }
        }

        let headers = self.default_headers();
        let mut req = self.client.get(url).headers(headers);
        if let Some(token) = &self.token {
            req = req.bearer_auth(token);
        }

        let (status, headers, body) = send_request(req).await?;
        let items = parse_check_runs_list_response(status, &headers, &body)?;

        let rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "GET /commits/{head_sha}/check-runs",
            status = status.as_u16(),
            rate_remaining,
            sha = head_sha,
            check_name = check_name.unwrap_or_default(),
            count = items.len(),
            "loaded github check runs"
        );

        Ok(items)
    }

    pub async fn create_check_run(
        &self,
        repo: &RepoRef,
        request: &CreateCheckRunRequest,
    ) -> Result<CheckRun> {
        let token = self.token.as_deref().ok_or(GitHubError::MissingToken)?;
        let url = format!(
            "{}/repos/{}/{}/check-runs",
            self.base_url.trim_end_matches('/'),
            repo.owner,
            repo.repo
        );

        let headers = self.default_headers();
        let req = self
            .client
            .post(url)
            .headers(headers)
            .bearer_auth(token)
            .json(request);

        let (status, headers, body) = send_request(req).await?;
        let run = parse_check_run_response(status, &headers, &body)?;
        let rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "POST /check-runs",
            status = status.as_u16(),
            rate_remaining,
            check_run_id = run.id,
            name = %run.name,
            sha = %run.head_sha,
            "created github check run"
        );
        Ok(run)
    }

    pub async fn update_check_run(
        &self,
        repo: &RepoRef,
        check_run_id: u64,
        request: &UpdateCheckRunRequest,
    ) -> Result<CheckRun> {
        let token = self.token.as_deref().ok_or(GitHubError::MissingToken)?;
        let url = format!(
            "{}/repos/{}/{}/check-runs/{}",
            self.base_url.trim_end_matches('/'),
            repo.owner,
            repo.repo,
            check_run_id
        );

        let headers = self.default_headers();
        let req = self
            .client
            .patch(url)
            .headers(headers)
            .bearer_auth(token)
            .json(request);

        let (status, headers, body) = send_request(req).await?;
        let run = parse_check_run_response(status, &headers, &body)?;
        let rate_remaining = header_i64(&headers, "x-ratelimit-remaining");
        info!(
            owner = %repo.owner,
            repo = %repo.repo,
            endpoint = "PATCH /check-runs/{check_run_id}",
            status = status.as_u16(),
            rate_remaining,
            check_run_id = run.id,
            name = %run.name,
            sha = %run.head_sha,
            "updated github check run"
        );
        Ok(run)
    }
}

async fn send_request(
    req: reqwest::RequestBuilder,
) -> Result<(reqwest::StatusCode, HeaderMap, Vec<u8>)> {
    let resp = req
        .send()
        .await
        .map_err(|e| GitHubError::Transport(e.to_string()))?;
    let status = resp.status();
    let headers = resp.headers().clone();
    let body = resp
        .bytes()
        .await
        .map_err(|e| GitHubError::Transport(e.to_string()))?;
    Ok((status, headers, body.to_vec()))
}

fn header_i64(headers: &HeaderMap, name: &str) -> Option<i64> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.parse::<i64>().ok())
}

fn parse_error_message(body: &[u8]) -> Option<String> {
    #[derive(Deserialize)]
    struct ApiError {
        message: Option<String>,
    }
    serde_json::from_slice::<ApiError>(body)
        .ok()
        .and_then(|e| e.message)
}

fn parse_issue_response(
    repo: &RepoRef,
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<RequirementContext> {
    if status.as_u16() == 429 {
        let remaining = header_i64(headers, "x-ratelimit-remaining").unwrap_or(-1);
        let reset = header_i64(headers, "x-ratelimit-reset").unwrap_or(-1);
        return Err(GitHubError::RateLimited { remaining, reset });
    }
    if status.as_u16() == 403 {
        let remaining = header_i64(headers, "x-ratelimit-remaining");
        let reset = header_i64(headers, "x-ratelimit-reset");
        if let (Some(remaining), Some(reset)) = (remaining, reset)
            && remaining <= 0
        {
            return Err(GitHubError::RateLimited { remaining, reset });
        }
    }

    if !status.is_success() {
        let message = parse_error_message(body).unwrap_or_else(|| status.to_string());
        return Err(GitHubError::Http { status: status.as_u16(), message });
    }

    let api_issue: ApiIssue =
        serde_json::from_slice(body).map_err(|e| GitHubError::Json(e.to_string()))?;

    let body = api_issue.body.unwrap_or_default();
    let extracted = extract_acceptance_criteria(&body);

    Ok(RequirementContext {
        source: "github".to_string(),
        repo: format!("{}/{}", repo.owner, repo.repo),
        kind: "issue".to_string(),
        number: api_issue.number,
        title: api_issue.title,
        url: api_issue.html_url,
        labels: api_issue.labels.into_iter().map(|l| l.name).collect(),
        assignees: api_issue.assignees.into_iter().map(|u| u.login).collect(),
        body_excerpt: extracted.body_excerpt,
        acceptance_criteria: extracted.items,
        truncated: extracted.truncated,
        truncated_reason: extracted.truncated_reason,
    })
}

#[derive(Deserialize)]
struct ApiIssueComment {
    id: u64,
    body: Option<String>,
    html_url: Option<String>,
    user: Option<ApiUser>,
    updated_at: Option<String>,
}

#[derive(Deserialize)]
struct ApiPullRequestFile {
    filename: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    previous_filename: Option<String>,
}

#[derive(Deserialize)]
struct ApiCheckRunsList {
    check_runs: Vec<ApiCheckRun>,
}

#[derive(Deserialize)]
struct ApiCheckRun {
    id: u64,
    name: String,
    head_sha: String,
    #[serde(default)]
    status: Option<String>,
    #[serde(default)]
    conclusion: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    details_url: Option<String>,
}

fn parse_issue_comments_response(
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Vec<IssueComment>> {
    if status.as_u16() == 429 {
        let remaining = header_i64(headers, "x-ratelimit-remaining").unwrap_or(-1);
        let reset = header_i64(headers, "x-ratelimit-reset").unwrap_or(-1);
        return Err(GitHubError::RateLimited { remaining, reset });
    }
    if status.as_u16() == 403 {
        let remaining = header_i64(headers, "x-ratelimit-remaining");
        let reset = header_i64(headers, "x-ratelimit-reset");
        if let (Some(remaining), Some(reset)) = (remaining, reset)
            && remaining <= 0
        {
            return Err(GitHubError::RateLimited { remaining, reset });
        }
    }

    if !status.is_success() {
        let message = parse_error_message(body).unwrap_or_else(|| status.to_string());
        return Err(GitHubError::Http { status: status.as_u16(), message });
    }

    let items: Vec<ApiIssueComment> =
        serde_json::from_slice(body).map_err(|e| GitHubError::Json(e.to_string()))?;
    Ok(items
        .into_iter()
        .map(|c| IssueComment {
            id: c.id,
            body: c.body.unwrap_or_default(),
            url: c.html_url,
            user: c.user.map(|u| u.login),
            updated_at: c.updated_at,
        })
        .collect())
}

fn parse_issue_comment_response(
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<IssueComment> {
    if status.as_u16() == 429 {
        let remaining = header_i64(headers, "x-ratelimit-remaining").unwrap_or(-1);
        let reset = header_i64(headers, "x-ratelimit-reset").unwrap_or(-1);
        return Err(GitHubError::RateLimited { remaining, reset });
    }
    if status.as_u16() == 403 {
        let remaining = header_i64(headers, "x-ratelimit-remaining");
        let reset = header_i64(headers, "x-ratelimit-reset");
        if let (Some(remaining), Some(reset)) = (remaining, reset)
            && remaining <= 0
        {
            return Err(GitHubError::RateLimited { remaining, reset });
        }
    }

    if !status.is_success() {
        let message = parse_error_message(body).unwrap_or_else(|| status.to_string());
        return Err(GitHubError::Http { status: status.as_u16(), message });
    }

    let c: ApiIssueComment =
        serde_json::from_slice(body).map_err(|e| GitHubError::Json(e.to_string()))?;
    Ok(IssueComment {
        id: c.id,
        body: c.body.unwrap_or_default(),
        url: c.html_url,
        user: c.user.map(|u| u.login),
        updated_at: c.updated_at,
    })
}

fn parse_pull_request_files_response(
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Vec<PullRequestFile>> {
    if status.as_u16() == 429 {
        let remaining = header_i64(headers, "x-ratelimit-remaining").unwrap_or(-1);
        let reset = header_i64(headers, "x-ratelimit-reset").unwrap_or(-1);
        return Err(GitHubError::RateLimited { remaining, reset });
    }
    if status.as_u16() == 403 {
        let remaining = header_i64(headers, "x-ratelimit-remaining");
        let reset = header_i64(headers, "x-ratelimit-reset");
        if let (Some(remaining), Some(reset)) = (remaining, reset)
            && remaining <= 0
        {
            return Err(GitHubError::RateLimited { remaining, reset });
        }
    }

    if !status.is_success() {
        let message = parse_error_message(body).unwrap_or_else(|| status.to_string());
        return Err(GitHubError::Http { status: status.as_u16(), message });
    }

    let items: Vec<ApiPullRequestFile> =
        serde_json::from_slice(body).map_err(|e| GitHubError::Json(e.to_string()))?;
    Ok(items
        .into_iter()
        .map(|f| PullRequestFile {
            filename: f.filename,
            status: f.status.unwrap_or_else(|| "modified".to_string()),
            previous_filename: f.previous_filename,
        })
        .collect())
}

fn parse_check_runs_list_response(
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<Vec<CheckRun>> {
    if status.as_u16() == 429 {
        let remaining = header_i64(headers, "x-ratelimit-remaining").unwrap_or(-1);
        let reset = header_i64(headers, "x-ratelimit-reset").unwrap_or(-1);
        return Err(GitHubError::RateLimited { remaining, reset });
    }
    if status.as_u16() == 403 {
        let remaining = header_i64(headers, "x-ratelimit-remaining");
        let reset = header_i64(headers, "x-ratelimit-reset");
        if let (Some(remaining), Some(reset)) = (remaining, reset)
            && remaining <= 0
        {
            return Err(GitHubError::RateLimited { remaining, reset });
        }
    }

    if !status.is_success() {
        let message = parse_error_message(body).unwrap_or_else(|| status.to_string());
        return Err(GitHubError::Http { status: status.as_u16(), message });
    }

    let list: ApiCheckRunsList =
        serde_json::from_slice(body).map_err(|e| GitHubError::Json(e.to_string()))?;
    Ok(list
        .check_runs
        .into_iter()
        .map(|r| CheckRun {
            id: r.id,
            name: r.name,
            head_sha: r.head_sha,
            status: r.status.unwrap_or_else(|| "unknown".to_string()),
            conclusion: r.conclusion,
            html_url: r.html_url,
            details_url: r.details_url,
        })
        .collect())
}

fn parse_check_run_response(
    status: reqwest::StatusCode,
    headers: &HeaderMap,
    body: &[u8],
) -> Result<CheckRun> {
    if status.as_u16() == 429 {
        let remaining = header_i64(headers, "x-ratelimit-remaining").unwrap_or(-1);
        let reset = header_i64(headers, "x-ratelimit-reset").unwrap_or(-1);
        return Err(GitHubError::RateLimited { remaining, reset });
    }
    if status.as_u16() == 403 {
        let remaining = header_i64(headers, "x-ratelimit-remaining");
        let reset = header_i64(headers, "x-ratelimit-reset");
        if let (Some(remaining), Some(reset)) = (remaining, reset)
            && remaining <= 0
        {
            return Err(GitHubError::RateLimited { remaining, reset });
        }
    }

    if !status.is_success() {
        let message = parse_error_message(body).unwrap_or_else(|| status.to_string());
        return Err(GitHubError::Http { status: status.as_u16(), message });
    }

    let r: ApiCheckRun =
        serde_json::from_slice(body).map_err(|e| GitHubError::Json(e.to_string()))?;
    Ok(CheckRun {
        id: r.id,
        name: r.name,
        head_sha: r.head_sha,
        status: r.status.unwrap_or_else(|| "unknown".to_string()),
        conclusion: r.conclusion,
        html_url: r.html_url,
        details_url: r.details_url,
    })
}

#[derive(Deserialize)]
struct ApiIssue {
    number: u64,
    title: String,
    body: Option<String>,
    html_url: String,
    labels: Vec<ApiLabel>,
    assignees: Vec<ApiUser>,
}

#[derive(Deserialize)]
struct ApiLabel {
    name: String,
}

#[derive(Deserialize)]
struct ApiUser {
    login: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtractedAcceptanceCriteria {
    pub items: Vec<String>,
    pub body_excerpt: String,
    pub truncated: bool,
    pub truncated_reason: Option<String>,
}

pub fn extract_acceptance_criteria(body: &str) -> ExtractedAcceptanceCriteria {
    const MAX_ITEMS: usize = 20;
    const MAX_EXCERPT: usize = 800;

    let lines: Vec<&str> = body.lines().collect();
    if let Some(section) = extract_section(&lines) {
        let items = extract_bullets(section);
        return finalize(items, body, MAX_ITEMS, MAX_EXCERPT, "section");
    }

    let items = extract_checklists(&lines);
    if !items.is_empty() {
        return finalize(items, body, MAX_ITEMS, MAX_EXCERPT, "checklist");
    }

    finalize(Vec::new(), body, MAX_ITEMS, MAX_EXCERPT, "excerpt")
}

fn finalize(
    mut items: Vec<String>,
    body: &str,
    max_items: usize,
    max_excerpt: usize,
    source: &str,
) -> ExtractedAcceptanceCriteria {
    let mut truncated = false;
    let mut truncated_reason = None;

    if items.len() > max_items {
        items.truncate(max_items);
        truncated = true;
        truncated_reason = Some(format!("acceptance_criteria truncated from {source}"));
    }

    let mut excerpt = body.trim().to_string();
    if excerpt.len() > max_excerpt {
        excerpt.truncate(max_excerpt);
        truncated = true;
        if truncated_reason.is_none() {
            truncated_reason = Some("body_excerpt truncated".to_string());
        }
    }

    ExtractedAcceptanceCriteria { items, body_excerpt: excerpt, truncated, truncated_reason }
}

fn extract_section<'a>(lines: &'a [&'a str]) -> Option<&'a [&'a str]> {
    for (idx, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if !trimmed.starts_with('#') {
            continue;
        }
        let heading = trimmed.trim_start_matches('#').trim();
        if !is_ac_heading(heading) {
            continue;
        }

        let start = idx + 1;
        let mut end = start;
        while end < lines.len() {
            let next = lines[end].trim();
            if next.starts_with('#') {
                break;
            }
            end += 1;
        }

        if start >= end {
            return Some(&lines[start..start]);
        }
        return Some(&lines[start..end]);
    }
    None
}

fn is_ac_heading(heading: &str) -> bool {
    let h = heading.trim().to_lowercase();
    h == "acceptance criteria"
        || h == "acceptance-criteria"
        || h == "ac"
        || h == "验收标准"
        || h == "验收条件"
}

fn extract_bullets(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(item) = strip_check_item(trimmed) {
            out.push(item);
            continue;
        }
        if let Some(item) = strip_bullet(trimmed) {
            out.push(item);
        }
    }
    out
}

fn extract_checklists(lines: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if let Some(item) = strip_check_item(trimmed) {
            out.push(item);
        }
    }
    out
}

fn strip_check_item(line: &str) -> Option<String> {
    let prefixes = ["- [ ]", "* [ ]", "- [x]", "* [x]", "- [X]", "* [X]"];
    for prefix in prefixes {
        if let Some(rest) = line.strip_prefix(prefix) {
            let item = rest.trim();
            if item.is_empty() {
                return None;
            }
            return Some(item.to_string());
        }
    }
    None
}

fn strip_bullet(line: &str) -> Option<String> {
    for prefix in ["- ", "* "] {
        if let Some(rest) = line.strip_prefix(prefix) {
            let item = rest.trim();
            if item.is_empty() {
                return None;
            }
            return Some(item.to_string());
        }
    }

    // naive numbered list support: "1. xxx"
    let mut chars = line.chars();
    let mut digits = 0usize;
    while matches!(chars.clone().next(), Some(c) if c.is_ascii_digit()) {
        chars.next();
        digits += 1;
    }
    if digits > 0 {
        let rest = chars.as_str().trim_start();
        if let Some(after_dot) = rest.strip_prefix('.') {
            let item = after_dot.trim();
            if !item.is_empty() {
                return Some(item.to_string());
            }
        }
    }

    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn repo_ref_parses_owner_repo() {
        let repo = RepoRef::parse("owner/repo").unwrap();
        assert_eq!(repo.owner, "owner");
        assert_eq!(repo.repo, "repo");
    }

    #[test]
    fn repo_ref_strips_dot_git() {
        let repo = RepoRef::parse("owner/repo.git").unwrap();
        assert_eq!(repo.repo, "repo");
    }

    #[test]
    fn extracts_owner_repo_from_remote_urls() {
        let cases = [
            ("https://github.com/OWNER/REPO.git", Some("OWNER/REPO")),
            ("https://github.com/OWNER/REPO", Some("OWNER/REPO")),
            ("git@github.com:OWNER/REPO.git", Some("OWNER/REPO")),
            ("ssh://git@github.com/OWNER/REPO.git", Some("OWNER/REPO")),
            ("https://example.com/OWNER/REPO.git", None),
        ];
        for (url, expected) in cases {
            assert_eq!(extract_owner_repo_from_remote_url(url).as_deref(), expected, "url={url}");
        }
    }

    #[test]
    fn parse_issue_comments_response_parses_list() {
        let body = r#"
[
  {
    "id": 1,
    "body": "hello",
    "html_url": "https://github.com/owner/repo/issues/1#issuecomment-1",
    "user": { "login": "alice" },
    "updated_at": "2025-01-01T00:00:00Z"
  }
]
"#;
        let items = super::parse_issue_comments_response(
            reqwest::StatusCode::OK,
            &HeaderMap::new(),
            body.as_bytes(),
        )
        .unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].id, 1);
        assert_eq!(items[0].body, "hello");
        assert_eq!(items[0].user.as_deref(), Some("alice"));
    }

    #[test]
    fn parse_pull_request_files_response_parses_list() {
        let body = r#"
[
  { "filename": "src/lib.rs", "status": "modified" },
  { "filename": "deleted.txt", "status": "removed" },
  { "filename": "new.txt", "status": "added" }
]
"#;
        let files = super::parse_pull_request_files_response(
            reqwest::StatusCode::OK,
            &HeaderMap::new(),
            body.as_bytes(),
        )
        .unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[0].filename, "src/lib.rs");
        assert_eq!(files[0].status, "modified");
        assert_eq!(files[1].status, "removed");
    }

    #[test]
    fn extracts_ac_from_section_list() {
        let body = r#"
## Acceptance Criteria
- item a
- item b

## Notes
- ignore
"#;
        let extracted = extract_acceptance_criteria(body);
        assert_eq!(extracted.items, vec!["item a".to_string(), "item b".to_string()]);
    }

    #[test]
    fn extracts_ac_from_checklist_when_no_section() {
        let body = r#"
Something
- [ ] first
* [x] second
"#;
        let extracted = extract_acceptance_criteria(body);
        assert_eq!(extracted.items, vec!["first".to_string(), "second".to_string()]);
    }

    #[test]
    fn excerpt_only_when_no_items() {
        let body = "No checklist and no section";
        let extracted = extract_acceptance_criteria(body);
        assert!(extracted.items.is_empty());
        assert!(extracted.body_excerpt.contains("No checklist"));
    }

    #[test]
    fn parse_issue_response_builds_requirement_context() {
        let repo = RepoRef::parse("owner/repo").unwrap();
        let body = r###"{
  "number": 123,
  "title": "Demo Issue",
  "body": "## Acceptance Criteria\n- [ ] first\n- [x] second\n",
  "html_url": "https://github.com/owner/repo/issues/123",
  "labels": [{"name":"course"}],
  "assignees": [{"login":"alice"}]
}"###;

        let ctx = super::parse_issue_response(
            &repo,
            reqwest::StatusCode::OK,
            &HeaderMap::new(),
            body.as_bytes(),
        )
        .unwrap();

        assert_eq!(ctx.source, "github");
        assert_eq!(ctx.repo, "owner/repo");
        assert_eq!(ctx.kind, "issue");
        assert_eq!(ctx.number, 123);
        assert_eq!(ctx.title, "Demo Issue");
        assert_eq!(ctx.labels, vec!["course".to_string()]);
        assert_eq!(ctx.assignees, vec!["alice".to_string()]);
        assert_eq!(ctx.acceptance_criteria, vec!["first".to_string(), "second".to_string()]);
    }

    fn headers_with_rate_limit(remaining: i64, reset: i64) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-ratelimit-remaining",
            HeaderValue::from_str(&remaining.to_string()).unwrap(),
        );
        headers.insert("x-ratelimit-reset", HeaderValue::from_str(&reset.to_string()).unwrap());
        headers
    }

    #[test]
    fn parse_issue_response_http_errors_are_structured() {
        let repo = RepoRef::parse("owner/repo").unwrap();

        let cases = [
            (reqwest::StatusCode::UNAUTHORIZED, 401),
            (reqwest::StatusCode::FORBIDDEN, 403),
            (reqwest::StatusCode::NOT_FOUND, 404),
            (reqwest::StatusCode::INTERNAL_SERVER_ERROR, 500),
        ];

        for (status, expected_code) in cases {
            let err = super::parse_issue_response(
                &repo,
                status,
                &HeaderMap::new(),
                br#"{ "message": "nope" }"#,
            )
            .unwrap_err();
            match err {
                GitHubError::Http { status, message } => {
                    assert_eq!(status, expected_code);
                    assert_eq!(message, "nope");
                }
                other => panic!("expected Http error, got {other:?}"),
            }
        }
    }

    #[test]
    fn parse_issue_response_rate_limited_on_403_with_headers() {
        let repo = RepoRef::parse("owner/repo").unwrap();
        let headers = headers_with_rate_limit(0, 1700000000);
        let err = super::parse_issue_response(
            &repo,
            reqwest::StatusCode::FORBIDDEN,
            &headers,
            br#"{ "message": "API rate limit exceeded" }"#,
        )
        .unwrap_err();
        match err {
            GitHubError::RateLimited { remaining, reset } => {
                assert_eq!(remaining, 0);
                assert_eq!(reset, 1700000000);
            }
            other => panic!("expected RateLimited, got {other:?}"),
        }
    }

    #[test]
    fn parse_issue_response_rate_limited_on_429_even_without_headers() {
        let repo = RepoRef::parse("owner/repo").unwrap();
        let err = super::parse_issue_response(
            &repo,
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            &HeaderMap::new(),
            br#"{ "message": "secondary rate limit" }"#,
        )
        .unwrap_err();
        match err {
            GitHubError::RateLimited { remaining, reset } => {
                assert_eq!(remaining, -1);
                assert_eq!(reset, -1);
            }
            other => panic!("expected RateLimited, got {other:?}"),
        }
    }

    #[test]
    fn parse_issue_response_json_error_on_invalid_body() {
        let repo = RepoRef::parse("owner/repo").unwrap();
        let err = super::parse_issue_response(
            &repo,
            reqwest::StatusCode::OK,
            &HeaderMap::new(),
            b"not json",
        )
        .unwrap_err();
        assert!(matches!(err, GitHubError::Json(_)));
    }

    #[test]
    fn parse_issue_comments_response_rate_limited_on_429() {
        let headers = headers_with_rate_limit(0, 1700000001);
        let err = super::parse_issue_comments_response(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            &headers,
            br#"{ "message": "nope" }"#,
        )
        .unwrap_err();
        assert!(matches!(err, GitHubError::RateLimited { .. }));
    }

    #[test]
    fn parse_pull_request_files_response_rate_limited_on_429() {
        let headers = headers_with_rate_limit(0, 1700000002);
        let err = super::parse_pull_request_files_response(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            &headers,
            br#"{ "message": "nope" }"#,
        )
        .unwrap_err();
        assert!(matches!(err, GitHubError::RateLimited { .. }));
    }

    #[test]
    fn parse_check_runs_list_response_parses_list() {
        let body = r#"
{
  "total_count": 2,
  "check_runs": [
    {
      "id": 101,
      "name": "GitAI Guard",
      "head_sha": "abc",
      "status": "completed",
      "conclusion": "success",
      "html_url": "https://github.com/owner/repo/runs/101",
      "details_url": "https://example.com/details"
    },
    {
      "id": 102,
      "name": "Other",
      "head_sha": "abc",
      "status": "in_progress"
    }
  ]
}
"#;
        let items = super::parse_check_runs_list_response(
            reqwest::StatusCode::OK,
            &HeaderMap::new(),
            body.as_bytes(),
        )
        .unwrap();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].id, 101);
        assert_eq!(items[0].name, "GitAI Guard");
        assert_eq!(items[0].status, "completed");
        assert_eq!(items[0].conclusion.as_deref(), Some("success"));
        assert_eq!(items[1].status, "in_progress");
        assert!(items[1].conclusion.is_none());
    }

    #[test]
    fn parse_check_runs_list_response_rate_limited_on_429() {
        let headers = headers_with_rate_limit(0, 1700000003);
        let err = super::parse_check_runs_list_response(
            reqwest::StatusCode::TOO_MANY_REQUESTS,
            &headers,
            br#"{ "message": "nope" }"#,
        )
        .unwrap_err();
        assert!(matches!(err, GitHubError::RateLimited { .. }));
    }

    #[test]
    fn parse_check_run_response_parses_item() {
        let body = r#"
{
  "id": 201,
  "name": "GitAI Guard",
  "head_sha": "def",
  "status": "completed",
  "conclusion": "failure",
  "html_url": "https://github.com/owner/repo/runs/201"
}
"#;
        let run = super::parse_check_run_response(
            reqwest::StatusCode::CREATED,
            &HeaderMap::new(),
            body.as_bytes(),
        )
        .unwrap();
        assert_eq!(run.id, 201);
        assert_eq!(run.name, "GitAI Guard");
        assert_eq!(run.head_sha, "def");
        assert_eq!(run.status, "completed");
        assert_eq!(run.conclusion.as_deref(), Some("failure"));
    }
}
