use axum::{
    body::{self, Body},
    http::{Request, StatusCode},
};
use gitai_web::{router, AppState, ScanStore};
use tower::ServiceExt;

#[tokio::test]
async fn submit_scan_returns_findings() {
    let state = AppState {
        name: "gitai-web-test".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
    };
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
    let items = body.as_array().unwrap();
    assert!(items.iter().any(|f| f.get("id") == Some(&"G-002".into()))); // mock finding
}

#[tokio::test]
async fn list_results_respects_paging() {
    let store = ScanStore::default();
    store
        .append(vec![
            gitai_scanner::Vulnerability {
                id: "A".into(),
                severity: gitai_scanner::Severity::Low,
                title: "a".into(),
                description: "a".into(),
                remediation: "a".into(),
                location: gitai_scanner::Location { file: "f".into(), line: 1 },
            },
            gitai_scanner::Vulnerability {
                id: "B".into(),
                severity: gitai_scanner::Severity::Low,
                title: "b".into(),
                description: "b".into(),
                remediation: "b".into(),
                location: gitai_scanner::Location { file: "f".into(), line: 2 },
            },
        ])
        .await;

    let state = AppState { name: "web".into(), version: "0.1.0".into(), store, ingest_token: None };
    let app = router(state);

    let response = app
        .oneshot(Request::builder().uri("/scan/results?offset=1&limit=1").body(Body::empty()).unwrap())
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body::to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let arr = body.get("items").unwrap().as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0].get("id"), Some(&"B".into()));
}
