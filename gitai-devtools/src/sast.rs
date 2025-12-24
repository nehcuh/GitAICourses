use gitai_core::{Location, Severity, Vulnerability};
use serde::{Deserialize, Serialize};
use std::time::Duration;

const REMOTE_SAST_URL_ENV: &str = "GITAI_REMOTE_SAST_URL";
const REMOTE_SAST_TOKEN_ENV: &str = "GITAI_REMOTE_SAST_TOKEN";
const REMOTE_SAST_TIMEOUT_MS_ENV: &str = "GITAI_REMOTE_SAST_TIMEOUT_MS";
const DEFAULT_REMOTE_SAST_TIMEOUT_MS: u64 = 10_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SastScanInput {
    pub path: String,
    pub code: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SastScanRequest {
    pub items: Vec<SastScanInput>,
}

impl SastScanRequest {
    pub fn new(items: Vec<SastScanInput>) -> Self {
        Self { items }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SastScanResponse {
    pub engine: String,
    pub findings: Vec<Vulnerability>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub warnings: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum SastError {
    #[error("missing remote SAST url; set GITAI_REMOTE_SAST_URL")]
    MissingUrl,
    #[error("invalid remote SAST url: {0}")]
    InvalidUrl(String),
    #[error("http error: {status} {body}")]
    Http { status: u16, body: String },
    #[error("transport error: {0}")]
    Transport(String),
    #[error("json error: {0}")]
    Json(String),
}

pub type Result<T> = std::result::Result<T, SastError>;

pub fn remote_sast_fallback_finding(err: SastError, path: &str) -> Vulnerability {
    Vulnerability {
        id: "REMOTE_SAST_FALLBACK".to_string(),
        severity: Severity::Low,
        title: "Remote SAST unavailable".to_string(),
        description: format!("{err}"),
        remediation: "Set GITAI_REMOTE_SAST_URL to enable remote fallback (e.g. http://127.0.0.1:9090/sast/scan) and optionally set GITAI_REMOTE_SAST_TOKEN."
            .to_string(),
        location: Location { file: path.to_string(), line: 1 },
    }
}

#[derive(Clone, Debug)]
pub struct SastClient {
    client: reqwest::Client,
    url: String,
    token: Option<String>,
}

impl SastClient {
    pub fn new(url: impl Into<String>, timeout: Duration) -> Result<Self> {
        let url = normalize_remote_sast_url(&url.into());
        if url.is_empty() {
            return Err(SastError::MissingUrl);
        }
        let parsed = reqwest::Url::parse(&url).map_err(|e| SastError::InvalidUrl(e.to_string()))?;
        if parsed.scheme() != "http" && parsed.scheme() != "https" {
            return Err(SastError::InvalidUrl(format!("unsupported scheme: {}", parsed.scheme())));
        }

        let client = reqwest::Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| SastError::Transport(e.to_string()))?;

        Ok(Self { client, url, token: None })
    }

    pub fn from_env() -> Result<Option<Self>> {
        let url = std::env::var(REMOTE_SAST_URL_ENV)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());
        let Some(url) = url else {
            return Ok(None);
        };

        let token = std::env::var(REMOTE_SAST_TOKEN_ENV)
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty());

        let timeout_ms = std::env::var(REMOTE_SAST_TIMEOUT_MS_ENV)
            .ok()
            .and_then(|v| v.parse::<u64>().ok())
            .filter(|&v| v > 0)
            .unwrap_or(DEFAULT_REMOTE_SAST_TIMEOUT_MS);

        let client = Self::new(url, Duration::from_millis(timeout_ms))?;
        Ok(Some(client.with_token(token)))
    }

    pub fn with_token(mut self, token: Option<String>) -> Self {
        self.token = token;
        self
    }

    pub async fn scan(&self, req: &SastScanRequest) -> Result<SastScanResponse> {
        let mut http_req = self.client.post(&self.url).json(req);
        if let Some(token) = self.token.as_ref() {
            http_req = http_req.bearer_auth(token);
        }

        let res = http_req
            .send()
            .await
            .map_err(|e| SastError::Transport(e.to_string()))?;

        let status = res.status();
        let body = res
            .text()
            .await
            .map_err(|e| SastError::Transport(e.to_string()))?;

        if !status.is_success() {
            return Err(SastError::Http { status: status.as_u16(), body });
        }

        serde_json::from_str::<SastScanResponse>(&body).map_err(|e| SastError::Json(e.to_string()))
    }
}

fn normalize_remote_sast_url(input: &str) -> String {
    let raw = input.trim().trim_end_matches('/');
    if raw.ends_with("/sast/scan") {
        return raw.to_string();
    }
    if raw.is_empty() {
        return String::new();
    }
    format!("{raw}/sast/scan")
}

pub fn mock_scan(req: &SastScanRequest) -> SastScanResponse {
    let mut findings = Vec::new();
    for item in &req.items {
        findings.extend(scan_code(&item.code, &item.path));
    }
    SastScanResponse { engine: "devtools-mock-sast".to_string(), findings, warnings: Vec::new() }
}

fn scan_code(code: &str, path: &str) -> Vec<Vulnerability> {
    let mut findings = Vec::new();
    let file = if path.trim().is_empty() { "snippet".to_string() } else { path.to_string() };

    for (idx, line) in code.lines().enumerate() {
        let line_no = (idx + 1) as u32;
        let lower = line.to_ascii_lowercase();

        if lower.contains("todo") || lower.contains("fixme") {
            findings.push(Vulnerability {
                id: "REMOTE-001".to_string(),
                severity: Severity::Low,
                title: "Found TODO/FIXME".to_string(),
                description: "TODO/FIXME indicates unfinished work.".to_string(),
                remediation: "Track the task or resolve before release.".to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("password") || lower.contains("passwd") {
            findings.push(Vulnerability {
                id: "REMOTE-002".to_string(),
                severity: Severity::High,
                title: "Possible secret in code".to_string(),
                description: "Detected keyword 'password', potential hardcoded secret.".to_string(),
                remediation: "Move secrets to env vars or secret manager; rotate credentials."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("api_key") || lower.contains("apikey") || lower.contains("token") {
            findings.push(Vulnerability {
                id: "REMOTE-003".to_string(),
                severity: Severity::Medium,
                title: "API key or token in code".to_string(),
                description: "Detected api_key/apikey/token keyword in source.".to_string(),
                remediation: "Store tokens in secrets manager; avoid hardcoding.".to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("secret") {
            findings.push(Vulnerability {
                id: "REMOTE-004".to_string(),
                severity: Severity::High,
                title: "Secret-like identifier".to_string(),
                description: "Found 'secret' keyword; ensure not hardcoded credentials."
                    .to_string(),
                remediation: "Move secrets to secure storage and rotate them.".to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if contains_aws_access_key(line) {
            findings.push(Vulnerability {
                id: "REMOTE-005".to_string(),
                severity: Severity::Critical,
                title: "Possible AWS access key".to_string(),
                description: "Found string resembling AWS access key (AKIA...).".to_string(),
                remediation: "Revoke and rotate the key; use IAM roles or secret manager."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("select * from") {
            findings.push(Vulnerability {
                id: "REMOTE-006".to_string(),
                severity: Severity::Medium,
                title: "Raw SQL string detected".to_string(),
                description:
                    "Found a raw SQL query; string concatenation can enable SQL injection."
                        .to_string(),
                remediation: "Use parameterized queries or query builders to avoid injection."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }

        if lower.contains("command::new(\"sh\"") || lower.contains("command::new(\"bash\"") {
            findings.push(Vulnerability {
                id: "REMOTE-007".to_string(),
                severity: Severity::High,
                title: "Shell execution detected".to_string(),
                description: "Spawning a shell via Command::new may allow command injection."
                    .to_string(),
                remediation: "Avoid shelling out or strictly validate inputs and use argv forms."
                    .to_string(),
                location: Location { file: file.clone(), line: line_no },
            });
        }
    }

    findings
}

fn contains_aws_access_key(line: &str) -> bool {
    for token in line.split(|c: char| !c.is_ascii_alphanumeric()) {
        if token.starts_with("AKIA")
            && token.len() >= 20
            && token.chars().all(|c| c.is_ascii_alphanumeric())
        {
            return true;
        }
    }
    false
}
