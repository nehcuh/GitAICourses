use gitai_scanner::{PipelineConfig, RemoteScanMode, ScanInputs, scan_pipeline};
use std::sync::{Mutex, OnceLock};

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn lock_env() -> std::sync::MutexGuard<'static, ()> {
    ENV_LOCK.get_or_init(|| Mutex::new(())).lock().unwrap()
}

#[tokio::test]
#[allow(clippy::await_holding_lock)]
async fn pipeline_remote_sast_env_client_failure_is_reported_as_fallback_finding() {
    let _guard = lock_env();

    // Force deterministic local behavior (avoid depending on developer machine opengrep install).
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
        // Configure remote SAST, but point to a likely-unreachable localhost port.
        // Even if outbound sockets are blocked in the harness, this should fail fast and be handled.
        std::env::set_var("GITAI_REMOTE_SAST_URL", "http://127.0.0.1:1");
        std::env::set_var("GITAI_REMOTE_SAST_TIMEOUT_MS", "50");
        std::env::remove_var("GITAI_REMOTE_SAST_TOKEN");
    }

    let result = scan_pipeline(
        ScanInputs::Snippet {
            code: "let password = \"123\";".to_string(),
            path: "src/main.rs".to_string(),
        },
        PipelineConfig {
            remote_mode: RemoteScanMode::Always,
            remote_client: None,
            ignore_root: None,
        },
    )
    .await
    .unwrap();

    assert!(
        result
            .envelope
            .findings
            .iter()
            .any(|f| f.id == "REMOTE_SAST_FALLBACK"),
        "expected REMOTE_SAST_FALLBACK finding when remote scan fails"
    );
}
