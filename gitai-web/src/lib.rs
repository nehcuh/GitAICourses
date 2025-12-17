use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response, Sse, sse::Event},
    routing::{Router, get, post},
};
use futures::{Stream, StreamExt};
use gitai_core::{SourceEdge, SourceGraph};
use gitai_scanner::{MockScanner, OpengrepScanner, Severity, Vulnerability};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashSet, VecDeque},
    net::SocketAddr,
    path::PathBuf,
    pin::Pin,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::net::TcpListener;
use tokio::sync::Mutex;
use tokio_stream::{once, wrappers::WatchStream};
use tower::limit::ConcurrencyLimitLayer;
use tracing::{info, instrument, warn};

#[derive(Clone, Debug)]
pub struct AppState {
    pub name: String,
    pub version: String,
    pub store: ScanStore,
    pub ingest_token: Option<String>,
    pub arch_store: Option<ArchStore>,
    pub arch_token: Option<String>,
    pub scan_limit: Option<usize>,
    pub arch_limit: Option<usize>,
    pub scan_rate_limit: Option<u64>,
    pub arch_rate_limit: Option<u64>,
    pub scan_timeout_ms: Option<u64>,
    pub arch_timeout_ms: Option<u64>,
}

#[derive(Serialize)]
struct HealthResponse<'a> {
    name: &'a str,
    version: &'a str,
    status: &'a str,
}

pub fn router(state: AppState) -> Router {
    let scan_router = apply_timeout(
        apply_rate_limit(
            apply_limit(
                Router::new()
                    .route("/results", get(list_results))
                    .route("/submit", post(submit_scan))
                    .route("/ingest", post(ingest_scan))
                    .route("/events", get(scan_events))
                    .route("/dashboard", get(scan_dashboard)),
                state.scan_limit,
            ),
            state.scan_rate_limit,
        ),
        state.scan_timeout_ms,
    );

    let arch_router = apply_timeout(
        apply_rate_limit(
            apply_limit(
                Router::new()
                    .route("/graph", post(arch_graph))
                    .route("/events", get(arch_events))
                    .route("/dashboard", get(arch_dashboard)),
                state.arch_limit,
            ),
            state.arch_rate_limit,
        ),
        state.arch_timeout_ms,
    );

    Router::new()
        .route("/health", get(health))
        .nest("/scan", scan_router)
        .nest("/arch", arch_router)
        .with_state(state)
        .layer(middleware::from_fn(log_middleware))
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
    if let Some(token) = &state.ingest_token
        && !verify_auth(&paging.auth, token)
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
    }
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
    auth: Option<String>,
}

#[derive(Default, Deserialize, Debug, Clone)]
struct AuthParam {
    auth: Option<String>,
}

fn apply_limit<S>(router: Router<S>, limit: Option<usize>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    match limit {
        Some(lim) if lim > 0 => router.layer(ConcurrencyLimitLayer::new(lim)),
        _ => router,
    }
}

fn apply_rate_limit<S>(router: Router<S>, per_sec: Option<u64>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    match per_sec {
        Some(rps) if rps > 0 => {
            let limiter = WindowRateLimiter::new(rps, Duration::from_secs(1));
            router.layer(middleware::from_fn(move |req, next| {
                let limiter = limiter.clone();
                async move { rate_limit_middleware(req, next, limiter).await }
            }))
        }
        _ => router,
    }
}

fn apply_timeout<S>(router: Router<S>, timeout_ms: Option<u64>) -> Router<S>
where
    S: Clone + Send + Sync + 'static,
{
    match timeout_ms {
        Some(ms) if ms > 0 => {
            let duration = Duration::from_millis(ms);
            router.layer(middleware::from_fn(move |req, next| async move {
                timeout_middleware(req, next, duration).await
            }))
        }
        _ => router,
    }
}

#[derive(Clone)]
struct WindowRateLimiter {
    limit: u64,
    window: Duration,
    state: Arc<Mutex<WindowState>>,
}

#[derive(Debug)]
struct WindowState {
    start: std::time::Instant,
    count: u64,
}

impl WindowRateLimiter {
    fn new(limit: u64, window: Duration) -> Self {
        Self {
            limit,
            window,
            state: Arc::new(Mutex::new(WindowState { start: std::time::Instant::now(), count: 0 })),
        }
    }

    async fn allow(&self) -> bool {
        let mut state = self.state.lock().await;
        let now = std::time::Instant::now();
        if now.duration_since(state.start) >= self.window {
            state.start = now;
            state.count = 0;
        }
        if state.count < self.limit {
            state.count += 1;
            true
        } else {
            false
        }
    }
}

async fn rate_limit_middleware(
    req: axum::http::Request<axum::body::Body>,
    next: Next,
    limiter: WindowRateLimiter,
) -> Response {
    if limiter.allow().await {
        next.run(req).await
    } else {
        (StatusCode::TOO_MANY_REQUESTS, Json(json!({"error":"rate_limited"}))).into_response()
    }
}

async fn timeout_middleware(
    req: axum::http::Request<axum::body::Body>,
    next: Next,
    duration: Duration,
) -> Response {
    match tokio::time::timeout(duration, next.run(req)).await {
        Ok(resp) => resp,
        Err(_) => (
            StatusCode::GATEWAY_TIMEOUT,
            Json(json!({"error":"timeout","timeout_ms": duration.as_millis()})),
        )
            .into_response(),
    }
}

async fn log_middleware(req: axum::http::Request<axum::body::Body>, next: Next) -> Response {
    let start = Instant::now();
    let path = req.uri().path().to_string();
    let method = req.method().to_string();
    let resp = next.run(req).await;
    let status = resp.status().as_u16();
    let duration_ms = start.elapsed().as_millis();
    info!(%method, %path, status, duration_ms, "http_request");
    resp
}

#[derive(Deserialize)]
struct IngestRequest {
    findings: Vec<Vulnerability>,
}

#[instrument(skip(req))]
async fn submit_scan(
    State(state): State<AppState>,
    Json(req): Json<SubmitScanRequest>,
) -> Response {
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
    headers: HeaderMap,
    Json(req): Json<IngestRequest>,
) -> Response {
    if let Some(expected) = state.ingest_token.as_ref() {
        let provided = extract_token(&headers);
        if provided.as_deref() != Some(expected.as_str()) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    state.store.append(req.findings).await;
    (StatusCode::ACCEPTED, Json(serde_json::json!({ "status": "ok" }))).into_response()
}

fn scan_code(code: &str, path: &str) -> Vec<Vulnerability> {
    match OpengrepScanner::from_env().and_then(|scanner| scanner.scan_snippet(code, path)) {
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
        location: gitai_scanner::Location { file: path.to_string(), line: 1 },
    }
}

fn extract_token(headers: &HeaderMap) -> Option<String> {
    if let Some(bearer) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let prefix = "Bearer ";
        if let Some(stripped) = bearer.strip_prefix(prefix) {
            return Some(stripped.to_string());
        }
    }
    headers
        .get("x-scan-token")
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

fn verify_auth(provided: &Option<String>, expected: &str) -> bool {
    match provided {
        Some(token) => token == expected,
        None => false,
    }
}

#[derive(Deserialize)]
struct ArchGraphRequest {
    edges: Option<Vec<SourceEdge>>,
    files: Option<Vec<ArchFile>>,
}

#[derive(Deserialize)]
struct ArchFile {
    file: String,
    deps: Vec<String>,
}

// 返回简单的节点/边 JSON，用于前端可视化。
async fn arch_graph(State(state): State<AppState>, Json(req): Json<Value>) -> Response {
    if let Some(token) = &state.arch_token {
        // 兼容 GET/POST，优先查询参数 auth
        let auth = req
            .get("auth")
            .and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .or_else(|| {
                req.get("token")
                    .and_then(|v| v.as_str())
                    .map(|s| s.to_string())
            });
        if !verify_auth(&auth, token) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }
    let parsed: Result<ArchGraphRequest, _> = serde_json::from_value(req.clone());
    let parsed = match parsed {
        Ok(v) => v,
        Err(e) => {
            warn!(error=%e, "invalid arch_graph payload");
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"invalid payload","detail": e.to_string()})),
            )
                .into_response();
        }
    };
    let mut graph = SourceGraph::new();
    if let Some(edges) = parsed.edges {
        for e in edges {
            graph.add_edge(e.from, e.to);
        }
    }
    if let Some(files) = parsed.files {
        for f in files {
            for dep in f.deps {
                graph.add_edge(f.file.clone(), dep);
            }
        }
    }
    if let Some(store) = &state.arch_store {
        store.set(graph.edges.clone()).await;
    }
    let mut seen = HashSet::new();
    let nodes: Vec<String> = graph
        .edges
        .iter()
        .flat_map(|e| vec![e.from.clone(), e.to.clone()])
        .filter(|n| seen.insert(n.clone()))
        .collect();
    let payload = json!({
        "nodes": nodes,
        "edges": graph.edges
    });
    (StatusCode::OK, Json(payload)).into_response()
}

// 简易可视化页面，发送请求到 /arch/graph 并用 mermaid 渲染。
async fn arch_dashboard() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang=\"en\">
<head>
  <meta charset=\"UTF-8\">
  <title>GitAI Architecture Graph</title>
  <style>
    body { margin:0; font-family: \"Inter\", system-ui, -apple-system, sans-serif; background:#0f172a; color:#e5e7eb;}
    header { padding:16px 20px; display:flex; align-items:center; justify-content:space-between; background:rgba(255,255,255,0.04); position:sticky; top:0; }
    h2 { margin:0; font-size:18px; }
    main { padding: 18px 20px; }
    textarea { width:100%; height:140px; background:#0b1220; color:#e5e7eb; border:1px solid rgba(255,255,255,0.08); border-radius:12px; padding:10px; }
    button { margin-top:10px; padding:10px 12px; border:none; border-radius:10px; background:#22d3ee; color:#0b1220; font-weight:700; cursor:pointer; }
    button:hover { opacity:0.9; }
    #graph { margin-top:18px; padding:12px; background:#111827; border:1px solid rgba(255,255,255,0.08); border-radius:12px; white-space:pre; overflow:auto; min-height:200px; }
    .muted { color:#94a3b8; font-size:12px; margin-top:6px; }
  </style>
</head>
<body>
  <header><h2>Architecture Graph (Mermaid)</h2><span class=\"muted\">POST /arch/graph</span></header>
  <main>
    <textarea id=\"payload\">{ \"edges\": [ { \"from\": \"A\", \"to\": \"B\" }, { \"from\": \"B\", \"to\": \"C\" } ] }</textarea>
    <button id=\"run\">Generate</button>
    <div id=\"graph\"></div>
    <div class=\"muted\">提示：仅做本地可视化，未做鉴权；生产环境请前置安全策略。</div>
  </main>
  <script type=\"module\">
    import mermaid from 'https://cdn.jsdelivr.net/npm/mermaid@11/dist/mermaid.esm.min.mjs';
    mermaid.initialize({ startOnLoad: false, theme: 'dark' });

    const runBtn = document.getElementById('run');
    const payloadEl = document.getElementById('payload');
    const graphEl = document.getElementById('graph');

    runBtn.onclick = async () => {
      try {
        const body = JSON.parse(payloadEl.value);
        const res = await fetch('/arch/graph', { method:'POST', headers:{'content-type':'application/json'}, body: JSON.stringify(body)});
        const json = await res.json();
        const edges = json.edges || [];
        let mer = 'graph LR\\n';
        edges.forEach(e => { mer += `  ${sanitize(e.from)} --> ${sanitize(e.to)}\\n`; });
        graphEl.innerHTML = '<div class=\"mermaid\">'+mer+'</div>';
        mermaid.run({ querySelector: '#graph .mermaid' });
      } catch(err) {
        graphEl.textContent = 'Error: '+err;
      }
    };

    function sanitize(str) {
      return (str || '').replace(/[^a-zA-Z0-9_]/g, '_');
    }
  </script>
</body>
</html>
"#,
    )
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
        let last;
        {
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
            last = guard.back().cloned();
        }

        if let (Some(path), Some(tail)) = (self.persist_path.clone(), last)
            && let Ok(encoded) = serde_json::to_vec(&tail)
        {
            let _ = append_line(&path, &encoded).await;
        }
    }

    pub async fn list(&self) -> Vec<Vulnerability> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        if let Some(path) = &self.persist_path {
            for v in read_persisted(path).await {
                let key = (v.id.clone(), v.location.file.clone(), v.location.line);
                if seen.insert(key) {
                    out.push(v);
                }
            }
        }

        let guard = self.inner.lock().await;
        for v in guard.iter() {
            let key = (v.id.clone(), v.location.file.clone(), v.location.line);
            if seen.insert(key) {
                out.push(v.clone());
            }
        }

        out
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

#[derive(Clone, Debug)]
pub struct ArchStore {
    inner: Arc<Mutex<Vec<SourceEdge>>>,
    watch: Arc<tokio::sync::watch::Sender<Vec<SourceEdge>>>,
    persist_path: Option<PathBuf>,
}

impl ArchStore {
    pub fn new(persist_path: Option<PathBuf>) -> Self {
        let initial = persist_path
            .as_ref()
            .and_then(|p| read_persisted_edges(p).ok())
            .unwrap_or_default();
        let (tx, _rx) = tokio::sync::watch::channel(initial.clone());
        Self { inner: Arc::new(Mutex::new(initial)), watch: Arc::new(tx), persist_path }
    }

    pub async fn set(&self, edges: Vec<SourceEdge>) {
        let mut dedup = HashSet::new();
        let mut unique = Vec::new();
        for e in edges {
            let key = format!("{}->{}", e.from, e.to);
            if dedup.insert(key) {
                unique.push(e);
            }
        }
        {
            let mut guard = self.inner.lock().await;
            *guard = unique.clone();
            let _ = self.watch.send(guard.clone());
        }

        if let (Some(path), Ok(encoded)) = (self.persist_path.clone(), serde_json::to_vec(&unique))
        {
            let _ = append_line(&path, &encoded).await;
        }
    }

    pub fn subscribe(&self) -> WatchStream<Vec<SourceEdge>> {
        WatchStream::new(self.watch.subscribe())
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
            if let Some(sev) = &params.severity
                && !format!("{:?}", f.severity).eq_ignore_ascii_case(sev)
            {
                return false;
            }
            true
        })
        .filter(|f| {
            if let Some(p) = &params.path
                && !f.location.file.contains(p)
            {
                return false;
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
    // SSE 暂不鉴权，如需保护请前置代理或添加 token 检查
    let stream = state.store.subscribe().map(|vulns| {
        let payload = serde_json::to_string(&vulns).unwrap_or_else(|_| "[]".to_string());
        Ok(Event::default().data(payload))
    });

    Sse::new(stream)
        .keep_alive(axum::response::sse::KeepAlive::new().interval(Duration::from_secs(15)))
}

async fn arch_events(
    State(state): State<AppState>,
    Query(auth): Query<AuthParam>,
) -> Sse<impl Stream<Item = Result<Event, std::io::Error>>> {
    // SSE 暂不鉴权；生产环境请前置鉴权/限流
    if let Some(token) = &state.arch_token
        && !verify_auth(&auth.auth, token)
    {
        let stream: Pin<Box<dyn Stream<Item = Result<Event, std::io::Error>> + Send>> =
            Box::pin(once(Ok(Event::default().data(r#"{"error":"unauthorized"}"#))));
        return Sse::new(stream)
            .keep_alive(axum::response::sse::KeepAlive::new().interval(Duration::from_secs(15)));
    }
    type EventStream = Pin<Box<dyn Stream<Item = Result<Event, std::io::Error>> + Send>>;
    let stream: EventStream = match &state.arch_store {
        Some(store) => Box::pin(store.subscribe().map(|edges| {
            let payload = serde_json::to_string(&edges).unwrap_or_else(|_| "[]".to_string());
            Ok(Event::default().data(payload))
        })),
        None => Box::pin(once(Ok(Event::default().data("[]")))),
    };

    Sse::new(stream)
        .keep_alive(axum::response::sse::KeepAlive::new().interval(Duration::from_secs(15)))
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
    main { padding: 20px 24px 40px; display: grid; grid-template-columns: 3fr 1.2fr; gap: 16px; align-items: start; }
    .panel { background: var(--card); border: 1px solid rgba(255,255,255,0.06); border-radius: 14px; padding: 16px; box-shadow: 0 10px 30px rgba(0,0,0,0.3); }
    .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 14px; }
    .card { background: var(--card); border: 1px solid rgba(255,255,255,0.06); border-radius: 14px; padding: 14px 16px; box-shadow: 0 10px 30px rgba(0,0,0,0.3); cursor: pointer; transition: border-color .2s ease; }
    .card:hover { border-color: rgba(34,211,238,0.3); }
    .meta { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; color: var(--muted); font-size: 12px; }
    .title { font-weight: 700; margin: 0 0 6px; font-size: 15px; }
    .sev { padding: 4px 10px; border-radius: 10px; font-weight: 700; font-size: 12px; }
    .sev.High { background: rgba(239,68,68,0.12); color: var(--high); }
    .sev.Medium { background: rgba(245,158,11,0.12); color: var(--med); }
    .sev.Low { background: rgba(34,197,94,0.12); color: var(--low); }
    .muted { color: var(--muted); font-size: 12px; }
    .toast { position: fixed; bottom: 18px; right: 18px; background: #111827; color: var(--text); padding: 12px 14px; border-radius: 12px; border: 1px solid rgba(255,255,255,0.06); box-shadow: 0 10px 30px rgba(0,0,0,0.35); opacity: 0; transform: translateY(10px); transition: all .3s ease; }
    .toast.show { opacity: 1; transform: translateY(0); }
    .filters { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
    .filters input, .filters select { background: #0b1220; color: var(--text); border: 1px solid rgba(255,255,255,0.08); border-radius: 10px; padding: 8px 10px; font-size: 13px; min-width: 150px; }
    .btn { background: rgba(34,211,238,0.12); color: var(--accent); border: 1px solid rgba(34,211,238,0.3); border-radius: 10px; padding: 8px 12px; cursor: pointer; font-weight: 700; }
    .btn:hover { background: rgba(34,211,238,0.18); }
    .detail h3 { margin: 0 0 8px; }
    .detail .section { margin-bottom: 10px; }
    .empty { color: var(--muted); text-align: center; padding: 20px 0; }
  </style>
</head>
<body>
  <header>
    <h2>Live Scan Results</h2>
    <span class="pill">SSE feed</span>
  </header>
  <main>
    <section>
      <div class="panel" style="margin-bottom:12px;">
        <div class="filters">
          <select id="sev">
            <option value="">Severity: Any</option>
            <option value="High">High</option>
            <option value="Medium">Medium</option>
            <option value="Low">Low</option>
          </select>
          <input id="pathFilter" placeholder="Path contains" />
          <input id="qFilter" placeholder="Search title/desc/id" />
          <button class="btn" id="refresh">Refresh</button>
        </div>
      </div>
      <div id="list" class="grid"></div>
      <div id="empty" class="empty" style="display:none;">暂无数据</div>
    </section>
    <aside class="panel detail" id="detail">
      <h3>详情</h3>
      <div id="detail-body" class="muted">点击左侧卡片查看详情</div>
    </aside>
  </main>
  <div id="toast" class="toast">Connected to /scan/events</div>
  <script>
    const toast = document.getElementById('toast');
    const list = document.getElementById('list');
    const detail = document.getElementById('detail-body');
    const empty = document.getElementById('empty');
    const state = { data: [], filtered: [] };

    document.getElementById('refresh').onclick = loadResults;
    document.getElementById('sev').onchange = applyFilters;
    document.getElementById('pathFilter').oninput = debounce(applyFilters, 200);
    document.getElementById('qFilter').oninput = debounce(applyFilters, 200);

    connectSSE();
    loadResults();

    function connectSSE() {
      const evtSource = new EventSource('/scan/events');
      evtSource.onmessage = (e) => {
        const data = JSON.parse(e.data || '[]');
        state.data = mergeByKey(state.data, data);
        applyFilters();
        ping('Updated results');
      };
      evtSource.onerror = () => { console.warn('SSE connection lost'); ping('Connection lost'); };
    }

    async function loadResults() {
      const params = new URLSearchParams();
      params.set('limit', '200');
      const sev = document.getElementById('sev').value;
      const path = document.getElementById('pathFilter').value;
      const q = document.getElementById('qFilter').value;
      if (sev) params.set('severity', sev);
      if (path) params.set('path', path);
      if (q) params.set('q', q);
      const res = await fetch('/scan/results?' + params.toString());
      const json = await res.json();
      state.data = json.items || [];
      applyFilters();
      ping('Loaded history');
    }

    function applyFilters() {
      const sev = document.getElementById('sev').value.toLowerCase();
      const path = document.getElementById('pathFilter').value.toLowerCase();
      const q = document.getElementById('qFilter').value.toLowerCase();
      state.filtered = state.data.filter(f => {
        const sevOk = !sev || (f.severity || '').toLowerCase() === sev;
        const pathOk = !path || (f.location && f.location.file || '').toLowerCase().includes(path);
        const text = `${f.title||''} ${f.description||''} ${f.id||''}`.toLowerCase();
        const qOk = !q || text.includes(q);
        return sevOk && pathOk && qOk;
      });
      render(state.filtered);
    }

    function render(items) {
      list.innerHTML = '';
      if (!items.length) {
        empty.style.display = 'block';
        detail.innerHTML = '<span class="muted">无匹配结果</span>';
        return;
      } else {
        empty.style.display = 'none';
      }
      items.forEach(f => {
        const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
        const card = document.createElement('div');
        const sev = f.severity || 'Info';
        card.className = 'card';
        card.innerHTML = `
          <div class="meta"><span class="sev ${sev}">${sev}</span><span>${loc}</span></div>
          <p class="title">${f.title || f.id}</p>
          <div class="muted">${f.description || ''}</div>
        `;
        card.onclick = () => showDetail(f);
        list.appendChild(card);
      });
      showDetail(items[0]);
    }

    function showDetail(f) {
      const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
      detail.innerHTML = `
        <div class="section"><strong>${f.title || f.id}</strong></div>
        <div class="section muted">${loc}</div>
        <div class="section">${f.description || 'No description'}</div>
        <div class="section"><span class="muted">Remediation:</span><br>${f.remediation || 'N/A'}</div>
        <div class="section muted">Severity: ${f.severity || 'Info'}</div>
      `;
    }

    function mergeByKey(prev, incoming) {
      const map = new Map();
      prev.forEach(f => map.set(key(f), f));
      incoming.forEach(f => map.set(key(f), f));
      return Array.from(map.values());
    }

    function key(f) {
      return `${f.id || ''}-${f.location?.file || ''}-${f.location?.line || 0}`;
    }

    function ping(msg) {
      toast.textContent = msg;
      toast.classList.add('show');
      setTimeout(() => toast.classList.remove('show'), 1800);
    }

    function debounce(fn, delay) {
      let t;
      return () => {
        clearTimeout(t);
        t = setTimeout(fn, delay);
      };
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

async fn read_persisted(path: &PathBuf) -> Vec<Vulnerability> {
    match tokio::fs::read_to_string(path).await {
        Ok(content) => content
            .lines()
            .filter_map(|line| match serde_json::from_str::<Vulnerability>(line) {
                Ok(v) => Some(v),
                Err(e) => {
                    warn!("Skip corrupted persisted line: {}", e);
                    None
                }
            })
            .collect(),
        Err(_) => Vec::new(),
    }
}

fn read_persisted_edges(path: &PathBuf) -> std::io::Result<Vec<SourceEdge>> {
    let content = std::fs::read_to_string(path)?;
    for line in content.lines().rev() {
        if let Ok(edges) = serde_json::from_str::<Vec<SourceEdge>>(line) {
            return Ok(edges);
        }
    }
    Ok(Vec::new())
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
            arch_store: None,
            arch_token: None,
            scan_limit: None,
            arch_limit: None,
            scan_rate_limit: None,
            arch_rate_limit: None,
            scan_timeout_ms: None,
            arch_timeout_ms: None,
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
