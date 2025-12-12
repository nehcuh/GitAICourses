use axum::{
    Json,
    extract::State,
    http::StatusCode,
    response::{IntoResponse, Response},
    routing::{Router, get},
};
use serde::Serialize;
use std::net::SocketAddr;
use tokio::net::TcpListener;
use tracing::{info, instrument};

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
        .with_state(state)
}

#[instrument(skip(state))]
async fn health(State(state): State<AppState>) -> Response {
    let body = HealthResponse { name: &state.name, version: &state.version, status: "ok" };
    (StatusCode::OK, Json(body)).into_response()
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
