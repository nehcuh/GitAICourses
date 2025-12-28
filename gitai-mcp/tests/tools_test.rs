//! 工具系统集成测试

use gitai_mcp::*;
use serde_json::json;
use std::process::Command;
use std::sync::{Arc, OnceLock};
use tokio::sync::Mutex;

static ENV_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

async fn lock_env() -> tokio::sync::MutexGuard<'static, ()> {
    ENV_LOCK.get_or_init(|| Mutex::new(())).lock().await
}

fn text_at(call_result: &CallToolResult, idx: usize) -> &str {
    match &call_result.content[idx] {
        ToolContent::Text { text } => text,
        _ => panic!("Expected Text content"),
    }
}

#[tokio::test]
async fn test_tools_list_request() {
    // 创建服务器并注册工具
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();

    // 先初始化服务器
    let client_info = ClientInfo::new("TestClient").with_version("1.0.0");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // 创建 tools/list 请求
    let request = Request::new(1, "tools/list");

    // 处理请求
    let response = server.handle_request(request).await.unwrap();

    // 验证响应
    assert!(response.is_success());
    let result = response.result.unwrap();
    let tools_result: ListToolsResult = serde_json::from_value(result).unwrap();

    assert_eq!(tools_result.tools.len(), 1);
    assert_eq!(tools_result.tools[0].name, "echo");
}

#[tokio::test]
async fn test_tools_call_echo() {
    // 创建服务器并注册工具
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();

    // 先初始化服务器
    let client_info = ClientInfo::new("TestClient").with_version("1.0.0");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // 创建 tools/call 请求
    let params = json!({
        "name": "echo",
        "arguments": {
            "message": "Hello from integration test!"
        }
    });
    let request = Request::new(2, "tools/call").with_params(params);

    // 处理请求
    let response = server.handle_request(request).await.unwrap();

    // 验证响应
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();

    assert_eq!(call_result.content.len(), 1);
    match &call_result.content[0] {
        ToolContent::Text { text } => {
            assert_eq!(text, "Hello from integration test!");
        }
        _ => panic!("Expected Text content"),
    }
}

#[tokio::test]
async fn test_tools_call_nonexistent() {
    // 创建服务器（不注册任何工具）
    let mut server = McpServer::with_default_config();

    // 初始化服务器
    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // 尝试调用不存在的工具
    let params = json!({
        "name": "nonexistent",
        "arguments": {}
    });
    let request = Request::new(3, "tools/call").with_params(params);

    // 处理请求
    let response = server.handle_request(request).await.unwrap();

    // 验证响应为错误
    assert!(response.is_error());
    let error = response.error.unwrap();
    assert_eq!(error.code, -32601); // Method not found
    assert!(error.message.contains("nonexistent"));
}

#[tokio::test]
async fn test_tools_list_before_initialize() {
    // 创建未初始化的服务器
    let mut server = McpServer::with_default_config();

    // 尝试在初始化前调用 tools/list
    let request = Request::new(4, "tools/list");
    let response = server.handle_request(request).await.unwrap();

    // 验证响应为错误
    assert!(response.is_error());
    let error = response.error.unwrap();
    assert_eq!(error.code, -32002); // Server not initialized
}

#[tokio::test]
async fn test_tools_call_before_initialize() {
    // 创建未初始化的服务器
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();

    // 尝试在初始化前调用工具
    let params = json!({
        "name": "echo",
        "arguments": {
            "message": "test"
        }
    });
    let request = Request::new(5, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    // 验证响应为错误
    assert!(response.is_error());
    let error = response.error.unwrap();
    assert_eq!(error.code, -32002); // Server not initialized
}

#[tokio::test]
async fn test_server_capabilities_with_tools() {
    // 创建服务器并注册工具
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();

    // 初始化服务器
    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    let result = server.handle_initialize(init_params).unwrap();

    // 验证 capabilities 中包含 tools
    assert!(result.capabilities.tools.is_some());
    let tools_cap = result.capabilities.tools.unwrap();
    assert_eq!(tools_cap.list_changed, Some(false));
}

#[tokio::test]
async fn test_server_capabilities_without_tools() {
    // 创建服务器（不注册工具）
    let mut server = McpServer::with_default_config();

    // 初始化服务器
    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    let result = server.handle_initialize(init_params).unwrap();

    // 验证 capabilities 中不包含 tools
    assert!(result.capabilities.tools.is_none());
}

#[tokio::test]
async fn test_multiple_tools_registration() {
    use async_trait::async_trait;
    use gitai_mcp::tool::{InputSchema, Tool, ToolInfo};
    use serde_json::Value;

    // 创建一个简单的测试工具
    struct TestTool {
        name: String,
    }

    #[async_trait]
    impl Tool for TestTool {
        fn info(&self) -> ToolInfo {
            ToolInfo::new(&self.name, "Test tool", InputSchema::new("object"))
        }

        async fn call(&self, _arguments: Option<Value>) -> Result<CallToolResult> {
            Ok(CallToolResult::success(vec![ToolContent::text("test")]))
        }
    }

    // 创建服务器并注册多个工具
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();
    server
        .tool_registry_mut()
        .register(Arc::new(TestTool { name: "test1".to_string() }))
        .unwrap();
    server
        .tool_registry_mut()
        .register(Arc::new(TestTool { name: "test2".to_string() }))
        .unwrap();
    server
        .tool_registry_mut()
        .register(Arc::new(SuggestFixTool::new()))
        .unwrap();

    // 初始化服务器
    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // 获取工具列表
    let request = Request::new(6, "tools/list");
    let response = server.handle_request(request).await.unwrap();

    assert!(response.is_success());
    let result = response.result.unwrap();
    let tools_result: ListToolsResult = serde_json::from_value(result).unwrap();

    // 验证有4个工具
    assert_eq!(tools_result.tools.len(), 4);

    // 验证工具名称
    let tool_names: Vec<&str> = tools_result.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(tool_names.contains(&"echo"));
    assert!(tool_names.contains(&"test1"));
    assert!(tool_names.contains(&"test2"));
    assert!(tool_names.contains(&"suggest_fix"));
}

#[tokio::test]
async fn test_tools_call_missing_params() {
    // 创建服务器并注册工具
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();

    // 初始化服务器
    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // 创建没有 params 的 tools/call 请求
    let request = Request::new(7, "tools/call");
    let response = server.handle_request(request).await.unwrap();

    // 验证响应为错误
    assert!(response.is_error());
    let error = response.error.unwrap();
    assert_eq!(error.code, -32602); // Invalid params
}

#[tokio::test]
async fn test_scan_opengrep_fallback_to_mock() {
    let _guard = lock_env().await;
    // Force fallback regardless of developer machine state.
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(MockScanTool::new()))
        .unwrap();
    server
        .tool_registry_mut()
        .register(Arc::new(SuggestFixTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_opengrep",
        "arguments": { "code": "let password = \"123\"; // TODO" }
    });
    let request = Request::new(8, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    assert!(text_at(&call_result, 0).contains("扫描结果"));

    let output = text_at(&call_result, 1);
    let envelope: serde_json::Value = serde_json::from_str(output).unwrap();
    assert_eq!(
        envelope.get("version").and_then(|v| v.as_str()),
        Some(gitai_core::SCAN_ENVELOPE_VERSION_V1)
    );
    let arr = envelope.get("findings").and_then(|v| v.as_array()).unwrap();
    assert!(!arr.is_empty());
}

#[tokio::test]
async fn test_scan_code_fallback_to_mock() {
    let _guard = lock_env().await;
    // Force fallback regardless of developer machine state.
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ScanCodeTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_code",
        "arguments": { "code": "let password = \"123\"; // TODO" }
    });
    let request = Request::new(80, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    assert!(text_at(&call_result, 0).contains("扫描结果"));

    let output = text_at(&call_result, 1);
    let envelope: serde_json::Value = serde_json::from_str(output).unwrap();
    assert_eq!(
        envelope.get("version").and_then(|v| v.as_str()),
        Some(gitai_core::SCAN_ENVELOPE_VERSION_V1)
    );
    let arr = envelope.get("findings").and_then(|v| v.as_array()).unwrap();
    assert!(!arr.is_empty());
}

#[tokio::test]
async fn test_scan_code_reads_repo_relative_path_when_gitai_root_is_set() {
    let _guard = lock_env().await;
    // Force fallback regardless of developer machine state.
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }

    let prev_root = std::env::var("GITAI_ROOT").ok();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("__gitai_test__")).unwrap();
    std::fs::write(root.join("__gitai_test__/demo.rs"), r#"let password = "123"; // TODO"#)
        .unwrap();

    unsafe {
        std::env::set_var("GITAI_ROOT", root.to_string_lossy().to_string());
    }

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ScanCodeTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_code",
        "arguments": { "code": "", "path": "__gitai_test__/demo.rs", "scan_file": true }
    });
    let request = Request::new(81, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    unsafe {
        match prev_root {
            Some(v) => std::env::set_var("GITAI_ROOT", v),
            None => std::env::remove_var("GITAI_ROOT"),
        }
    }

    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    let envelope: serde_json::Value = serde_json::from_str(text_at(&call_result, 1)).unwrap();
    let arr = envelope.get("findings").and_then(|v| v.as_array()).unwrap();
    assert!(!arr.is_empty());
}

#[tokio::test]
async fn test_scan_opengrep_webhook_error_is_surfaced_in_summary() {
    let _guard = lock_env().await;
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }

    let prev_url = std::env::var("SCAN_WEBHOOK_URL").ok();
    let prev_token = std::env::var("SCAN_INGEST_TOKEN").ok();
    unsafe {
        // Invalid URL so the request fails before any real networking (stable in sandboxes).
        std::env::set_var("SCAN_WEBHOOK_URL", "http://");
        std::env::set_var("SCAN_INGEST_TOKEN", "secret");
    }

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(MockScanTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_opengrep",
        "arguments": { "code": "let password = \"123\"; // TODO" }
    });
    let request = Request::new(88, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert!(text_at(&call_result, 0).contains("Webhook:"), "{}", text_at(&call_result, 0));

    unsafe {
        match prev_url {
            Some(v) => std::env::set_var("SCAN_WEBHOOK_URL", v),
            None => std::env::remove_var("SCAN_WEBHOOK_URL"),
        }
        match prev_token {
            Some(v) => std::env::set_var("SCAN_INGEST_TOKEN", v),
            None => std::env::remove_var("SCAN_INGEST_TOKEN"),
        }
    }
}

#[tokio::test]
async fn test_scan_opengrep_with_fake_cli() {
    let _guard = lock_env().await;
    // Fake opengrep that emits semgrep-like JSON
    let dir = tempfile::tempdir().unwrap();
    let bin_path = dir.path().join("opengrep_fake.sh");
    std::fs::write(
        &bin_path,
        r#"#!/bin/sh
echo '{"results":[{"check_id":"semgrep-rule","path":"fake.rs","start":{"line":5},"extra":{"message":"hardcoded secret"}}]}'
"#,
    )
    .unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(&bin_path).unwrap().permissions();
        perms.set_mode(0o755);
        std::fs::set_permissions(&bin_path, perms).unwrap();
    }

    let rules = dir.path().join("rules");
    std::fs::create_dir_all(&rules).unwrap();

    unsafe {
        std::env::set_var("OPENGREP_BIN", &bin_path);
        std::env::set_var("SEMGREP_RULES_PATH", &rules);
    }

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(MockScanTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_opengrep",
        "arguments": { "code": "let x = 1;" }
    });
    let request = Request::new(9, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let output = text_at(&call_result, 1);
    let envelope: serde_json::Value = serde_json::from_str(output).unwrap();
    assert_eq!(
        envelope.get("version").and_then(|v| v.as_str()),
        Some(gitai_core::SCAN_ENVELOPE_VERSION_V1)
    );
    let findings = envelope.get("findings").and_then(|v| v.as_array()).unwrap();
    let first = findings.first().unwrap();
    assert_eq!(first.get("id").and_then(|v| v.as_str()), Some("semgrep-rule"));
    assert_eq!(
        first
            .get("location")
            .and_then(|l| l.get("line"))
            .and_then(|l| l.as_u64()),
        Some(5)
    );
}

#[tokio::test]
async fn test_scan_opengrep_reads_file_when_code_empty() {
    let _guard = lock_env().await;
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }
    let dir = tempfile::tempdir().unwrap();
    let file_path = dir.path().join("demo.rs");
    std::fs::write(&file_path, r#"let password = "123"; // TODO"#).unwrap();

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(MockScanTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_opengrep",
        "arguments": { "code": "", "path": file_path.to_string_lossy(), "scan_file": true }
    });
    let request = Request::new(20, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    let envelope: serde_json::Value = serde_json::from_str(text_at(&call_result, 1)).unwrap();
    let arr = envelope.get("findings").and_then(|v| v.as_array()).unwrap();
    assert!(!arr.is_empty());
    let fallback_count = arr
        .iter()
        .filter(|v| v.get("id").and_then(|id| id.as_str()) == Some("SCAN_FALLBACK"))
        .count();
    assert_eq!(fallback_count, 1);
}

#[tokio::test]
async fn test_scan_opengrep_reads_directory() {
    let _guard = lock_env().await;
    unsafe {
        std::env::set_var("OPENGREP_BIN", "/__gitai__/missing/opengrep");
        std::env::set_var("SEMGREP_RULES_PATH", "/__gitai__/missing/semgrep-rules");
    }
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("a.rs"), "// TODO fix\n").unwrap();
    std::fs::create_dir_all(dir.path().join("nested")).unwrap();
    std::fs::write(dir.path().join("nested").join("b.py"), "token = 'abc'").unwrap();

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(MockScanTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_opengrep",
        "arguments": { "code": "", "path": dir.path().to_string_lossy(), "scan_file": true }
    });
    let request = Request::new(21, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    let envelope: serde_json::Value = serde_json::from_str(text_at(&call_result, 1)).unwrap();
    let arr = envelope.get("findings").and_then(|v| v.as_array()).unwrap();
    assert!(!arr.is_empty());
    let fallback_count = arr
        .iter()
        .filter(|v| v.get("id").and_then(|id| id.as_str()) == Some("SCAN_FALLBACK"))
        .count();
    assert_eq!(fallback_count, 1);
}

#[tokio::test]
async fn test_architecture_tool() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "A",
            "edges": [
                {"from":"A","to":"B"},
                {"from":"B","to":"C"},
                {"from":"X","to":"A"}
            ]
        }
    });
    let request = Request::new(10, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    let a = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("A"))
        .unwrap();
    let upstream = a.get("upstream").and_then(|v| v.as_array()).unwrap();
    let downstream = a.get("downstream").and_then(|v| v.as_array()).unwrap();
    assert!(upstream.iter().any(|v| v.as_str() == Some("X")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("B")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("C")), "{text}");
}

#[tokio::test]
async fn test_architecture_tool_auto_rust() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    // init git to let discover_git_changes pick up status
    Command::new("git")
        .arg("init")
        .current_dir(root)
        .output()
        .unwrap();
    std::fs::write(
        root.join("src/lib.rs"),
        r#"
        mod a;
        mod b;
        use crate::a::foo;
        "#,
    )
    .unwrap();
    std::fs::write(root.join("src/a.rs"), r#"use crate::b::Bar; fn foo() {}"#).unwrap();
    std::fs::write(root.join("src/b.rs"), r#"pub struct Bar;"#).unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "src/lib.rs",
            "auto": true,
            "root": root.to_string_lossy()
        }
    });
    let request = Request::new(11, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    let lib_imp = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/lib.rs"))
        .unwrap();
    let downstream = lib_imp
        .get("downstream")
        .and_then(|v| v.as_array())
        .unwrap();
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/a.rs")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/b.rs")), "{text}");

    // changed_files impact
    assert!(
        impacts
            .iter()
            .any(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/a.rs"))
    );
}

#[tokio::test]
async fn test_architecture_tool_auto_js_ts() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    Command::new("git")
        .arg("init")
        .current_dir(root)
        .output()
        .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/index.ts"), r#"import util from "./util";"#).unwrap();
    std::fs::write(
        root.join("src/util.ts"),
        r#"import { core } from "./core"; export default core;"#,
    )
    .unwrap();
    std::fs::write(root.join("src/core.ts"), r#"export const core = 1;"#).unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "src/index.ts",
            "auto": true,
            "root": root.to_string_lossy()
        }
    });
    let request = Request::new(12, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    let index_imp = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/index.ts"))
        .unwrap();
    let downstream = index_imp
        .get("downstream")
        .and_then(|v| v.as_array())
        .unwrap();
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/util.ts")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/core.ts")), "{text}");
}

#[tokio::test]
async fn test_architecture_graph_tool() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureGraphTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "architecture_graph",
        "arguments": {
            "edges": [
                {"from":"A","to":"B"},
                {"from":"B","to":"C"}
            ]
        }
    });
    let request = Request::new(14, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let nodes = json.get("nodes").and_then(|v| v.as_array()).unwrap();
    assert!(nodes.iter().any(|n| n.as_str() == Some("A")), "{text}");
    assert!(nodes.iter().any(|n| n.as_str() == Some("C")), "{text}");
}

#[tokio::test]
async fn test_architecture_tool_respects_default_include_git_changes_flag() {
    let mut server = McpServer::with_default_config();
    let mut tool = ArchitectureTool::new();
    tool.set_include_git_changes(false);
    server.tool_registry_mut().register(Arc::new(tool)).unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    Command::new("git")
        .arg("init")
        .current_dir(root)
        .output()
        .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn a() {}").unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "src/lib.rs",
            "auto": true,
            "root": root.to_string_lossy()
        }
    });
    let request = Request::new(18, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    assert_eq!(impacts.len(), 1, "{text}");
    assert_eq!(impacts[0].get("target").and_then(|v| v.as_str()), Some("src/lib.rs"), "{text}");
}

#[tokio::test]
async fn test_architecture_graph_tool_respects_default_include_git_changes_flag() {
    let mut server = McpServer::with_default_config();
    let mut tool = ArchitectureGraphTool::new();
    tool.set_include_git_changes(false);
    server.tool_registry_mut().register(Arc::new(tool)).unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    Command::new("git")
        .arg("init")
        .current_dir(root)
        .output()
        .unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/lib.rs"), "pub fn a() {}").unwrap();

    let params = json!({
        "name": "architecture_graph",
        "arguments": {
            "auto": true,
            "root": root.to_string_lossy()
        }
    });
    let request = Request::new(19, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let edges = json.get("edges").and_then(|v| v.as_array()).unwrap();
    assert!(
        edges
            .iter()
            .all(|e| e.get("from").and_then(|v| v.as_str()) != Some("git-changed")),
        "{text}"
    );
}

#[tokio::test]
async fn test_architecture_tool_auto_python_and_java() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src/com/demo")).unwrap();
    std::fs::write(root.join("src/main.py"), "from . import util").unwrap();
    std::fs::write(root.join("src/util.py"), "from .helpers import foo, bar").unwrap();
    std::fs::write(root.join("src/helpers.py"), "# helper").unwrap();
    std::fs::write(root.join("src/com/demo/Main.java"), "import com.demo.*; class Main {}")
        .unwrap();
    std::fs::write(root.join("src/com/demo/Util.java"), "public class Util {}").unwrap();
    std::fs::write(
        root.join("src/com/demo/More.java"),
        "import static com.demo.Util.*; class More {}",
    )
    .unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "src/main.py",
            "auto": true,
            "include_git_changes": false,
            "changed_files": ["src/com/demo/Main.java"],
            "root": root.to_string_lossy()
        }
    });
    let request = Request::new(13, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    let main_imp = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/main.py"))
        .unwrap();
    let downstream = main_imp
        .get("downstream")
        .and_then(|v| v.as_array())
        .unwrap();
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/util.py")), "{text}");
    assert!(
        downstream
            .iter()
            .any(|v| v.as_str() == Some("src/helpers.py")),
        "{text}"
    );
    assert!(impacts.iter().any(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/com/demo/Main.java")));
    let main_java = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/com/demo/Main.java"))
        .unwrap();
    let down_java = main_java
        .get("downstream")
        .and_then(|v| v.as_array())
        .unwrap();
    assert!(
        down_java
            .iter()
            .any(|v| v.as_str() == Some("src/com/demo/Util.java")),
        "{text}"
    );
}

#[tokio::test]
async fn test_architecture_tool_ignores_virtualenv() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::create_dir_all(root.join(".venv/lib")).unwrap();
    std::fs::write(root.join("src/main.py"), "import sys").unwrap();
    std::fs::write(root.join(".venv/lib/ignore.py"), "from src import main").unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "src/main.py",
            "auto": true,
            "include_git_changes": false,
            "root": root.to_string_lossy()
        }
    });
    let request = Request::new(16, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let files = json
        .get("auto_files")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    assert!(
        files
            .iter()
            .any(|f| f.get("file").and_then(|v| v.as_str()) == Some("src/main.py")),
        "{text}"
    );
    assert!(
        files.iter().all(|f| !f
            .get("file")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .contains(".venv")),
        "{text}"
    );
}

#[tokio::test]
async fn test_architecture_tool_reports_large_repo_summary() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    for i in 0..5 {
        std::fs::write(root.join("pkg").join(format!("file{i}.py")), "import os").unwrap();
    }

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "pkg/file0.py",
            "auto": true,
            "root": root.to_string_lossy(),
            "auto_limit": 3,
            "include_git_changes": false
        }
    });
    let request = Request::new(17, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let auto_summary = json.get("auto_summary").expect("{text}");
    assert_eq!(auto_summary.get("limit").and_then(|v| v.as_u64()), Some(3), "{text}");
    assert_eq!(auto_summary.get("truncated").and_then(|v| v.as_bool()), Some(true), "{text}");
    assert_eq!(auto_summary.get("total_files").and_then(|v| v.as_u64()), Some(3), "{text}");
    assert!(
        auto_summary
            .get("languages")
            .and_then(|v| v.as_array())
            .map(|arr| !arr.is_empty())
            .unwrap_or(false),
        "{text}"
    );
    assert!(
        json.get("auto_files")
            .and_then(|v| v.as_array())
            .map(|arr| arr.is_empty())
            .unwrap_or(false),
        "{text}"
    );
}

#[tokio::test]
async fn test_architecture_tool_skips_large_files_by_max_file_bytes() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    std::fs::write(root.join("pkg/a.py"), "from . import b\n").unwrap();
    std::fs::write(root.join("pkg/b.py"), "x".repeat(1024)).unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "pkg/a.py",
            "auto": true,
            "root": root.to_string_lossy(),
            "auto_limit": 100,
            "auto_max_file_bytes": 64,
            "include_git_changes": false
        }
    });
    let request = Request::new(36, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();

    let auto_summary = json
        .get("auto_summary")
        .and_then(|v| v.as_object())
        .unwrap();
    assert_eq!(
        auto_summary
            .get("skipped_large_files")
            .and_then(|v| v.as_u64()),
        Some(1),
        "{text}"
    );
    assert_eq!(auto_summary.get("parsed_files").and_then(|v| v.as_u64()), Some(1), "{text}");
    assert_eq!(auto_summary.get("truncated").and_then(|v| v.as_bool()), Some(false), "{text}");
}

#[tokio::test]
async fn test_architecture_tool_truncates_by_max_total_bytes() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    std::fs::create_dir_all(root.join("pkg")).unwrap();
    std::fs::write(root.join("pkg/a.py"), "x".repeat(50)).unwrap();
    std::fs::write(root.join("pkg/b.py"), "y".repeat(50)).unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": {
            "target": "pkg/a.py",
            "auto": true,
            "root": root.to_string_lossy(),
            "auto_limit": 100,
            "auto_max_file_bytes": 60,
            "auto_max_total_bytes": 60,
            "include_git_changes": false
        }
    });
    let request = Request::new(37, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());

    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();

    let auto_summary = json
        .get("auto_summary")
        .and_then(|v| v.as_object())
        .unwrap();
    assert_eq!(auto_summary.get("truncated").and_then(|v| v.as_bool()), Some(true), "{text}");
    assert_eq!(
        auto_summary
            .get("truncated_reason")
            .and_then(|v| v.as_str()),
        Some("max_total_bytes"),
        "{text}"
    );
    let auto_files = json.get("auto_files").and_then(|v| v.as_array()).unwrap();
    assert!(auto_files.is_empty(), "{text}");
}

#[tokio::test]
async fn test_validate_jsonl_tool() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(JsonlValidateTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("scan.jsonl");
    std::fs::write(
        &path,
        r#"{"id":"X","severity":"Low","title":"ok","description":"","remediation":"","location":{"file":"a","line":1}}
{"id": 1}
"#,
    )
    .unwrap();

    let params = json!({
        "name": "validate_jsonl",
        "arguments": {
            "path": path.to_string_lossy(),
            "kind": "scan"
        }
    });
    let request = Request::new(30, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json.get("total").and_then(|v| v.as_u64()), Some(2));
    assert_eq!(json.get("parsed").and_then(|v| v.as_u64()), Some(1));
    let errors = json.get("errors").and_then(|v| v.as_array()).unwrap();
    assert_eq!(errors.len(), 1);
}

#[tokio::test]
async fn test_validate_jsonl_symbol_graph_tool() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(JsonlValidateTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("symbol_graph.jsonl");
    std::fs::write(
        &path,
        r#"{"schema_version":1,"language":"rust","nodes":[{"id":"rust::src/lib.rs::fn::a::1","language":"rust","kind":"function","name":"a","file":"src/lib.rs","span":{"start_line":1,"end_line":1}}]}
{"schema_version":"oops"}
"#,
    )
    .unwrap();

    let params = json!({
        "name": "validate_jsonl",
        "arguments": {
            "path": path.to_string_lossy(),
            "kind": "symbol_graph"
        }
    });
    let request = Request::new(31, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json.get("total").and_then(|v| v.as_u64()), Some(2));
    assert_eq!(json.get("parsed").and_then(|v| v.as_u64()), Some(1));
    let errors = json.get("errors").and_then(|v| v.as_array()).unwrap();
    assert_eq!(errors.len(), 1);
}

#[tokio::test]
async fn test_validate_jsonl_guard_tool() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(JsonlValidateTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("guard.jsonl");

    let report = gitai_core::GuardReport {
        version: "0.1.0".to_string(),
        root: ".".to_string(),
        changed_files: vec!["src/lib.rs".to_string()],
        scanned_files: vec!["src/lib.rs".to_string()],
        scan: gitai_core::ScanReport {
            engine: "mock".to_string(),
            used_fallback: true,
            fallback_reason: Some("no opengrep".to_string()),
            files: vec!["src/lib.rs".to_string()],
            findings: Vec::new(),
            suppressed: Vec::new(),
            stats: gitai_core::FindingStats::default(),
        },
        architecture: None,
        requirements: None,
        suggest_fix: None,
        decision: gitai_core::GuardDecision {
            status: gitai_core::DecisionStatus::Allow,
            fail_on: gitai_core::FailOn::High,
            stats: gitai_core::FindingStats::default(),
            reason: "no findings".to_string(),
        },
        warnings: Vec::new(),
    };
    let ok = serde_json::to_string(&report).unwrap();
    std::fs::write(&path, format!("{ok}\n{{\"version\":1}}\n")).unwrap();

    let params = json!({
        "name": "validate_jsonl",
        "arguments": {
            "path": path.to_string_lossy(),
            "kind": "guard"
        }
    });
    let request = Request::new(38, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let text = text_at(&call_result, 1).to_string();
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    assert_eq!(json.get("total").and_then(|v| v.as_u64()), Some(2));
    assert_eq!(json.get("parsed").and_then(|v| v.as_u64()), Some(1));
    let errors = json.get("errors").and_then(|v| v.as_array()).unwrap();
    assert_eq!(errors.len(), 1);
}

#[tokio::test]
async fn test_echo_missing_message_returns_invalid_params() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(EchoTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "echo",
        "arguments": {}
    });
    let request = Request::new(31, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_error());
    assert_eq!(response.error.unwrap().code, -32602);
}

#[tokio::test]
async fn test_scan_opengrep_empty_code_returns_invalid_params() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(MockScanTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "scan_opengrep",
        "arguments": { "code": "   " }
    });
    let request = Request::new(32, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_error());
    assert_eq!(response.error.unwrap().code, -32602);
}

#[tokio::test]
async fn test_architecture_summary_empty_target_returns_invalid_params() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "architecture_summary",
        "arguments": { "target": "  " }
    });
    let request = Request::new(33, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_error());
    assert_eq!(response.error.unwrap().code, -32602);
}

#[tokio::test]
async fn test_validate_jsonl_invalid_kind_returns_invalid_params() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(JsonlValidateTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("items.jsonl");
    std::fs::write(&path, r#"{"ok":true}"#).unwrap();

    let params = json!({
        "name": "validate_jsonl",
        "arguments": {
            "path": path.to_string_lossy(),
            "kind": "nope"
        }
    });
    let request = Request::new(34, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_error());
    assert_eq!(response.error.unwrap().code, -32602);
}

#[tokio::test]
async fn test_architecture_graph_auto_limit_zero_returns_invalid_params() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(ArchitectureGraphTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "architecture_graph",
        "arguments": { "auto": true, "root": ".", "auto_limit": 0 }
    });
    let request = Request::new(35, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_error());
    assert_eq!(response.error.unwrap().code, -32602);
}

#[tokio::test]
async fn test_suggest_fix_generates_prompt() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(SuggestFixTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "suggest_fix",
        "arguments": {
            "vulnerabilities": [{
                "id": "RULE001",
                "severity": "High",
                "title": "Hardcoded password",
                "description": "Hardcoded secret detected",
                "remediation": "Move to secrets manager",
                "location": {"file":"src/main.rs","line":10}
            }],
            "language": "rust",
            "mode": "both"
        }
    });
    let request = Request::new(41, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    assert_eq!(call_result.content.len(), 2);
    let prompt_json = text_at(&call_result, 1);
    assert!(prompt_json.contains("RULE001"));
    assert!(prompt_json.contains("prompt"));
}

#[tokio::test]
async fn test_suggest_fix_includes_requirements_context() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(SuggestFixTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "suggest_fix",
        "arguments": {
            "vulnerabilities": [{
                "id": "RULE001",
                "severity": "High",
                "title": "Hardcoded password",
                "description": "Hardcoded secret detected",
                "remediation": "Move to secrets manager",
                "location": {"file":"src/main.rs","line":10}
            }],
            "requirements": {
                "source": "github",
                "repo": "owner/repo",
                "kind": "issue",
                "number": 123,
                "title": "Demo Issue",
                "url": "https://github.com/owner/repo/issues/123",
                "labels": ["course"],
                "assignees": ["alice"],
                "body_excerpt": "excerpt",
                "acceptance_criteria": ["must not hardcode secrets"],
                "truncated": false
            },
            "mode": "both"
        }
    });
    let request = Request::new(42, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();
    let json_text = text_at(&call_result, 1);
    assert!(json_text.contains("must not hardcode secrets"));
    assert!(json_text.contains("Requirement context"));
}

#[test]
fn test_github_issue_context_tool_schema_includes_api_base() {
    let tool = GitHubIssueContextTool::new();
    let info = tool.info();
    assert_eq!(info.name, "github_issue_context");
    let required = info.input_schema.required.unwrap_or_default();
    assert!(required.contains(&"issue".to_string()));
    let props = info.input_schema.properties.unwrap_or_default();
    assert!(props.contains_key("api_base"));
    assert!(props.contains_key("repo"));
    assert!(props.contains_key("issue"));
}

#[tokio::test]
async fn test_github_issue_context_tool_missing_repo_returns_invalid_params() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(GitHubIssueContextTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let params = json!({
        "name": "github_issue_context",
        "arguments": { "issue": 123 }
    });
    let request = Request::new(43, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_error());
    assert_eq!(response.error.unwrap().code, -32602);
}

#[tokio::test]
async fn test_suggest_fix_auto_gathers_context() {
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(SuggestFixTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    let file_path = root.join("main.rs");

    std::fs::write(
        &file_path,
        r#"
        use std::collections::HashMap;
        fn main() {
            let password = "123"; // VULNERABILITY
        }
    "#,
    )
    .unwrap();

    let params = json!({
        "name": "suggest_fix",
        "arguments": {
            "vulnerabilities": [{
                "id": "RULE001",
                "severity": "High",
                "title": "Hardcoded password",
                "description": "Hardcoded secret detected",
                "remediation": "Move to secrets manager",
                "location": {"file": file_path.to_string_lossy(), "line": 4}
            }],
            "mode": "json"
        }
    });

    let request = Request::new(45, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();

    assert_eq!(call_result.content.len(), 1);

    let json_text = text_at(&call_result, 0);
    let json: serde_json::Value = serde_json::from_str(json_text).unwrap();

    // Check snippets
    let snippets = json
        .get("code_snippets")
        .and_then(|v| v.as_object())
        .unwrap();
    let key = file_path.to_string_lossy();
    assert!(snippets.contains_key(key.as_ref()));
    let snippet = snippets.get(key.as_ref()).and_then(|v| v.as_str()).unwrap();
    assert!(snippet.contains("let password = \"123\";"));

    // Check dependencies
    let dependencies = json
        .get("dependencies")
        .and_then(|v| v.as_object())
        .unwrap();
    assert!(dependencies.contains_key(key.as_ref()));
    let dep_ctx = dependencies.get(key.as_ref()).unwrap();
    let upstream = dep_ctx.get("upstream").and_then(|v| v.as_array()).unwrap();

    assert!(
        upstream
            .iter()
            .any(|v| v.as_str() == Some("std::collections::HashMap"))
    );
}

#[tokio::test]
async fn test_suggest_fix_resolves_downstream() {
    // This test simulates a scenario where file B depends on file A.
    // We report a vulnerability in A, and expect suggest_fix to find B as downstream.
    // Since we need full discovery, we must setup a valid git repo or rely on fallback.
    // DiscoveryEngine uses `git status` for "changed" files but for full scan it walks dir.
    // However, find_project_root looks for .git.

    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(SuggestFixTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    // Create .git to satisfy find_project_root
    Command::new("git")
        .arg("init")
        .current_dir(root)
        .output()
        .unwrap();

    let src = root.join("src");
    std::fs::create_dir_all(&src).unwrap();
    let lib_rs = src.join("lib.rs");
    let dep_rs = src.join("dep.rs");

    // lib.rs depends on dep
    std::fs::write(
        &lib_rs,
        r#"
        mod dep;
        pub fn use_dep() { let _ = dep::Foo; }
    "#,
    )
    .unwrap();

    std::fs::write(
        &dep_rs,
        r#"
        pub struct Foo;
        // VULNERABILITY HERE
        pub fn dangerous() {}
    "#,
    )
    .unwrap();

    // We must ensure the test runs in `root` so `find_project_root` finds it?
    // suggest_fix calls `std::env::current_dir` inside `find_project_root`.
    // We cannot easily change CWD of the test process safely in multithreaded test.
    // BUT `SuggestFixTool` code:
    // let root = find_project_root().unwrap_or_else(|| PathBuf::from("."));
    // If we run this test, CWD is the package root. It won't find the temp dir's .git.
    // It will scan the ACTUAL project (GitAICourses).
    // This is problematic for the test.

    // Fix: We should probably allow passing `root` in arguments for testing/override purposes,
    // just like `architecture` tool does.
    // But `suggest_fix` spec didn't have `root`.
    // For now, let's skip the actual "full scan" test if we can't control root, OR
    // we modify `suggest_fix` to accept an optional `root` param (hidden or explicit).
    // The `architecture` tool has `root` param.
    // Let's add `root` to `SuggestRequest` for testing support.

    let params = json!({
        "name": "suggest_fix",
        "arguments": {
            "vulnerabilities": [{
                "id": "RULE001",
                "severity": "High",
                "title": "Unsafe code",
                "description": "Unsafe block",
                "remediation": "Wrap in safe abstraction",
                "location": {"file": dep_rs.to_string_lossy(), "line": 4}
            }],
            "mode": "json",
            "resolve_downstream": true,
            "root": root.to_string_lossy()
        }
    });

    let request = Request::new(46, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();

    let json_text = text_at(&call_result, 0);
    let json: serde_json::Value = serde_json::from_str(json_text).unwrap();

    let dependencies = json
        .get("dependencies")
        .and_then(|v| v.as_object())
        .unwrap();
    // dep_rs key might be absolute path or relative?
    // suggest_fix uses `file_path` from vulnerability as key.
    let key = dep_rs.to_string_lossy();
    assert!(dependencies.contains_key(key.as_ref()));
    let dep_ctx = dependencies.get(key.as_ref()).unwrap();

    let downstream = dep_ctx
        .get("downstream")
        .and_then(|v| v.as_array())
        .unwrap();

    // We expect "src/lib.rs" (relative path discovered by engine)
    // NOTE: ImpactAnalyzer returns nodes as discovered by DiscoveryEngine.
    // DiscoveryEngine returns relative paths like "src/lib.rs".
    // So downstream list will contain "src/lib.rs".
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/lib.rs")));
}

#[tokio::test]
async fn validate_jsonl_scan_envelope() {
    use gitai_core::ScanEnvelopeV1;
    use std::io::Write;

    let _lock = lock_env().await;

    // Create a temporary JSONL file with ScanEnvelopeV1 entries
    let temp_file = tempfile::NamedTempFile::new().unwrap();
    let path = temp_file.path().to_str().unwrap();

    // Write valid ScanEnvelopeV1 entries
    let envelope1 =
        ScanEnvelopeV1::new("native+mock".to_string(), false, None, false, vec![], vec![], vec![]);

    let envelope2 = ScanEnvelopeV1::new(
        "opengrep+native+mock".to_string(),
        false,
        None,
        false,
        vec![],
        vec![],
        vec![],
    );

    let mut file = std::fs::File::create(path).unwrap();
    writeln!(file, "{}", serde_json::to_string(&envelope1).unwrap()).unwrap();
    writeln!(file, "{}", serde_json::to_string(&envelope2).unwrap()).unwrap();
    // Add an invalid entry
    writeln!(file, "{{invalid json}}").unwrap();
    drop(file);

    // Create server and register tool
    let mut server = McpServer::with_default_config();
    server
        .tool_registry_mut()
        .register(Arc::new(tools::JsonlValidateTool::new()))
        .unwrap();

    let client_info = ClientInfo::new("TestClient").with_version("1.0.0");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // Create tools/call request for validate_jsonl with kind=scan_envelope
    let request = Request::new(1, "tools/call").with_params(json!({
        "name": "validate_jsonl",
        "arguments": {
            "path": path,
            "kind": "scan_envelope"
        }
    }));

    // Handle request
    let response = server.handle_request(request).await.unwrap();

    // Verify response
    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();

    // Should have 2 successful parses (envelope1 and envelope2)
    let text = text_at(&call_result, 1); // Second part is the JSON payload
    let payload: serde_json::Value = serde_json::from_str(text).unwrap();

    assert_eq!(payload["path"], path);
    assert_eq!(payload["kind"], "scan_envelope");
    assert_eq!(payload["total"], 3); // 2 valid + 1 invalid
    assert_eq!(payload["parsed"], 2); // 2 successfully parsed
    assert_eq!(payload["errors"].as_array().unwrap().len(), 1); // 1 error

    // Verify the error is on line 3
    let error = &payload["errors"][0];
    assert_eq!(error["line"], 3);
}

#[tokio::test]
async fn test_fetch_devops_story_tool_info() {
    let mut server = McpServer::with_default_config();
    let tool = FetchDevOpsStoryTool::default();
    server.tool_registry_mut().register(Arc::new(tool)).unwrap();

    let client_info = ClientInfo::new("TestClient").with_version("1.0.0");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // Create tools/list request
    let request = Request::new(1, "tools/list");

    // Handle request
    let response = server.handle_request(request).await.unwrap();

    // Verify response
    assert!(response.is_success());
    let result = response.result.unwrap();
    let tools_result: ListToolsResult = serde_json::from_value(result).unwrap();

    assert_eq!(tools_result.tools.len(), 1);
    assert_eq!(tools_result.tools[0].name, "fetch_devops_story");
    assert!(tools_result.tools[0].description.contains("DevOps"));
}

#[tokio::test]
async fn test_fetch_devops_story_no_provider_error() {
    let mut server = McpServer::with_default_config();
    let tool = FetchDevOpsStoryTool::new(vec![]); // No providers configured
    server.tool_registry_mut().register(Arc::new(tool)).unwrap();

    let client_info = ClientInfo::new("TestClient").with_version("1.0.0");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    // Create tools/call request with no providers available
    let request = Request::new(1, "tools/call").with_params(json!({
        "name": "fetch_devops_story",
        "arguments": {
            "id": "DEV-123",
            "provider": "auto"
        }
    }));

    // Handle request - should return an error response
    let result = server.handle_request(request).await;

    // Should get an error or error result
    match result {
        Ok(response) => {
            // If we get a response, it should contain an error
            if let Some(error_obj) = response.error {
                assert!(
                    error_obj.message.contains("No available provider")
                        || error_obj.message.contains("Invalid params")
                );
            } else if let Some(result_val) = response.result {
                let call_result: CallToolResult = serde_json::from_value(result_val).unwrap();
                assert_eq!(call_result.is_error, Some(true));
            } else {
                panic!("Expected either error or error result");
            }
        }
        Err(e) => {
            // Or handle_request itself returns an error
            assert!(
                e.to_string().contains("No available provider")
                    || e.to_string().contains("Invalid params")
            );
        }
    }
}
