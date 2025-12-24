use axum::{
    body::{self, Body},
    http::{Request, StatusCode},
};
use gitai_core::SCAN_ENVELOPE_VERSION_V1;
use gitai_web::{AppState, ArchStore, GuardStore, ScanStore, router};
use tower::ServiceExt;

#[tokio::test]
async fn submit_scan_returns_findings() {
    // Force fallback regardless of developer machine state (opengrep + rules may exist locally).
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }

    let state = AppState {
        name: "gitai-web-test".into(),
        version: "0.1.0".into(),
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
    assert_eq!(
        body.get("version").and_then(|v| v.as_str()),
        Some(gitai_core::SCAN_ENVELOPE_VERSION_V1)
    );
    let items = body.get("findings").and_then(|v| v.as_array()).unwrap();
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

    let state = AppState {
        name: "web".into(),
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

    let response = app
        .oneshot(
            Request::builder()
                .uri("/scan/results?offset=1&limit=1")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let bytes = body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    let arr = body.get("items").unwrap().as_array().unwrap();
    assert_eq!(arr.len(), 1);
    assert_eq!(arr[0].get("id"), Some(&"B".into()));
    assert_eq!(
        arr[0]
            .get("location")
            .and_then(|v| v.get("line"))
            .and_then(|v| v.as_u64()),
        Some(2)
    );
}

#[tokio::test]
async fn list_results_requires_auth_when_token_set() {
    let store = ScanStore::default();
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store,
        ingest_token: Some("secret".into()),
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

    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/scan/results")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = app
        .oneshot(
            Request::builder()
                .uri("/scan/results?auth=secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);
}

#[tokio::test]
async fn scan_runs_and_history_work() {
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
                severity: gitai_scanner::Severity::High,
                title: "b".into(),
                description: "b".into(),
                remediation: "b".into(),
                location: gitai_scanner::Location { file: "f".into(), line: 2 },
            },
        ])
        .await;

    let state = AppState {
        name: "web".into(),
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
    let runs = runs_json.get("items").and_then(|v| v.as_array()).unwrap();
    assert!(!runs.is_empty());
    let scan_id = runs[0].get("scan_id").and_then(|v| v.as_str()).unwrap();

    let history_res = app
        .oneshot(
            Request::builder()
                .uri(format!("/scan/history?scan_id={scan_id}"))
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(history_res.status(), StatusCode::OK);
    let history_bytes = body::to_bytes(history_res.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let history_json: serde_json::Value = serde_json::from_slice(&history_bytes).unwrap();
    let items = history_json
        .get("items")
        .and_then(|v| v.as_array())
        .unwrap();
    assert!(!items.is_empty());
    assert!(
        items
            .iter()
            .all(|i| i.get("scan_id").and_then(|v| v.as_str()) == Some(scan_id))
    );
    assert!(items[0].get("finding").is_some());
}

#[tokio::test]
async fn scan_runs_and_history_require_auth_when_token_set() {
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: Some("secret".into()),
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

    let unauthorized_runs = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/scan/runs")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized_runs.status(), StatusCode::UNAUTHORIZED);

    let authorized_runs = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/scan/runs?auth=secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized_runs.status(), StatusCode::OK);

    let unauthorized_history = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/scan/history")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized_history.status(), StatusCode::UNAUTHORIZED);

    let authorized_history = app
        .oneshot(
            Request::builder()
                .uri("/scan/history?auth=secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized_history.status(), StatusCode::OK);
}

#[tokio::test]
async fn scan_suggest_fix_returns_prompt() {
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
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

    let payload = r#"{
      "vulnerability": {
        "id":"G-002",
        "severity":"High",
        "title":"Possible secret in code",
        "description":"Detected keyword 'password'",
        "remediation":"Move secrets to env vars",
        "location":{"file":"src/main.rs","line":7}
      },
      "context_lines": 2
    }"#;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/scan/suggest_fix")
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
    let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
    assert!(
        json.get("summary")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("suggest_fix")
    );
    assert!(
        json.get("payload")
            .and_then(|p| p.get("prompt"))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains("Findings")
    );
}

#[tokio::test]
async fn scan_suggest_fix_requires_auth_when_token_set() {
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: Some("secret".into()),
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

    let payload = r#"{
      "vulnerability": {
        "id":"X",
        "severity":"Low",
        "title":"t",
        "description":"d",
        "remediation":"r",
        "location":{"file":"a","line":1}
      }
    }"#;

    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/scan/suggest_fix")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/scan/suggest_fix?auth=secret")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);
}

#[tokio::test]
async fn ingest_scan_requires_token() {
    let store = ScanStore::default();
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store,
        ingest_token: Some("secret".into()),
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

    let payload = r#"{"findings":[{"id":"X","severity":"Low","title":"t","description":"d","remediation":"r","location":{"file":"a","line":1}}]}"#;
    let unauthorized = app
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
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/scan/ingest")
                .header("content-type", "application/json")
                .header("Authorization", "Bearer secret")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn list_results_reads_persisted_file() {
    let path = std::env::temp_dir().join(format!(
        "scan_store_test_{}.jsonl",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));

    let store = ScanStore::with_persistence(Some(path.clone()));
    store
        .append(vec![gitai_scanner::Vulnerability {
            id: "PERSIST".into(),
            severity: gitai_scanner::Severity::Medium,
            title: "persisted".into(),
            description: "persisted".into(),
            remediation: "fix".into(),
            location: gitai_scanner::Location { file: "src/main.rs".into(), line: 7 },
        }])
        .await;

    // 新实例仅依赖持久化文件
    let store_cold = ScanStore::with_persistence(Some(path.clone()));
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: store_cold,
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
                .uri("/scan/results")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let items = json.get("items").and_then(|v| v.as_array()).unwrap();
    assert!(items.iter().any(|i| i.get("id") == Some(&"PERSIST".into())));

    let _ = tokio::fs::remove_file(path).await;
}

#[tokio::test]
async fn arch_graph_persists_edges() {
    let path = std::env::temp_dir().join(format!(
        "arch_store_test_{}.jsonl",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));

    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
        guard_store: GuardStore::default(),
        guard_token: None,
        arch_store: Some(ArchStore::new(Some(path.clone()))),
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

    let payload = r#"{"edges":[{"from":"A","to":"B"},{"from":"B","to":"C"}]}"#;
    let res = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/arch/graph")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(res.status(), StatusCode::OK);

    let persisted = tokio::fs::read_to_string(&path).await.unwrap();
    assert!(
        persisted.contains("\"A\"") && persisted.contains("\"B\"") && persisted.contains("\"C\""),
        "persisted edges should contain saved graph"
    );

    let _ = tokio::fs::remove_file(path).await;
}

#[tokio::test]
async fn arch_graph_requires_auth_when_token_set() {
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
        guard_store: GuardStore::default(),
        guard_token: None,
        arch_store: None,
        arch_token: Some("secret".into()),
        scan_limit: None,
        arch_limit: None,
        scan_rate_limit: None,
        arch_rate_limit: None,
        scan_timeout_ms: None,
        arch_timeout_ms: None,
        llm_client: None,
    };
    let app = router(state);

    let payload = r#"{"edges":[{"from":"A","to":"B"}]}"#;
    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/arch/graph")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/arch/graph")
                .header("content-type", "application/json")
                .body(Body::from(r#"{"auth":"secret","edges":[{"from":"A","to":"B"}]}"#))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);
}

fn guard_report_payload() -> String {
    serde_json::json!({
        "version": "0.1.0",
        "root": ".",
        "changed_files": ["a.rs"],
        "scanned_files": ["a.rs"],
        "scan": {
            "engine": "mock",
            "used_fallback": true,
            "fallback_reason": "no opengrep",
            "files": ["a.rs"],
            "findings": [],
            "suppressed": [],
            "stats": {"critical":0,"high":0,"medium":0,"low":0,"total":0}
        },
        "decision": {
            "status": "allow",
            "fail_on": "high",
            "stats": {"critical":0,"high":0,"medium":0,"low":0,"total":0},
            "reason": "no findings"
        },
        "warnings": []
    })
    .to_string()
}

#[tokio::test]
async fn ingest_guard_requires_token() {
    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
        guard_store: GuardStore::default(),
        guard_token: Some("secret".into()),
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

    let payload = guard_report_payload();
    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/guard/ingest")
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
                .uri("/guard/ingest")
                .header("content-type", "application/json")
                .header("Authorization", "Bearer secret")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::ACCEPTED);
}

#[tokio::test]
async fn list_guard_results_requires_auth_when_token_set() {
    let guard_store = GuardStore::default();
    let report: gitai_core::GuardReport = serde_json::from_str(&guard_report_payload()).unwrap();
    guard_store.append(report).await;

    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
        guard_store,
        guard_token: Some("secret".into()),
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

    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/guard/results")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);

    let authorized = app
        .oneshot(
            Request::builder()
                .uri("/guard/results?auth=secret")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(authorized.status(), StatusCode::OK);
}

#[tokio::test]
async fn list_guard_results_reads_persisted_file() {
    let path = std::env::temp_dir().join(format!(
        "guard_store_test_{}.jsonl",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis()
    ));

    let state = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
        guard_store: GuardStore::with_persistence(Some(path.clone())),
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

    let payload = guard_report_payload();
    let ingest = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/guard/ingest")
                .header("content-type", "application/json")
                .body(Body::from(payload))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ingest.status(), StatusCode::ACCEPTED);

    // 新实例仅依赖持久化文件
    let state_cold = AppState {
        name: "web".into(),
        version: "0.1.0".into(),
        store: ScanStore::default(),
        ingest_token: None,
        guard_store: GuardStore::with_persistence(Some(path.clone())),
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
    let app_cold = router(state_cold);

    let response = app_cold
        .oneshot(
            Request::builder()
                .uri("/guard/results")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = body::to_bytes(response.into_body(), 1024 * 1024)
        .await
        .unwrap();
    let json: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let items = json.get("items").and_then(|v| v.as_array()).unwrap();
    assert!(items.iter().any(|i| i.get("root") == Some(&".".into())));

    let _ = tokio::fs::remove_file(path).await;
}
