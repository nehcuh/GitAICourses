use axum::{
    body::{self, Body},
    http::{Request, StatusCode},
};
use gitai_devtools::{
    sast::{SastScanInput, SastScanRequest},
    server::{SastServerConfig, router},
};
use tower::ServiceExt;

#[tokio::test]
async fn scan_returns_findings() {
    let app = router(SastServerConfig::default());
    let payload = serde_json::to_string(&SastScanRequest::new(vec![SastScanInput {
        path: "src/main.rs".to_string(),
        code: r#"let password = "123"; // TODO"#.to_string(),
    }]))
    .unwrap();

    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/sast/scan")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert_eq!(body.get("engine").and_then(|v| v.as_str()), Some("devtools-mock-sast"));

    let findings = body
        .get("findings")
        .and_then(|v| v.as_array())
        .unwrap()
        .clone();
    assert!(
        findings
            .iter()
            .any(|f| f.get("id") == Some(&"REMOTE-001".into()))
    );
    assert!(
        findings
            .iter()
            .any(|f| f.get("id") == Some(&"REMOTE-002".into()))
    );
}

#[tokio::test]
async fn scan_requires_token_when_configured() {
    let app = router(SastServerConfig { token: Some("secret".to_string()) });
    let payload = serde_json::to_string(&SastScanRequest::new(vec![SastScanInput {
        path: "src/main.rs".to_string(),
        code: "token = 'abc'".to_string(),
    }]))
    .unwrap();

    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/sast/scan")
                .header("content-type", "application/json")
                .body(Body::from(payload.clone()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/sast/scan")
                .header("content-type", "application/json")
                .header("authorization", "Bearer secret")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);
}
