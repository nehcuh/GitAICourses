use anyhow::Result;
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use gitai_web::{AppState, ArchStore, GuardStore, ScanStore, router};
use tower::ServiceExt; // for oneshot

fn test_state() -> AppState {
    AppState {
        name: "test".into(),
        version: "0.0.0".into(),
        store: ScanStore::new(),
        guard_store: GuardStore::new(),
        arch_store: Some(ArchStore::new(None)),
        ingest_token: Some("secret123".into()),
        guard_token: Some("secret123".into()),
        arch_token: None,
        // Optional limits
        scan_limit: None,
        arch_limit: None,
        scan_rate_limit: None,
        arch_rate_limit: None,
        scan_timeout_ms: None,
        arch_timeout_ms: None,
        llm_client: None,
    }
}

#[tokio::test]
async fn test_auth_query_param() -> Result<()> {
    let app = router(test_state());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/scan/runs?auth=secret123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn test_auth_cookie() -> Result<()> {
    let app = router(test_state());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/scan/runs")
                .header("Cookie", "gitai_token=secret123")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    Ok(())
}

#[tokio::test]
async fn test_auth_missing() -> Result<()> {
    let app = router(test_state());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/scan/runs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}

#[tokio::test]
async fn test_auth_wrong_cookie() -> Result<()> {
    let app = router(test_state());

    let response = app
        .oneshot(
            Request::builder()
                .uri("/scan/runs")
                .header("Cookie", "gitai_token=wrong")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    Ok(())
}
