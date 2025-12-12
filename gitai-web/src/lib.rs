use axum::{
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{get, post, Router},
    Json,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tracing::{info, instrument};

use gitai_scanner::{MockScanner, OpengrepScanner, Severity, Vulnerability};

#[derive(Clone, Debug)]
pub struct AppState {
    pub name: String,
    pub version: String,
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
async fn list_results() -> Response {
    let results = vec![ScanResult {
        id: "G-001".into(),
        file: "src/main.rs".into(),
        line: 12,
        severity: "High".into(),
        title: "Hardcoded secret (mock)".into(),
    }];
    (StatusCode::OK, Json(results)).into_response()
}

#[derive(Deserialize)]
struct SubmitScanRequest {
    code: String,
    path: Option<String>,
}

#[instrument(skip(req))]
async fn submit_scan(Json(req): Json<SubmitScanRequest>) -> Response {
    let path = req.path.unwrap_or_else(|| "snippet.rs".into());
    let code = req.code;

    let scan = tokio::task::spawn_blocking(move || scan_code(&code, &path)).await;

    match scan {
        Ok(findings) => (StatusCode::ACCEPTED, Json(findings)).into_response(),
        Err(err) => (
            StatusCode::INTERNAL_SERVER_ERROR,
            Json(serde_json::json!({ "error": format!("{err}") })),
        )
            .into_response(),
    }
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
        let state = AppState { name: "gitai-web-test".to_string(), version: "0.1.0".to_string() };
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
