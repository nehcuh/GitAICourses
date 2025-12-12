use axum::{
    extract::{Query, State},
    http::StatusCode,
    response::{sse::Event, Html, IntoResponse, Response, Sse},
    routing::{get, post, Router},
    Json,
};
use futures::Stream;
use serde::{Deserialize, Serialize};
use std::{collections::VecDeque, net::SocketAddr, path::PathBuf, time::Duration};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_stream::{wrappers::WatchStream, StreamExt};
use tracing::{info, instrument};

use gitai_scanner::{MockScanner, OpengrepScanner, Severity, Vulnerability};

#[derive(Clone, Debug)]
pub struct AppState {
    pub name: String,
    pub version: String,
    pub store: ScanStore,
}

#[derive(Serialize)]
struct HealthResponse<'a> {
    name: &'a str,
    version: &'a str,
    status: &'a str,
}

pub fn router(state: AppState) -> Router {
    Router::new()
        .route("/health", get(health))
        .route("/scan/results", get(list_results))
        .route("/scan/submit", post(submit_scan))
        .route("/scan/ingest", post(ingest_scan))
        .route("/scan/events", get(scan_events))
        .route("/scan/dashboard", get(scan_dashboard))
        .with_state(state)
}

#[instrument(skip(state))]
async fn health(State(state): State<AppState>) -> Response {
    let body = HealthResponse { name: &state.name, version: &state.version, status: "ok" };
    (StatusCode::OK, Json(body)).into_response()
}

#[derive(Serialize)]
struct ScanResult {
    id: String,
    file: String,
    line: u32,
    severity: String,
    title: String,
}

#[instrument]
async fn list_results(
    State(state): State<AppState>,
    Query(paging): Query<PagingParams>,
) -> Response {
    let findings = state.store.list().await;
    let slice = paginate(findings, paging.offset.unwrap_or(0), paging.limit.unwrap_or(100));
    let results: Vec<ScanResult> = slice
        .into_iter()
        .map(|f| ScanResult {
            id: f.id,
            file: f.location.file,
            line: f.location.line,
            severity: format!("{:?}", f.severity),
            title: f.title,
        })
        .collect();
    (StatusCode::OK, Json(results)).into_response()
}

#[derive(Deserialize)]
struct SubmitScanRequest {
    code: String,
    path: Option<String>,
}

#[derive(Default, Deserialize, Debug)]
struct PagingParams {
    offset: Option<usize>,
    limit: Option<usize>,
}

#[derive(Deserialize)]
struct IngestRequest {
    findings: Vec<Vulnerability>,
}

#[instrument(skip(req))]
async fn submit_scan(State(state): State<AppState>, Json(req): Json<SubmitScanRequest>) -> Response {
    let path = req.path.unwrap_or_else(|| "snippet.rs".into());
    let code = req.code;

    let store = state.store.clone();
    let scan = tokio::task::spawn_blocking(move || scan_code(&code, &path)).await;

    match scan {
        Ok(findings) => {
            store.append(findings.clone()).await;
            (StatusCode::ACCEPTED, Json(findings)).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("{err}") })),
        )
            .into_response(),
    }
}

#[instrument(skip(req, state))]
async fn ingest_scan(State(state): State<AppState>, Json(req): Json<IngestRequest>) -> Response {
    state.store.append(req.findings).await;
    (StatusCode::ACCEPTED, Json(serde_json::json!({ "status": "ok" }))).into_response()
}

fn scan_code(code: &str, path: &str) -> Vec<Vulnerability> {
    match OpengrepScanner::from_env()
        .and_then(|scanner| scanner.scan_snippet(code, path))
    {
        Ok(res) => res,
        Err(err) => {
            let mut res = MockScanner::scan_snippet(code, Some(path));
            res.push(fallback_error(err, path));
            res
        }
    }
}

fn fallback_error(err: gitai_scanner::ScannerError, path: &str) -> Vulnerability {
    Vulnerability {
        id: "SCAN_FALLBACK".to_string(),
        severity: Severity::Low,
        title: "Opengrep unavailable, used mock rules".to_string(),
        description: format!("{}", err),
        remediation: "Set OPENGREP_BIN and SEMGREP_RULES_PATH to enable real scanning.".to_string(),
        location: gitai_scanner::Location {
            file: path.to_string(),
            line: 1,
        },
    }
}

#[derive(Clone, Debug)]
pub struct ScanStore {
    inner: std::sync::Arc<Mutex<VecDeque<Vulnerability>>>,
    watch: std::sync::Arc<tokio::sync::watch::Sender<Vec<Vulnerability>>>,
    persist_path: Option<PathBuf>,
}

impl ScanStore {
    pub fn new() -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(Vec::new());
        Self {
            inner: std::sync::Arc::new(Mutex::new(VecDeque::new())),
            watch: std::sync::Arc::new(tx),
            persist_path: None,
        }
    }

    pub fn with_persistence(path: Option<PathBuf>) -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(Vec::new());
        Self {
            inner: std::sync::Arc::new(Mutex::new(VecDeque::new())),
            watch: std::sync::Arc::new(tx),
            persist_path: path,
        }
    }

    pub async fn append(&self, findings: Vec<Vulnerability>) {
        let mut guard = self.inner.lock().await;
        for f in findings {
            guard.push_back(f);
        }
        // 可选：限制存储大小
        const MAX_ITEMS: usize = 1000;
        while guard.len() > MAX_ITEMS {
            guard.pop_front();
        }
        let snapshot: Vec<Vulnerability> = guard.iter().cloned().collect();
        let _ = self.watch.send(snapshot);

        if let Some(path) = &self.persist_path {
            let encoded = serde_json::to_vec(&guard.back().cloned().unwrap_or_else(|| {
                Vulnerability {
                    id: "EMPTY".into(),
                    severity: Severity::Low,
                    title: "empty".into(),
                    description: "".into(),
                    remediation: "".into(),
                    location: gitai_scanner::Location { file: "".into(), line: 0 },
                }
            }))
            .unwrap_or_default();
            // best-effort append
            let path = path.clone();
            tokio::spawn(async move {
                let _ = append_line(&path, &encoded).await;
            });
        }
    }

    pub async fn list(&self) -> Vec<Vulnerability> {
        let guard = self.inner.lock().await;
        guard.iter().cloned().collect()
    }

    pub fn subscribe(&self) -> WatchStream<Vec<Vulnerability>> {
        WatchStream::new(self.watch.subscribe())
    }
}

impl Default for ScanStore {
    fn default() -> Self {
        Self::new()
    }
}

fn paginate(data: Vec<Vulnerability>, offset: usize, limit: usize) -> Vec<Vulnerability> {
    if offset >= data.len() {
        return Vec::new();
    }
    data.into_iter().skip(offset).take(limit).collect()
}

async fn scan_events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, std::io::Error>>> {
    let stream = state.store.subscribe().map(|vulns| {
        let payload = serde_json::to_string(&vulns).unwrap_or_else(|_| "[]".to_string());
        Ok(Event::default().data(payload))
    });

    Sse::new(stream).keep_alive(axum::response::sse::KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn scan_dashboard() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>GitAI Scan Dashboard</title>
  <style>
    body { font-family: Arial, sans-serif; margin: 24px; }
    .item { border-bottom: 1px solid #eee; padding: 8px 0; }
    .sev { font-weight: bold; margin-right: 8px; }
  </style>
</head>
<body>
  <h2>Live Scan Results (SSE)</h2>
  <div id="list"></div>
  <script>
    const list = document.getElementById('list');
    const evtSource = new EventSource('/scan/events');
    evtSource.onmessage = (e) => {
      const data = JSON.parse(e.data || '[]');
      list.innerHTML = '';
      data.forEach(f => {
        const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
        const div = document.createElement('div');
        div.className = 'item';
        div.innerHTML = `<span class="sev">[${f.severity}]</span>${f.title} @ ${loc}`;
        list.appendChild(div);
      });
    };
    evtSource.onerror = () => { console.warn('SSE connection lost'); };
  </script>
</body>
</html>
"#,
    )
}

async fn append_line(path: &PathBuf, payload: &[u8]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    file.write_all(payload).await?;
    file.write_all(b"\n").await?;
    Ok(())
}

/// 启动 Axum Web 服务
pub async fn serve(addr: SocketAddr, state: AppState) -> anyhow::Result<()> {
    let listener = TcpListener::bind(addr).await?;
    let app = router(state);

    info!(%addr, "Web server listening");
    axum::serve(listener, app).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use axum::http::Request;
    use tower::ServiceExt;

    #[tokio::test]
    async fn health_returns_ok() {
        let state = AppState {
            name: "gitai-web-test".to_string(),
            version: "0.1.0".to_string(),
            store: ScanStore::default(),
        };
        let app = router(state);

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/health")
                    .body(axum::body::Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();

        assert_eq!(response.status(), StatusCode::OK);
    }
}
