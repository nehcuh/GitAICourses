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
use serde_json::json;

use gitai_scanner::{MockScanner, OpengrepScanner, Severity, Vulnerability};

#[derive(Clone, Debug)]
pub struct AppState {
    pub name: String,
    pub version: String,
    pub store: ScanStore,
    pub ingest_token: Option<String>,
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

#[derive(Serialize)]
struct ScanResponse {
    total: usize,
    items: Vec<ScanResult>,
}

#[instrument]
async fn list_results(
    State(state): State<AppState>,
    Query(paging): Query<PagingParams>,
) -> Response {
    let findings = state.store.list().await;
    let filtered = filter_findings(findings, &paging);
    let total = filtered.len();
    let slice = paginate(filtered, paging.offset.unwrap_or(0), paging.limit.unwrap_or(100));
    let items: Vec<ScanResult> = slice
        .into_iter()
        .map(|f| ScanResult {
            id: f.id,
            file: f.location.file,
            line: f.location.line,
            severity: format!("{:?}", f.severity),
            title: f.title,
        })
        .collect();
    (StatusCode::OK, Json(ScanResponse { total, items })).into_response()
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
    severity: Option<String>,
    path: Option<String>,
    q: Option<String>,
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
async fn ingest_scan(
    State(state): State<AppState>,
    Json(req): Json<IngestRequest>,
) -> Response {
    if let Some(expected) = state.ingest_token.as_ref() {
        let provided = std::env::var("SCAN_INGEST_TOKEN").unwrap_or_default();
        if &provided != expected {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
        }
    }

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

fn filter_findings(data: Vec<Vulnerability>, params: &PagingParams) -> Vec<Vulnerability> {
    data.into_iter()
        .filter(|f| {
            if let Some(sev) = &params.severity {
                if !format!("{:?}", f.severity).eq_ignore_ascii_case(sev) {
                    return false;
                }
            }
            true
        })
        .filter(|f| {
            if let Some(p) = &params.path {
                if !f.location.file.contains(p) {
                    return false;
                }
            }
            true
        })
        .filter(|f| {
            if let Some(q) = &params.q {
                let q = q.to_lowercase();
                let hay = format!("{}{}{}", f.title, f.description, f.id).to_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .collect()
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
    :root {
      color-scheme: light;
      --bg: #0f172a;
      --card: #111827;
      --text: #e5e7eb;
      --accent: #22d3ee;
      --muted: #94a3b8;
      --high: #ef4444;
      --med: #f59e0b;
      --low: #22c55e;
    }
    body { margin: 0; font-family: "Inter", system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); }
    header { padding: 20px 24px; display: flex; align-items: center; justify-content: space-between; background: rgba(255,255,255,0.03); backdrop-filter: blur(6px); position: sticky; top: 0; }
    h2 { margin: 0; font-size: 20px; letter-spacing: 0.3px; }
    .pill { padding: 6px 12px; border-radius: 999px; background: rgba(34,211,238,0.12); color: var(--accent); font-weight: 600; font-size: 12px; text-transform: uppercase; letter-spacing: 0.4px; }
    main { padding: 20px 24px 40px; }
    .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 14px; }
    .card { background: var(--card); border: 1px solid rgba(255,255,255,0.06); border-radius: 14px; padding: 14px 16px; box-shadow: 0 10px 30px rgba(0,0,0,0.3); }
    .meta { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; color: var(--muted); font-size: 12px; }
    .title { font-weight: 700; margin: 0 0 6px; font-size: 15px; }
    .sev { padding: 4px 10px; border-radius: 10px; font-weight: 700; font-size: 12px; }
    .sev.High { background: rgba(239,68,68,0.12); color: var(--high); }
    .sev.Medium { background: rgba(245,158,11,0.12); color: var(--med); }
    .sev.Low { background: rgba(34,197,94,0.12); color: var(--low); }
    .muted { color: var(--muted); font-size: 12px; }
    .toast { position: fixed; bottom: 18px; right: 18px; background: #111827; color: var(--text); padding: 12px 14px; border-radius: 12px; border: 1px solid rgba(255,255,255,0.06); box-shadow: 0 10px 30px rgba(0,0,0,0.35); opacity: 0; transform: translateY(10px); transition: all .3s ease; }
    .toast.show { opacity: 1; transform: translateY(0); }
  </style>
</head>
<body>
  <header>
    <h2>Live Scan Results</h2>
    <span class="pill">SSE feed</span>
  </header>
  <main>
    <div id="list" class="grid"></div>
  </main>
  <div id="toast" class="toast">Connected to /scan/events</div>
  <script>
    const toast = document.getElementById('toast');
    const list = document.getElementById('list');
    const evtSource = new EventSource('/scan/events');
    evtSource.onmessage = (e) => {
      const data = JSON.parse(e.data || '[]');
      list.innerHTML = '';
      data.forEach(f => {
        const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
        const card = document.createElement('div');
        const sev = f.severity || 'Info';
        card.className = 'card';
        card.innerHTML = `
          <div class="meta"><span class="sev ${sev}">${sev}</span><span>${loc}</span></div>
          <p class="title">${f.title || f.id}</p>
          <div class="muted">${f.description || ''}</div>
        `;
        list.appendChild(card);
      });
      ping('Updated results');
    };
    evtSource.onerror = () => { console.warn('SSE connection lost'); ping('Connection lost'); };

    function ping(msg) {
      toast.textContent = msg;
      toast.classList.add('show');
      setTimeout(() => toast.classList.remove('show'), 1800);
    }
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
            ingest_token: None,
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
