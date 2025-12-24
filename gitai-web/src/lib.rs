use axum::{
    Json,
    extract::{Query, State},
    http::{HeaderMap, StatusCode},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response, Sse, sse::Event},
    routing::{Router, get, post},
};
use futures::{Stream, StreamExt};
use gitai_core::{GuardReport, ScanEnvelopeV1, SourceEdge, SourceGraph};
use gitai_mcp::{SuggestFixTool, Tool, ToolContent};
use gitai_scanner::{
    GitAiIgnore, PipelineConfig, RemoteScanMode, ScanInputs, SuppressedFinding, Vulnerability,
    scan_pipeline,
};

pub mod llm;
use llm::LlmClient;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{HashMap, HashSet, VecDeque},
    net::SocketAddr,
    path::{Path, PathBuf},
    pin::Pin,
    sync::{
        Arc,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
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
    pub guard_store: GuardStore,
    pub guard_token: Option<String>,
    pub arch_store: Option<ArchStore>,
    pub arch_token: Option<String>,
    pub scan_limit: Option<usize>,
    pub arch_limit: Option<usize>,
    pub scan_rate_limit: Option<u64>,
    pub arch_rate_limit: Option<u64>,
    pub scan_timeout_ms: Option<u64>,
    pub arch_timeout_ms: Option<u64>,
    pub llm_client: Option<LlmClient>,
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
                    .route("/history", get(list_scan_history))
                    .route("/runs", get(list_scan_runs))
                    .route("/suggest_fix", post(scan_suggest_fix))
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

    let guard_router = apply_timeout(
        apply_rate_limit(
            apply_limit(
                Router::new()
                    .route("/results", get(list_guard_results))
                    .route("/ingest", post(ingest_guard))
                    .route("/events", get(guard_events))
                    .route("/dashboard", get(guard_dashboard)),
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
        .nest("/guard", guard_router)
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
struct ScanResponse {
    total: usize,
    items: Vec<Vulnerability>,
}

#[derive(Serialize)]
struct ScanHistoryResponse {
    total: usize,
    items: Vec<ScanFindingRecord>,
}

#[derive(Serialize)]
struct ScanRunsResponse {
    total: usize,
    items: Vec<ScanRunSummary>,
}

#[derive(Serialize)]
struct GuardResponse {
    total: usize,
    items: Vec<GuardReport>,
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
    let findings = state.store.latest_run_findings().await;
    let filtered = filter_findings(findings, &paging);
    let total = filtered.len();
    let items = paginate(filtered, paging.offset.unwrap_or(0), paging.limit.unwrap_or(100));
    (StatusCode::OK, Json(ScanResponse { total, items })).into_response()
}

#[instrument]
async fn list_scan_history(
    State(state): State<AppState>,
    Query(params): Query<ScanHistoryParams>,
) -> Response {
    if let Some(token) = &state.ingest_token
        && !verify_auth(&params.auth, token)
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
    }

    let history = state.store.list_history().await;
    let filtered = filter_history(history, &params);
    let total = filtered.len();
    let items = paginate(filtered, params.offset.unwrap_or(0), params.limit.unwrap_or(200));
    (StatusCode::OK, Json(ScanHistoryResponse { total, items })).into_response()
}

#[instrument]
async fn list_scan_runs(
    State(state): State<AppState>,
    Query(params): Query<ScanRunsParams>,
) -> Response {
    if let Some(token) = &state.ingest_token
        && !verify_auth(&params.auth, token)
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
    }

    let runs = state.store.list_runs().await;
    let filtered = filter_runs(runs, &params);
    let total = filtered.len();
    let items = paginate(filtered, params.offset.unwrap_or(0), params.limit.unwrap_or(50));
    (StatusCode::OK, Json(ScanRunsResponse { total, items })).into_response()
}

#[instrument(skip(state, req))]
async fn scan_suggest_fix(
    State(state): State<AppState>,
    Query(auth): Query<AuthParam>,
    Json(req): Json<SuggestFixRequest>,
) -> Response {
    if let Some(token) = &state.ingest_token
        && !verify_auth(&auth.auth, token)
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
    }

    let context_lines = req.context_lines.unwrap_or(4).min(50);
    let root = infer_ignore_root().unwrap_or_else(|| PathBuf::from("."));

    let mut snippets = std::collections::HashMap::new();
    if let Some(snippet) = read_snippet(
        &root,
        &req.vulnerability.location.file,
        req.vulnerability.location.line,
        context_lines,
    ) {
        snippets.insert(req.vulnerability.location.file.clone(), snippet);
    }

    let args = json!({
        "vulnerabilities": vec![req.vulnerability],
        "code_snippets": if snippets.is_empty() { None::<std::collections::HashMap<String, String>> } else { Some(snippets) },
        "language": req.language,
        "mode": "both",
    });

    let tool = SuggestFixTool::new();
    let res = match tool.call(Some(args)).await {
        Ok(v) => v,
        Err(e) => {
            warn!(error=%e, "suggest_fix tool failed");
            return (
                StatusCode::BAD_REQUEST,
                Json(json!({"error":"suggest_fix_failed","detail": e.to_string()})),
            )
                .into_response();
        }
    };

    let Some((summary, payload_text)) = extract_two_texts(res.content) else {
        return (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(json!({"error":"unexpected suggest_fix content"})),
        )
            .into_response();
    };

    let payload: Value = match serde_json::from_str(&payload_text) {
        Ok(v) => v,
        Err(e) => {
            warn!(error=%e, "invalid suggest_fix payload json");
            return (
                StatusCode::INTERNAL_SERVER_ERROR,
                Json(json!({"error":"invalid suggest_fix payload","detail": e.to_string()})),
            )
                .into_response();
        }
    };

    let mut ai_answer = None;
    if let Some(client) = &state.llm_client {
        // Extract prompt from payload
        if let Some(prompt) = payload.get("prompt").and_then(|v| v.as_str()) {
            match client.complete(prompt).await {
                Ok(ans) => ai_answer = Some(ans),
                Err(e) => warn!(error=%e, "llm completion failed"),
            }
        }
    }

    (StatusCode::OK, Json(SuggestFixResponse { summary, payload, ai_answer })).into_response()
}

#[derive(Default, Deserialize, Debug)]
struct GuardPagingParams {
    offset: Option<usize>,
    limit: Option<usize>,
    auth: Option<String>,
}

#[instrument]
async fn list_guard_results(
    State(state): State<AppState>,
    Query(paging): Query<GuardPagingParams>,
) -> Response {
    if let Some(token) = &state.guard_token
        && !verify_auth(&paging.auth, token)
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
    }
    let reports = state.guard_store.list().await;
    let total = reports.len();
    let offset = paging.offset.unwrap_or(0);
    let limit = paging.limit.unwrap_or(20);
    let items = if offset >= reports.len() {
        Vec::new()
    } else {
        reports.into_iter().skip(offset).take(limit).collect()
    };
    (StatusCode::OK, Json(GuardResponse { total, items })).into_response()
}

#[derive(Deserialize)]
struct SubmitScanRequest {
    code: String,
    path: Option<String>,
}

#[derive(Deserialize)]
struct SuggestFixRequest {
    vulnerability: Vulnerability,
    context_lines: Option<usize>,
    language: Option<String>,
}

#[derive(Serialize)]
struct SuggestFixResponse {
    summary: String,
    payload: Value,
    ai_answer: Option<String>,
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

#[derive(Default, Deserialize, Debug)]
struct ScanHistoryParams {
    offset: Option<usize>,
    limit: Option<usize>,
    severity: Option<String>,
    path: Option<String>,
    q: Option<String>,
    scan_id: Option<String>,
    since_ms: Option<u64>,
    until_ms: Option<u64>,
    auth: Option<String>,
}

#[derive(Default, Deserialize, Debug)]
struct ScanRunsParams {
    offset: Option<usize>,
    limit: Option<usize>,
    since_ms: Option<u64>,
    until_ms: Option<u64>,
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

    // 使用统一扫描 Pipeline
    let inputs = ScanInputs::Snippet { code, path };
    let config = PipelineConfig {
        remote_mode: RemoteScanMode::Auto,
        remote_client: None, // Pipeline 会尝试从环境变量创建
        ignore_root: infer_ignore_root(),
    };

    match scan_pipeline(inputs, config).await {
        Ok(pipeline_result) => {
            let envelope = pipeline_result.envelope;

            // 存储 findings
            store
                .append_with_source(envelope.findings.clone(), "submit")
                .await;

            (StatusCode::ACCEPTED, Json(envelope)).into_response()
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
        let provided = extract_scan_token(&headers);
        if provided.as_deref() != Some(expected.as_str()) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    let outcome = apply_gitaiignore(req.findings);
    state
        .store
        .append_with_source(outcome.findings, "ingest")
        .await;
    (StatusCode::ACCEPTED, Json(serde_json::json!({ "status": "ok" }))).into_response()
}

#[instrument(skip(report, state))]
async fn ingest_guard(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(report): Json<GuardReport>,
) -> Response {
    if let Some(expected) = state.guard_token.as_ref() {
        let provided = extract_guard_token(&headers);
        if provided.as_deref() != Some(expected.as_str()) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    state.guard_store.append(report).await;
    (StatusCode::ACCEPTED, Json(json!({ "status": "ok" }))).into_response()
}

#[derive(Default)]
struct IgnoreOutcome {
    findings: Vec<Vulnerability>,
    suppressed: Vec<SuppressedFinding>,
    warnings: Vec<String>,
}

fn apply_gitaiignore(findings: Vec<Vulnerability>) -> IgnoreOutcome {
    let Some(root) = infer_ignore_root() else {
        return IgnoreOutcome { findings, ..Default::default() };
    };
    let load = match GitAiIgnore::load_from_root(&root) {
        Ok(v) => v,
        Err(err) => {
            warn!(%err, "failed to load .gitaiignore");
            return IgnoreOutcome { findings, ..Default::default() };
        }
    };
    let Some(load) = load else {
        return IgnoreOutcome { findings, ..Default::default() };
    };
    let mut warnings = load.warnings.clone();
    for w in &warnings {
        warn!(warning = %w, "gitaiignore warning");
    }
    if load.ignore.is_empty() {
        return IgnoreOutcome { findings, warnings, ..Default::default() };
    }

    let filtered = load.ignore.apply(findings, Some(&root));
    if !filtered.suppressed.is_empty() {
        info!(
            suppressed = filtered.suppressed.len(),
            path = %load.path.display(),
            "suppressed findings via .gitaiignore"
        );
    }
    IgnoreOutcome { findings: filtered.findings, suppressed: filtered.suppressed, warnings }
}

fn infer_ignore_root() -> Option<PathBuf> {
    if let Ok(v) = std::env::var("GITAI_ROOT") {
        let v = v.trim().to_string();
        if !v.is_empty() {
            return Some(PathBuf::from(v));
        }
    }
    std::env::current_dir().ok()
}

fn extract_two_texts(content: Vec<ToolContent>) -> Option<(String, String)> {
    let mut texts = Vec::new();
    for c in content {
        if let ToolContent::Text { text } = c {
            texts.push(text);
        }
    }
    if texts.len() >= 2 { Some((texts.remove(0), texts.remove(0))) } else { None }
}

fn read_snippet(root: &Path, file: &str, line: u32, context_lines: usize) -> Option<String> {
    if context_lines == 0 {
        return None;
    }
    let root = match root.canonicalize() {
        Ok(r) => r,
        Err(e) => {
            warn!("read_snippet: root canonicalize failed: {}", e);
            return None;
        }
    };
    let file_path = PathBuf::from(file);
    let abs = if file_path.is_absolute() { file_path } else { root.join(file_path) };
    let abs = match abs.canonicalize() {
        Ok(a) => a,
        Err(e) => {
            warn!("read_snippet: file canonicalize failed: {:?} ({})", abs, e);
            return None;
        }
    };
    if !abs.starts_with(&root) {
        warn!("read_snippet: security check failed: {:?} not in {:?}", abs, root);
        return None;
    }
    let src = match std::fs::read_to_string(&abs) {
        Ok(s) => s,
        Err(e) => {
            warn!("read_snippet: read failed: {:?} ({})", abs, e);
            return None;
        }
    };
    let start = line.saturating_sub(context_lines as u32);
    let end = line.saturating_add(context_lines as u32);
    let mut buf = String::new();
    for (idx, text) in src.lines().enumerate() {
        let ln = (idx + 1) as u32;
        if ln >= start && ln <= end {
            buf.push_str(&format!("{ln:>4} | {text}\n"));
        }
    }
    if buf.trim().is_empty() { None } else { Some(buf) }
}

fn extract_bearer_token(headers: &HeaderMap) -> Option<String> {
    if let Some(bearer) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
    {
        let prefix = "Bearer ";
        if let Some(stripped) = bearer.strip_prefix(prefix) {
            return Some(stripped.to_string());
        }
    }
    None
}

fn extract_named_token(headers: &HeaderMap, header: &str) -> Option<String> {
    headers
        .get(header)
        .and_then(|v| v.to_str().ok())
        .map(|s| s.to_string())
}

fn extract_scan_token(headers: &HeaderMap) -> Option<String> {
    extract_bearer_token(headers).or_else(|| extract_named_token(headers, "x-scan-token"))
}

fn extract_guard_token(headers: &HeaderMap) -> Option<String> {
    extract_bearer_token(headers).or_else(|| extract_named_token(headers, "x-guard-token"))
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

// 简易可视化页面：通过 SSE(/arch/events) 展示存储的依赖边；也支持手动 POST /arch/graph。
async fn arch_dashboard() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>GitAI Architecture Graph</title>
  <style>
    :root { --bg:#0f172a; --card:#111827; --text:#e5e7eb; --muted:#94a3b8; --accent:#22d3ee; }
    body { margin:0; font-family:"Inter",system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--text); }
    header { padding:20px 24px; display:flex; align-items:center; justify-content:space-between; background:rgba(255,255,255,0.03); position:sticky; top:0; }
    h2 { margin:0; font-size:20px; letter-spacing:0.3px; }
    .pill { padding:6px 12px; border-radius:999px; background:rgba(34,211,238,0.12); color:var(--accent); font-weight:800; font-size:12px; text-transform:uppercase; letter-spacing:0.4px; }
    main { padding:20px 24px 40px; display:grid; grid-template-columns: 1.6fr 1fr; gap:16px; align-items:start; }
    .panel { background:var(--card); border:1px solid rgba(255,255,255,0.06); border-radius:14px; padding:16px; box-shadow:0 10px 30px rgba(0,0,0,0.3); }
    input { background:#0b1220; color:var(--text); border:1px solid rgba(255,255,255,0.08); border-radius:10px; padding:10px 12px; min-width:260px; }
    textarea { width:100%; height:140px; background:#0b1220; color:var(--text); border:1px solid rgba(255,255,255,0.08); border-radius:12px; padding:10px; }
    button { margin-top:10px; padding:10px 12px; border:none; border-radius:10px; background:var(--accent); color:#0b1220; font-weight:800; cursor:pointer; }
    button:hover { opacity:0.9; }
    .muted { color:var(--muted); font-size:12px; }
    #svgWrap { margin-top:12px; background:rgba(255,255,255,0.03); border:1px solid rgba(255,255,255,0.08); border-radius:12px; overflow:auto; }
    svg { display:block; min-width:700px; min-height:360px; }
    pre { margin:0; white-space:pre-wrap; word-break:break-word; font-size:12px; line-height:1.5; color:#cbd5e1; }
    .row { display:flex; gap:10px; align-items:center; flex-wrap:wrap; }
    #toast { position:fixed; bottom:18px; right:18px; background:rgba(17,24,39,0.92); border:1px solid rgba(255,255,255,0.08); padding:10px 12px; border-radius:12px; opacity:0; transition:opacity 0.2s ease; }
    #toast.show { opacity:1; }
  </style>
</head>
<body>
  <header>
    <h2>Architecture Graph</h2>
    <span class="pill">/arch</span>
  </header>
  <main>
    <section class="panel">
      <div class="row">
        <input id="auth" placeholder="auth token (optional, for /arch/events + /arch/graph)" />
        <button id="connect" style="margin-top:0;">Connect</button>
        <div class="muted">SSE /arch/events · POST /arch/graph</div>
      </div>
      <textarea id="payload">{ "edges": [ { "from": "A", "to": "B" }, { "from": "B", "to": "C" } ] }</textarea>
      <button id="run">POST /arch/graph</button>
      <div id="svgWrap"><svg id="svg" xmlns="http://www.w3.org/2000/svg"></svg></div>
      <div class="muted" style="margin-top:10px;">提示：生产环境请前置鉴权/限流。</div>
    </section>
    <section class="panel">
      <div class="muted" style="margin-bottom:10px;">Mermaid source (copy/paste)</div>
      <pre id="mermaid">Waiting for /arch/events ...</pre>
    </section>
  </main>
  <div id="toast"></div>
  <script>
    const authEl = document.getElementById('auth');
    const connectBtn = document.getElementById('connect');
    const runBtn = document.getElementById('run');
    const payloadEl = document.getElementById('payload');
    const svg = document.getElementById('svg');
    const mermaidEl = document.getElementById('mermaid');
    const toast = document.getElementById('toast');
    let evtSource = null;

    const params = new URLSearchParams(location.search);
    authEl.value = params.get('auth') || '';

    function ping(msg) {
      toast.textContent = msg;
      toast.classList.add('show');
      setTimeout(() => toast.classList.remove('show'), 1600);
    }

    function sanitize(str) {
      return (str || '').toString().replace(/[^a-zA-Z0-9_]/g, '_');
    }

    function buildMermaid(edges) {
      let mer = 'graph LR\n';
      edges.forEach(e => { mer += `  ${sanitize(e.from)} --> ${sanitize(e.to)}\n`; });
      return mer.trim();
    }

    function renderSvg(edges) {
      const nodes = [];
      const seen = new Set();
      edges.forEach(e => {
        const a = sanitize(e.from);
        const b = sanitize(e.to);
        if (!seen.has(a)) { seen.add(a); nodes.push(a); }
        if (!seen.has(b)) { seen.add(b); nodes.push(b); }
      });

      const n = Math.max(nodes.length, 1);
      const cols = Math.ceil(Math.sqrt(n));
      const rows = Math.ceil(n / cols);
      const cellW = 180;
      const cellH = 90;
      const pad = 24;
      const nodeW = 130;
      const nodeH = 44;
      const width = pad * 2 + cols * cellW;
      const height = pad * 2 + rows * cellH;

      svg.setAttribute('viewBox', `0 0 ${width} ${height}`);
      svg.setAttribute('width', width);
      svg.setAttribute('height', height);
      svg.innerHTML = '';

      const defs = document.createElementNS('http://www.w3.org/2000/svg', 'defs');
      const marker = document.createElementNS('http://www.w3.org/2000/svg', 'marker');
      marker.setAttribute('id', 'arrow');
      marker.setAttribute('viewBox', '0 0 10 10');
      marker.setAttribute('refX', '10');
      marker.setAttribute('refY', '5');
      marker.setAttribute('markerWidth', '8');
      marker.setAttribute('markerHeight', '8');
      marker.setAttribute('orient', 'auto-start-reverse');
      const arrowPath = document.createElementNS('http://www.w3.org/2000/svg', 'path');
      arrowPath.setAttribute('d', 'M 0 0 L 10 5 L 0 10 z');
      arrowPath.setAttribute('fill', '#22d3ee');
      marker.appendChild(arrowPath);
      defs.appendChild(marker);
      svg.appendChild(defs);

      const pos = new Map();
      nodes.forEach((id, idx) => {
        const col = idx % cols;
        const row = Math.floor(idx / cols);
        const x = pad + col * cellW + (cellW - nodeW) / 2;
        const y = pad + row * cellH + (cellH - nodeH) / 2;
        pos.set(id, { x, y });
      });

      // edges (under nodes)
      edges.forEach(e => {
        const from = sanitize(e.from);
        const to = sanitize(e.to);
        const a = pos.get(from);
        const b = pos.get(to);
        if (!a || !b) return;
        const line = document.createElementNS('http://www.w3.org/2000/svg', 'line');
        line.setAttribute('x1', a.x + nodeW);
        line.setAttribute('y1', a.y + nodeH / 2);
        line.setAttribute('x2', b.x);
        line.setAttribute('y2', b.y + nodeH / 2);
        line.setAttribute('stroke', '#22d3ee');
        line.setAttribute('stroke-width', '2');
        line.setAttribute('opacity', '0.85');
        line.setAttribute('marker-end', 'url(#arrow)');
        svg.appendChild(line);
      });

      // nodes (on top)
      nodes.forEach(id => {
        const p = pos.get(id);
        if (!p) return;
        const g = document.createElementNS('http://www.w3.org/2000/svg', 'g');
        const rect = document.createElementNS('http://www.w3.org/2000/svg', 'rect');
        rect.setAttribute('x', p.x);
        rect.setAttribute('y', p.y);
        rect.setAttribute('width', nodeW);
        rect.setAttribute('height', nodeH);
        rect.setAttribute('rx', '10');
        rect.setAttribute('fill', '#0b1220');
        rect.setAttribute('stroke', 'rgba(255,255,255,0.16)');
        rect.setAttribute('stroke-width', '1');
        const text = document.createElementNS('http://www.w3.org/2000/svg', 'text');
        text.setAttribute('x', p.x + nodeW / 2);
        text.setAttribute('y', p.y + nodeH / 2 + 4);
        text.setAttribute('text-anchor', 'middle');
        text.setAttribute('font-family', 'Inter, system-ui, -apple-system, sans-serif');
        text.setAttribute('font-size', '13');
        text.setAttribute('fill', '#e5e7eb');
        text.textContent = id;
        g.appendChild(rect);
        g.appendChild(text);
        svg.appendChild(g);
      });
    }

    function renderEdges(edges) {
      mermaidEl.textContent = buildMermaid(edges);
      renderSvg(edges);
    }

    function connectSse() {
      if (evtSource) {
        try { evtSource.close(); } catch (_) {}
      }
      const auth = (authEl.value || '').trim();
      const url = auth ? `/arch/events?auth=${encodeURIComponent(auth)}` : '/arch/events';
      evtSource = new EventSource(url);
      evtSource.onmessage = (e) => {
        try {
          const data = JSON.parse(e.data || '[]');
          if (data && data.error) {
            ping('Unauthorized');
            mermaidEl.textContent = 'Error: unauthorized (missing/invalid auth)';
            svg.innerHTML = '';
            return;
          }
          const edges = Array.isArray(data) ? data : (data.edges || []);
          renderEdges(edges);
          ping(`Updated (${(edges || []).length} edges)`);
        } catch (err) {
          ping('Error');
          mermaidEl.textContent = 'Error: ' + err;
          svg.innerHTML = '';
        }
      };
      evtSource.onerror = () => { ping('SSE error'); };
      ping('Connected');
    }

    async function postGraph() {
      try {
        const body = JSON.parse(payloadEl.value || '{}');
        const auth = (authEl.value || '').trim();
        if (auth && !body.auth && !body.token) body.auth = auth;
        const res = await fetch('/arch/graph', {
          method:'POST',
          headers:{'content-type':'application/json'},
          body: JSON.stringify(body),
        });
        const json = await res.json();
        if (!res.ok) {
          ping('Error');
          mermaidEl.textContent = 'Error: ' + (json.error || res.statusText || 'request failed');
          svg.innerHTML = '';
          return;
        }
        const edges = json.edges || [];
        renderEdges(edges);
        ping(`Posted (${edges.length} edges)`);
      } catch (err) {
        ping('Error');
        mermaidEl.textContent = 'Error: ' + err;
        svg.innerHTML = '';
      }
    }

    connectBtn.onclick = connectSse;
    runBtn.onclick = postGraph;
    connectSse();
  </script>
</body>
</html>
"#,
    )
}

#[derive(Clone, Debug)]
pub struct ScanStore {
    inner: std::sync::Arc<Mutex<VecDeque<ScanFindingRecord>>>,
    runs: std::sync::Arc<Mutex<VecDeque<ScanRunSummary>>>,
    watch: std::sync::Arc<tokio::sync::watch::Sender<Vec<Vulnerability>>>,
    persist_path: Option<PathBuf>,
    persist_lock: std::sync::Arc<Mutex<()>>,
}

impl ScanStore {
    pub fn new() -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(Vec::new());
        Self {
            inner: std::sync::Arc::new(Mutex::new(VecDeque::new())),
            runs: std::sync::Arc::new(Mutex::new(VecDeque::new())),
            watch: std::sync::Arc::new(tx),
            persist_path: None,
            persist_lock: std::sync::Arc::new(Mutex::new(())),
        }
    }

    pub fn with_persistence(path: Option<PathBuf>) -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(Vec::new());
        Self {
            inner: std::sync::Arc::new(Mutex::new(VecDeque::new())),
            runs: std::sync::Arc::new(Mutex::new(VecDeque::new())),
            watch: std::sync::Arc::new(tx),
            persist_path: path,
            persist_lock: std::sync::Arc::new(Mutex::new(())),
        }
    }

    pub async fn append(&self, findings: Vec<Vulnerability>) {
        self.append_with_source(findings, "unknown").await;
    }

    pub async fn append_with_source(&self, findings: Vec<Vulnerability>, source: &str) {
        let ts_ms = now_ms();
        let scan_id = new_scan_id(ts_ms);
        let run = ScanRunSummary {
            scan_id: scan_id.clone(),
            ts_ms,
            source: source.to_string(),
            findings_count: findings.len(),
        };

        let mut to_persist: Vec<ScanFindingRecord> = Vec::with_capacity(findings.len());
        let mut latest_run_snapshot: Vec<Vulnerability> = Vec::with_capacity(findings.len());
        {
            let mut guard = self.inner.lock().await;
            for (idx, finding) in findings.into_iter().enumerate() {
                let record =
                    ScanFindingRecord { scan_id: scan_id.clone(), ts_ms, seq: idx as u32, finding };
                latest_run_snapshot.push(record.finding.clone());
                to_persist.push(record.clone());
                guard.push_back(record);
            }
            // 可选：限制存储大小
            const MAX_ITEMS: usize = 2000;
            while guard.len() > MAX_ITEMS {
                guard.pop_front();
            }
        }

        // SSE: 只推送最新一次 scan run 的结果，避免旧结果长期“粘住”在 latest 视图里。
        let _ = self.watch.send(latest_run_snapshot);

        {
            let mut guard = self.runs.lock().await;
            guard.push_back(run.clone());
            const MAX_RUNS: usize = 200;
            while guard.len() > MAX_RUNS {
                guard.pop_front();
            }
        }

        if let Some(path) = self.persist_path.clone() {
            let _lock = self.persist_lock.lock().await;

            let mut lines = Vec::with_capacity(1 + to_persist.len());
            if let Ok(encoded) = serde_json::to_vec(&ScanPersistLine::Run(run)) {
                lines.push(encoded);
            }
            for record in &to_persist {
                if let Ok(encoded) = serde_json::to_vec(&ScanPersistLine::Finding(record.clone())) {
                    lines.push(encoded);
                }
            }
            let _ = append_jsonl_batch(&path, &lines).await;
        }
    }

    pub async fn list(&self) -> Vec<Vulnerability> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        if let Some(path) = &self.persist_path {
            for record in read_persisted_scan_history(path).await {
                let v = record.finding;
                let key = (v.id.clone(), v.location.file.clone(), v.location.line);
                if seen.insert(key) {
                    out.push(v);
                }
            }
        }

        let guard = self.inner.lock().await;
        for record in guard.iter() {
            let v = &record.finding;
            let key = (v.id.clone(), v.location.file.clone(), v.location.line);
            if seen.insert(key) {
                out.push(v.clone());
            }
        }

        out
    }

    pub async fn latest_run_findings(&self) -> Vec<Vulnerability> {
        let runs = self.list_runs().await;
        let Some(latest) = runs.first() else {
            return Vec::new();
        };

        let mut records: Vec<ScanFindingRecord> = self
            .list_history()
            .await
            .into_iter()
            .filter(|r| r.scan_id == latest.scan_id)
            .collect();
        records.sort_by(|a, b| a.seq.cmp(&b.seq));
        records.into_iter().map(|r| r.finding).collect()
    }

    async fn list_history(&self) -> Vec<ScanFindingRecord> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        if let Some(path) = &self.persist_path {
            for record in read_persisted_scan_history(path).await {
                let key = history_key(&record);
                if seen.insert(key) {
                    out.push(record);
                }
            }
        }

        let guard = self.inner.lock().await;
        for record in guard.iter() {
            let key = history_key(record);
            if seen.insert(key) {
                out.push(record.clone());
            }
        }

        out.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms).then_with(|| a.seq.cmp(&b.seq)));
        out
    }

    async fn list_runs(&self) -> Vec<ScanRunSummary> {
        let mut runs = HashMap::<String, ScanRunSummary>::new();
        let mut counts = HashMap::<String, usize>::new();
        let mut min_ts = HashMap::<String, u64>::new();

        if let Some(path) = &self.persist_path {
            for line in read_persisted_scan_lines(path).await {
                match line {
                    ScanPersistLine::Run(run) => {
                        runs.insert(run.scan_id.clone(), run);
                    }
                    ScanPersistLine::Finding(rec) => {
                        *counts.entry(rec.scan_id.clone()).or_insert(0) += 1;
                        min_ts
                            .entry(rec.scan_id.clone())
                            .and_modify(|v| *v = (*v).min(rec.ts_ms))
                            .or_insert(rec.ts_ms);
                    }
                }
            }
        }

        let guard = self.runs.lock().await;
        for run in guard.iter() {
            runs.entry(run.scan_id.clone())
                .or_insert_with(|| run.clone());
        }

        for (scan_id, count) in counts {
            let entry = runs
                .entry(scan_id.clone())
                .or_insert_with(|| ScanRunSummary {
                    scan_id: scan_id.clone(),
                    ts_ms: min_ts.get(&scan_id).copied().unwrap_or(0),
                    source: "unknown".to_string(),
                    findings_count: 0,
                });
            if entry.findings_count == 0 {
                entry.findings_count = count;
            }
            if entry.ts_ms == 0 {
                entry.ts_ms = min_ts.get(&scan_id).copied().unwrap_or(0);
            }
        }

        let mut out: Vec<ScanRunSummary> = runs.into_values().collect();
        out.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms));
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
pub struct GuardStore {
    inner: Arc<Mutex<VecDeque<GuardReport>>>,
    watch: Arc<tokio::sync::watch::Sender<Vec<GuardReport>>>,
    persist_path: Option<PathBuf>,
}

impl GuardStore {
    pub fn new() -> Self {
        Self::with_persistence(None)
    }

    pub fn with_persistence(persist_path: Option<PathBuf>) -> Self {
        const MAX_ITEMS: usize = 200;
        let mut initial = persist_path
            .as_ref()
            .and_then(|p| read_persisted_guard_reports(p).ok())
            .unwrap_or_default();
        if initial.len() > MAX_ITEMS {
            initial = initial.split_off(initial.len() - MAX_ITEMS);
        }
        let (tx, _rx) = tokio::sync::watch::channel(initial.clone());
        let inner = VecDeque::from(initial);
        Self { inner: Arc::new(Mutex::new(inner)), watch: Arc::new(tx), persist_path }
    }

    pub async fn append(&self, report: GuardReport) {
        const MAX_ITEMS: usize = 200;
        let last;
        {
            let mut guard = self.inner.lock().await;
            guard.push_back(report);
            while guard.len() > MAX_ITEMS {
                guard.pop_front();
            }
            let snapshot: Vec<GuardReport> = guard.iter().cloned().collect();
            let _ = self.watch.send(snapshot);
            last = guard.back().cloned();
        }

        if let (Some(path), Some(tail)) = (self.persist_path.clone(), last)
            && let Ok(encoded) = serde_json::to_vec(&tail)
        {
            let _ = append_line(&path, &encoded).await;
        }
    }

    pub async fn list(&self) -> Vec<GuardReport> {
        let guard = self.inner.lock().await;
        guard.iter().cloned().collect()
    }

    pub fn subscribe(&self) -> WatchStream<Vec<GuardReport>> {
        WatchStream::new(self.watch.subscribe())
    }
}

impl Default for GuardStore {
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

fn paginate<T>(data: Vec<T>, offset: usize, limit: usize) -> Vec<T> {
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

fn filter_history(
    data: Vec<ScanFindingRecord>,
    params: &ScanHistoryParams,
) -> Vec<ScanFindingRecord> {
    data.into_iter()
        .filter(|r| {
            if let Some(scan_id) = &params.scan_id
                && r.scan_id != scan_id.trim()
            {
                return false;
            }
            true
        })
        .filter(|r| {
            if let Some(since) = params.since_ms
                && r.ts_ms < since
            {
                return false;
            }
            true
        })
        .filter(|r| {
            if let Some(until) = params.until_ms
                && r.ts_ms > until
            {
                return false;
            }
            true
        })
        .filter(|r| {
            if let Some(sev) = &params.severity
                && !format!("{:?}", r.finding.severity).eq_ignore_ascii_case(sev)
            {
                return false;
            }
            true
        })
        .filter(|r| {
            if let Some(p) = &params.path
                && !r.finding.location.file.contains(p)
            {
                return false;
            }
            true
        })
        .filter(|r| {
            if let Some(q) = &params.q {
                let q = q.to_lowercase();
                let hay = format!("{}{}{}", r.finding.title, r.finding.description, r.finding.id)
                    .to_lowercase();
                if !hay.contains(&q) {
                    return false;
                }
            }
            true
        })
        .collect()
}

fn filter_runs(data: Vec<ScanRunSummary>, params: &ScanRunsParams) -> Vec<ScanRunSummary> {
    data.into_iter()
        .filter(|r| {
            if let Some(since) = params.since_ms
                && r.ts_ms < since
            {
                return false;
            }
            true
        })
        .filter(|r| {
            if let Some(until) = params.until_ms
                && r.ts_ms > until
            {
                return false;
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

async fn guard_events(
    State(state): State<AppState>,
) -> Sse<impl Stream<Item = Result<Event, std::io::Error>>> {
    // SSE 暂不鉴权，如需保护请前置代理或添加 token 检查
    let stream = state.guard_store.subscribe().map(|reports| {
        let payload = serde_json::to_string(&reports).unwrap_or_else(|_| "[]".to_string());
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

async fn guard_dashboard() -> Html<&'static str> {
    Html(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>GitAI Guard Dashboard</title>
  <style>
    :root { color-scheme: light; --bg:#0f172a; --card:#111827; --text:#e5e7eb; --muted:#94a3b8; --accent:#a78bfa; }
    body { margin:0; font-family:"Inter",system-ui,-apple-system,sans-serif; background:var(--bg); color:var(--text); }
    header { padding:20px 24px; display:flex; align-items:center; justify-content:space-between; background:rgba(255,255,255,0.03); position:sticky; top:0; }
    h2 { margin:0; font-size:20px; letter-spacing:0.3px; }
    .pill { padding:6px 12px; border-radius:999px; background:rgba(167,139,250,0.12); color:var(--accent); font-weight:700; font-size:12px; text-transform:uppercase; letter-spacing:0.4px; }
    main { padding:20px 24px 40px; display:grid; grid-template-columns: 2.2fr 1.3fr; gap:16px; align-items:start; }
    .panel { background:var(--card); border:1px solid rgba(255,255,255,0.06); border-radius:14px; padding:16px; box-shadow:0 10px 30px rgba(0,0,0,0.3); }
    .row { display:flex; gap:10px; align-items:center; flex-wrap:wrap; }
    input { background:#0b1220; color:var(--text); border:1px solid rgba(255,255,255,0.08); border-radius:10px; padding:10px 12px; min-width:260px; }
    button { padding:10px 12px; border:none; border-radius:10px; background:var(--accent); color:#0b1220; font-weight:800; cursor:pointer; }
    button:hover { opacity:0.9; }
    .muted { color:var(--muted); font-size:12px; }
    .list { display:grid; gap:10px; margin-top:12px; }
    .card { padding:12px; border-radius:12px; border:1px solid rgba(255,255,255,0.08); background:rgba(255,255,255,0.03); cursor:pointer; }
    .card:hover { border-color: rgba(167,139,250,0.5); }
    .title { display:flex; justify-content:space-between; gap:10px; }
    .tag { padding:3px 8px; border-radius:999px; font-size:12px; background:rgba(148,163,184,0.14); color:var(--text); }
    .kpi { display:flex; gap:8px; align-items:center; flex-wrap:wrap; margin-bottom:8px; }
    .status { padding:6px 12px; border-radius:999px; font-size:12px; font-weight:900; letter-spacing:0.4px; text-transform:uppercase; }
    .status.allow { background:rgba(34,197,94,0.14); color:#22c55e; }
    .status.warn { background:rgba(245,158,11,0.14); color:#f59e0b; }
    .status.block { background:rgba(239,68,68,0.14); color:#ef4444; }
    .section { margin-top:12px; }
    .chips { display:flex; gap:6px; flex-wrap:wrap; margin-top:6px; }
    .chip { padding:4px 8px; border-radius:999px; font-size:12px; border:1px solid rgba(255,255,255,0.08); background:rgba(255,255,255,0.03); color:var(--text); }
    .finding { margin-top:8px; padding:10px; border-radius:12px; border:1px solid rgba(255,255,255,0.08); background:rgba(255,255,255,0.03); }
    .finding .meta { display:flex; gap:8px; align-items:center; flex-wrap:wrap; color:var(--muted); font-size:12px; margin-bottom:4px; }
    .sev { padding:3px 8px; border-radius:999px; font-size:12px; font-weight:800; }
    .sev.critical { background:rgba(239,68,68,0.14); color:#ef4444; }
    .sev.high { background:rgba(239,68,68,0.10); color:#f87171; }
    .sev.medium { background:rgba(245,158,11,0.12); color:#f59e0b; }
    .sev.low { background:rgba(34,197,94,0.12); color:#22c55e; }
    pre { margin:0; white-space:pre-wrap; word-break:break-word; font-size:12px; line-height:1.5; color:#cbd5e1; }
    #toast { position:fixed; bottom:18px; right:18px; background:rgba(17,24,39,0.92); border:1px solid rgba(255,255,255,0.08); padding:10px 12px; border-radius:12px; opacity:0; transition:opacity 0.2s ease; }
    #toast.show { opacity:1; }
  </style>
</head>
<body>
  <header>
    <h2>GitAI Guard Dashboard</h2>
    <span class="pill">/guard</span>
  </header>
  <main>
    <section class="panel">
      <div class="row">
        <input id="auth" placeholder="auth token (optional, for /guard/results)" />
        <button id="reload">Reload</button>
        <span class="muted">GET /guard/results · POST /guard/ingest · SSE /guard/events</span>
      </div>
      <div id="list" class="list"></div>
    </section>
    <section class="panel">
      <div class="muted" style="margin-bottom:10px;">Summary</div>
      <div id="summary"></div>
      <div class="muted" style="margin:14px 0 10px;">Raw JSON</div>
      <pre id="detail">No report yet.</pre>
    </section>
  </main>
  <div id="toast"></div>
  <script>
    const authEl = document.getElementById('auth');
    const listEl = document.getElementById('list');
    const detailEl = document.getElementById('detail');
    const summaryEl = document.getElementById('summary');
    const toast = document.getElementById('toast');
    const reloadBtn = document.getElementById('reload');

    const params = new URLSearchParams(location.search);
    authEl.value = params.get('auth') || '';

    function api(path) {
      const auth = (authEl.value || '').trim();
      if (!auth) return path;
      const url = new URL(path, location.origin);
      url.searchParams.set('auth', auth);
      return url.pathname + '?' + url.searchParams.toString();
    }

    function fmtStats(s) {
      if (!s) return 'n/a';
      return `C${s.critical||0} H${s.high||0} M${s.medium||0} L${s.low||0} T${s.total||0}`;
    }

    function ping(msg) {
      toast.textContent = msg;
      toast.classList.add('show');
      setTimeout(() => toast.classList.remove('show'), 1600);
    }

    function esc(s) {
      return (s || '').toString()
        .replaceAll('&', '&amp;')
        .replaceAll('<', '&lt;')
        .replaceAll('>', '&gt;')
        .replaceAll('"', '&quot;')
        .replaceAll("'", '&#39;');
    }

    function norm(s) {
      return (s || '').toString().trim().toLowerCase();
    }

    function uniq(arr) {
      const seen = new Set();
      const out = [];
      (arr || []).forEach(x => {
        const v = (x || '').toString();
        if (!v) return;
        if (seen.has(v)) return;
        seen.add(v);
        out.push(v);
      });
      return out;
    }

    function collectAffected(report) {
      const arch = report.architecture || {};
      const payload = arch.payload || {};
      const impacts = payload.impacts || [];
      const upstream = [];
      const downstream = [];
      impacts.forEach(imp => {
        (imp.upstream || []).forEach(x => upstream.push(x));
        (imp.downstream || []).forEach(x => downstream.push(x));
      });
      const changed = new Set((report.changed_files || []).map(x => (x || '').toString()));
      return {
        upstream: uniq(upstream).filter(x => !changed.has(x)),
        downstream: uniq(downstream).filter(x => !changed.has(x)),
      };
    }

    function severityRank(sev) {
      switch (norm(sev)) {
        case 'critical': return 0;
        case 'high': return 1;
        case 'medium': return 2;
        case 'low': return 3;
        default: return 9;
      }
    }

    function show(report) {
      const decision = report.decision || {};
      const scan = report.scan || {};
      const status = norm(decision.status) || 'unknown';
      const reason = decision.reason || '';
      const changed = report.changed_files || [];
      const scanned = report.scanned_files || [];
      const affected = collectAffected(report);
      const req = report.requirements || null;

      const findings = (scan.findings || []).slice().sort((a, b) => {
        const ar = severityRank(a.severity);
        const br = severityRank(b.severity);
        if (ar !== br) return ar - br;
        const af = (a.location && a.location.file) || '';
        const bf = (b.location && b.location.file) || '';
        if (af !== bf) return af.localeCompare(bf);
        const al = (a.location && a.location.line) || 0;
        const bl = (b.location && b.location.line) || 0;
        return al - bl;
      });

      const top = findings.slice(0, 8);
      const statusClass = status === 'allow' ? 'allow' : (status === 'warn' ? 'warn' : (status === 'block' ? 'block' : ''));

      summaryEl.innerHTML = `
        <div class="kpi">
          <span class="status ${statusClass}">${esc(status)}</span>
          <span class="tag">fail_on=${esc(decision.fail_on || 'n/a')}</span>
          <span class="tag">engine=${esc(scan.engine || 'n/a')}</span>
          <span class="tag">${esc(fmtStats(scan.stats))}</span>
        </div>
        <div class="muted">${esc(reason)}</div>
        ${req ? `<div class="section">
          <div class="muted">Requirements</div>
          <div class="chips">
            <span class="chip">${esc(req.source || 'source')}</span>
            <span class="chip">${esc(req.repo || '')}#${esc(req.number || '')}</span>
            <span class="chip">${esc(req.title || '')}</span>
          </div>
        </div>` : ''}
        <div class="section">
          <div class="muted">Changed (${changed.length}) · Scanned (${scanned.length})</div>
          <div class="chips">
            ${changed.slice(0, 12).map(f => `<span class="chip">${esc(f)}</span>`).join('')}
            ${changed.length > 12 ? `<span class="muted">+${changed.length - 12} more</span>` : ''}
          </div>
        </div>
        <div class="section">
          <div class="muted">Affected files · Upstream (${affected.upstream.length}) / Downstream (${affected.downstream.length})</div>
          <div class="chips">
            ${affected.upstream.slice(0, 6).map(f => `<span class="chip">${esc(f)}</span>`).join('')}
            ${affected.downstream.slice(0, 6).map(f => `<span class="chip">${esc(f)}</span>`).join('')}
            ${(affected.upstream.length + affected.downstream.length) > 12 ? `<span class="muted">+${(affected.upstream.length + affected.downstream.length) - 12} more</span>` : ''}
          </div>
        </div>
        <div class="section">
          <div class="muted">Top findings (${findings.length})</div>
          ${top.map(f => {
            const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
            const sev = norm(f.severity) || 'info';
            return `<div class="finding">
              <div class="meta"><span class="sev ${sev}">${esc(f.severity || sev)}</span><span>${esc(loc)}</span><span>${esc(f.id || '')}</span></div>
              <div><strong>${esc(f.title || f.id || '')}</strong></div>
              <div class="muted">${esc(f.description || '')}</div>
            </div>`;
          }).join('')}
          ${findings.length > top.length ? `<div class="muted" style="margin-top:8px;">… ${findings.length - top.length} more findings in JSON</div>` : ''}
        </div>
      `;

      detailEl.textContent = JSON.stringify(report, null, 2);
    }

    function render(reports) {
      listEl.innerHTML = '';
      if (!reports || reports.length === 0) {
        listEl.innerHTML = '<div class="muted">No guard reports yet.</div>';
        summaryEl.innerHTML = '';
        detailEl.textContent = 'No report yet.';
        return;
      }
      reports.slice().reverse().forEach((r, idx) => {
        const decision = r.decision || {};
        const scan = r.scan || {};
        const card = document.createElement('div');
        card.className = 'card';
        const title = document.createElement('div');
        title.className = 'title';
        title.innerHTML = `<div><strong>${decision.status || 'unknown'}</strong> <span class="muted">(${decision.fail_on || 'n/a'})</span></div><span class="tag">${fmtStats(scan.stats)}</span>`;
        const meta = document.createElement('div');
        meta.className = 'muted';
        const changed = (r.changed_files || []).length;
        const findings = (scan.findings || []).length;
        meta.textContent = `changed_files=${changed} findings=${findings} engine=${scan.engine || 'n/a'}`;
        card.appendChild(title);
        card.appendChild(meta);
        card.onclick = () => {
          show(r);
          ping('Selected');
        };
        listEl.appendChild(card);
        if (idx === 0) {
          show(r);
        }
      });
    }

    async function load() {
      try {
        const res = await fetch(api('/guard/results?offset=0&limit=50'));
        if (!res.ok) {
          detailEl.textContent = `Error: ${res.status} ${res.statusText}`;
          ping('Load failed');
          return;
        }
        const json = await res.json();
        render(json.items || []);
        ping('Loaded');
      } catch (e) {
        detailEl.textContent = `Error: ${e}`;
        ping('Load error');
      }
    }

    reloadBtn.onclick = load;
    load();

    const es = new EventSource('/guard/events');
    es.onmessage = (e) => {
      try {
        const reports = JSON.parse(e.data || '[]');
        if (Array.isArray(reports)) {
          render(reports);
        }
      } catch (_) {}
    };
  </script>
</body>
</html>
"#,
    )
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
	    pre { margin: 0; white-space: pre-wrap; word-break: break-word; font-size: 12px; line-height: 1.5; color: #cbd5e1; }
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
		          <input id="auth" placeholder="auth token (optional)" />
		          <select id="view">
		            <option value="latest">View: Latest run</option>
		            <option value="history">View: History (by run)</option>
		          </select>
		          <select id="run" style="display:none; min-width:240px;"></select>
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
	      <div class="filters" style="justify-content:space-between;">
	        <h3 style="margin:0;">详情</h3>
	        <button class="btn" id="aiFix">AI 修复建议</button>
	      </div>
	      <div id="detail-body" class="muted section">点击左侧卡片查看详情</div>
	      <div class="section">
	        <div class="muted" style="margin-bottom:6px;">Code snippet (from repo root)</div>
	        <pre id="code-snippet">N/A</pre>
	      </div>
	      <div class="section">
	        <div class="muted" style="margin-bottom:6px;">AI prompt (suggest_fix)</div>
	        <pre id="ai-prompt">点击「AI 修复建议」生成提示词</pre>
	      </div>
	    </aside>
	  </main>
	  <div id="toast" class="toast">Connected to /scan/events</div>
	  <script>
		    const toast = document.getElementById('toast');
		    const list = document.getElementById('list');
		    const detail = document.getElementById('detail-body');
		    const authEl = document.getElementById('auth');
		    const viewEl = document.getElementById('view');
		    const runEl = document.getElementById('run');
		    const aiBtn = document.getElementById('aiFix');
		    const snippetEl = document.getElementById('code-snippet');
		    const aiPromptEl = document.getElementById('ai-prompt');
		    const empty = document.getElementById('empty');
		    const state = { data: [], filtered: [], selected: null, runs: [] };
		
		    document.getElementById('refresh').onclick = loadResults;
		    viewEl.onchange = () => { onViewChanged(); };
		    runEl.onchange = loadResults;
		    document.getElementById('sev').onchange = applyFilters;
		    document.getElementById('pathFilter').oninput = debounce(applyFilters, 200);
		    document.getElementById('qFilter').oninput = debounce(applyFilters, 200);
		    aiBtn.onclick = suggestFix;
		
		    const urlParams = new URLSearchParams(location.search);
		    authEl.value = urlParams.get('auth') || '';
		    viewEl.value = urlParams.get('view') || 'latest';
		    let runFromUrl = urlParams.get('run') || '';
		    let runFromUrlUsed = false;
		
		    connectSSE();
		    onViewChanged();

	    function connectSSE() {
	      const evtSource = new EventSource('/scan/events');
	      evtSource.onmessage = (e) => {
	        if (viewEl.value !== 'latest') return;
	        const data = JSON.parse(e.data || '[]');
	        state.data = data;
	        applyFilters();
	        ping('Updated results');
      };
	      evtSource.onerror = () => { console.warn('SSE connection lost'); ping('Connection lost'); };
	    }

		    async function onViewChanged() {
		      const mode = viewEl.value;
		      if (mode === 'history') {
		        runEl.style.display = 'inline-block';
		        await loadRuns();
		        if (runFromUrl && !runFromUrlUsed) {
		          runEl.value = runFromUrl;
		          runFromUrlUsed = true;
		        }
		        if (!runEl.value && runEl.options.length) {
		          runEl.value = runEl.options[0].value;
		        }
		      } else {
		        runEl.style.display = 'none';
		      }
		      loadResults();
		    }

		    async function loadRuns() {
		      const params = new URLSearchParams();
		      params.set('limit', '50');
		      const auth = (authEl.value || '').trim();
		      if (auth) params.set('auth', auth);
		      const res = await fetch('/scan/runs?' + params.toString());
		      const json = await res.json();
		      if (!res.ok) {
		        ping(json.error || 'Load runs failed');
		        runEl.innerHTML = '';
		        const opt = document.createElement('option');
		        opt.value = '';
		        opt.textContent = 'Load runs failed';
		        runEl.appendChild(opt);
		        return;
		      }
		      const runs = json.items || [];
		      state.runs = runs;
		      runEl.innerHTML = '';
		      runs.forEach(r => {
		        const opt = document.createElement('option');
		        const date = r.ts_ms ? new Date(r.ts_ms).toLocaleString() : 'unknown time';
		        opt.value = r.scan_id || '';
		        opt.textContent = `${date} · ${r.scan_id} · ${r.source || 'unknown'} · ${r.findings_count || 0} findings`;
		        runEl.appendChild(opt);
		      });
		      if (!runs.length) {
		        const opt = document.createElement('option');
		        opt.value = '';
		        opt.textContent = 'No runs yet';
		        runEl.appendChild(opt);
		      }
		    }

		    async function loadResults() {
		      const params = new URLSearchParams();
		      params.set('limit', '200');
		      const auth = (authEl.value || '').trim();
	      if (auth) params.set('auth', auth);
	      const sev = document.getElementById('sev').value;
	      const path = document.getElementById('pathFilter').value;
		      const q = document.getElementById('qFilter').value;
		      if (sev) params.set('severity', sev);
		      if (path) params.set('path', path);
		      if (q) params.set('q', q);

		      const mode = viewEl.value;
		      let url = '/scan/results?' + params.toString();
		      if (mode === 'history') {
		        const scanId = (runEl.value || '').trim();
		        if (scanId) params.set('scan_id', scanId);
		        url = '/scan/history?' + params.toString();
		      }
		      const res = await fetch(url);
		      const json = await res.json();
		      if (!res.ok) {
		        ping(json.error || 'Load failed');
		        state.data = [];
	        render([]);
		        return;
		      }
		      state.data = json.items || [];
		      applyFilters();
		      ping(mode === 'history' ? 'Loaded run history' : 'Loaded latest run');
		    }

	    function applyFilters() {
	      const sev = document.getElementById('sev').value.toLowerCase();
	      const path = document.getElementById('pathFilter').value.toLowerCase();
	      const q = document.getElementById('qFilter').value.toLowerCase();
	      state.filtered = state.data.filter(item => {
	        const f = unwrap(item);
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
	      items.forEach(item => {
	        const f = unwrap(item);
	        const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
	        const card = document.createElement('div');
	        const sev = f.severity || 'Info';
	        const stamp = item && item.ts_ms ? new Date(item.ts_ms).toLocaleString() : '';
	        const run = item && item.scan_id ? item.scan_id : '';
	        const extra = stamp && run ? `${stamp} · ${run}` : (stamp || run);
	        card.className = 'card';
	        card.innerHTML = `
	          <div class="meta"><span class="sev ${sev}">${sev}</span><span>${loc}</span>${extra ? `<span>${extra}</span>` : ''}</div>
	          <p class="title">${f.title || f.id}</p>
	          <div class="muted">${f.description || ''}</div>
	        `;
	        card.onclick = () => showDetail(item);
	        list.appendChild(card);
	      });
	      showDetail(items[0]);
	    }

		    function showDetail(item) {
		      const f = unwrap(item);
		      const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
		      const stamp = item && item.ts_ms ? new Date(item.ts_ms).toLocaleString() : '';
		      const run = item && item.scan_id ? item.scan_id : '';
		      state.selected = item;
		      snippetEl.textContent = 'N/A';
		      aiPromptEl.textContent = '点击「AI 修复建议」生成提示词';
		      detail.innerHTML = `
		        <div class="section"><strong>${f.title || f.id}</strong></div>
		        <div class="section muted">${loc}</div>
		        ${run ? `<div class="section muted">Run: ${run}</div>` : ''}
		        ${stamp ? `<div class="section muted">Seen: ${stamp}</div>` : ''}
		        <div class="section">${f.description || 'No description'}</div>
		        <div class="section"><span class="muted">Remediation:</span><br>${f.remediation || 'N/A'}</div>
		        <div class="section muted">Severity: ${f.severity || 'Info'}</div>
		      `;
		    }
		
		    async function suggestFix() {
		      if (!state.selected) {
		        ping('No selection');
		        return;
		      }
		      const vuln = unwrap(state.selected);
		      const auth = (authEl.value || '').trim();
		      const url = auth
		        ? `/scan/suggest_fix?auth=${encodeURIComponent(auth)}`
		        : '/scan/suggest_fix';
	      aiPromptEl.textContent = 'Loading...';
	      snippetEl.textContent = 'Loading...';
	      try {
		        const res = await fetch(url, {
		          method: 'POST',
		          headers: { 'content-type': 'application/json' },
		          body: JSON.stringify({ vulnerability: vuln, context_lines: 4 }),
		        });
	        const json = await res.json();
	        if (!res.ok) {
	          aiPromptEl.textContent = `Error: ${json.error || res.statusText}`;
	          snippetEl.textContent = 'N/A';
	          ping('Error');
	          return;
	        }
	        const payload = json.payload || {};
	        if (json.ai_answer) {
	            aiPromptEl.textContent = "=== AI Generated Fix ===\n\n" + json.ai_answer + "\n\n=== Prompt Used ===\n" + (payload.prompt || '');
	        } else {
	            aiPromptEl.textContent = payload.prompt || '(missing prompt)';
	        }
	        const snips = payload.code_snippets || {};
	        const keys = Object.keys(snips);
	        snippetEl.textContent = keys.length ? (snips[keys[0]] || 'N/A') : 'N/A';
	        ping(json.ai_answer ? 'AI Answer Received' : 'Prompt Generated');
	      } catch (e) {
	        aiPromptEl.textContent = 'Error: ' + e;
	        snippetEl.textContent = 'N/A';
	        ping('Error');
		      }
		    }

		    function unwrap(item) {
		      return item && item.finding ? item.finding : item;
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

async fn append_jsonl_batch(path: &PathBuf, lines: &[Vec<u8>]) -> std::io::Result<()> {
    use tokio::io::AsyncWriteExt;
    let mut file = tokio::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .await?;
    for line in lines {
        file.write_all(line).await?;
        file.write_all(b"\n").await?;
    }
    Ok(())
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct ScanRunSummary {
    scan_id: String,
    ts_ms: u64,
    source: String,
    findings_count: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
struct ScanFindingRecord {
    scan_id: String,
    ts_ms: u64,
    seq: u32,
    finding: Vulnerability,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum ScanPersistLine {
    Run(ScanRunSummary),
    Finding(ScanFindingRecord),
}

static SCAN_ID_SEQ: AtomicU64 = AtomicU64::new(1);

fn new_scan_id(ts_ms: u64) -> String {
    let seq = SCAN_ID_SEQ.fetch_add(1, Ordering::Relaxed);
    format!("scan-{ts_ms}-{seq}")
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_else(|_| Duration::from_secs(0))
        .as_millis() as u64
}

fn history_key(record: &ScanFindingRecord) -> (String, String, String, u32, u32) {
    (
        record.scan_id.clone(),
        record.finding.id.clone(),
        record.finding.location.file.clone(),
        record.finding.location.line,
        record.seq,
    )
}

fn parse_scan_persist_line(line: &str) -> Option<ScanPersistLine> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }

    if let Ok(parsed) = serde_json::from_str::<ScanPersistLine>(trimmed) {
        return Some(parsed);
    }

    match serde_json::from_str::<Vulnerability>(trimmed) {
        Ok(v) => Some(ScanPersistLine::Finding(ScanFindingRecord {
            scan_id: "legacy".to_string(),
            ts_ms: 0,
            seq: 0,
            finding: v,
        })),
        Err(e) => {
            warn!("Skip corrupted persisted line: {}", e);
            None
        }
    }
}

async fn read_persisted_scan_lines(path: &PathBuf) -> Vec<ScanPersistLine> {
    match tokio::fs::read_to_string(path).await {
        Ok(content) => content
            .lines()
            .filter_map(parse_scan_persist_line)
            .collect(),
        Err(_) => Vec::new(),
    }
}

async fn read_persisted_scan_history(path: &PathBuf) -> Vec<ScanFindingRecord> {
    read_persisted_scan_lines(path)
        .await
        .into_iter()
        .filter_map(|line| match line {
            ScanPersistLine::Run(_) => None,
            ScanPersistLine::Finding(r) => Some(r),
        })
        .collect()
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

fn read_persisted_guard_reports(path: &PathBuf) -> std::io::Result<Vec<GuardReport>> {
    let content = std::fs::read_to_string(path)?;
    let mut out = Vec::new();
    for line in content.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        match serde_json::from_str::<GuardReport>(trimmed) {
            Ok(v) => out.push(v),
            Err(e) => warn!("Skip corrupted guard report line: {}", e),
        }
    }
    Ok(out)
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
            guard_store: GuardStore::default(),
            guard_token: None,
            arch_store: None,
            arch_token: None,
            scan_limit: None,
            arch_limit: None,
            scan_rate_limit: None,
            arch_rate_limit: None,
            scan_timeout_ms: None,
            arch_timeout_ms: None,
            llm_client: None,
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
