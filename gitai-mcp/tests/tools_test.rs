//! 工具系统集成测试

use gitai_mcp::*;
use serde_json::json;
use std::sync::Arc;
use std::process::Command;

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

    // 验证有3个工具
    assert_eq!(tools_result.tools.len(), 3);

    // 验证工具名称
    let tool_names: Vec<&str> = tools_result.tools.iter().map(|t| t.name.as_str()).collect();
    assert!(tool_names.contains(&"echo"));
    assert!(tool_names.contains(&"test1"));
    assert!(tool_names.contains(&"test2"));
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
    // Ensure env is unset so the tool falls back to mock scanner
    unsafe {
        std::env::remove_var("OPENGREP_BIN");
        std::env::remove_var("SEMGREP_RULES_PATH");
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
    let request = Request::new(8, "tools/call").with_params(params);
    let response = server.handle_request(request).await.unwrap();

    assert!(response.is_success());
    let result = response.result.unwrap();
    let call_result: CallToolResult = serde_json::from_value(result).unwrap();

    let output = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    let findings: serde_json::Value = serde_json::from_str(&output).unwrap();
    let arr = findings.as_array().unwrap();
    assert!(!arr.is_empty());
    assert!(!arr.is_empty());
}

#[tokio::test]
async fn test_scan_opengrep_with_fake_cli() {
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
    let output = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    assert!(output.contains("semgrep-rule"));
    assert!(output.contains("\"line\": 5"));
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
    let text = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    eprintln!("resp={text}");
    assert!(text.contains("A"));
    assert!(text.contains("B"));
    assert!(text.contains("X"));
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
    Command::new("git").arg("init").current_dir(root).output().unwrap();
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
    let text = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json
        .get("impacts")
        .and_then(|v| v.as_array())
        .unwrap();
    let lib_imp = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/lib.rs"))
        .unwrap();
    let downstream = lib_imp.get("downstream").and_then(|v| v.as_array()).unwrap();
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/a.rs")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/b.rs")), "{text}");

    // changed_files impact
    assert!(impacts.iter().any(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/a.rs")));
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
    Command::new("git").arg("init").current_dir(root).output().unwrap();
    std::fs::create_dir_all(root.join("src")).unwrap();
    std::fs::write(root.join("src/index.ts"), r#"import util from "./util";"#).unwrap();
    std::fs::write(root.join("src/util.ts"), r#"import { core } from "./core"; export default core;"#).unwrap();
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
    let text = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    let index_imp = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/index.ts"))
        .unwrap();
    let downstream = index_imp.get("downstream").and_then(|v| v.as_array()).unwrap();
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/util.ts")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/core.ts")), "{text}");
}

#[tokio::test]
async fn test_architecture_graph_tool() {
    let mut server = McpServer::with_default_config();
    server.tool_registry_mut().register(Arc::new(ArchitectureGraphTool::new())).unwrap();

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
    let text = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let nodes = json.get("nodes").and_then(|v| v.as_array()).unwrap();
    assert!(nodes.iter().any(|n| n.as_str() == Some("A")), "{text}");
    assert!(nodes.iter().any(|n| n.as_str() == Some("C")), "{text}");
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
    std::fs::write(root.join("src/util.py"), "from . import helpers").unwrap();
    std::fs::write(root.join("src/helpers.py"), "# helper").unwrap();
    std::fs::write(root.join("src/com/demo/Main.java"), "import com.demo.*; class Main {}").unwrap();
    std::fs::write(root.join("src/com/demo/Util.java"), "public class Util {}").unwrap();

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
    let text = match &call_result.content[0] {
        ToolContent::Text { text } => text.clone(),
        _ => String::new(),
    };
    let json: serde_json::Value = serde_json::from_str(&text).unwrap();
    let impacts = json.get("impacts").and_then(|v| v.as_array()).unwrap();
    let main_imp = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/main.py"))
        .unwrap();
    let downstream = main_imp.get("downstream").and_then(|v| v.as_array()).unwrap();
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/util.py")), "{text}");
    assert!(downstream.iter().any(|v| v.as_str() == Some("src/helpers.py")), "{text}");
    assert!(impacts.iter().any(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/com/demo/Main.java")));
    let main_java = impacts
        .iter()
        .find(|imp| imp.get("target").and_then(|v| v.as_str()) == Some("src/com/demo/Main.java"))
        .unwrap();
    let down_java = main_java.get("downstream").and_then(|v| v.as_array()).unwrap();
    assert!(down_java.iter().any(|v| v.as_str() == Some("src/com/demo/Util.java")), "{text}");
}
