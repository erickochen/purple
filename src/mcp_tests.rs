use super::*;

/// A policy file that lets every call run and hides commands, so tests of
/// argument handling are answered by the tool and not by the gate.
fn open_policy() -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-policy.toml");
    std::fs::write(&path, "default = \"never-ask\"\nlog_commands = false\n").unwrap();
    (dir, path)
}

/// Build a default `McpContext` and dispatch.
fn mcp_dispatch(method: &str, params: Option<Value>, path: &std::path::Path) -> JsonRpcResponse {
    mcp_dispatch_with(method, params, path, McpOptions::default()).0
}

/// Build a context with custom `McpOptions` and dispatch.
fn mcp_dispatch_with(
    method: &str,
    params: Option<Value>,
    path: &std::path::Path,
    options: McpOptions,
) -> (JsonRpcResponse, McpContext) {
    let (_dir, policy_path) = open_policy();
    let mut ctx = McpContext::new(
        path.to_path_buf(),
        options,
        std::sync::Arc::new(crate::runtime::env::Env::empty()),
    );
    ctx.policy_path = Some(policy_path);
    let resp = dispatch(method, params, &ctx);
    (resp, ctx)
}

// --- Task 1: JSON-RPC types and parsing ---

#[test]
fn parse_valid_request() {
    let json = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
    let req: JsonRpcRequest = serde_json::from_str(json).unwrap();
    assert_eq!(req.method, "initialize");
    assert_eq!(req.id, Some(Value::Number(1.into())));
}

#[test]
fn parse_notification_no_id() {
    let json = r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#;
    let req: JsonRpcRequest = serde_json::from_str(json).unwrap();
    assert!(req.id.is_none());
    assert!(req.params.is_none());
}

#[test]
fn parse_invalid_json() {
    let result: Result<JsonRpcRequest, _> = serde_json::from_str("not json");
    assert!(result.is_err());
}

#[test]
fn response_success_serialization() {
    let resp = JsonRpcResponse::success(Some(Value::Number(1.into())), Value::Bool(true));
    let json = serde_json::to_string(&resp).unwrap();
    assert!(json.contains(r#""result":true"#));
    assert!(!json.contains("error"));
}

#[test]
fn response_error_serialization() {
    let resp = JsonRpcResponse::error(
        Some(Value::Number(1.into())),
        -32601,
        "Method not found".to_string(),
    );
    let json = serde_json::to_string(&resp).unwrap();
    assert!(json.contains("-32601"));
    assert!(!json.contains("result"));
}

// --- Task 2: MCP initialize and tools/list handlers ---

#[test]
fn test_handle_initialize() {
    let params = serde_json::json!({
        "protocolVersion": "2024-11-05",
        "capabilities": {},
        "clientInfo": {"name": "test", "version": "1.0"}
    });
    let resp = mcp_dispatch(
        "initialize",
        Some(params),
        &std::path::PathBuf::from("/dev/null"),
    );
    let result = resp.result.unwrap();
    assert_eq!(result["protocolVersion"], "2024-11-05");
    assert!(result["capabilities"]["tools"].is_object());
    assert_eq!(result["serverInfo"]["name"], "purple");
}

#[test]
fn test_handle_tools_list() {
    let resp = mcp_dispatch("tools/list", None, &std::path::PathBuf::from("/dev/null"));
    let result = resp.result.unwrap();
    let tools = result["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 6);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert!(names.contains(&"inspect"));
    assert!(names.contains(&"list_hosts"));
    assert!(names.contains(&"get_host"));
    assert!(names.contains(&"run_command"));
    assert!(names.contains(&"list_containers"));
    assert!(names.contains(&"container_action"));
}

#[test]
fn test_handle_unknown_method() {
    let resp = mcp_dispatch("bogus/method", None, &std::path::PathBuf::from("/dev/null"));
    assert!(resp.error.is_some());
    assert_eq!(resp.error.unwrap().code, -32601);
}

// --- Task 3: list_hosts and get_host tool handlers ---

#[test]
fn tool_list_hosts_returns_all_concrete_hosts() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0]["alias"], "web-1");
    assert_eq!(hosts[1]["alias"], "db-1");
}

#[test]
fn tool_list_hosts_filter_by_tag() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"tag": "database"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0]["alias"], "db-1");
}

#[test]
fn tool_get_host_found() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let host: Value = serde_json::from_str(text).unwrap();
    assert_eq!(host["alias"], "web-1");
    assert_eq!(host["hostname"], "10.0.1.5");
    assert_eq!(host["user"], "deploy");
    assert_eq!(host["identity_file"], "~/.ssh/id_ed25519");
    assert_eq!(host["provider"], "aws");
}

#[test]
fn tool_get_host_not_found() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "nonexistent"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_get_host_missing_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

// --- Task 4: run_command tool handler ---

#[test]
fn tool_run_command_missing_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"command": "uptime"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_run_command_missing_command() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_run_command_empty_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "", "command": "uptime"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_run_command_empty_command() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "command": ""});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

// --- Task 5: list_containers and container_action tool handlers ---

#[test]
fn tool_list_containers_missing_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_containers", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_container_action_missing_fields() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_container_action_invalid_action() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "container_id": "abc", "action": "destroy"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_container_action_invalid_container_id() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args =
        serde_json::json!({"alias": "web-1", "container_id": "abc;rm -rf /", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

// --- Protocol-level tests ---

#[test]
fn tools_call_missing_params() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let resp = mcp_dispatch("tools/call", None, &config_path);
    assert!(resp.result.is_none());
    let err = resp.error.unwrap();
    assert_eq!(err.code, -32602);
    assert!(err.message.contains("missing params"));
}

#[test]
fn tools_call_missing_tool_name() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"arguments": {}})),
        &config_path,
    );
    assert!(resp.result.is_none());
    let err = resp.error.unwrap();
    assert_eq!(err.code, -32602);
    assert!(err.message.contains("missing tool name"));
}

#[test]
fn tools_call_unknown_tool() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "nonexistent_tool", "arguments": {}})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Unknown tool")
    );
}

#[test]
fn tools_call_name_is_number_not_string() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": 42, "arguments": {}})),
        &config_path,
    );
    assert!(resp.result.is_none());
    let err = resp.error.unwrap();
    assert_eq!(err.code, -32602);
}

#[test]
fn tools_call_no_arguments_field() {
    // arguments defaults to {} when missing
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts"})),
        &config_path,
    );
    let result = resp.result.unwrap();
    // Should succeed - list_hosts with no args returns all hosts
    assert!(result.get("isError").is_none());
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 2);
}

// --- list_hosts additional tests ---

#[test]
fn tool_list_hosts_empty_config() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_empty_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert!(hosts.is_empty());
}

#[test]
fn tool_list_hosts_filter_by_provider_name() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"tag": "aws"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0]["alias"], "web-1");
}

#[test]
fn tool_list_hosts_filter_case_insensitive() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"tag": "PROD"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 2); // both web-1 and db-1 have "prod" tag
}

#[test]
fn tool_list_hosts_filter_no_match() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"tag": "nonexistent-tag"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert!(hosts.is_empty());
}

// Regression for the .mcpb-with-unexpanded-${HOME} bug. Before this guard
// existed the parser silently produced an empty config for missing files,
// and list_hosts returned `[]` with `isError: false`. The MCP client then
// presented "no hosts configured" to the user instead of surfacing the real
// problem.
#[test]
fn tool_list_hosts_missing_config_returns_explicit_error() {
    let config_path = std::path::PathBuf::from("/nonexistent/purple/mcp/test/path/ssh_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert_eq!(
        result["isError"].as_bool(),
        Some(true),
        "missing config must surface as MCP-level error, not empty result"
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(
        text.contains("not found"),
        "error message must indicate the file is missing, got: {text}"
    );
}

#[test]
fn tool_get_host_missing_config_returns_explicit_error() {
    let config_path = std::path::PathBuf::from("/nonexistent/purple/mcp/test/path/ssh_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({
            "name": "get_host",
            "arguments": {"alias": "anything"}
        })),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"].as_bool(), Some(true));
}

#[test]
fn tool_list_hosts_filter_by_provider_tags() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_provider_tags_config");
    let args = serde_json::json!({"tag": "backend"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 1);
    assert_eq!(hosts[0]["alias"], "tagged-1");
}

#[test]
fn tool_list_hosts_filters_on_and_reports_inherited_tags() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_inherited_tags_config");
    for tag in ["fleet", "gated"] {
        let args = serde_json::json!({"tag": tag});
        let resp = mcp_dispatch(
            "tools/call",
            Some(serde_json::json!({"name": "list_hosts", "arguments": args})),
            &config_path,
        );
        let result = resp.result.unwrap();
        let text = result["content"][0]["text"].as_str().unwrap();
        let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
        assert_eq!(hosts.len(), 1, "{tag}");
        assert_eq!(hosts[0]["alias"], "web.example");
        assert_eq!(hosts[0]["tags"], serde_json::json!(["own"]));
        assert_eq!(
            hosts[0]["inherited_tags"],
            serde_json::json!(["fleet", "gated"])
        );
    }
}

#[test]
fn tool_get_host_reports_inherited_tags() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_inherited_tags_config");
    let args = serde_json::json!({"alias": "web.example"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let host: Value = serde_json::from_str(text).unwrap();
    assert_eq!(host["tags"], serde_json::json!(["own"]));
    assert_eq!(
        host["inherited_tags"],
        serde_json::json!(["fleet", "gated"])
    );
}

#[test]
fn tool_list_hosts_stale_field_is_boolean() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_stale_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    let stale_host = hosts.iter().find(|h| h["alias"] == "stale-1").unwrap();
    let active_host = hosts.iter().find(|h| h["alias"] == "active-1").unwrap();
    assert_eq!(stale_host["stale"], true);
    assert_eq!(active_host["stale"], false);
}

#[test]
fn tool_list_hosts_output_fields() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<Value> = serde_json::from_str(text).unwrap();
    let host = &hosts[0];
    // Verify all expected fields are present
    assert!(host.get("alias").is_some());
    assert!(host.get("hostname").is_some());
    assert!(host.get("user").is_some());
    assert!(host.get("port").is_some());
    assert!(host.get("tags").is_some());
    assert!(host.get("provider").is_some());
    assert!(host.get("stale").is_some());
    // Verify types
    assert!(host["port"].is_number());
    assert!(host["tags"].is_array());
    assert!(host["stale"].is_boolean());
}

// --- get_host additional tests ---

#[test]
fn tool_get_host_rejects_empty_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": ""});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert_eq!(text, "Missing required parameter: alias");
}

#[test]
fn tool_get_host_alias_is_number() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": 42});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_get_host_output_fields() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let host: Value = serde_json::from_str(text).unwrap();
    // Verify all expected fields
    assert_eq!(host["port"], 22);
    assert!(host["tags"].is_array());
    assert!(host["provider_tags"].is_array());
    assert!(host["provider_meta"].is_object());
    assert!(host["stale"].is_boolean());
    assert_eq!(host["stale"], false);
    assert_eq!(host["tunnel_count"], 0);
    // Verify provider_meta content
    assert_eq!(host["provider_meta"]["region"], "us-east-1");
    assert_eq!(host["provider_meta"]["instance"], "t3.micro");
}

#[test]
fn tool_get_host_no_provider() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "db-1"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let host: Value = serde_json::from_str(text).unwrap();
    assert!(host["provider"].is_null());
    assert!(host["provider_meta"].as_object().unwrap().is_empty());
    assert_eq!(host["port"], 5432);
}

#[test]
fn tool_get_host_stale_is_boolean() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_stale_config");
    let args = serde_json::json!({"alias": "stale-1"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    let host: Value = serde_json::from_str(text).unwrap();
    assert_eq!(host["stale"], true);
}

#[test]
fn tool_get_host_case_sensitive() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "WEB-1"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

// --- run_command additional tests ---

#[test]
fn tool_run_command_nonexistent_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "nonexistent-host", "command": "uptime"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

#[test]
fn tool_run_command_alias_is_number() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": 42, "command": "uptime"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_run_command_rejects_non_string_command() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "command": 123});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_run_command_timeout_string_falls_back_to_default() {
    // Use a deliberately non-existent alias so the test never invokes ssh
    // even if the local fixture name resolves on the host machine.
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({
        "alias": "nonexistent-host",
        "command": "uptime",
        "timeout": "not-a-number"
    });
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"], true);
    // The error should be the alias-not-found path, not an input validation
    // error - which proves the bad timeout was tolerated.
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("not found"), "got: {text}");
}

// --- container_action additional tests ---

#[test]
fn tool_container_action_empty_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "", "container_id": "abc", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_container_action_empty_container_id() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "container_id": "", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_container_action_nonexistent_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args =
        serde_json::json!({"alias": "nonexistent", "container_id": "abc", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

#[test]
fn tool_container_action_uppercase_action() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "container_id": "abc", "action": "START"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("Invalid action")
    );
}

#[test]
fn tool_container_action_container_id_with_dots_and_hyphens() {
    // Valid container IDs can have dots, hyphens, underscores
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "web-1", "container_id": "my-container_v1.2", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    // Should NOT error on validation - container_id is valid
    // Will proceed to alias check and SSH (which may fail), but no validation error
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(!text.contains("invalid character"));
}

#[test]
fn tool_container_action_container_id_with_spaces() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args =
        serde_json::json!({"alias": "web-1", "container_id": "my container", "action": "start"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "container_action", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("invalid character")
    );
}

#[test]
fn tool_list_containers_rejects_empty_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": ""});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_containers", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
}

#[test]
fn tool_list_containers_nonexistent_alias() {
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({"alias": "nonexistent"});
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "list_containers", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert!(result["isError"].as_bool().unwrap());
    assert!(
        result["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("not found")
    );
}

// --- initialize and tools/list output tests ---

#[test]
fn initialize_contains_version() {
    let resp = mcp_dispatch("initialize", None, &std::path::PathBuf::from("/dev/null"));
    let result = resp.result.unwrap();
    assert!(!result["serverInfo"]["version"].as_str().unwrap().is_empty());
}

#[test]
fn tools_list_schema_has_required_fields() {
    let resp = mcp_dispatch("tools/list", None, &std::path::PathBuf::from("/dev/null"));
    let result = resp.result.unwrap();
    let tools = result["tools"].as_array().unwrap();
    for tool in tools {
        assert!(tool["name"].is_string(), "Tool missing name");
        assert!(tool["description"].is_string(), "Tool missing description");
        assert!(tool["inputSchema"].is_object(), "Tool missing inputSchema");
        assert_eq!(tool["inputSchema"]["type"], "object");
    }
}

#[test]
fn every_tool_has_annotations_required_by_directory_submission() {
    // Anthropic's Desktop Extension submission requires every tool to expose
    // a `title` and the appropriate `readOnlyHint` or `destructiveHint`. The
    // hints must agree with the READ_ONLY_TOOLS allowlist: a tool is in the
    // allowlist iff `readOnlyHint == true` and `destructiveHint == false`.
    let resp = mcp_dispatch("tools/list", None, &std::path::PathBuf::from("/dev/null"));
    let result = resp.result.unwrap();
    let tools = result["tools"].as_array().unwrap();
    for tool in tools {
        let name = tool["name"].as_str().unwrap();
        let ann = &tool["annotations"];
        assert!(
            ann.is_object(),
            "{name} is missing the annotations object required for directory submission"
        );
        let title = ann["title"].as_str();
        assert!(
            title.is_some_and(|s| s.len() >= 5 && !s.contains('_')),
            "{name} annotations.title must be a human readable string (>=5 chars, no underscores), got {title:?}"
        );
        let read_only = ann["readOnlyHint"]
            .as_bool()
            .expect("readOnlyHint must be a bool");
        let destructive = ann["destructiveHint"]
            .as_bool()
            .expect("destructiveHint must be a bool");
        let in_allowlist = READ_ONLY_TOOLS.contains(&name);
        assert_eq!(
            in_allowlist,
            read_only && !destructive,
            "{name} hints disagree with READ_ONLY_TOOLS allowlist (read_only={read_only}, destructive={destructive}, in_allowlist={in_allowlist})"
        );
    }
}

#[test]
fn tool_annotations_have_exact_per_tool_values() {
    // Double-entry ledger: a bug that flips both READ_ONLY_TOOLS and the
    // annotations together would slip past the consistency check. This test
    // pins each tool's hints to the exact values we publish to the directory.
    // (tool_name, read_only, destructive, idempotent)
    let expected = [
        ("list_hosts", true, false, true),
        ("get_host", true, false, true),
        ("list_containers", true, false, true),
        ("inspect", true, false, true),
        ("run_command", false, true, false),
        ("container_action", false, true, false),
    ];
    let resp = mcp_dispatch("tools/list", None, &std::path::PathBuf::from("/dev/null"));
    let tools = resp.result.unwrap()["tools"].as_array().cloned().unwrap();
    assert_eq!(tools.len(), expected.len());
    for (name, ro, destr, idem) in expected {
        let tool = tools
            .iter()
            .find(|t| t["name"] == name)
            .unwrap_or_else(|| panic!("missing tool {name}"));
        let ann = &tool["annotations"];
        assert_eq!(ann["readOnlyHint"], ro, "{name}.readOnlyHint");
        assert_eq!(ann["destructiveHint"], destr, "{name}.destructiveHint");
        assert_eq!(ann["idempotentHint"], idem, "{name}.idempotentHint");
    }
}

// --- Read-only mode tests ---

#[test]
fn read_only_filters_state_changing_tools_from_list() {
    let opts = McpOptions {
        read_only: true,
        audit_log_path: None,
    };
    let (resp, _ctx) = mcp_dispatch_with(
        "tools/list",
        None,
        &std::path::PathBuf::from("/dev/null"),
        opts,
    );
    let result = resp.result.unwrap();
    let tools = result["tools"].as_array().unwrap();
    let mut names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    names.sort();
    let mut expected: Vec<&str> = READ_ONLY_TOOLS.to_vec();
    expected.sort();
    assert_eq!(
        names, expected,
        "read-only tools/list must match the READ_ONLY_TOOLS allowlist"
    );
}

#[test]
fn read_only_denies_run_command() {
    let opts = McpOptions {
        read_only: true,
        audit_log_path: None,
    };
    let (resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "run_command",
            "arguments": {"alias": "web-1", "command": "uptime"}
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert_eq!(text, crate::messages::MCP_TOOL_DENIED_READ_ONLY);
}

#[test]
fn read_only_denies_container_action() {
    let opts = McpOptions {
        read_only: true,
        audit_log_path: None,
    };
    let (resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "container_action",
            "arguments": {"alias": "web-1", "container_id": "abc", "action": "start"}
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert_eq!(text, crate::messages::MCP_TOOL_DENIED_READ_ONLY);
}

#[test]
fn read_only_gates_before_argument_validation() {
    // The read-only guard must fire BEFORE the per-tool argument validation,
    // otherwise an attacker probing in read-only mode could distinguish
    // "tool denied" from "tool would have been called but args were bad",
    // leaking information about which tools the server supports.
    let opts = McpOptions {
        read_only: true,
        audit_log_path: None,
    };
    let (resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "container_action",
            "arguments": {"alias": "web-1", "container_id": "abc", "action": "nuke"}
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let result = resp.result.unwrap();
    let text = result["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        text,
        crate::messages::MCP_TOOL_DENIED_READ_ONLY,
        "read-only must trump argument validation"
    );
    assert!(!text.contains("Invalid action"));
}

#[test]
fn read_only_allows_list_hosts() {
    let opts = McpOptions {
        read_only: true,
        audit_log_path: None,
    };
    let (resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let result = resp.result.unwrap();
    assert!(
        result.get("isError").is_none(),
        "list_hosts should succeed in read-only mode, got: {result}"
    );
}

#[test]
fn read_only_allows_get_host() {
    let opts = McpOptions {
        read_only: true,
        audit_log_path: None,
    };
    let (resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "get_host", "arguments": {"alias": "web-1"}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let result = resp.result.unwrap();
    assert!(result.get("isError").is_none());
}

// --- Audit log tests ---

/// Parse all JSON Lines in an audit log into structured `Value`s.
/// Failing to parse any line is an assertion failure: the audit log MUST
/// remain valid JSON Lines under all inputs.
fn read_audit_entries(path: &std::path::Path) -> Vec<Value> {
    let contents = std::fs::read_to_string(path).unwrap();
    contents
        .lines()
        .map(|line| {
            serde_json::from_str::<Value>(line)
                .unwrap_or_else(|e| panic!("malformed audit line {line:?}: {e}"))
        })
        .collect()
}

#[test]
fn audit_log_records_allowed_call() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e["tool"], "list_hosts");
    assert_eq!(e["outcome"], "allowed");
    // The reason field MUST be present and null on allowed entries so SIEM
    // ingest can rely on a stable schema.
    assert!(e.get("reason").is_some(), "reason field must be present");
    assert!(e["reason"].is_null(), "reason must be null on allowed");
    assert!(e["ts"].is_string());
}

#[test]
fn audit_log_records_denied_call_in_read_only_mode() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: true,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "run_command",
            "arguments": {"alias": "web-1", "command": "uptime"}
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e["tool"], "run_command");
    assert_eq!(e["outcome"], "denied");
    assert_eq!(e["reason"], "read-only mode");
}

#[test]
fn audit_log_records_error_outcome() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "get_host",
            "arguments": {"alias": "does-not-exist"}
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e["outcome"], "error");
    assert!(e["reason"].is_null(), "error outcomes carry no reason");
}

#[test]
fn audit_log_appends_multiple_entries() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let ctx = McpContext::new(
        std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
        std::sync::Arc::new(crate::runtime::env::Env::empty()),
    );
    for _ in 0..3 {
        dispatch(
            "tools/call",
            Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
            &ctx,
        );
    }
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 3);
    for e in &entries {
        assert_eq!(e["tool"], "list_hosts");
        assert_eq!(e["outcome"], "allowed");
    }
}

#[test]
fn audit_log_handles_concurrent_writes() {
    // The AuditLog's `Mutex<File>` claim in the doc comment is only meaningful
    // if it actually holds under concurrent writers. Spawn N threads each
    // writing one entry, then verify N well-formed lines with no truncation
    // or interleaving.
    use std::sync::Arc;
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let ctx = Arc::new(McpContext::new(
        std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        McpOptions {
            read_only: false,
            audit_log_path: Some(log_path.clone()),
        },
        std::sync::Arc::new(crate::runtime::env::Env::empty()),
    ));
    let handles: Vec<_> = (0..16)
        .map(|i| {
            let ctx = Arc::clone(&ctx);
            std::thread::spawn(move || {
                dispatch(
                    "tools/call",
                    Some(serde_json::json!({
                        "name": "list_hosts",
                        "arguments": {"tag": format!("tag-{i}")}
                    })),
                    &ctx,
                );
            })
        })
        .collect();
    for h in handles {
        h.join().unwrap();
    }
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 16);
    for e in &entries {
        assert_eq!(e["tool"], "list_hosts");
        assert_eq!(e["outcome"], "allowed");
    }
}

#[test]
fn audit_log_disabled_when_no_path() {
    let opts = McpOptions {
        read_only: false,
        audit_log_path: None,
    };
    let (_resp, ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    assert!(ctx.audit.is_none());
}

#[test]
fn audit_log_creates_parent_directory() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("nested").join("subdir").join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    assert!(log_path.exists());
}

#[cfg(unix)]
#[test]
fn audit_log_init_failure_does_not_break_dispatch() {
    use std::os::unix::fs::PermissionsExt;
    // Skip under root (e.g. inside CI Docker containers): root ignores
    // filesystem mode bits, so the 0o555 parent below would not actually
    // block file creation and the assertion would fire spuriously.
    // SAFETY: getuid() is a thread-safe POSIX call with no preconditions.
    if unsafe { libc::getuid() } == 0 {
        return;
    }
    // Build an unwriteable parent in a tempdir so the test is portable
    // across Linux and macOS (no /proc dependency).
    let dir = tempfile::tempdir().unwrap();
    let ro_parent = dir.path().join("ro");
    std::fs::create_dir(&ro_parent).unwrap();
    std::fs::set_permissions(&ro_parent, std::fs::Permissions::from_mode(0o555)).unwrap();
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(ro_parent.join("audit.log")),
    };
    let (resp, ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    // The dispatch should still succeed even though audit log failed to open.
    assert!(resp.result.is_some());
    assert!(
        ctx.audit.is_none(),
        "audit should be None after init failure"
    );
    // Restore permissions so tempdir cleanup works.
    let _ = std::fs::set_permissions(&ro_parent, std::fs::Permissions::from_mode(0o755));
}

#[test]
fn audit_log_records_allowed_call_in_read_only_mode() {
    // Closes the gap where read-only + audit + an allowed tool was not
    // exercised together. Earlier tests covered each pair but not the trio.
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: true,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e["tool"], "list_hosts");
    assert_eq!(e["outcome"], "allowed");
    assert!(e["reason"].is_null());
}

#[test]
fn audit_log_appends_to_existing_file() {
    // Pre-existing entries must survive: AuditLog::open uses append(true).
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    std::fs::write(&log_path, "{\"pre\":\"existing\"}\n").unwrap();
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 2, "pre-existing line + new entry");
    assert_eq!(entries[0]["pre"], "existing");
    assert_eq!(entries[1]["tool"], "list_hosts");
}

#[test]
fn audit_log_redacts_run_command_command() {
    // The `command` field for run_command may carry secrets. The audit log
    // records that the tool was called and on which host, not the literal
    // command body.
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "run_command",
            "arguments": {"alias": "nonexistent", "command": "mysql -pSUPERSECRET"}
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 1);
    let e = &entries[0];
    assert_eq!(e["args"]["command"], "<redacted>");
    assert_eq!(e["args"]["alias"], "nonexistent");
    let raw = std::fs::read_to_string(&log_path).unwrap();
    assert!(!raw.contains("SUPERSECRET"), "secret leaked: {raw}");
}

#[test]
fn audit_log_redacts_run_command_when_args_is_not_an_object() {
    // Defensive: if a malformed client sends `arguments` as an array or
    // string for run_command, the secret could land anywhere inside that
    // value. Redact the whole payload.
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "run_command",
            "arguments": ["mysql -pSUPERSECRET", "--force"]
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let raw = std::fs::read_to_string(&log_path).unwrap();
    assert!(
        !raw.contains("SUPERSECRET"),
        "secret leaked via non-object args: {raw}"
    );
}

#[test]
fn audit_log_does_not_redact_other_tools() {
    // Only run_command's command field is sensitive. list_hosts args (which
    // include a tag filter) and others should remain visible.
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {"tag": "prod"}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let entries = read_audit_entries(&log_path);
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0]["args"]["tag"], "prod");
}

#[cfg(unix)]
#[test]
fn audit_log_file_is_owner_only() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let _ = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let mode = std::fs::metadata(&log_path).unwrap().permissions().mode() & 0o777;
    assert_eq!(
        mode, 0o600,
        "audit log must be owner read/write only, got {mode:o}"
    );
}

// --- iso8601 helpers ---

#[test]
fn iso8601_format_known_timestamp() {
    // 2026-04-19T00:00:00Z = 1776556800 seconds since epoch
    assert_eq!(format_iso8601_utc(1_776_556_800), "2026-04-19T00:00:00Z");
}

#[test]
fn iso8601_format_epoch() {
    assert_eq!(format_iso8601_utc(0), "1970-01-01T00:00:00Z");
}

#[test]
fn iso8601_format_includes_seconds() {
    // 2026-04-19T12:34:56Z = 1776602096
    assert_eq!(format_iso8601_utc(1_776_602_096), "2026-04-19T12:34:56Z");
}

#[test]
fn iso8601_format_leap_day() {
    // 2024-02-29T00:00:00Z = 1709164800
    assert_eq!(format_iso8601_utc(1_709_164_800), "2024-02-29T00:00:00Z");
}

#[test]
fn iso8601_format_year_2000() {
    // 2000-01-01T00:00:00Z = 946684800
    assert_eq!(format_iso8601_utc(946_684_800), "2000-01-01T00:00:00Z");
}

#[test]
fn iso8601_format_non_leap_century() {
    // 2100 is divisible by 100 but not by 400, so NOT a leap year per Gregorian.
    // 2100-03-01T00:00:00Z = 4107542400.
    // If the algorithm wrongly treated 2100 as leap (Feb 29 inserted), this
    // would render "2100-02-29..." instead.
    assert_eq!(format_iso8601_utc(4_107_542_400), "2100-03-01T00:00:00Z");
}

// --- Additional safety tests ---

#[test]
fn audit_log_redacts_run_command_when_args_is_a_string() {
    let dir = tempfile::tempdir().unwrap();
    let log_path = dir.path().join("audit.log");
    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(log_path.clone()),
    };
    let (_resp, _ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({
            "name": "run_command",
            "arguments": "mysql -pSUPERSECRET"
        })),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    let raw = std::fs::read_to_string(&log_path).unwrap();
    assert!(
        !raw.contains("SUPERSECRET"),
        "secret leaked via string args: {raw}"
    );
}

#[cfg(unix)]
#[test]
fn audit_log_refuses_symlink_target() {
    use std::os::unix::fs::symlink;
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("real.log");
    std::fs::write(&real, b"existing\n").unwrap();
    let link = dir.path().join("link.log");
    symlink(&real, &link).unwrap();

    let opts = McpOptions {
        read_only: false,
        audit_log_path: Some(link.clone()),
    };
    let (resp, ctx) = mcp_dispatch_with(
        "tools/call",
        Some(serde_json::json!({"name": "list_hosts", "arguments": {}})),
        &std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        opts,
    );
    assert!(
        resp.result.is_some(),
        "dispatch should not break on symlink refusal"
    );
    assert!(
        ctx.audit.is_none(),
        "symlink target must produce a None audit handle"
    );
    // The original file content must be untouched (we never opened it).
    let real_after = std::fs::read_to_string(&real).unwrap();
    assert_eq!(real_after, "existing\n");
}

#[test]
fn run_command_timeout_clamps_to_max_300() {
    // We cannot easily observe the internal clamped value via dispatch, so we
    // exercise the path with an unreachable host. The clamp guarantees that a
    // huge `timeout` does not actually affect this code path either way -
    // assertion is that the call returns an error WITHOUT hanging the test.
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({
        "alias": "nonexistent-host",
        "command": "uptime",
        "timeout": 99_999_999u64
    });
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"], true);
}

#[test]
fn run_command_timeout_clamps_zero_to_one() {
    // A timeout of 0 would cause the wait to fire immediately. The clamp
    // floors to 1 second, giving the not-found path room to return.
    let config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    let args = serde_json::json!({
        "alias": "nonexistent-host",
        "command": "uptime",
        "timeout": 0u64
    });
    let resp = mcp_dispatch(
        "tools/call",
        Some(serde_json::json!({"name": "run_command", "arguments": args})),
        &config_path,
    );
    let result = resp.result.unwrap();
    assert_eq!(result["isError"], true);
    let text = result["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("not found"), "got: {text}");
}

// ── default_audit_log_path branches ──────────────────────────────────

#[test]
fn default_audit_log_path_lives_in_the_state_directory() {
    let legacy = crate::runtime::env::Paths::new("/var/test/home/eric");
    assert_eq!(
        super::default_audit_log_path(Some(&legacy)),
        Some(std::path::PathBuf::from(
            "/var/test/home/eric/.purple/mcp-audit.log"
        ))
    );
    let split = crate::runtime::env::Paths::resolve("/var/test/home/eric", |k| {
        (k == "XDG_STATE_HOME").then(|| "/var/test/state".to_string())
    });
    assert_eq!(
        super::default_audit_log_path(Some(&split)),
        Some(std::path::PathBuf::from(
            "/var/test/state/purple/mcp-audit.log"
        ))
    );
}

#[test]
fn default_audit_log_path_none_without_home_returns_none_silently() {
    // The warn! is fire-and-forget; we just verify the return value.
    // In production this disables auditing without crashing the server.
    assert_eq!(super::default_audit_log_path(None), None);
}

// --- Protocol generations ---

use crate::mcp_protocol::{LinePeer, NoPeer, Session};

fn plain_ctx() -> McpContext {
    McpContext::new(
        std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        McpOptions::default(),
        std::sync::Arc::new(crate::runtime::env::Env::empty()),
    )
}

fn null_config() -> std::path::PathBuf {
    std::path::PathBuf::from("/dev/null")
}

/// Dispatch one request in a fresh session with no way to ask.
fn in_session(method: &str, params: Value) -> JsonRpcResponse {
    let ctx = plain_ctx();
    let mut session = Session::default();
    dispatch_in(method, Some(params), &ctx, &mut session, &mut NoPeer)
}

fn modern_params() -> Value {
    serde_json::json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    }})
}

#[test]
fn discover_answers_with_a_result() {
    let result = in_session("server/discover", modern_params())
        .result
        .unwrap();
    assert_eq!(result["supportedVersions"][0], "2026-07-28");
}

#[test]
fn unsupported_version_returns_the_documented_error() {
    let params = serde_json::json!({"_meta": {
        "io.modelcontextprotocol/protocolVersion": "2099-01-01"
    }});
    let error = in_session("tools/list", params).error.unwrap();
    assert_eq!(error.code, -32022);
    let data = error.data.unwrap();
    assert_eq!(data["requested"], "2099-01-01");
    assert_eq!(data["supported"][0], "2026-07-28");
    assert_eq!(data["supported"][1], "2025-11-25");
}

#[test]
fn modern_results_carry_result_type_complete() {
    let result = in_session("tools/list", modern_params()).result.unwrap();
    assert_eq!(result["resultType"], "complete");
}

#[test]
fn legacy_results_carry_no_result_type() {
    let resp = mcp_dispatch("tools/list", None, &null_config());
    assert!(resp.result.unwrap().get("resultType").is_none());
}

#[test]
fn initialize_answers_with_the_latest_version_by_default() {
    let resp = mcp_dispatch("initialize", None, &null_config());
    assert_eq!(resp.result.unwrap()["protocolVersion"], "2025-11-25");
}

fn serve_lines(input: &str) -> Vec<Value> {
    let ctx = plain_ctx();
    let mut out = Vec::new();
    {
        let reader = std::io::Cursor::new(input.as_bytes().to_vec());
        let mut peer = LinePeer::new(reader, &mut out);
        serve(&ctx, &mut peer).unwrap();
    }
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn serve_answers_each_request_and_skips_notifications() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","method":"notifications/initialized"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n"
    );
    let replies = serve_lines(input);
    assert_eq!(replies.len(), 2);
    assert_eq!(replies[0]["id"], 1);
    assert_eq!(replies[1]["id"], 2);
}

#[test]
fn serve_survives_an_unknown_method() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":1,"method":"no/such/method"}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n"
    );
    let replies = serve_lines(input);
    assert_eq!(replies[0]["error"]["code"], -32601);
    assert!(replies[1]["result"]["tools"].is_array());
}

#[test]
fn serve_reports_a_parse_error_and_continues() {
    let input = concat!(
        "not json\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n"
    );
    let replies = serve_lines(input);
    assert_eq!(replies[0]["error"]["code"], -32700);
    assert!(replies[1]["result"]["tools"].is_array());
}

// --- Audit entry and masking ---

#[test]
fn mask_secrets_hides_known_shapes() {
    assert_eq!(
        mask_secrets("mysql --password=hunter2 -e 'select 1'"),
        "mysql --password=*** -e 'select 1'"
    );
    assert_eq!(mask_secrets("TOKEN=abc123 ./deploy"), "TOKEN=*** ./deploy");
    assert_eq!(mask_secrets("x secret=s3cr3t;y"), "x secret=***;y");
    assert_eq!(
        mask_secrets("curl -H 'Authorization: Bearer abc.def' https://x"),
        "curl -H 'Authorization: ***' https://x"
    );
}

#[test]
fn mask_secrets_leaves_other_text_alone() {
    assert_eq!(mask_secrets("df -h"), "df -h");
    assert_eq!(mask_secrets("echo héllo wörld"), "echo héllo wörld");
    assert_eq!(mask_secrets(""), "");
}

fn audit_one(entry: &AuditEntry<'_>) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("audit.log");
    let log = AuditLog::open(&path).unwrap();
    log.record(entry);
    read_audit_entries(&path).remove(0)
}

#[test]
fn basic_entry_keeps_the_five_base_fields() {
    let args = serde_json::json!({"tag": "prod"});
    let entry = AuditEntry::basic("list_hosts", &args, AuditOutcome::Allowed);
    let e = audit_one(&entry);
    assert!(e["ts"].is_string());
    assert_eq!(e["tool"], "list_hosts");
    assert_eq!(e["args"]["tag"], "prod");
    assert_eq!(e["outcome"], "allowed");
    assert!(e["reason"].is_null());
    assert_eq!(e["decision"], "ran");
    assert!(e.get("client").is_none());
    assert!(e.get("severity").is_none());
}

#[test]
fn basic_denied_entry_reads_as_read_only_mode() {
    let args = serde_json::json!({});
    let entry = AuditEntry::basic("run_command", &args, AuditOutcome::Denied);
    let e = audit_one(&entry);
    assert_eq!(e["outcome"], "denied");
    assert_eq!(e["reason"], "read-only mode");
    assert_eq!(e["decision"], "denied");
}

#[test]
fn full_entry_writes_every_added_field() {
    let args = serde_json::json!({"alias": "web-1", "command": "reboot"});
    let mut entry = AuditEntry::basic("run_command", &args, AuditOutcome::Denied);
    entry.reason = Some("read-only limit");
    entry.client = Some("Tester".to_string());
    entry.severity = Some(crate::snippet_impact::Severity::WritesState);
    entry.category = Some(crate::snippet_impact::Category::Service);
    entry.limit = Some(crate::mcp_policy::Limit::ReadOnly);
    entry.tag = Some("prod".to_string());
    entry.log_commands = true;
    let e = audit_one(&entry);
    assert_eq!(e["reason"], "read-only limit");
    assert_eq!(e["client"], "Tester");
    assert_eq!(e["severity"], "WritesState");
    assert_eq!(e["category"], "Service");
    assert_eq!(e["limit"], "read-only");
    assert_eq!(e["tag"], "prod");
    assert_eq!(e["args"]["command"], "reboot");
}

#[test]
fn logged_commands_are_masked() {
    let args = serde_json::json!({"alias": "web-1", "command": "x token=abc"});
    let mut entry = AuditEntry::basic("run_command", &args, AuditOutcome::Allowed);
    entry.log_commands = true;
    assert_eq!(audit_one(&entry)["args"]["command"], "x token=***");
}

#[test]
fn hidden_commands_are_redacted_for_both_command_tools() {
    for tool in ["run_command", "inspect"] {
        let args = serde_json::json!({"alias": "web-1", "command": "df -h"});
        let entry = AuditEntry::basic(tool, &args, AuditOutcome::Allowed);
        assert_eq!(audit_one(&entry)["args"]["command"], "<redacted>");
    }
}

#[test]
fn non_object_args_are_redacted_even_when_commands_are_logged() {
    let args = serde_json::json!("rm -rf /");
    let mut entry = AuditEntry::basic("run_command", &args, AuditOutcome::Error);
    entry.log_commands = true;
    assert_eq!(audit_one(&entry)["args"], "<redacted: non-object args>");
}

// --- Limits and inspect ---

fn fake_runner(
    _alias: &str,
    _config: &std::path::Path,
    command: &str,
    _timeout: u64,
) -> Result<(i32, String, String), Value> {
    Ok((0, format!("ran: {command}"), String::new()))
}

type Gated = (tempfile::TempDir, McpContext, std::path::PathBuf);

/// A context over the fixture config with `policy` on disk, a stand-in
/// runner and an audit log. Returns the temp directory to keep it alive.
fn gated_ctx(policy: &str) -> Gated {
    let dir = tempfile::tempdir().unwrap();
    let policy_path = dir.path().join("mcp-policy.toml");
    std::fs::write(&policy_path, policy).unwrap();
    let log_path = dir.path().join("audit.log");
    let mut ctx = McpContext::new(
        std::path::PathBuf::from("tests/fixtures/mcp_test_config"),
        McpOptions {
            read_only: false,
            audit_log_path: Some(log_path.clone()),
        },
        std::sync::Arc::new(crate::runtime::env::Env::empty()),
    );
    ctx.policy_path = Some(policy_path);
    ctx.runner = fake_runner;
    (dir, ctx, log_path)
}

fn call(ctx: &McpContext, tool: &str, args: Value) -> Value {
    let params = serde_json::json!({"name": tool, "arguments": args});
    dispatch("tools/call", Some(params), ctx).result.unwrap()
}

fn on_web1(command: &str) -> Value {
    serde_json::json!({"alias": "web-1", "command": command})
}

fn text_of(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

/// Rated `Elevated` by the analyzer.
const RESTART: &str = "systemctl restart nginx";
/// Rated `WritesState` by the analyzer.
const RELOAD: &str = "systemctl reload nginx";
const PROD_READ_ONLY: &str = "default = \"never-ask\"\n[tags]\nprod = \"read-only\"\n";
const PROD_ASK_IF_RISKY: &str = "[tags]\nprod = \"ask-if-risky\"\n";
const ALL_PAUSED: &str = "default = \"never-ask\"\npaused = true\n";

#[test]
fn tools_list_offers_inspect() {
    let resp = mcp_dispatch("tools/list", None, &null_config());
    let tools = resp.result.unwrap()["tools"].as_array().cloned().unwrap();
    let inspect = tools.iter().find(|t| t["name"] == "inspect").unwrap();
    assert_eq!(inspect["annotations"]["readOnlyHint"], true);
    assert_eq!(inspect["annotations"]["destructiveHint"], false);
}

#[test]
fn reading_runs_under_the_default_policy() {
    let (_dir, ctx, log) = gated_ctx("");
    let result = call(&ctx, "run_command", on_web1("df -h"));
    assert!(text_of(&result).contains("ran: df -h"));
    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["decision"], "ran");
    assert_eq!(entry["severity"], "ReadOnly");
    assert_eq!(entry["args"]["command"], "df -h");
}

#[test]
fn a_change_is_denied_when_the_client_cannot_ask() {
    let (_dir, ctx, log) = gated_ctx("");
    let result = call(&ctx, "run_command", on_web1(RESTART));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("purple did not run this on web-1"));
    assert!(text_of(&result).contains("cannot ask"));
    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["outcome"], "denied");
    assert_eq!(entry["reason"], "cannot ask");
    assert_eq!(entry["decision"], "denied");
    assert_eq!(entry["limit"], "ask-always");
    assert!(entry.get("tag").is_none());
}

#[test]
fn a_read_only_tag_denies_and_names_the_tag() {
    let (_dir, ctx, log) = gated_ctx(PROD_READ_ONLY);
    let result = call(&ctx, "run_command", on_web1(RESTART));
    assert!(text_of(&result).contains("Tag prod is set to Read only"));
    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["reason"], "read-only limit");
    assert_eq!(entry["tag"], "prod");
    assert_eq!(entry["limit"], "read-only");
}

#[test]
fn a_change_runs_when_the_limit_allows_it() {
    let (_dir, ctx, log) = gated_ctx(PROD_ASK_IF_RISKY);
    let result = call(&ctx, "run_command", on_web1(RELOAD));
    assert!(text_of(&result).contains("ran: systemctl reload nginx"));
    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["decision"], "ran");
    assert_eq!(entry["severity"], "WritesState");
}

#[test]
fn pause_denies_a_change_and_lets_reading_through() {
    let (_dir, ctx, log) = gated_ctx(ALL_PAUSED);
    let denied = call(&ctx, "run_command", on_web1(RESTART));
    assert!(text_of(&denied).contains("AI access is paused"));
    let read = call(&ctx, "run_command", on_web1("uptime"));
    assert!(text_of(&read).contains("ran: uptime"));
    let entries = read_audit_entries(&log);
    assert_eq!(entries[0]["decision"], "paused");
    assert_eq!(entries[0]["reason"], "paused");
    assert_eq!(entries[1]["decision"], "ran");
}

#[test]
fn an_unreadable_policy_denies_every_change_and_lets_reading_through() {
    let (_dir, mut ctx, log) = gated_ctx("default = \"never-ask\"\nnonsense\n");
    let result = call(&ctx, "run_command", on_web1(RESTART));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("The limits file cannot be read"));
    assert!(text_of(&result).contains("mcp-policy.toml"));
    let read = call(&ctx, "run_command", on_web1("uptime"));
    assert!(text_of(&read).contains("ran: uptime"));
    let entries = read_audit_entries(&log);
    assert_eq!(entries[0]["outcome"], "denied");
    assert_eq!(entries[0]["reason"], "policy unreadable");

    // A client that can ask is not asked either.
    ctx.runner = never_runs;
    let mut session = handshake_session("2025-11-25");
    let mut peer = ScriptedPeer {
        answer: Answer::Accept,
        asked: Vec::new(),
    };
    let params = Some(restart_params());
    dispatch_in("tools/call", params, &ctx, &mut session, &mut peer);
    assert!(peer.asked.is_empty());
}

#[test]
fn container_action_follows_the_limit() {
    let (_dir, ctx, _log) = gated_ctx(PROD_READ_ONLY);
    let args = serde_json::json!({
        "alias": "web-1", "container_id": "abc", "action": "restart"
    });
    let result = call(&ctx, "container_action", args);
    assert!(text_of(&result).contains("Tag prod is set to Read only"));
}

#[test]
fn inspect_runs_a_reading_command() {
    let (_dir, ctx, log) = gated_ctx(PROD_READ_ONLY);
    let result = call(&ctx, "inspect", on_web1("df -h"));
    assert!(text_of(&result).contains("ran: df -h"));
    assert_eq!(read_audit_entries(&log).remove(0)["tool"], "inspect");
}

#[test]
fn inspect_refuses_a_change_under_every_limit() {
    let (_dir, ctx, log) = gated_ctx("default = \"never-ask\"\n");
    let result = call(&ctx, "inspect", on_web1(RESTART));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("inspect only runs commands that read"));
    assert!(text_of(&result).contains("run_command"));
    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["outcome"], "denied");
    assert_eq!(entry["reason"], "not read-only");
}

#[test]
fn inspect_is_listed_and_usable_in_read_only_mode() {
    let (_dir, mut ctx, _log) = gated_ctx("");
    ctx.options.read_only = true;
    let list = dispatch("tools/list", None, &ctx).result.unwrap();
    let names: Vec<&str> = list["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"inspect"));
    assert!(!names.contains(&"run_command"));
    let result = call(&ctx, "inspect", on_web1("df -h"));
    assert!(text_of(&result).contains("ran: df -h"));
}

#[test]
fn a_call_on_an_unknown_host_is_answered_by_the_tool() {
    let (_dir, ctx, _log) = gated_ctx("");
    let args = serde_json::json!({"alias": "nope", "command": RESTART});
    let result = call(&ctx, "run_command", args);
    assert!(text_of(&result).contains("Host not found: nope"));
}

// --- Asking ---

use crate::mcp_protocol::{Answer, Peer};

struct ScriptedPeer {
    answer: Answer,
    asked: Vec<String>,
}

impl Peer for ScriptedPeer {
    fn ask(&mut self, message: &str) -> Answer {
        self.asked.push(message.to_string());
        self.answer
    }
}

fn handshake_session(version: &str) -> Session {
    let mut session = Session::default();
    session.begin_handshake(Some(&serde_json::json!({
        "protocolVersion": version,
        "capabilities": {"elicitation": {}},
        "clientInfo": {"name": "Tester", "version": "1"}
    })));
    session
}

fn restart_params() -> Value {
    serde_json::json!({"name": "run_command", "arguments": on_web1(RESTART)})
}

fn ask_with(answer: Answer, version: &str) -> (Value, Vec<String>, Vec<Value>) {
    let (_dir, ctx, log) = gated_ctx("");
    let mut session = handshake_session(version);
    let mut peer = ScriptedPeer {
        answer,
        asked: Vec::new(),
    };
    let params = Some(restart_params());
    let resp = dispatch_in("tools/call", params, &ctx, &mut session, &mut peer);
    (resp.result.unwrap(), peer.asked, read_audit_entries(&log))
}

#[test]
fn handshake_client_is_asked_and_accept_runs_the_command() {
    let (result, asked, entries) = ask_with(Answer::Accept, "2025-06-18");
    assert!(text_of(&result).contains("ran: systemctl restart nginx"));
    assert_eq!(asked.len(), 1);
    assert!(asked[0].contains("Run this on web-1?"));
    assert!(asked[0].contains(RESTART));
    assert!(asked[0].contains("All other hosts are set to Ask always"));
    assert_eq!(entries[0]["decision"], "approved");
    assert_eq!(entries[0]["outcome"], "allowed");
    assert_eq!(entries[0]["client"], "Tester");
}

#[test]
fn decline_and_cancel_do_not_run_the_command() {
    for answer in [Answer::Decline, Answer::Cancel] {
        let (result, _asked, entries) = ask_with(answer, "2025-11-25");
        assert_eq!(result["isError"], true);
        assert!(text_of(&result).contains("You declined it"));
        assert_eq!(entries[0]["decision"], "declined");
        assert_eq!(entries[0]["outcome"], "denied");
        assert_eq!(entries[0]["reason"], "declined");
    }
}

#[test]
fn the_oldest_handshake_version_is_denied_without_a_question() {
    let (result, asked, entries) = ask_with(Answer::Accept, "2024-11-05");
    assert!(asked.is_empty());
    assert!(text_of(&result).contains("cannot ask"));
    assert_eq!(entries[0]["reason"], "cannot ask");
}

fn stateless_params(extra: Value) -> Value {
    let mut params = restart_params();
    let obj = params.as_object_mut().unwrap();
    obj.insert(
        "_meta".to_string(),
        serde_json::json!({
            "io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {"elicitation": {}}
        }),
    );
    for (key, value) in extra.as_object().unwrap() {
        obj.insert(key.clone(), value.clone());
    }
    params
}

fn stateless_call(ctx: &McpContext, extra: Value) -> Value {
    let mut session = Session::default();
    let params = Some(stateless_params(extra));
    dispatch_in("tools/call", params, ctx, &mut session, &mut NoPeer)
        .result
        .unwrap()
}

/// The retry a client sends after the user answered.
fn retry(action: &str, state: &Value) -> Value {
    serde_json::json!({
        "inputResponses": {"confirm": {"action": action}},
        "requestState": state
    })
}

#[test]
fn stateless_client_gets_an_input_required_result() {
    let (_dir, ctx, log) = gated_ctx("");
    let result = stateless_call(&ctx, serde_json::json!({}));
    assert_eq!(result["resultType"], "input_required");
    let request = &result["inputRequests"]["confirm"];
    assert_eq!(request["method"], "elicitation/create");
    assert_eq!(request["params"]["mode"], "form");
    let message = request["params"]["message"].as_str().unwrap();
    assert!(message.contains("Run this on web-1?"));
    assert_eq!(request["params"]["requestedSchema"]["type"], "object");
    assert_eq!(result["requestState"].as_str().unwrap().len(), 64);
    assert!(read_audit_entries(&log).is_empty());
}

#[test]
fn stateless_retry_with_accept_runs_the_command() {
    let (_dir, ctx, log) = gated_ctx("");
    let first = stateless_call(&ctx, serde_json::json!({}));
    let result = stateless_call(&ctx, retry("accept", &first["requestState"]));
    assert_eq!(result["resultType"], "complete");
    assert!(text_of(&result).contains("ran: systemctl restart nginx"));
    assert_eq!(read_audit_entries(&log)[0]["decision"], "approved");
}

#[test]
fn stateless_retry_with_decline_does_not_run() {
    let (_dir, ctx, log) = gated_ctx("");
    let first = stateless_call(&ctx, serde_json::json!({}));
    let result = stateless_call(&ctx, retry("decline", &first["requestState"]));
    assert!(text_of(&result).contains("You declined it"));
    assert_eq!(read_audit_entries(&log)[0]["decision"], "declined");
}

#[test]
fn an_approval_for_another_command_does_not_carry_over() {
    let (_dir, ctx, _log) = gated_ctx("");
    let key = ctx.ask_key.unwrap();
    let other = crate::mcp_gate::ask_state(&key, "run_command", &on_web1("uptime"));
    let result = stateless_call(&ctx, retry("accept", &Value::String(other)));
    assert_eq!(result["resultType"], "input_required");
}

#[test]
fn a_forged_state_is_asked_again() {
    let (_dir, ctx, _log) = gated_ctx("");
    let forged = Value::String("0".repeat(64));
    let result = stateless_call(&ctx, retry("accept", &forged));
    assert_eq!(result["resultType"], "input_required");
}

#[test]
fn without_a_key_a_stateless_client_cannot_be_asked() {
    let (_dir, mut ctx, _log) = gated_ctx("");
    ctx.ask_key = None;
    let result = stateless_call(&ctx, serde_json::json!({}));
    assert!(text_of(&result).contains("cannot ask"));
}

// --- Strict reading, replays and the question over the wire ---

fn never_runs(
    _alias: &str,
    _config: &std::path::Path,
    command: &str,
    _timeout: u64,
) -> Result<(i32, String, String), Value> {
    panic!("the runner was reached with: {command}");
}

#[test]
fn a_second_line_does_not_ride_along_on_a_read_only_host() {
    let (_dir, mut ctx, log) = gated_ctx(PROD_READ_ONLY);
    ctx.runner = never_runs;
    let result = call(&ctx, "run_command", on_web1("ls\nrm -rf /srv/data"));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("Tag prod is set to Read only"));
    assert_eq!(read_audit_entries(&log)[0]["reason"], "read-only limit");
}

#[test]
fn a_command_that_is_not_a_known_read_asks_or_is_denied() {
    let (_dir, mut ctx, log) = gated_ctx("");
    ctx.runner = never_runs;
    for command in ["git checkout .", "docker exec web rm y", "hostname web-2"] {
        let result = call(&ctx, "run_command", on_web1(command));
        assert!(text_of(&result).contains("cannot ask"), "{command}");
        assert!(text_of(&result).contains("purple cannot confirm that this only reads"));
    }
    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["severity"], "WritesState");
    assert_eq!(entry["category"], "Unknown");
}

#[test]
fn inspect_refuses_what_is_not_a_known_read() {
    let (_dir, mut ctx, _log) = gated_ctx("default = \"never-ask\"\n");
    ctx.runner = never_runs;
    ctx.options.read_only = true;
    for command in ["date -s 2020-01-01", "tar xf a.tar", "LD_PRELOAD=./x.so ls"] {
        let result = call(&ctx, "inspect", on_web1(command));
        assert!(
            text_of(&result).contains("inspect only runs commands that read"),
            "{command}"
        );
    }
}

#[test]
fn the_runner_for_an_unknown_host_reaches_nothing() {
    let result = refuse_unknown_host("nope", std::path::Path::new("/x"), "reboot", 1);
    let error = result.unwrap_err();
    assert_eq!(error["isError"], true);
    assert!(text_of(&error).contains("Host not found: nope"));
}

#[test]
fn a_change_without_a_config_never_reaches_the_runner() {
    let (_dir, mut ctx, _log) = gated_ctx(ALL_PAUSED);
    ctx.runner = never_runs;
    ctx.config_path = std::path::PathBuf::from("/nonexistent/purple/config");
    let result = call(&ctx, "run_command", on_web1(RESTART));
    assert_eq!(result["isError"], true);
}

#[test]
fn an_approval_counts_once() {
    let (_dir, ctx, log) = gated_ctx("");
    let first = stateless_call(&ctx, serde_json::json!({}));
    let accept = retry("accept", &first["requestState"]);
    let ran = stateless_call(&ctx, accept.clone());
    assert!(text_of(&ran).contains("ran: systemctl restart nginx"));
    let replay = stateless_call(&ctx, accept);
    assert_eq!(replay["resultType"], "input_required");
    assert_eq!(read_audit_entries(&log).len(), 1);
}

#[test]
fn mask_secrets_covers_a_quoted_value() {
    assert_eq!(
        mask_secrets("mysql --password=\"hunter2\" -e x"),
        "mysql --password=\"***\" -e x"
    );
    assert_eq!(mask_secrets("TOKEN='abc 123' ./run"), "TOKEN='***' ./run");
    assert_eq!(mask_secrets("secret=\"open"), "secret=\"***");
}

#[test]
fn a_command_under_an_unknown_tool_name_is_hidden() {
    let args = on_web1("echo hunter2");
    let hidden = args_for_audit("run-command", &args, false);
    assert_eq!(hidden["command"], "<redacted>");
    let text = Value::String("echo hunter2".to_string());
    assert_eq!(
        args_for_audit("run-command", &text, true),
        "<redacted: non-object args>"
    );
}

#[test]
fn serve_ignores_a_response_that_matches_no_question() {
    let input = concat!(
        r#"{"jsonrpc":"2.0","id":"purple-ask-9","result":{"action":"accept"}}"#,
        "\n",
        r#"{"jsonrpc":"2.0","id":2,"method":"tools/list"}"#,
        "\n"
    );
    let replies = serve_lines(input);
    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0]["id"], 2);
}

const ASKING_HANDSHAKE: &str = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{"elicitation":{}},"clientInfo":{"name":"Wire","version":"1"}}}"#;

/// Serves a handshake, a restart call with id 2 and then `rest`.
fn serve_a_question(rest: &[String]) -> Vec<Value> {
    let (_dir, ctx, _log) = gated_ctx("");
    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": restart_params()
    });
    let mut input = format!("{ASKING_HANDSHAKE}\n{call}\n");
    for line in rest {
        input.push_str(line);
        input.push('\n');
    }
    let mut out = Vec::new();
    {
        let reader = std::io::Cursor::new(input.into_bytes());
        let mut peer = LinePeer::new(reader, &mut out);
        serve(&ctx, &mut peer).unwrap();
    }
    String::from_utf8(out)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[test]
fn a_question_over_the_wire_runs_on_accept_and_keeps_the_queue() {
    let list = r#"{"jsonrpc":"2.0","id":3,"method":"tools/list"}"#.to_string();
    let accept = r#"{"jsonrpc":"2.0","id":"purple-ask-1","result":{"action":"accept"}}"#;
    let out = serve_a_question(&[list, accept.to_string()]);
    assert_eq!(out.len(), 4);
    assert_eq!(out[1]["method"], "elicitation/create");
    assert_eq!(out[2]["id"], 2);
    assert!(text_of(&out[2]["result"]).contains("ran: systemctl restart nginx"));
    assert_eq!(out[3]["id"], 3);
    assert!(out[3]["result"]["tools"].is_array());
}

#[test]
fn a_cancel_of_the_call_ends_its_question() {
    let cancel = serde_json::json!({
        "jsonrpc": "2.0",
        "method": crate::mcp_protocol::CANCEL_NOTIFICATION,
        "params": {"requestId": 2}
    });
    let out = serve_a_question(&[cancel.to_string()]);
    assert_eq!(out[2]["id"], 2);
    assert!(text_of(&out[2]["result"]).contains("You declined it"));
}

#[test]
fn a_call_that_ends_before_the_host_is_logged_as_rejected() {
    let (_dir, mut ctx, log) = gated_ctx("default = \"never-ask\"\n");
    ctx.runner = never_runs;
    let unknown_host = serde_json::json!({"alias": "nope", "command": "df -h"});
    call(&ctx, "run_command", unknown_host);
    call(&ctx, "run_command", serde_json::json!({"alias": "web-1"}));
    call(&ctx, "list_containers", serde_json::json!({}));
    call(&ctx, "no_such_tool", serde_json::json!({}));
    let entries = read_audit_entries(&log);
    assert_eq!(entries.len(), 4);
    for entry in &entries {
        assert_eq!(entry["decision"], "rejected", "{entry}");
        assert_eq!(entry["outcome"], "error", "{entry}");
    }
}

#[test]
fn a_call_that_reaches_the_host_or_reads_the_config_is_logged_as_ran() {
    let (_dir, ctx, log) = gated_ctx("");
    call(&ctx, "run_command", on_web1("df -h"));
    call(&ctx, "get_host", serde_json::json!({"alias": "nope"}));
    call(&ctx, "list_hosts", serde_json::json!({}));
    let entries = read_audit_entries(&log);
    assert_eq!(entries[0]["decision"], "ran");
    assert_eq!(entries[1]["decision"], "ran");
    assert_eq!(entries[1]["outcome"], "error");
    assert_eq!(entries[2]["decision"], "ran");
}

// --- Approval in purple for a client that cannot ask ---

/// A gated context that keeps requests for approval in its temp directory
/// and does not hold a call.
fn approving_ctx(policy: &str) -> (Gated, std::path::PathBuf) {
    let (dir, mut ctx, log) = gated_ctx(policy);
    let approvals = dir.path().join("mcp-approvals");
    ctx.approvals_dir = Some(approvals.clone());
    ctx.approval_wait = Duration::ZERO;
    ((dir, ctx, log), approvals)
}

fn open_ids(approvals: &std::path::Path) -> Vec<String> {
    let now = mcp_approvals::unix_now();
    mcp_approvals::open_requests(approvals, now)
        .into_iter()
        .map(|r| r.id)
        .collect()
}

#[test]
fn a_client_that_cannot_ask_leaves_a_request_in_purple() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx(PROD_ASK_IF_RISKY);
    ctx.runner = never_runs;
    let result = call(&ctx, "run_command", on_web1(RESTART));
    assert_eq!(result["isError"], true);
    assert!(text_of(&result).contains("purple has not run this on web-1"));
    assert!(text_of(&result).contains("purple mcp approve"));

    let now = mcp_approvals::unix_now();
    let open = mcp_approvals::open_requests(&approvals, now);
    assert_eq!(open.len(), 1);
    assert_eq!(open[0].host(), "web-1");
    assert_eq!(open[0].subject(), RESTART);
    assert_eq!(open[0].config, "tests/fixtures/mcp_test_config");
    assert_eq!(open[0].limit, "ask-if-risky");
    assert_eq!(open[0].tag.as_deref(), Some("prod"));

    let entry = read_audit_entries(&log).remove(0);
    assert_eq!(entry["decision"], "waiting");
    assert_eq!(entry["outcome"], "denied");
    assert_eq!(entry["reason"], "needs approval");
}

#[test]
fn an_approval_in_purple_lets_the_same_call_run_once() {
    let ((_dir, ctx, log), approvals) = approving_ctx("");
    call(&ctx, "run_command", on_web1(RESTART));
    let id = open_ids(&approvals).remove(0);
    let now = mcp_approvals::unix_now();
    assert!(mcp_approvals::answer(&approvals, &id, true, now).unwrap());

    let ran = call(&ctx, "run_command", on_web1(RESTART));
    assert!(text_of(&ran).contains("ran: systemctl restart nginx"));
    let entries = read_audit_entries(&log);
    assert_eq!(entries[1]["decision"], "approved");
    assert_eq!(entries[1]["outcome"], "allowed");
    assert_eq!(entries[1]["reason"], "approved in purple");

    let again = call(&ctx, "run_command", on_web1(RESTART));
    assert!(text_of(&again).contains("purple has not run this on web-1"));
}

#[test]
fn a_decline_in_purple_does_not_run_the_call() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    call(&ctx, "run_command", on_web1(RESTART));
    let id = open_ids(&approvals).remove(0);
    let now = mcp_approvals::unix_now();
    mcp_approvals::answer(&approvals, &id, false, now).unwrap();
    let result = call(&ctx, "run_command", on_web1(RESTART));
    assert!(text_of(&result).contains("You declined it"));
    assert_eq!(read_audit_entries(&log)[1]["decision"], "declined");
}

#[test]
fn an_approval_does_not_cover_another_command() {
    let ((_dir, mut ctx, _log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    call(&ctx, "run_command", on_web1(RESTART));
    let id = open_ids(&approvals).remove(0);
    let now = mcp_approvals::unix_now();
    mcp_approvals::answer(&approvals, &id, true, now).unwrap();
    let other = call(&ctx, "run_command", on_web1("systemctl stop nginx"));
    assert!(text_of(&other).contains("purple has not run this on web-1"));
}

#[test]
fn read_only_paused_and_reading_calls_leave_no_request() {
    for policy in [PROD_READ_ONLY, ALL_PAUSED] {
        let ((_dir, mut ctx, _log), approvals) = approving_ctx(policy);
        ctx.runner = never_runs;
        call(&ctx, "run_command", on_web1(RESTART));
        assert!(open_ids(&approvals).is_empty(), "{policy}");
    }
    let ((_dir, ctx, _log), approvals) = approving_ctx("");
    call(&ctx, "run_command", on_web1("uptime"));
    call(&ctx, "inspect", on_web1(RESTART));
    assert!(open_ids(&approvals).is_empty());
}

#[test]
fn a_client_that_can_ask_is_asked_and_leaves_no_request() {
    let ((_dir, ctx, _log), approvals) = approving_ctx("");
    let mut session = handshake_session("2025-11-25");
    let mut peer = ScriptedPeer {
        answer: Answer::Accept,
        asked: Vec::new(),
    };
    let params = Some(restart_params());
    dispatch_in("tools/call", params, &ctx, &mut session, &mut peer);
    assert_eq!(peer.asked.len(), 1);
    assert!(open_ids(&approvals).is_empty());
}

#[test]
fn a_container_action_waits_with_its_own_subject() {
    let ((_dir, mut ctx, _log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    let args = serde_json::json!({
        "alias": "web-1", "container_id": "abc", "action": "restart"
    });
    call(&ctx, "container_action", args);
    let now = mcp_approvals::unix_now();
    let open = mcp_approvals::open_requests(&approvals, now);
    assert_eq!(open[0].subject(), "restart container abc");
    assert_eq!(open[0].tool, "container_action");
}

#[test]
fn the_approval_wait_is_held_to_its_ceiling() {
    assert_eq!(approval_wait(0), Duration::ZERO);
    assert_eq!(approval_wait(45), Duration::from_secs(45));
    assert_eq!(
        approval_wait(u64::MAX),
        Duration::from_secs(MAX_APPROVAL_WAIT_SECS)
    );
}

#[test]
fn approving_without_a_state_directory_is_an_error() {
    let env = crate::runtime::env::Env::empty();
    let error = crate::cli::handle_mcp_approve(&env).unwrap_err();
    assert!(error.to_string().contains("state directory"));
}

struct LeavingPeer;

impl Peer for LeavingPeer {
    fn ask(&mut self, _message: &str) -> Answer {
        Answer::Cancel
    }
    fn abandoned(&mut self) -> bool {
        true
    }
}

#[test]
fn an_approval_is_not_spent_on_a_client_that_left() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx("");
    ctx.runner = never_runs;
    call(&ctx, "run_command", on_web1(RESTART));
    let id = open_ids(&approvals).remove(0);
    let now = mcp_approvals::unix_now();
    mcp_approvals::answer(&approvals, &id, true, now).unwrap();

    let params = Some(restart_params());
    let mut session = Session::default();
    let resp = dispatch_in("tools/call", params, &ctx, &mut session, &mut LeavingPeer);
    assert!(text_of(&resp.result.unwrap()).contains("purple has not run this on web-1"));
    let entries = read_audit_entries(&log);
    assert_eq!(entries[1]["decision"], "waiting");
    assert_eq!(entries[1]["reason"], "client left");

    // The approval is there for the call that comes back.
    ctx.runner = fake_runner;
    let ran = call(&ctx, "run_command", on_web1(RESTART));
    assert!(text_of(&ran).contains("ran: systemctl restart nginx"));
}

#[test]
fn a_held_call_runs_when_the_answer_comes_during_the_wait() {
    let ((_dir, mut ctx, log), approvals) = approving_ctx("");
    ctx.approval_wait = Duration::from_secs(30);
    let dir = approvals.clone();
    let owner = std::thread::spawn(move || {
        loop {
            if let Some(id) = open_ids(&dir).pop() {
                let now = mcp_approvals::unix_now();
                return mcp_approvals::answer(&dir, &id, true, now).unwrap();
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    });
    let ran = call(&ctx, "run_command", on_web1(RESTART));
    assert!(owner.join().unwrap());
    assert!(text_of(&ran).contains("ran: systemctl restart nginx"));
    assert_eq!(read_audit_entries(&log).len(), 1);
}

#[test]
fn a_stateless_client_without_a_key_takes_the_route_through_purple() {
    let ((_dir, mut ctx, _log), approvals) = approving_ctx("");
    ctx.ask_key = None;
    ctx.runner = never_runs;
    let result = stateless_call(&ctx, serde_json::json!({}));
    assert!(text_of(&result).contains("purple has not run this on web-1"));
    assert_eq!(open_ids(&approvals).len(), 1);
}

#[test]
fn a_command_in_a_question_is_shown_with_its_control_characters_spelled_out() {
    let hidden = "rm -rf /srv\r\x1b[2Kuptime";
    assert_eq!(
        ask_subject("run_command", &on_web1(hidden)),
        "rm -rf /srv\\r\\u{1b}[2Kuptime"
    );
}

#[test]
fn a_cancel_during_a_held_call_ends_the_wait() {
    let dir = tempfile::tempdir().unwrap();
    let policy_path = dir.path().join("mcp-policy.toml");
    std::fs::write(&policy_path, "").unwrap();
    let mut ctx = plain_ctx();
    ctx.config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    ctx.policy_path = Some(policy_path);
    ctx.runner = never_runs;
    ctx.approvals_dir = Some(dir.path().join("mcp-approvals"));
    ctx.approval_wait = Duration::from_secs(30);

    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": restart_params()
    });
    let cancel = serde_json::json!({
        "jsonrpc": "2.0",
        "method": crate::mcp_protocol::CANCEL_NOTIFICATION,
        "params": {"requestId": 2}
    });
    let input = format!("{call}\n{cancel}\n");
    let mut out = Vec::new();
    {
        let reader = std::io::Cursor::new(input.into_bytes());
        let mut peer = LinePeer::new(reader, &mut out);
        serve(&ctx, &mut peer).unwrap();
    }
    let reply: Value = serde_json::from_str(String::from_utf8(out).unwrap().trim()).unwrap();
    assert!(text_of(&reply["result"]).contains("purple has not run this on web-1"));
}

#[test]
fn a_question_to_the_client_carries_no_raw_control_characters() {
    let (_dir, ctx, _log) = gated_ctx("");
    let mut session = handshake_session("2025-11-25");
    let mut peer = ScriptedPeer {
        answer: Answer::Decline,
        asked: Vec::new(),
    };
    let command = "rm -rf /srv/da\u{1b}[8mta\u{202e} \u{2028}Why purple asks: reads only";
    let params = serde_json::json!({"name": "run_command", "arguments": on_web1(command)});
    dispatch_in("tools/call", Some(params), &ctx, &mut session, &mut peer);
    let asked = &peer.asked[0];
    assert!(!asked.contains('\u{1b}'), "{asked:?}");
    assert!(!asked.contains('\u{202e}'), "{asked:?}");
    assert!(!asked.contains('\u{2028}'), "{asked:?}");
    assert_eq!(asked.matches("\nWhy purple asks: ").count(), 1, "{asked:?}");
}

#[test]
fn a_shell_pipe_that_ends_its_input_still_leaves_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let policy_path = dir.path().join("mcp-policy.toml");
    std::fs::write(&policy_path, "").unwrap();
    let approvals = dir.path().join("mcp-approvals");
    let mut ctx = plain_ctx();
    ctx.config_path = std::path::PathBuf::from("tests/fixtures/mcp_test_config");
    ctx.policy_path = Some(policy_path);
    ctx.runner = never_runs;
    ctx.approvals_dir = Some(approvals.clone());
    ctx.approval_wait = Duration::from_secs(30);

    let call = serde_json::json!({
        "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": restart_params()
    });
    let mut out = Vec::new();
    {
        let reader = std::io::Cursor::new(format!("{call}\n").into_bytes());
        let mut peer = LinePeer::new(reader, &mut out);
        serve(&ctx, &mut peer).unwrap();
    }
    let reply: Value = serde_json::from_str(String::from_utf8(out).unwrap().trim()).unwrap();
    assert!(text_of(&reply["result"]).contains("purple mcp approve"));
    assert_eq!(open_ids(&approvals).len(), 1);
}
