use gitai_mcp::{IdeGuardTool, PatchValidateTool, Tool, ToolContent};
use serde_json::{Value, json};
use tempfile::tempdir;

/// Test that patch_validate handles Markdown file URIs from IDEs
#[tokio::test]
async fn patch_validate_v1_accepts_markdown_file_uri() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().to_string_lossy().to_string();

    // Simulate IDE input like: [@CherryQuant](file:///Users/...)
    // Note: root needs to be a file URI inside the markdown link
    let file_uri = format!("file://{}", root);
    let args = json!({
        "version": 1,
        "root": format!("[@Project]({})", file_uri),
        "policy": "strict",
        "findings_files": ["src/lib.rs"],
        "diff": r#"--- src/lib.rs
+++ src/lib.rs
@@ -1,1 +1,2 @@
 fn a() {}
+fn password_leak() {}
"#
    });

    let tool = PatchValidateTool::new();
    let out = tool.call(Some(args)).await.unwrap();
    assert_eq!(out.content.len(), 1);
    let ToolContent::Text { text } = &out.content[0] else {
        panic!("expected ToolContent::Text");
    };
    let v: Value = serde_json::from_str(text).expect("json");
    assert_eq!(v.get("version").and_then(|v| v.as_u64()), Some(1));
    // Debug: print the response when ok is false
    if v.get("ok").and_then(|v| v.as_bool()) != Some(true) {
        eprintln!("patch_validate response: {}", text);
    }
    assert_eq!(v.get("ok").and_then(|v| v.as_bool()), Some(true));
}

/// Test that ide_guard handles Markdown file URIs from IDEs
#[tokio::test]
async fn ide_guard_v1_accepts_markdown_file_uri() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().to_string_lossy().to_string();

    // Simulate IDE input like: [@CherryQuant](file:///Users/...)
    let file_uri = format!("file://{}", root);
    let args = json!({
        "version": 1,
        "event": "manual_scan",
        "root": format!("[@Project]({})", file_uri),
        "snippet": { "path": "src/main.rs", "code": "let password = \"x\";\n" },
        "files": { "src/main.rs": "let password = \"x\";\n" },
        "ext": {}
    });

    let tool = IdeGuardTool::new();
    let out = tool.call(Some(args)).await.unwrap();
    assert_eq!(out.content.len(), 1);
    let ToolContent::Text { text } = &out.content[0] else {
        panic!("expected ToolContent::Text");
    };
    let v: Value = serde_json::from_str(text).expect("json");
    assert_eq!(v.get("version").and_then(|v| v.as_u64()), Some(1));
    assert!(v.get("scan").is_some());
    assert!(v.get("findings").is_some());
}

#[tokio::test]
async fn patch_validate_v1_ok_and_normalizes() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().to_string_lossy().to_string();

    let args = json!({
        "version": 1,
        "root": root,
        "policy": "strict",
        "findings_files": ["src/lib.rs"],
        "diff": r#"--- src/lib.rs
+++ src/lib.rs
@@ -1,1 +1,2 @@
 fn a() {}
+fn password_leak() {}
"#
    });

    let tool = PatchValidateTool::new();
    let out = tool.call(Some(args)).await.unwrap();
    assert_eq!(out.content.len(), 1);
    let ToolContent::Text { text } = &out.content[0] else {
        panic!("expected ToolContent::Text");
    };
    let v: Value = serde_json::from_str(text).expect("json");
    assert_eq!(v.get("version").and_then(|v| v.as_u64()), Some(1));
    assert_eq!(v.get("ok").and_then(|v| v.as_bool()), Some(true));
    let normalized = v.get("normalized_diff").and_then(|v| v.as_str()).unwrap();
    assert!(normalized.contains("diff --git a/src/lib.rs b/src/lib.rs"));
}

#[tokio::test]
async fn patch_validate_strict_rejects_outside_findings() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().to_string_lossy().to_string();

    let args = json!({
        "version": 1,
        "root": root,
        "policy": "strict",
        "findings_files": ["src/lib.rs"],
        "diff": r#"--- src/main.rs
+++ src/main.rs
@@ -1,1 +1,1 @@
-fn a() {}
+fn b() {}
"#
    });

    let tool = PatchValidateTool::new();
    let out = tool.call(Some(args)).await.unwrap();
    let ToolContent::Text { text } = &out.content[0] else {
        panic!("expected ToolContent::Text");
    };
    let v: Value = serde_json::from_str(text).expect("json");
    assert_eq!(v.get("ok").and_then(|v| v.as_bool()), Some(false));
    let risks = v.get("risks").and_then(|v| v.as_array()).unwrap();
    assert!(
        risks
            .iter()
            .any(|r| r.get("kind").and_then(|k| k.as_str()) == Some("touches_outside_findings"))
    );
}

#[tokio::test]
async fn ide_guard_v1_outputs_single_json_text() {
    let tmp = tempdir().unwrap();
    let root = tmp.path().to_string_lossy().to_string();

    let args = json!({
        "version": 1,
        "event": "manual_scan",
        "root": root,
        "snippet": { "path": "src/main.rs", "code": "let password = \"x\";\n" },
        "files": { "src/main.rs": "let password = \"x\";\n" },
        "ext": {}
    });

    let tool = IdeGuardTool::new();
    let out = tool.call(Some(args)).await.unwrap();
    assert_eq!(out.content.len(), 1);
    let ToolContent::Text { text } = &out.content[0] else {
        panic!("expected ToolContent::Text");
    };
    let v: Value = serde_json::from_str(text).expect("json");
    assert_eq!(v.get("version").and_then(|v| v.as_u64()), Some(1));
    assert!(v.get("scan").is_some());
    assert!(v.get("findings").is_some());
    assert!(v.get("meta").is_some());
}
