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
            // Avoid system proxy auto-detection (can panic in sandboxed environments).
            .no_proxy()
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fallback_finding_stable_id_and_severity() {
        let v = remote_sast_fallback_finding(SastError::MissingUrl, "src/main.rs");
        assert_eq!(v.id, "REMOTE_SAST_FALLBACK");
        assert_eq!(v.severity, Severity::Low);
        assert_eq!(v.location.file, "src/main.rs");
        assert_eq!(v.location.line, 1);
    }

    #[test]
    fn request_serialization_shape_matches_contract() {
        let req = SastScanRequest::new(vec![SastScanInput {
            path: "src/lib.rs".to_string(),
            code: "fn main() {}".to_string(),
        }]);
        let value = serde_json::to_value(req).unwrap();
        assert!(value.get("items").and_then(|v| v.as_array()).is_some());
        let item = &value["items"][0];
        assert_eq!(item["path"], "src/lib.rs");
        assert_eq!(item["code"], "fn main() {}");
    }
}
