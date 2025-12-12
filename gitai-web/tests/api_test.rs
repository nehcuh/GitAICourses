use axum::{
    body::{self, Body},
    http::{Request, StatusCode},
};
use gitai_web::{router, AppState};
use tower::ServiceExt;

#[tokio::test]
async fn submit_scan_returns_findings() {
    let state = AppState { name: "gitai-web-test".into(), version: "0.1.0".into() };
    let app = router(state);

    let payload = r#"{"code":"let password = \"123\"; // TODO","path":"src/main.rs"}"#;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/scan/submit")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::ACCEPTED);

    let bytes = body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let arr = body.as_array().unwrap();
    assert!(arr.iter().any(|f| f.get("id") == Some(&"G-002".into()))); // mock finding
}
