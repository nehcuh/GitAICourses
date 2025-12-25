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
                    .route("/dashboard", get(scan_dashboard))
                    .route("/run", get(get_scan_run)),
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
        .route("/", get(console_home))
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
    #[serde(skip_serializing_if = "Option::is_none")]
    run_info: Option<ScanRunSummary>,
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
    headers: HeaderMap,
    Query(paging): Query<PagingParams>,
) -> Response {
    if let Some(expected) = &state.ingest_token {
        let provided = paging.auth.clone().or_else(|| extract_scan_token(&headers));
        if !verify_auth(&provided, expected) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }
    let findings = state.store.latest_run_findings().await;
    let run_info = state.store.get_latest_run_summary().await;
    let filtered = filter_findings(findings, &paging);
    let total = filtered.len();
    let items = paginate(filtered, paging.offset.unwrap_or(0), paging.limit.unwrap_or(100));
    (StatusCode::OK, Json(ScanResponse { total, items, run_info })).into_response()
}

#[instrument]
async fn list_scan_history(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ScanHistoryParams>,
) -> Response {
    if let Some(expected) = &state.ingest_token {
        let provided = params.auth.clone().or_else(|| extract_scan_token(&headers));
        if !verify_auth(&provided, expected) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    let history = state.store.list_history().await;
    let filtered = filter_history(history, &params);
    let total = filtered.len();
    let items = paginate(filtered, params.offset.unwrap_or(0), params.limit.unwrap_or(200));
    (StatusCode::OK, Json(ScanHistoryResponse { total, items })).into_response()
}

#[instrument]
#[instrument]
async fn list_scan_runs(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ScanRunsParams>,
) -> Response {
    if let Some(expected) = &state.ingest_token {
        let provided = params.auth.clone().or_else(|| extract_scan_token(&headers));
        if !verify_auth(&provided, expected) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    let runs = state.store.list_runs().await;
    let filtered = filter_runs(runs, &params);
    let total = filtered.len();
    let items = paginate(filtered, params.offset.unwrap_or(0), params.limit.unwrap_or(50));
    (StatusCode::OK, Json(ScanRunsResponse { total, items })).into_response()
}

#[derive(Deserialize, Debug)]
struct ScanRunParams {
    scan_id: String,
    auth: Option<String>,
}

#[instrument]
async fn get_scan_run(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(params): Query<ScanRunParams>,
) -> Response {
    if let Some(expected) = &state.ingest_token {
        let provided = params.auth.clone().or_else(|| extract_scan_token(&headers));
        if !verify_auth(&provided, expected) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    match state.store.get_run(&params.scan_id).await {
        Some(env) => (StatusCode::OK, Json(env)).into_response(),
        None => (StatusCode::NOT_FOUND, Json(json!({"error":"run not found"}))).into_response(),
    }
}

#[instrument(skip(state, req))]
async fn scan_suggest_fix(
    State(state): State<AppState>,
    headers: HeaderMap,
    Query(auth): Query<AuthParam>,
    Json(req): Json<SuggestFixRequest>,
) -> Response {
    if let Some(expected) = &state.ingest_token {
        let provided = auth.auth.clone().or_else(|| extract_scan_token(&headers));
        if !verify_auth(&provided, expected) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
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

            // 存储完整 envelope（保留 engine/fallback/warnings/suppressed 等 run 元信息）
            store.ingest_envelope(envelope.clone(), "submit").await;

            (StatusCode::ACCEPTED, Json(envelope)).into_response()
        }
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("{err}") })),
        )
            .into_response(),
    }
}

#[instrument(skip(json, state))]
async fn ingest_scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(json): Json<Value>,
) -> Response {
    if let Some(expected) = state.ingest_token.as_ref() {
        let provided = extract_scan_token(&headers);
        if provided.as_deref() != Some(expected.as_str()) {
            return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"})))
                .into_response();
        }
    }

    // Try parsing as Envelope V1
    if let Ok(env) = serde_json::from_value::<ScanEnvelopeV1>(json.clone()) {
        // Ensure web-side ignore rules apply (consistency with submit/pipeline/guard).
        let outcome = apply_gitaiignore(env.findings);
        let mut warnings = env.warnings;
        warnings.extend(outcome.warnings);
        let mut suppressed = env.suppressed;
        suppressed.extend(outcome.suppressed);

        let env = ScanEnvelopeV1::new(
            env.engine,
            env.used_fallback,
            env.fallback_reason,
            env.remote_used,
            warnings,
            suppressed,
            outcome.findings,
        );

        state.store.ingest_envelope(env, "ingest").await;
        return (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "status": "ok", "type": "envelope" })),
        )
            .into_response();
    }

    // Fallback: Try parsing as Legacy IngestRequest
    if let Ok(req) = serde_json::from_value::<IngestRequest>(json) {
        let outcome = apply_gitaiignore(req.findings);
        let env = ScanEnvelopeV1::new(
            "legacy".to_string(),
            false,
            None,
            false,
            outcome.warnings,
            outcome.suppressed,
            outcome.findings,
        );
        state.store.ingest_envelope(env, "ingest").await;
        return (
            StatusCode::ACCEPTED,
            Json(serde_json::json!({ "status": "ok", "type": "legacy" })),
        )
            .into_response();
    }

    (StatusCode::BAD_REQUEST, Json(json!({"error":"invalid payload"}))).into_response()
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
    let warnings = load.warnings.clone();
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

fn extract_cookie_token(headers: &HeaderMap, key: &str) -> Option<String> {
    headers
        .get("cookie")
        .and_then(|h| h.to_str().ok())
        .and_then(|cookie_str| {
            cookie_str.split(';').find_map(|s| {
                let s = s.trim();
                let prefix = format!("{}=", key);
                if s.starts_with(&prefix) { Some(s[prefix.len()..].to_string()) } else { None }
            })
        })
}

fn extract_scan_token(headers: &HeaderMap) -> Option<String> {
    extract_bearer_token(headers)
        .or_else(|| extract_named_token(headers, "x-scan-token"))
        .or_else(|| extract_cookie_token(headers, "gitai_token"))
}

fn extract_guard_token(headers: &HeaderMap) -> Option<String> {
    extract_bearer_token(headers)
        .or_else(|| extract_named_token(headers, "x-guard-token"))
        .or_else(|| extract_cookie_token(headers, "gitai_token"))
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
async fn arch_dashboard() -> Html<String> {
    Html(render_layout(
        "Architecture",
        "Arch",
        r#"
    .pill { padding:6px 12px; border-radius:999px; background:rgba(34,211,238,0.12); color:var(--accent); font-weight:800; font-size:12px; text-transform:uppercase; letter-spacing:0.4px; }
    #svgWrap { margin-top:12px; background:rgba(255,255,255,0.03); border:1px solid rgba(255,255,255,0.08); border-radius:12px; overflow:auto; }
    svg { display:block; min-width:700px; min-height:360px; }
    pre { margin:0; white-space:pre-wrap; word-break:break-word; font-size:12px; line-height:1.5; color:#cbd5e1; }
    .row { display:flex; gap:10px; align-items:center; flex-wrap:wrap; }
    body main { display:grid; grid-template-columns: 1.6fr 1fr; gap:16px; align-items:start; }
    @media (max-width: 1000px) { body main { grid-template-columns: 1fr; } }
        "#,
        r##"
    <section class="panel">
      <div class="row">
        <input id="auth" placeholder="auth token (optional)" class="form-input" />
        <button id="connect" class="btn" style="margin-top:0;">Connect</button>
        <div class="muted">SSE /arch/events · POST /arch/graph</div>
      </div>
      <div class="row" style="margin-top:12px;">
         <input id="search" placeholder="Search node..." class="form-input" style="flex:1;" />
      </div>
      <textarea id="payload" style="display:none;">{ "edges": [] }</textarea>
      <!-- Hidden POST UI for now to clean up, can be toggled if needed -->
      
      <div id="svgWrap"><svg id="svg" xmlns="http://www.w3.org/2000/svg"></svg></div>
    </section>
    <section class="panel">
      <div class="row" style="justify-content:space-between; margin-bottom:10px;">
          <div class="muted">Mermaid source</div>
          <button class="btn outline" style="padding:4px 8px; font-size:11px;" onclick="copyMermaid()">Copy</button>
      </div>
      <pre id="mermaid">Waiting for /arch/events ...</pre>
    </section>
    <div id="toast" class="toast"></div>
    <script>
    const authEl = document.getElementById('auth');
    const connectBtn = document.getElementById('connect');
    const svg = document.getElementById('svg');
    const mermaidEl = document.getElementById('mermaid');
    const toast = document.getElementById('toast');
    const searchEl = document.getElementById('search');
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
    
    // Highlight logic
    searchEl.oninput = () => {
        const q = (searchEl.value || '').trim().toLowerCase();
        const groups = svg.querySelectorAll('g');
        groups.forEach(g => {
            const text = (g.textContent || '').toLowerCase();
            const rect = g.querySelector('rect');
            if(rect) {
                if (q && text.includes(q)) {
                    rect.setAttribute('stroke', '#f59e0b');
                    rect.setAttribute('stroke-width', '3');
                } else {
                    rect.setAttribute('stroke', 'rgba(255,255,255,0.16)');
                    rect.setAttribute('stroke-width', '1');
                }
            }
        });
    };
    
    window.copyMermaid = function() {
        navigator.clipboard.writeText(mermaidEl.textContent)
          .then(() => ping('Copied!'))
          .catch(() => ping('Failed to copy'));
    };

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
          // Trigger search highlight again after update
          if(searchEl.value) searchEl.oninput();
        } catch (err) {
          ping('Error');
          mermaidEl.textContent = 'Error: ' + err;
          // svg.innerHTML = ''; // Don't clear svg on error, keep old one
        }
      };
      evtSource.onerror = () => { ping('SSE error'); };
      ping('Connected');
    }

    connectBtn.onclick = connectSse;
    connectSse();
  </script>
        "##,
    ))
}

#[derive(Clone, Debug)]
pub struct ScanStore {
    // Map scan_id -> Envelope
    envelopes: Arc<Mutex<HashMap<String, ScanEnvelopeV1>>>,
    // Ordered summaries for list_runs
    runs: Arc<Mutex<VecDeque<ScanRunSummary>>>,
    // Notifications
    watch: Arc<tokio::sync::watch::Sender<Vec<Vulnerability>>>,
    persist_path: Option<PathBuf>,
    persist_lock: Arc<Mutex<()>>,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct ScanRunSummary {
    pub scan_id: String,
    pub ts_ms: u64,
    pub source: String,
    pub findings_count: usize,
    // M1: Add more metadata
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub used_fallback: bool,
}

#[derive(Clone, Serialize, Deserialize, Debug)]
pub struct ScanFindingRecord {
    pub scan_id: String,
    pub ts_ms: u64,
    pub seq: u32,
    pub finding: Vulnerability,
}

#[derive(Serialize, Deserialize)]
enum ScanPersistLine {
    // Legacy format support if needed, but for M1 we switch to Envelopes
    V1(PersistedScan),
    // We might encounter old lines if we don't migrate, but for simplicity we assume V1 or ignore errors
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum LegacyScanPersistLine {
    Run(ScanRunSummary),
    Finding(ScanFindingRecord),
}

#[derive(Serialize, Deserialize)]
struct PersistedScan {
    scan_id: String,
    ts_ms: u64,
    source: String,
    envelope: ScanEnvelopeV1,
}

impl ScanStore {
    pub fn new() -> Self {
        Self::with_persistence(None)
    }

    pub fn with_persistence(persist_path: Option<PathBuf>) -> Self {
        let (tx, _rx) = tokio::sync::watch::channel(Vec::new());
        Self {
            envelopes: Arc::new(Mutex::new(HashMap::new())),
            runs: Arc::new(Mutex::new(VecDeque::new())),
            watch: Arc::new(tx),
            persist_path,
            persist_lock: Arc::new(Mutex::new(())),
        }
    }

    /// Ingests a raw list of vulnerabilities (Legacy support)
    pub async fn append(&self, findings: Vec<Vulnerability>) {
        self.append_with_source(findings, "unknown").await;
    }

    /// Ingests a raw list with source (Legacy support)
    pub async fn append_with_source(&self, findings: Vec<Vulnerability>, source: &str) {
        // Wrap in default envelope
        let env = ScanEnvelopeV1::new(
            "legacy".to_string(), // engine
            false,                // fallback
            None,                 // reason
            false,                // remote
            vec![],               // warnings
            vec![],               // suppressed
            findings,
        );
        self.ingest_envelope(env, source).await;
    }
    pub async fn ingest_envelope(&self, env: ScanEnvelopeV1, source: &str) {
        let ts_ms = now_ms();
        let scan_id = new_scan_id(ts_ms);

        let run = ScanRunSummary {
            scan_id: scan_id.clone(),
            ts_ms,
            source: source.to_string(),
            findings_count: env.findings.len(),
            engine: env.engine.clone(),
            used_fallback: env.used_fallback,
        };

        let persist_obj = PersistedScan {
            scan_id: scan_id.clone(),
            ts_ms,
            source: source.to_string(),
            envelope: env.clone(),
        };

        // Update in-memory state
        {
            let mut envs = self.envelopes.lock().await;
            envs.insert(scan_id.clone(), env.clone());
        }

        {
            let mut runs = self.runs.lock().await;
            runs.push_back(run.clone());
            const MAX_RUNS: usize = 200;
            if runs.len() > MAX_RUNS {
                if let Some(removed) = runs.pop_front() {
                    let mut envs = self.envelopes.lock().await;
                    envs.remove(&removed.scan_id);
                }
            }
        }

        let _ = self.watch.send(env.findings.clone());

        if let Some(path) = self.persist_path.clone() {
            let _lock = self.persist_lock.lock().await;
            if let Ok(encoded) = serde_json::to_vec(&ScanPersistLine::V1(persist_obj)) {
                let _ = append_line(&path, &encoded).await;
            }
        }
    }
}

// ... existing impl Default ...

// ... existing Guard/Arch/etc ...

// Add this helper function
fn trim_ascii_whitespace(mut bytes: &[u8]) -> &[u8] {
    while !bytes.is_empty() && bytes[0].is_ascii_whitespace() {
        bytes = &bytes[1..];
    }
    while !bytes.is_empty() && bytes[bytes.len() - 1].is_ascii_whitespace() {
        bytes = &bytes[..bytes.len() - 1];
    }
    bytes
}

async fn read_persisted_scan_lines_v1(path: &Path) -> std::io::Result<Vec<PersistedScan>> {
    let mut out = Vec::new();
    if !path.exists() {
        return Ok(out);
    }
    let content = tokio::fs::read(path).await?;
    let mut legacy_runs: HashMap<String, ScanRunSummary> = HashMap::new();
    let mut legacy_findings: HashMap<String, Vec<ScanFindingRecord>> = HashMap::new();
    let mut legacy_vulns: Vec<Vulnerability> = Vec::new();

    for raw in content.split(|b| *b == b'\n') {
        let line = trim_ascii_whitespace(raw);
        if line.is_empty() {
            continue;
        }

        // New format (current implementation): {"V1": { scan_id, ts_ms, source, envelope }}
        if let Ok(ScanPersistLine::V1(p)) = serde_json::from_slice::<ScanPersistLine>(line) {
            out.push(p);
            continue;
        }

        // Some environments may have written PersistedScan directly (allow it).
        if let Ok(p) = serde_json::from_slice::<PersistedScan>(line) {
            out.push(p);
            continue;
        }

        // Legacy format: {"type":"run",...} / {"type":"finding",...}
        if let Ok(v) = serde_json::from_slice::<LegacyScanPersistLine>(line) {
            match v {
                LegacyScanPersistLine::Run(run) => {
                    legacy_runs.insert(run.scan_id.clone(), run);
                }
                LegacyScanPersistLine::Finding(rec) => {
                    legacy_findings
                        .entry(rec.scan_id.clone())
                        .or_default()
                        .push(rec);
                }
            }
            continue;
        }

        // Legacy: raw Vulnerability JSON line (treated as a single run)
        if let Ok(v) = serde_json::from_slice::<Vulnerability>(line) {
            legacy_vulns.push(v);
            continue;
        }

        warn!("Skip corrupted persisted scan line: {}", String::from_utf8_lossy(line));
    }

    // Upgrade legacy run/finding records into PersistedScan entries.
    if !(legacy_runs.is_empty() && legacy_findings.is_empty()) {
        let mut scan_ids: HashSet<String> = HashSet::new();
        scan_ids.extend(legacy_runs.keys().cloned());
        scan_ids.extend(legacy_findings.keys().cloned());

        for scan_id in scan_ids {
            let run = legacy_runs.get(&scan_id);
            let mut records = legacy_findings.remove(&scan_id).unwrap_or_default();
            records.sort_by(|a, b| a.seq.cmp(&b.seq));

            let max_ts_ms = records.iter().map(|r| r.ts_ms).max().unwrap_or(0);
            let ts_ms = run.map(|r| r.ts_ms).unwrap_or(max_ts_ms);
            let source = run
                .map(|r| r.source.clone())
                .unwrap_or_else(|| "legacy".to_string());
            let engine = run
                .map(|r| {
                    if r.engine.trim().is_empty() { "legacy".to_string() } else { r.engine.clone() }
                })
                .unwrap_or_else(|| "legacy".to_string());
            let used_fallback = run.map(|r| r.used_fallback).unwrap_or(false);
            let findings: Vec<Vulnerability> = records.into_iter().map(|r| r.finding).collect();

            let envelope = ScanEnvelopeV1::new(
                engine,
                used_fallback,
                None,
                false,
                Vec::new(),
                Vec::new(),
                findings,
            );

            out.push(PersistedScan { scan_id, ts_ms, source, envelope });
        }
    }

    if !legacy_vulns.is_empty() {
        let envelope = ScanEnvelopeV1::new(
            "legacy".to_string(),
            false,
            None,
            false,
            Vec::new(),
            Vec::new(),
            legacy_vulns,
        );
        out.push(PersistedScan {
            scan_id: "legacy".to_string(),
            ts_ms: 0,
            source: "legacy".to_string(),
            envelope,
        });
    }

    out.sort_by(|a, b| a.ts_ms.cmp(&b.ts_ms));
    Ok(out)
}

impl ScanStore {
    // List latest findings (for /scan/results default view)
    pub async fn list(&self) -> Vec<Vulnerability> {
        let runs = self.runs.lock().await;
        if let Some(last) = runs.back() {
            let envs = self.envelopes.lock().await;
            if let Some(env) = envs.get(&last.scan_id) {
                return env.findings.clone();
            }
        }
        // Fallback to disk if memory empty
        if let Some(path) = &self.persist_path {
            if let Ok(lines) = read_persisted_scan_lines_v1(path).await {
                if let Some(last_line) = lines.last() {
                    return last_line.envelope.findings.clone();
                }
            }
        }
        Vec::new()
    }

    // Get full run metadata
    pub async fn get_run(&self, scan_id: &str) -> Option<ScanEnvelopeV1> {
        let envs = self.envelopes.lock().await;
        if let Some(env) = envs.get(scan_id) {
            return Some(env.clone());
        }
        // Try disk
        if let Some(path) = &self.persist_path {
            if let Ok(lines) = read_persisted_scan_lines_v1(path).await {
                for line in lines {
                    if line.scan_id == scan_id {
                        return Some(line.envelope);
                    }
                }
            }
        }
        None
    }

    pub async fn latest_run_findings(&self) -> Vec<Vulnerability> {
        self.list().await
    }

    pub async fn get_latest_run_summary(&self) -> Option<ScanRunSummary> {
        self.list_runs().await.into_iter().next()
    }

    /// Returns flattened findings for history view.
    /// Note: This reconstructs the legacy "Sequence" view by iterating findings in an envelope.
    pub async fn list_history(&self) -> Vec<ScanFindingRecord> {
        let mut seen = HashSet::new();
        let mut out = Vec::new();

        // 1. From Disk (V1 format)
        if let Some(path) = &self.persist_path {
            if let Ok(lines) = read_persisted_scan_lines_v1(path).await {
                for line in lines {
                    for (idx, finding) in line.envelope.findings.iter().enumerate() {
                        let rec = ScanFindingRecord {
                            scan_id: line.scan_id.clone(),
                            ts_ms: line.ts_ms,
                            seq: idx as u32,
                            finding: finding.clone(),
                        };
                        let key = history_key(&rec);
                        if seen.insert(key) {
                            out.push(rec);
                        }
                    }
                }
            }
        }

        // 2. From Memory
        let runs_guard = self.runs.lock().await;
        // We iterate runs in reverse (newest first) to prioritize newer duplicates?
        // Actually history view usually wants all uniques.
        let envs_guard = self.envelopes.lock().await;

        for run in runs_guard.iter() {
            if let Some(env) = envs_guard.get(&run.scan_id) {
                for (idx, finding) in env.findings.iter().enumerate() {
                    let rec = ScanFindingRecord {
                        scan_id: run.scan_id.clone(),
                        ts_ms: run.ts_ms,
                        seq: idx as u32,
                        finding: finding.clone(),
                    };
                    let key = history_key(&rec);
                    if seen.insert(key) {
                        out.push(rec);
                    }
                }
            }
        }

        out.sort_by(|a, b| b.ts_ms.cmp(&a.ts_ms).then_with(|| a.seq.cmp(&b.seq)));
        out
    }

    pub async fn list_runs(&self) -> Vec<ScanRunSummary> {
        let mut runs = HashMap::<String, ScanRunSummary>::new();

        // 1. From Disk
        if let Some(path) = &self.persist_path {
            if let Ok(lines) = read_persisted_scan_lines_v1(path).await {
                for line in lines {
                    runs.insert(
                        line.scan_id.clone(),
                        ScanRunSummary {
                            scan_id: line.scan_id,
                            ts_ms: line.ts_ms,
                            source: line.source,
                            findings_count: line.envelope.findings.len(),
                            engine: line.envelope.engine,
                            used_fallback: line.envelope.used_fallback,
                        },
                    );
                }
            }
        }

        // 2. From Memory (overwrites disk if duplicates, which is correct as memory is latest)
        let guard = self.runs.lock().await;
        for run in guard.iter() {
            runs.insert(run.scan_id.clone(), run.clone());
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

async fn guard_dashboard() -> Html<String> {
    Html(render_layout(
        "Guard",
        "Guard",
        r#"
    .row { display:flex; gap:10px; align-items:center; flex-wrap:wrap; }
    .list { display:grid; gap:10px; margin-top:12px; }
    .card { padding:12px; border-radius:12px; border:1px solid rgba(255,255,255,0.08); background:rgba(255,255,255,0.03); cursor:pointer; transition: border-color .2s ease; }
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
    body main { display:grid; grid-template-columns: 2.2fr 1.3fr; gap:16px; align-items:start; }
    @media (max-width: 1000px) { body main { grid-template-columns: 1fr; } }
        "#,
        r##"
    <section class="panel">
      <div class="row">
        <input id="auth" placeholder="auth token (optional)" class="form-input" />
        <select id="statusFilter">
          <option value="">Filter: Any Status</option>
          <option value="allow">Status: Allow</option>
          <option value="warn">Status: Warn</option>
          <option value="block">Status: Block</option>
        </select>
        <select id="failOnFilter">
          <option value="">Filter: Any fail_on</option>
          <option value="error">fail_on: error</option>
          <option value="warn">fail_on: warn</option>
          <option value="info">fail_on: info</option>
        </select>
        <button id="reload" class="btn">Reload</button>
        <span class="muted">GET /guard/results · POST /guard/ingest · SSE /guard/events</span>
      </div>
      <div id="guardSummary" class="muted" style="margin-top:10px;"></div>
      <div id="list" class="list"></div>
    </section>
    <section class="panel">
      <div class="muted" style="margin-bottom:10px;">Summary</div>
      <div id="summary"></div>
      <div class="muted" style="margin:14px 0 10px;">Raw JSON</div>
      <pre id="detail">No report yet.</pre>
    </section>
    <div id="toast" class="toast"></div>
    <script>
    const authEl = document.getElementById('auth');
    const statusFilterEl = document.getElementById('statusFilter');
    const failOnFilterEl = document.getElementById('failOnFilter');
    const listEl = document.getElementById('list');
    const detailEl = document.getElementById('detail');
    const summaryEl = document.getElementById('summary');
    const guardSummaryEl = document.getElementById('guardSummary');
    const toast = document.getElementById('toast');
    const reloadBtn = document.getElementById('reload');

    const params = new URLSearchParams(location.search);
    authEl.value = params.get('auth') || '';
    statusFilterEl.value = params.get('status') || '';
    failOnFilterEl.value = params.get('fail_on') || '';

    // Save filter state to URL on change
    statusFilterEl.onchange = () => syncFilters();
    failOnFilterEl.onchange = () => syncFilters();

    function syncFilters() {
        const p = new URLSearchParams(location.search);
        if (authEl.value) p.set('auth', authEl.value);
        else p.delete('auth');
        if (statusFilterEl.value) p.set('status', statusFilterEl.value);
        else p.delete('status');
        if (failOnFilterEl.value) p.set('fail_on', failOnFilterEl.value);
        else p.delete('fail_on');
        const newUrl = location.pathname + (p.toString() ? '?' + p.toString() : '');
        history.replaceState({}, '', newUrl);
        load();
    }

    function api(path) {
      const auth = (authEl.value || '').trim();
      if (!auth) return path;
      const url = new URL(path, location.origin);
      url.searchParams.set('auth', auth);
      return url.pathname + '?' + url.searchParams.toString();
    }

    function apiWithFilters(path) {
      const auth = (authEl.value || '').trim();
      const url = new URL(path, location.origin);
      if (auth) url.searchParams.set('auth', auth);
      if (statusFilterEl.value) url.searchParams.set('status', statusFilterEl.value);
      if (failOnFilterEl.value) url.searchParams.set('fail_on', failOnFilterEl.value);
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
              <button class="btn outline" style="margin-top:4px;padding:4px 8px;font-size:12px;" onclick="navigator.clipboard.writeText('${esc(loc)}').then(()=>ping('Copied: ${esc(loc)}'))">Copy Loc</button>
            </div>`;
          }).join('')}
          ${findings.length > top.length ? `<div class="muted" style="margin-top:8px;">… ${findings.length - top.length} more findings in details</div>` : ''}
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

      const statusFilter = statusFilterEl.value.toLowerCase();
      const failOnFilter = failOnFilterEl.value.toLowerCase();

      const filteredReports = reports.slice().reverse().filter(r => {
        const decision = r.decision || {};
        const status = norm(decision.status) || '';
        const failOn = norm(decision.fail_on) || '';

        const statusOk = !statusFilter || status === statusFilter;
        const failOnOk = !failOnFilter || failOn === failOnFilter;

        return statusOk && failOnOk;
      });

      // Update guard summary with quick stats
      if (filteredReports.length > 0) {
        const totalReports = filteredReports.length;
        const blocked = filteredReports.filter(r => (r.decision || {}).status === 'block').length;
        const warned = filteredReports.filter(r => (r.decision || {}).status === 'warn').length;
        const totalFindings = filteredReports.reduce((sum, r) => sum + ((r.scan || {}).findings || []).length, 0);
        guardSummaryEl.innerHTML = `${totalReports} reports · ${blocked} blocked · ${warned} warned · ${totalFindings} findings`;
      } else {
        guardSummaryEl.textContent = 'No guard reports yet.';
      }

      filteredReports.forEach((r, idx) => {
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
        const res = await fetch(apiWithFilters('/guard/results?offset=0&limit=50'));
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
        "##,
    ))
}

async fn scan_dashboard() -> Html<String> {
    Html(render_layout(
        "Scan",
        "Scan",
        r#"
    .grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(320px, 1fr)); gap: 14px; }
    .card { background: var(--card); border: 1px solid rgba(255,255,255,0.06); border-radius: 14px; padding: 14px 16px; box-shadow: 0 10px 30px rgba(0,0,0,0.3); cursor: pointer; transition: border-color .2s ease; }
    .card:hover { border-color: rgba(34,211,238,0.3); }
    .card.active { border-color: var(--accent); background: rgba(34,211,238,0.03); }
    .meta { display: flex; align-items: center; gap: 8px; margin-bottom: 6px; color: var(--muted); font-size: 12px; }
    .title { font-weight: 700; margin: 0 0 6px; font-size: 15px; }
    .sev { padding: 4px 10px; border-radius: 10px; font-weight: 700; font-size: 12px; }
    .sev.High { background: rgba(239,68,68,0.12); color: var(--high); }
    .sev.Medium { background: rgba(245,158,11,0.12); color: var(--med); }
    .sev.Low { background: rgba(34,197,94,0.12); color: var(--low); }
    .filters { display: flex; gap: 10px; align-items: center; flex-wrap: wrap; }
    .detail h3 { margin: 0 0 8px; }
    .detail .section { margin-bottom: 15px; }
    pre { margin: 0; white-space: pre-wrap; word-break: break-word; font-size: 12px; line-height: 1.5; color: #cbd5e1; background: rgba(0,0,0,0.2); padding: 8px; border-radius: 6px; }
    .empty { color: var(--muted); text-align: center; padding: 20px 0; }
    .actions { display: flex; gap: 8px; margin-bottom: 12px; }
    body main { display: grid; grid-template-columns: 3fr 1.2fr; gap: 24px; align-items: start; max-width: 1600px; }
    @media (max-width: 1000px) { body main { grid-template-columns: 1fr; } }
        "#,
        r##"
      <section>
        <div class="panel" style="margin-bottom:16px;">
          <div class="filters">
            <input id="auth" placeholder="auth token" class="form-input" style="width:120px;" />
            <select id="view">
              <option value="latest">View: Latest run</option>
              <option value="history">View: All History</option>
              <option value="compare">View: Compare Runs</option>
            </select>
            <select id="sev">
              <option value="">Filter: Any Severity</option>
              <option value="high">High</option>
              <option value="medium">Medium</option>
              <option value="low">Low</option>
            </select>
            <select id="sort">
              <option value="sev_asc">Sort: Severity (High→Low)</option>
              <option value="sev_desc">Sort: Severity (Low→High)</option>
              <option value="file">Sort: File</option>
              <option value="newest">Sort: Newest</option>
            </select>
            <input id="pathFilter" placeholder="Path contains" style="width:140px;" />
            <input id="qFilter" placeholder="Search..." style="width:140px;" />
            <button class="btn" id="refresh">Refresh</button>
          </div>
          <div class="actions" style="margin-top:8px; display:flex; gap:8px; align-items:center;">
             <span class="muted" style="font-size:12px;">Export:</span>
             <button class="btn outline" style="padding:4px 8px; font-size:12px;" onclick="exportJSON()">JSON</button>
             <button class="btn outline" style="padding:4px 8px; font-size:12px;" onclick="exportMarkdown()">Markdown</button>
          </div>
          <div id="run-bar" style="margin-top:12px; padding-top:12px; border-top:1px solid var(--border); display:none; align-items:center; gap:16px; font-size:13px;">
             <div style="display:flex; align-items:center; gap:6px;">
                <span class="muted">Run:</span>
                <select id="run-select" style="min-width:240px; background:rgba(0,0,0,0.2);"></select>
             </div>
             <div id="run-meta-info" style="display:flex; gap:16px; color:var(--text); align-items:center;"></div>
          </div>
          <div id="compare-bar" style="margin-top:12px; padding-top:12px; border-top:1px solid var(--border); display:none; align-items:center; gap:16px; font-size:13px;">
             <div style="display:flex; align-items:center; gap:6px;">
                <span class="muted">Base:</span>
                <select id="base-run" style="min-width:200px; background:rgba(0,0,0,0.2);"></select>
             </div>
             <div style="display:flex; align-items:center; gap:6px;">
                <span class="muted">Head:</span>
                <select id="head-run" style="min-width:200px; background:rgba(0,0,0,0.2);"></select>
             </div>
             <button class="btn" id="do-compare">Compare</button>
             <select id="diff-filter" style="background:rgba(0,0,0,0.2); font-size:12px;">
               <option value="">All Changes</option>
               <option value="new">✨ New Only</option>
               <option value="fixed">✅ Fixed Only</option>
               <option value="existing">⚠️ Existing Only</option>
             </select>
             <div id="compare-meta" style="color:var(--text);"></div>
          </div>
        </div>
        <div id="list" class="grid"></div>
        <div id="empty" class="empty" style="display:none;">暂无数据</div>
      </section>
      
      <aside class="panel detail" id="detail">
        <div class="filters" style="justify-content:space-between; margin-bottom:12px;">
          <h3 style="margin:0;">详情</h3>
          <button class="btn" id="aiFix">AI 修复建议</button>
        </div>
        <div class="actions" style="flex-wrap:wrap; gap:8px;">
            <button class="btn outline" onclick="copy('loc')">Copy Loc</button>
            <button class="btn outline" onclick="copy('remed')">Copy Fix</button>
            <button class="btn outline" onclick="copy('prompt')">Copy Prompt</button>
            <button class="btn outline" onclick="generateIgnore()">Ignore Rule</button>
        </div>
        <div class="actions" style="margin-bottom:12px; display:flex; gap:8px; align-items:center;">
            <span class="muted" style="font-size:12px">Status:</span>
            <select id="disposition" class="form-input" style="padding:4px; font-size:12px;" onchange="updateDisposition(this.value)">
                <option value="Open">Open</option>
                <option value="False Positive">False Positive</option>
                <option value="Accepted Risk">Accepted Risk</option>
            </select>
        </div>
        <div id="detail-body" class="muted section">点击左侧卡片查看详情</div>
        <div class="section">
          <div class="muted" style="margin-bottom:6px;">Code snippet</div>
          <pre id="code-snippet">N/A</pre>
        </div>
        <div class="section">
          <div class="muted" style="margin-bottom:6px;">AI prompt</div>
          <pre id="ai-prompt">点击「AI 修复建议」生成提示词</pre>
        </div>
      </aside>
      
      <div id="toast" class="toast">Connected to /scan/events</div>
      
      <script>
            const toast = document.getElementById('toast');
            const list = document.getElementById('list');
            const detail = document.getElementById('detail-body');
            const authEl = document.getElementById('auth');
            const viewEl = document.getElementById('view');
            const runSelectEl = document.getElementById('run-select');
            const runBarEl = document.getElementById('run-bar');
            const runMetaEl = document.getElementById('run-meta-info');
            const compareBarEl = document.getElementById('compare-bar');
            const baseRunEl = document.getElementById('base-run');
            const headRunEl = document.getElementById('head-run');
            const compareBtn = document.getElementById('do-compare');
            const diffFilterEl = document.getElementById('diff-filter');
            const compareMetaEl = document.getElementById('compare-meta');
            const sevEl = document.getElementById('sev');
            const sortEl = document.getElementById('sort');
            const pathEl = document.getElementById('pathFilter');
            const qEl = document.getElementById('qFilter');
            const aiBtn = document.getElementById('aiFix');
            const snippetEl = document.getElementById('code-snippet');
            const aiPromptEl = document.getElementById('ai-prompt');
            const dispositionEl = document.getElementById('disposition');
            const empty = document.getElementById('empty');
            const state = { data: [], filtered: [], selected: null, runs: [] };

            document.getElementById('refresh').onclick = loadResults;
            viewEl.onchange = () => { syncState(); onViewChanged(); };
            runSelectEl.onchange = () => {
                syncState();
                const id = (runSelectEl.value || '').trim();
                if (id) loadSpecificRun(id);
                else loadResults();
            };
            sevEl.onchange = () => { syncState(); applyFilters(); };
            sortEl.onchange = () => { syncState(); applyFilters(); };
            pathEl.oninput = debounce(() => { syncState(); applyFilters(); }, 200);
            qEl.oninput = debounce(() => { syncState(); applyFilters(); }, 200);
            diffFilterEl.onchange = () => { syncState(); applyFilters(); };
            authEl.onchange = () => {
                const token = (authEl.value || '').trim();
                if (token) {
                    document.cookie = `gitai_token=${token}; path=/; max-age=31536000; SameSite=Strict`;
                } else {
                    document.cookie = `gitai_token=; path=/; max-age=0; SameSite=Strict`;
                }
                syncState();
                onViewChanged();
            };
            aiBtn.onclick = suggestFix;

            // Load state from URL or LocalStorage
            loadState();
        
            connectSSE();
            onViewChanged(); // Loads results

            function esc(s) {
                return (s || '')
                    .toString()
                    .replace(/&/g, '&amp;')
                    .replace(/</g, '&lt;')
                    .replace(/>/g, '&gt;')
                    .replace(/"/g, '&quot;')
                    .replace(/'/g, '&#39;');
            }

            function normalizeSeverity(sev) {
                const s = (sev || '').toString().trim().toLowerCase();
                if (s === 'critical') return 'Critical';
                if (s === 'high') return 'High';
                if (s === 'medium') return 'Medium';
                if (s === 'low') return 'Low';
                return 'Info';
            }

            function loadState() {
                const p = new URLSearchParams(location.search);
                const local = JSON.parse(localStorage.getItem('gitai_scan_state') || '{}');
                
                // Auth: URL -> Cookie -> Local
                let token = p.get('auth');
                if (token) {
                     document.cookie = `gitai_token=${token}; path=/; max-age=31536000; SameSite=Strict`;
                     // Clean URL
                     p.delete('auth');
                     const newUrl = location.pathname + (p.toString() ? '?' + p.toString() : '');
                     history.replaceState({}, '', newUrl);
                } else {
                     const match = document.cookie.match(/(^|;)\s*gitai_token=([^;]+)/);
                     if (match) token = match[2];
                     else token = local.auth || '';
                }
                authEl.value = token;

                viewEl.value = p.get('view') || local.view || 'latest';
                sevEl.value = p.get('sev') || local.sev || '';
                sortEl.value = p.get('sort') || local.sort || 'sev_asc';
                pathEl.value = p.get('path') || local.path || '';
                qEl.value = p.get('q') || local.q || '';
                
                if (p.get('run')) state.currentRunId = p.get('run');
            }

            function syncState() {
                const s = {
                    auth: authEl.value,
                    view: viewEl.value,
                    sev: sevEl.value,
                    sort: sortEl.value,
                    path: pathEl.value,
                    q: qEl.value
                };
                localStorage.setItem('gitai_scan_state', JSON.stringify(s));
                
                const url = new URL(location);
                Object.entries(s).forEach(([k, v]) => {
                    if (k === 'auth') return; // Secure: Don't put auth in URL
                    if(v) url.searchParams.set(k, v);
                    else url.searchParams.delete(k);
                });
                if (viewEl.value === 'latest' && runSelectEl.value) {
                    url.searchParams.set('run', runSelectEl.value);
                } else {
                    url.searchParams.delete('run');
                }
                history.replaceState({}, '', url);
            }

            function connectSSE() {
              const evtSource = new EventSource('/scan/events');
              evtSource.onmessage = (e) => {
                if (viewEl.value !== 'latest') return;
                // Auto refresh if viewing latest
                if (runSelectEl.value && state.runs.length && runSelectEl.value !== state.runs[0]?.scan_id) return;
                loadResults();
                ping('Updated results');
              };
              evtSource.onerror = () => { console.warn('SSE connection lost'); };
            }

            async function onViewChanged() {
              const mode = viewEl.value;
              syncState();
              
              runBarEl.style.display = 'none';
              compareBarEl.style.display = 'none';
              
              if (mode === 'latest') {
                runBarEl.style.display = 'flex';
                await loadRuns();
                if (state.currentRunId) {
                    runSelectEl.value = state.currentRunId;
                    loadSpecificRun(state.currentRunId);
                    state.currentRunId = null;
                } else {
                    loadResults();
                }
              } else if (mode === 'compare') {
                compareBarEl.style.display = 'flex';
                await loadRuns();
                if (state.runs.length >= 2) {
                   if (!baseRunEl.value) baseRunEl.value = state.runs[1].scan_id;
                   if (!headRunEl.value) headRunEl.value = state.runs[0].scan_id;
                }
                state.data = []; // Clear until compare clicked
                render([]);
              } else {
                loadHistory();
              }
            }

            async function loadRuns() {
              const params = new URLSearchParams({limit: '20'});
              if (authEl.value) params.set('auth', authEl.value);
              try {
                  const res = await fetch('/scan/runs?' + params.toString());
                  const json = await res.json().catch(() => ({}));
                  if (!res.ok) {
                      const msg = (json && json.error) ? json.error : (res.statusText || 'request failed');
                      if (res.status === 401) throw new Error('Unauthorized: set auth token');
                      throw new Error(msg);
                  }
                  state.runs = json.items || [];
                  
                  const fill = (sel) => {
                      const val = sel.value;
                      sel.innerHTML = '';
                      state.runs.forEach(r => {
                          const opt = document.createElement('option');
                          opt.value = r.scan_id;
                          opt.textContent = `${new Date(r.ts_ms).toLocaleString()} (${r.scan_id})`;
                          sel.appendChild(opt);
                      });
                      if(val && state.runs.find(r => r.scan_id === val)) sel.value = val;
                  };
                  
                  fill(runSelectEl);
                  fill(baseRunEl);
                  fill(headRunEl);
                  if (!state.runs.length) ping('No runs yet (check SCAN_WEBHOOK_URL/SCAN_INGEST_TOKEN)');
              } catch(e) {
                  console.error(e);
                  ping(String(e && e.message ? e.message : e || 'Load runs failed'));
              }
            }

            async function loadSpecificRun(scanId) {
                if (!scanId) return;
                const params = new URLSearchParams({scan_id: scanId});
                if (authEl.value) params.set('auth', authEl.value);
                state.runInfo = null;
                
                try {
                    const res = await fetch('/scan/run?' + params.toString());
                    const json = await res.json().catch(() => ({}));
                    if (!res.ok) {
                        const msg = (json && json.error) ? json.error : (res.statusText || 'request failed');
                        if (res.status === 401) throw new Error('Unauthorized: set auth token');
                        throw new Error(msg);
                    }
                    
                    state.data = json.findings || [];
                    ping(`Loaded run ${scanId}`);
                    applyFilters();

                    const summary = {
                        scan_id: scanId,
                        engine: json.engine,
                        used_fallback: json.used_fallback,
                        msg: json.fallback_reason,
                        warnings: json.warnings || [],
                        suppressed: json.suppressed || [],
                        // Timestamp not in envelope, try to find in runs
                        ts_ms: state.runs.find(r => r.scan_id == scanId)?.ts_ms || 0
                    };
                    state.runInfo = summary;
                    updateRunMeta(summary);
                    
                } catch(e) {
                    ping(String(e && e.message ? e.message : e || 'Failed to load run'));
                }
            }

            async function loadResults() {
              const params = new URLSearchParams();
              if (authEl.value) params.set('auth', authEl.value);
              // Load all results (set a high limit to avoid pagination issues)
              params.set('limit', '10000');
              state.runInfo = null;

              try {
                  const res = await fetch('/scan/results?' + params.toString());
                  const json = await res.json().catch(() => ({}));
                  if (!res.ok) {
                      const msg = (json && json.error) ? json.error : (res.statusText || 'request failed');
                      if (res.status === 401) throw new Error('Unauthorized: set auth token');
                      throw new Error(msg);
                  }
                  state.data = json.items || [];
                  applyFilters();
                  
                  if (json.run_info) {
                      const runInfo = {
                          scan_id: json.run_info.scan_id,
                          engine: json.run_info.engine,
                          used_fallback: json.run_info.used_fallback,
                          msg: json.run_info.msg,
                          warnings: json.run_info.warnings || [],
                          suppressed: json.run_info.suppressed || [],
                          ts_ms: json.run_info.ts_ms
                      };
                      state.runInfo = runInfo;
                      updateRunMeta(runInfo);
                      if(runSelectEl.options.length === 0) {
                          const opt = document.createElement('option');
                          opt.value = json.run_info.scan_id;
                          opt.textContent = `${new Date(json.run_info.ts_ms).toLocaleString()} (Latest)`;
                          runSelectEl.appendChild(opt);
                      }
                      runSelectEl.value = json.run_info.scan_id; 
                  }
                  if (!json.run_info && state.data.length === 0) {
                      updateRunMeta({engine:'', used_fallback:false, msg:'', ts_ms:0});
                      ping('No results yet (trigger scan_opengrep webhook)');
                  } else {
                      ping('Loaded latest run');
                  }
              } catch(e) {
                  ping(String(e && e.message ? e.message : e || 'Load failed'));
              }
            }
            
            async function loadHistory() {
                 const params = new URLSearchParams({limit: '500'});
                 if (authEl.value) params.set('auth', authEl.value);
                 state.runInfo = null;
                 try {
                     const res = await fetch('/scan/history?' + params.toString());
                     const json = await res.json().catch(() => ({}));
                     if (!res.ok) {
                         const msg = (json && json.error) ? json.error : (res.statusText || 'request failed');
                         if (res.status === 401) throw new Error('Unauthorized: set auth token');
                         throw new Error(msg);
                     }
                     // Keep records
                     state.data = json.items || [];
                     applyFilters();
                     ping('Loaded full history');
                 } catch(e) { ping(String(e && e.message ? e.message : e || 'Load history failed')); }
            }

            function updateRunMeta(info) {
                if (!info) {
                    runMetaEl.innerHTML = '';
                    return;
                }
                const engine = esc(info.engine || 'unknown');
                const fallbackMsg = info.msg ? (': ' + esc(info.msg)) : '';
                const warn = info.used_fallback
                    ? `<span style="color:var(--med)">⚠️ Fallback used${fallbackMsg}</span>`
                    : '';
                
                // Warnings display
                let warningsHtml = '';
                if (info.warnings && info.warnings.length > 0) {
                    warningsHtml = `<span style="color:var(--med)" title="${esc(info.warnings.join('; '))}">⚠️ ${info.warnings.length} warnings</span>`;
                }
                
                // Suppressed display
                let suppressedHtml = '';
                const suppressedCount = info.suppressed ? info.suppressed.length : 0;
                if (suppressedCount > 0) {
                    suppressedHtml = `<span style="color:var(--muted)">🚫 ${suppressedCount} suppressed</span>`;
                }
                
                runMetaEl.innerHTML = `
                    <span class="pill" style="color:var(--text); background:rgba(255,255,255,0.1)">${engine}</span>
                    ${warn}
                    ${warningsHtml}
                    ${suppressedHtml}
                    <span class="muted">${state.data.length} findings</span>
                `;
            }

            function applyFilters() {
              const sev = sevEl.value.toLowerCase();
              const path = pathEl.value.toLowerCase();
              const q = qEl.value.toLowerCase();
              const sort = sortEl.value;
              const diffFilter = diffFilterEl ? diffFilterEl.value : '';

              state.filtered = state.data.filter(item => {
                const f = unwrap(item);
                // Severity filter
                const sevOk = !sev || (f.severity || '').toLowerCase() === sev;
                // Path filter
                const pathOk = !path || (f.location && f.location.file || '').toLowerCase().includes(path);
                // Text search
                const text = `${f.title||''} ${f.description||''} ${f.id||''}`.toLowerCase();
                const qOk = !q || text.includes(q);
                // Diff type filter (only in compare mode)
                let diffOk = true;
                if (diffFilter && item.diff) {
                    diffOk = item.diff === diffFilter;
                } else if (diffFilter) {
                    diffOk = false;
                }
                return sevOk && pathOk && qOk && diffOk;
              });

              // Sorting
              state.filtered.sort((a, b) => {
                  const fa = unwrap(a), fb = unwrap(b);
                  switch(sort) {
                      case 'sev_asc': return severityRank(fa.severity) - severityRank(fb.severity);
                      case 'sev_desc': return severityRank(fb.severity) - severityRank(fa.severity);
                      case 'file': return (fa.location?.file||'').localeCompare(fb.location?.file||'');
                      case 'newest': return (b.ts_ms||0) - (a.ts_ms||0);
                      case 'oldest': return (a.ts_ms||0) - (b.ts_ms||0);
                      default: return 0;
                  }
              });

              render(state.filtered);
            }
            
            compareBtn.onclick = async () => {
                const baseId = baseRunEl.value;
                const headId = headRunEl.value;
                if(!baseId || !headId) return;
                
                compareMetaEl.textContent = 'Comparing...';
                try {
                    const fetchRun = async (id) => {
                        const res = await fetch(`/scan/run?scan_id=${id}` + (authEl.value ? `&auth=${authEl.value}` : ''));
                        const json = await res.json();
                        return json.findings || [];
                    };
                    
                    const [baseFindings, headFindings] = await Promise.all([fetchRun(baseId), fetchRun(headId)]);
                    const keyOf = (f) => `${f.id || ''}::${f.location?.file || ''}::${f.location?.line || 0}`;
                    const baseMap = new Map(baseFindings.map(f => [keyOf(f), f]));
                    const headMap = new Map(headFindings.map(f => [keyOf(f), f]));
                    
                    const diffItems = [];
                    // Fixed
                    for (const [k, f] of baseMap) {
                        if (!headMap.has(k)) diffItems.push({ finding: f, diff: 'fixed', scan_id: baseId });
                    }
                    // New & Existing
                    for (const [k, f] of headMap) {
                        if (baseMap.has(k)) {
                             diffItems.push({ finding: f, diff: 'existing', scan_id: headId });
                        } else {
                             diffItems.push({ finding: f, diff: 'new', scan_id: headId });
                        }
                    }
                    
                    state.data = diffItems;
                    applyFilters();
                    
                    const fixed = diffItems.filter(i=>i.diff==='fixed').length;
                    const neew = diffItems.filter(i=>i.diff==='new').length; 
                    const exist = diffItems.filter(i=>i.diff==='existing').length;
                    
                    compareMetaEl.innerHTML = `
                        <span style="color:var(--low)">✅ Fixed: ${fixed}</span>
                        <span style="color:var(--high)">✨ New: ${neew}</span>
                        <span style="color:var(--med)">⚠️ Existing: ${exist}</span>
                    `;
                } catch(e) {
                     compareMetaEl.textContent = 'Error: ' + e.message;
                     console.error(e);
                }
            };
            
            function severityRank(s) {
                s = (s||'').toLowerCase();
                if (s==='critical') return 0;
                if (s==='high') return 1;
                if (s==='medium') return 2;
                if (s==='low') return 3;
                return 4;
            }

            function render(items) {
              list.innerHTML = '';
              empty.style.display = items.length ? 'none' : 'block';
              if (!items.length) {
                detail.innerHTML = '<span class="muted">无匹配结果</span>';
                return;
              }
              
              const diffGroup = (item) => {
                  if (item.diff === 'new') return '✨ New';
                  if (item.diff === 'fixed') return '✅ Fixed';
                  if (item.diff === 'existing') return '⚠️ Existing';
                  return null;
              };
              
              let lastGroup = null;
              
              items.forEach(item => {
                const group = diffGroup(item);
                if (group && group !== lastGroup) {
                    const h = document.createElement('div');
                    h.className = 'muted';
                    h.style.margin = '10px 0 6px 0';
                    h.style.fontSize = '12px';
                    h.style.borderBottom = '1px solid rgba(255,255,255,0.1)';
                    h.textContent = group;
                    list.appendChild(h);
                    lastGroup = group;
                }
              
                const f = unwrap(item);
                const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
                const card = document.createElement('div');
                const sev = normalizeSeverity(f.severity);
                const status = getDisposition(f);
                const resolved = status !== 'Open';
                
                card.className = `card ${state.selected === item ? 'active' : ''}`;
                if (resolved) {
                    card.style.opacity = '0.6';
                    card.style.textDecoration = 'line-through';
                }
                card.innerHTML = `
                  <div class="meta"><span class="sev ${sev}">${esc(sev)}</span><span>${esc(loc)}</span></div>
                  <p class="title">${esc(f.title || f.id)}</p>
                  <div class="muted" style="white-space:nowrap; overflow:hidden; text-overflow:ellipsis;">${esc(f.description || '')}</div>
                `;
                card.onclick = () => showDetail(item);
                list.appendChild(card);
              });
              
              const current = state.selected;
              if (items.length && (!current || !items.includes(current))) {
                  showDetail(items[0]);
              }
            }

            function showDetail(item) {
                const f = unwrap(item);
                const loc = f.location ? `${f.location.file}:${f.location.line}` : '';
                
                let ts = item.ts_ms;
                let runId = item.scan_id;
                if (!ts && state.runInfo) ts = state.runInfo.ts_ms;
                if (!runId && state.runInfo) runId = state.runInfo.scan_id;
                
                const stamp = ts ? new Date(ts).toLocaleString() : '';
                const sev = normalizeSeverity(f.severity);
                
                
                state.selected = item;
                dispositionEl.value = getDisposition(f);
                
                Array.from(list.children).forEach((el, idx) => {
                   el.classList.toggle('active', state.filtered[idx] === item);
                });
  
                snippetEl.textContent = 'N/A';
                aiPromptEl.textContent = '点击「AI 修复建议」生成提示词';
                detail.innerHTML = `
                  <div class="section"><strong>${esc(f.title || f.id)}</strong></div>
                  <div class="section muted">${esc(loc)}</div>
                  ${runId ? `<div class="section muted">Run: ${esc(runId)}</div>` : ''}
                  ${stamp ? `<div class="section muted">Seen: ${esc(stamp)}</div>` : ''}
                  <div class="section">${esc(f.description || 'No description')}</div>
                  <div class="section"><span class="muted">Remediation:</span><br>${esc(f.remediation || 'N/A')}</div>
                  <div class="section muted">Severity: ${esc(sev)}</div>
                `;
            }

            window.exportJSON = function() {
                const data = state.filtered.map(item => unwrap(item));
                downloadFile('scan_results.json', JSON.stringify(data, null, 2));
            };

            window.exportMarkdown = function() {
                let md = '| ID | Severity | File | Line | Title |\n|---|---|---|---|---|\n';
                state.filtered.forEach(item => {
                    const f = unwrap(item);
                    const file = f.location ? f.location.file : '';
                    const line = f.location ? f.location.line : '';
                    md += `| ${f.id} | ${f.severity} | ${file} | ${line} | ${f.title} |\n`;
                });
                downloadFile('scan_results.md', md);
            };

            function downloadFile(name, content) {
                const blob = new Blob([content], {type: 'text/plain'});
                const a = document.createElement('a');
                a.href = URL.createObjectURL(blob);
                a.download = name;
                a.click();
            }
            
            window.generateIgnore = function() {
                if (!state.selected) return;
                const f = unwrap(state.selected);
                const rule = `# Check: ${f.id}\n# Reason: False positive or accepted risk\n${f.location?.file || '*'}`;
                navigator.clipboard.writeText(rule).then(() => ping('Ignore rule copied!'));
            };
            
            window.updateDisposition = function(status) {
                if (!state.selected) return;
                const f = unwrap(state.selected);
                const key = getDispositionKey(f);
                const dispositions = JSON.parse(localStorage.getItem('gitai_dispositions') || '{}');
                dispositions[key] = status;
                localStorage.setItem('gitai_dispositions', JSON.stringify(dispositions));
                ping(`Marked as ${status}`);
                render(state.filtered); // Refresh UI
            };
            
            function getDispositionKey(f) {
                // Ideally fingerprint, fallback to ID + Location
                return f.id + '|' + (f.location ? f.location.file + ':' + f.location.line : '');
            }
            
            function getDisposition(f) {
                 const dispositions = JSON.parse(localStorage.getItem('gitai_dispositions') || '{}');
                 return dispositions[getDispositionKey(f)] || 'Open';
            }

            window.copy = function(type) {
                if (!state.selected) return;
                const f = unwrap(state.selected);
                let text = '';
                switch(type) {
                    case 'loc': text = `${f.location?.file}:${f.location?.line}`; break;
                    case 'remed': text = f.remediation || ''; break;
                    case 'prompt':
                        // Try to get from aiPromptEl first if generated
                        const content = aiPromptEl.textContent;
                        if(content && !content.includes('点击')) text = content;
                        else text = `Explain vulnerability ${f.id} in ${f.location?.file} line ${f.location?.line}`;
                        break;
                }
                if(text) navigator.clipboard.writeText(text).then(() => ping('Copied!'));
            };

            // Keyboard navigation support
            document.addEventListener('keydown', (e) => {
                // Don't interfere with input fields
                if (e.target.tagName === 'INPUT' || e.target.tagName === 'TEXTAREA' || e.target.tagName === 'SELECT') return;

                const items = state.filtered;
                if (items.length === 0) return;

                const currentIndex = items.indexOf(state.selected);

                switch(e.key) {
                    case 'ArrowUp':
                        e.preventDefault();
                        if (currentIndex > 0) {
                            showDetail(items[currentIndex - 1]);
                        }
                        break;
                    case 'ArrowDown':
                        e.preventDefault();
                        if (currentIndex < items.length - 1) {
                            showDetail(items[currentIndex + 1]);
                        }
                        break;
                    case 'Home':
                        e.preventDefault();
                        showDetail(items[0]);
                        break;
                    case 'End':
                        e.preventDefault();
                        showDetail(items[items.length - 1]);
                        break;
                    case '/':
                        e.preventDefault();
                        qEl.focus();
                        break;
                    case 'f':
                        e.preventDefault();
                        pathEl.focus();
                        break;
                }
            });

            async function suggestFix() { // ... same ... 
              // (keeping logic same, just re-declaring for completeness if I replace whole block)
              if (!state.selected) { ping('No selection'); return; }
              const vuln = unwrap(state.selected);
              const auth = (authEl.value || '').trim();
              const url = auth ? `/scan/suggest_fix?auth=${encodeURIComponent(auth)}` : '/scan/suggest_fix';
              aiPromptEl.textContent = 'Loading...';
              snippetEl.textContent = 'Loading...';
              try {
                const res = await fetch(url, {
                  method: 'POST',
                  headers: { 'content-type': 'application/json' },
                  body: JSON.stringify({ vulnerability: vuln, context_lines: 4 }),
                });
                const json = await res.json();
                if (!res.ok) throw new Error(json.error || res.statusText);
                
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

            // Keyboard navigation
            document.addEventListener('keydown', (e) => {
                // Only handle keyboard nav when dashboard is visible
                if (viewEl.value === 'compare') return;

                const filtered = state.filtered;
                if (filtered.length === 0) return;

                // Find current selection index
                let currentIndex = filtered.findIndex(item => item === state.selected);
                if (currentIndex === -1 && filtered.length > 0) {
                    currentIndex = 0;
                }

                switch(e.key) {
                    case 'ArrowDown':
                        e.preventDefault();
                        if (currentIndex < filtered.length - 1) {
                            currentIndex++;
                            showDetail(filtered[currentIndex]);
                            // Scroll into view
                            setTimeout(() => {
                                const cards = list.querySelectorAll('.card');
                                if (cards[currentIndex]) {
                                    cards[currentIndex].scrollIntoView({ block: 'nearest', behavior: 'smooth' });
                                }
                            }, 50);
                        }
                        break;
                    case 'ArrowUp':
                        e.preventDefault();
                        if (currentIndex > 0) {
                            currentIndex--;
                            showDetail(filtered[currentIndex]);
                            setTimeout(() => {
                                const cards = list.querySelectorAll('.card');
                                if (cards[currentIndex]) {
                                    cards[currentIndex].scrollIntoView({ block: 'nearest', behavior: 'smooth' });
                                }
                            }, 50);
                        }
                        break;
                    case 'ArrowRight':
                        e.preventDefault();
                        // Focus on detail panel
                        const detailPanel = document.getElementById('detail');
                        if (detailPanel) {
                            detailPanel.focus();
                        }
                        break;
                    case 'ArrowLeft':
                        e.preventDefault();
                        // Focus on first input
                        if (qEl) {
                            qEl.focus();
                        }
                        break;
                    case 'Enter':
                        e.preventDefault();
                        // Copy location of current selected item
                        if (state.selected) {
                            const f = unwrap(state.selected);
                            const text = f.location ? `${f.location.file}:${f.location.line}` : '';
                            if (text) {
                                navigator.clipboard.writeText(text).then(() => ping('Copied location!'));
                            }
                        }
                        break;
                    case 'Escape':
                        e.preventDefault();
                        // Clear selection
                        state.selected = null;
                        detail.innerHTML = '<div class="section muted">点击左侧卡片查看详情</div>';
                        render(filtered);
                        break;
                    case '/':
                    case 'f':
                        if (!e.ctrlKey && !e.metaKey) {
                            e.preventDefault();
                            if (qEl) qEl.focus();
                        }
                        break;
                }
            });
      </script>
        "##,
    ))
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

async fn console_home() -> Html<String> {
    let content = r#"
    <div style="display: grid; grid-template-columns: repeat(auto-fit, minmax(300px, 1fr)); gap: 24px;">
        <div class="panel">
            <div style="display:flex; justify-content:space-between; align-items:center; margin-bottom:12px;">
                <h3>Scan Dashboard</h3>
                <span class="pill">/scan</span>
            </div>
            <p class="muted" style="margin-bottom:20px;">View live scan results, analyze findings, and get AI-powered remediation.</p>
            <a href="/scan/dashboard" class="btn">Open Scan</a>
        </div>
        <div class="panel">
            <div style="display:flex; justify-content:space-between; align-items:center; margin-bottom:12px;">
                <h3>Guard Dashboard</h3>
                <span class="pill">/guard</span>
            </div>
            <p class="muted" style="margin-bottom:20px;">Check CI/CD guard reports, enforcement status, and policy violations.</p>
            <a href="/guard/dashboard" class="btn">Open Guard</a>
        </div>
        <div class="panel">
            <div style="display:flex; justify-content:space-between; align-items:center; margin-bottom:12px;">
                <h3>Architecture Graph</h3>
                <span class="pill">/arch</span>
            </div>
            <p class="muted" style="margin-bottom:20px;">Visualize code dependencies and architecture with interactive graphs.</p>
            <a href="/arch/dashboard" class="btn">Open Arch</a>
        </div>
    </div>
    "#;
    Html(render_layout("Home", "Home", "", content))
}

fn render_layout(title: &str, active_tab: &str, extra_css: &str, content: &str) -> String {
    let nav_items = [
        ("Home", "/"),
        ("Scan", "/scan/dashboard"),
        ("Guard", "/guard/dashboard"),
        ("Arch", "/arch/dashboard"),
    ];

    let mut nav_html = String::new();
    for (name, path) in nav_items {
        let active_class = if active_tab == name { "active" } else { "" };
        nav_html.push_str(&format!(
            r#"<a href="{}" class="nav-item {}">{}</a>"#,
            path, active_class, name
        ));
    }

    format!(
        r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="UTF-8">
  <title>{} - GitAI Console</title>
  <style>
    :root {{
      color-scheme: dark;
      --bg: #0f172a;
      --card: #111827;
      --text: #e5e7eb;
      --muted: #94a3b8;
      --accent: #22d3ee;
      --accent-hover: rgba(34, 211, 238, 0.1);
      --border: rgba(255, 255, 255, 0.08);
      --high: #ef4444;
      --med: #f59e0b;
      --low: #22c55e;
    }}
    body {{ margin: 0; font-family: "Inter", system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); }}
    header {{
      height: 60px; padding: 0 24px; display: flex; align-items: center; justify-content: space-between;
      background: rgba(15, 23, 42, 0.8); backdrop-filter: blur(8px);
      border-bottom: 1px solid var(--border); position: sticky; top: 0; z-index: 10;
    }}
    .brand {{ font-weight: 700; font-size: 18px; color: #fff; text-decoration: none; display: flex; align-items: center; gap: 8px; }}
    .nav {{ display: flex; gap: 4px; }}
    .nav-item {{
      padding: 8px 16px; border-radius: 6px; color: var(--muted); text-decoration: none; font-size: 14px; font-weight: 500; transition: all 0.2s;
    }}
    .nav-item:hover {{ background: var(--border); color: var(--text); }}
    .nav-item.active {{ background: var(--accent-hover); color: var(--accent); }}
    main {{ padding: 24px; max-width: 1400px; margin: 0 auto; }}

    /* Shared Utilities */
    .panel {{ background: var(--card); border: 1px solid var(--border); border-radius: 12px; padding: 20px; box-shadow: 0 4px 6px -1px rgba(0, 0, 0, 0.1); }}
    .btn {{ display: inline-flex; align-items: center; justify-content: center; gap: 6px; padding: 8px 16px; background: var(--accent); color: #0f172a; border-radius: 8px; font-weight: 700; font-size: 13px; border: none; cursor: pointer; transition: opacity 0.2s; text-decoration: none; }}
    .btn:hover {{ opacity: 0.9; }}
    .muted {{ color: var(--muted); font-size: 13px; }}
    h3 {{ margin: 0 0 8px; font-size: 16px; color: var(--text); }}
    input, select, textarea {{ background: #0b1220; border: 1px solid var(--border); color: var(--text); padding: 8px 12px; border-radius: 8px; outline: none; transition: border-color 0.2s; font-family: inherit; }}
    input:focus, select:focus, textarea:focus {{ border-color: var(--accent); }}

    /* Page Specific Utilities */
    .pill {{ padding: 4px 10px; border-radius: 999px; background: rgba(34,211,238,0.12); color: var(--accent); font-weight: 700; font-size: 11px; text-transform: uppercase; letter-spacing: 0.5px; }}
    .toast {{ position: fixed; bottom: 24px; right: 24px; background: #111827; color: var(--text); padding: 12px 16px; border-radius: 8px; border: 1px solid var(--border); box-shadow: 0 10px 15px -3px rgba(0, 0, 0, 0.5); opacity: 0; transform: translateY(10px); transition: all 0.3s ease; z-index: 50; }}
    .toast.show {{ opacity: 1; transform: translateY(0); }}

    {}
  </style>
</head>
<body>
  <header>
    <a href="/" class="brand">GitAI <span style="font-weight:400; opacity:0.6; font-size: 14px; margin-left: 4px; padding-top: 2px;">Console</span></a>
    <nav class="nav">
        {}
    </nav>
    <div style="width: 80px;"></div>
  </header>
  <main>
    {}
  </main>
</body>
</html>
"#,
        title, extra_css, nav_html, content
    )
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
