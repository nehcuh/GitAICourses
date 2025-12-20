use gitai_mcp::*;
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn resources_list_and_read_work() {
    let mut server = McpServer::with_default_config();
    server
        .resource_registry_mut()
        .register_text(
            ResourceInfo {
                uri: "gitai://test/hello".to_string(),
                name: "Hello".to_string(),
                description: None,
                mime_type: Some("text/plain".to_string()),
            },
            "hello".to_string(),
        )
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let req = Request::new(1, "resources/list");
    let resp = server.handle_request(req).await.unwrap();
    assert!(resp.is_success());
    let result: ListResourcesResult = serde_json::from_value(resp.result.unwrap()).unwrap();
    assert_eq!(result.resources.len(), 1);
    assert_eq!(result.resources[0].uri, "gitai://test/hello");

    let req = Request::new(2, "resources/read").with_params(json!({ "uri": "gitai://test/hello" }));
    let resp = server.handle_request(req).await.unwrap();
    assert!(resp.is_success());
    let result: ReadResourceResult = serde_json::from_value(resp.result.unwrap()).unwrap();
    assert_eq!(result.contents.len(), 1);
    assert_eq!(result.contents[0].text.as_deref(), Some("hello"));
}

#[tokio::test]
async fn prompts_list_and_get_work() {
    let mut server = McpServer::with_default_config();
    server
        .prompt_registry_mut()
        .register(Arc::new(RequirementAlignmentPrompt))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    server.handle_initialize(init_params).unwrap();

    let req = Request::new(1, "prompts/list");
    let resp = server.handle_request(req).await.unwrap();
    assert!(resp.is_success());
    let result: ListPromptsResult = serde_json::from_value(resp.result.unwrap()).unwrap();
    assert_eq!(result.prompts.len(), 1);
    assert_eq!(result.prompts[0].name, "requirements_alignment");

    let req = Request::new(2, "prompts/get").with_params(json!({
        "name": "requirements_alignment",
        "arguments": { "issueRef": "#123" }
    }));
    let resp = server.handle_request(req).await.unwrap();
    assert!(resp.is_success());
    let result: GetPromptResult = serde_json::from_value(resp.result.unwrap()).unwrap();
    assert!(!result.messages.is_empty());
    assert_eq!(result.messages[0].role, "user");
}

#[tokio::test]
async fn capabilities_include_resources_and_prompts() {
    let mut server = McpServer::with_default_config();
    server
        .resource_registry_mut()
        .register_text(
            ResourceInfo {
                uri: "gitai://test/r".to_string(),
                name: "R".to_string(),
                description: None,
                mime_type: None,
            },
            "x".to_string(),
        )
        .unwrap();
    server
        .prompt_registry_mut()
        .register(Arc::new(SecureFixPrompt))
        .unwrap();

    let client_info = ClientInfo::new("TestClient");
    let init_params = InitializeParams::new("2024-11-05", client_info);
    let result = server.handle_initialize(init_params).unwrap();

    assert!(result.capabilities.resources.is_some());
    assert!(result.capabilities.prompts.is_some());
}
