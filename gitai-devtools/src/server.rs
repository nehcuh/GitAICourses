use crate::sast::{SastScanRequest, mock_scan};
use crate::story::{DevOpsStory, STORY_STORE};
use axum::{
    Json, Router,
    extract::Path,
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{delete, get, post},
};
use serde_json::json;
use std::net::SocketAddr;
use tracing::info;

#[derive(Debug, Clone, Default)]
pub struct SastServerConfig {
    pub token: Option<String>,
}

#[derive(Clone, Default)]
struct AppState {
    token: Option<String>,
}

pub fn router(config: SastServerConfig) -> Router {
    let state = AppState { token: config.token.filter(|t| !t.trim().is_empty()) };
    Router::new()
        .route("/health", get(health))
        .route("/sast/scan", post(scan))
        .route("/story/{id}", get(get_story))
        .route("/story", get(list_stories))
        .route("/story", post(upsert_story))
        .route("/story/{id}", delete(delete_story))
        .with_state(state)
}

// Story endpoints
async fn get_story(Path(id): Path<String>) -> impl IntoResponse {
    match STORY_STORE.get(&id) {
        Some(story) => Json(json!({ "story": story })).into_response(),
        None => {
            (StatusCode::NOT_FOUND, Json(json!({ "error": "Story not found" }))).into_response()
        }
    }
}

async fn list_stories() -> impl IntoResponse {
    let stories = STORY_STORE.list();
    Json(json!({ "stories": stories, "count": stories.len() }))
}

async fn upsert_story(Json(story): Json<DevOpsStory>) -> impl IntoResponse {
    STORY_STORE.upsert(story.clone());
    Json(json!({ "story": story }))
}

async fn delete_story(Path(id): Path<String>) -> impl IntoResponse {
    Json(json!({ "deleted": id, "success": true }))
}

pub async fn serve(addr: SocketAddr, config: SastServerConfig) -> std::io::Result<()> {
    let listener = tokio::net::TcpListener::bind(addr).await?;
    info!(%addr, "Devtools mock SAST server listening");
    axum::serve(listener, router(config)).await
}

async fn health() -> &'static str {
    "ok"
}

async fn scan(
    State(state): State<AppState>,
    headers: HeaderMap,
    Json(req): Json<SastScanRequest>,
) -> Response {
    if let Some(token) = state.token.as_ref()
        && !verify_token(&headers, token)
    {
        return (StatusCode::UNAUTHORIZED, Json(json!({"error":"unauthorized"}))).into_response();
    }

    let res = mock_scan(&req);
    (StatusCode::OK, Json(res)).into_response()
}

fn verify_token(headers: &HeaderMap, expected: &str) -> bool {
    let expected = expected.trim();
    if expected.is_empty() {
        return true;
    }

    if let Some(value) = headers
        .get(axum::http::header::AUTHORIZATION)
        .and_then(|v| v.to_str().ok())
        && let Some(token) = value
            .strip_prefix("Bearer ")
            .or_else(|| value.strip_prefix("bearer "))
        && token.trim() == expected
    {
        return true;
    }

    if let Some(value) = headers.get("x-sast-token").and_then(|v| v.to_str().ok())
        && value.trim() == expected
    {
        return true;
    }

    false
}
