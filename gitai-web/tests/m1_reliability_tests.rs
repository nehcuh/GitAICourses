use axum::{
    body::{self, Body},
    http::{Request, StatusCode},
};
use gitai_web::{AppState, GuardStore, ScanStore, router};
use tower::ServiceExt;

#[tokio::test]
async fn m1_ingest_envelope_and_retrieve_run() {
    let store = ScanStore::default();
    let state = AppState {
        name: "test-m1".into(),
        version: "0.1.0".into(),
        store,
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

    // 1. Ingest Envelope
    let payload = serde_json::json!({
        "version": "1.0",
        "engine": "test-engine",
        "used_fallback": true,
        "fallback_reason": "testing",
        "remote_used": false,
        "files": ["test.rs"],
        "findings": [
            {
                "id": "T-100",
                "severity": "High",
                "title": "Test Vuln",
                "description": "Integration Test",
                "remediation": "None",
                "location": {"file": "test.rs", "line": 10}
            }
        ],
        "suppressed": [],
        "stats": {"critical":0,"high":1,"medium":0,"low":0,"total":1},
        "scan_id": "scan-m1-test",
        "ts_ms": 1700000000000u64
    })
    .to_string();

    let ingest_res = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/scan/ingest")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ingest_res.status(), StatusCode::ACCEPTED);

    // 2. Get Runs
    let runs_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/scan/runs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(runs_res.status(), StatusCode::OK);

    let runs_bytes = body::to_bytes(runs_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let runs_json: serde_json::Value = serde_json::from_slice(&runs_bytes).unwrap();
    let items = runs_json.get("items").and_then(|v| v.as_array()).unwrap();
    println!("DEBUG: items = {:?}", items);

    let run = items
        .iter()
        .find(|r| r["engine"] == "test-engine")
        .expect("run not found");
    assert_eq!(run["used_fallback"], true);
    let scan_id = run["scan_id"].as_str().unwrap().to_string();

    // 3. Get Specific Run Details
    let run_res = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!("/scan/run?scan_id={}", scan_id))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(run_res.status(), StatusCode::OK);

    let run_bytes = body::to_bytes(run_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let run_json: serde_json::Value = serde_json::from_slice(&run_bytes).unwrap();

    assert_eq!(run_json["engine"], "test-engine");
    assert_eq!(run_json["findings"].as_array().unwrap().len(), 1);
    assert_eq!(run_json["findings"][0]["id"], "T-100");

    // 4. Get Latest Results
    let results_res = app
        .oneshot(
            Request::builder()
                .uri("/scan/results")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(results_res.status(), StatusCode::OK);

    let res_bytes = body::to_bytes(results_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let res_json: serde_json::Value = serde_json::from_slice(&res_bytes).unwrap();

    assert_eq!(res_json["items"].as_array().unwrap().len(), 1);
    // Since parallel tests might run, 'latest' might be different, but in isolation it's this one.
    // We check if THIS run is returned OR if finding exists.
    // Actually, scan store is fresh for each test?
    // YES, `ScanStore::default()` creates new store.
    // So it should be the ONLY run.
    assert_eq!(res_json["run_info"]["scan_id"], scan_id);
}
