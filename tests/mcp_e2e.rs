use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};

fn send_and_receive(
    stdin: &mut impl Write,
    stdout: &mut impl BufRead,
    request: &serde_json::Value,
) -> serde_json::Value {
    let json = serde_json::to_string(request).unwrap();
    writeln!(stdin, "{json}").unwrap();
    stdin.flush().unwrap();
    let mut line = String::new();
    stdout.read_line(&mut line).unwrap();
    serde_json::from_str(line.trim()).unwrap()
}

fn send_notification(stdin: &mut impl Write, request: &serde_json::Value) {
    let json = serde_json::to_string(request).unwrap();
    writeln!(stdin, "{json}").unwrap();
    stdin.flush().unwrap();
}

/// Variables that move purple's directories away from `HOME`.
const LAYOUT_VARS: [&str; 8] = [
    "PURPLE_CONFIG_DIR",
    "PURPLE_DATA_DIR",
    "PURPLE_STATE_DIR",
    "PURPLE_CACHE_DIR",
    "XDG_CONFIG_HOME",
    "XDG_DATA_HOME",
    "XDG_STATE_HOME",
    "XDG_CACHE_HOME",
];

/// The purple binary with every user directory under `home`, so a test
/// run reads and writes nothing outside it.
fn sandboxed(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_purple"));
    command.env("HOME", home);
    for var in LAYOUT_VARS {
        command.env_remove(var);
    }
    command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    command
}

#[test]
fn mcp_e2e_full_session() {
    let home = tempfile::tempdir().unwrap();
    let mut child = sandboxed(home.path())
        .args(["--config", "tests/fixtures/mcp_test_config", "mcp"])
        .spawn()
        .expect("Failed to start purple mcp");

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    // 1. Initialize
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        }),
    );
    assert_eq!(resp["id"], 1);
    assert_eq!(resp["result"]["protocolVersion"], "2024-11-05");
    assert_eq!(resp["result"]["serverInfo"]["name"], "purple");

    // 2. Initialized notification (no response expected)
    send_notification(
        &mut stdin,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": "notifications/initialized"
        }),
    );

    // 3. List tools
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/list"
        }),
    );
    assert_eq!(resp["id"], 2);
    let tools = resp["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 6);

    // 4. Call list_hosts
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "list_hosts",
                "arguments": {}
            }
        }),
    );
    assert_eq!(resp["id"], 3);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<serde_json::Value> = serde_json::from_str(text).unwrap();
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0]["alias"], "web-1");

    // 5. Call get_host
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "get_host",
                "arguments": {"alias": "web-1"}
            }
        }),
    );
    assert_eq!(resp["id"], 4);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    let host: serde_json::Value = serde_json::from_str(text).unwrap();
    assert_eq!(host["hostname"], "10.0.1.5");
    assert_eq!(host["provider"], "aws");

    // 6. Unknown method
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "bogus/method"
        }),
    );
    assert_eq!(resp["id"], 5);
    assert_eq!(resp["error"]["code"], -32601);

    let audit = home.path().join(".purple").join("mcp-audit.log");
    assert!(audit.exists(), "the audit log belongs under the temp home");

    // Close stdin to signal EOF
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}

// Regression for the .mcpb-on-Claude-Desktop bug: Claude Desktop did not
// substitute `${HOME}` in mcp_config.args before spawning purple, so purple
// got `${HOME}/.ssh/config` literally and silently returned an empty host
// list. The unit tests for `expand_user_path` cover the function in isolation;
// this test covers the full subprocess chain that mirrors how the .mcpb
// bundle launches in production.
#[test]
fn mcp_subprocess_expands_literal_home_in_args() {
    use tempfile::TempDir;

    let tmp = TempDir::new().unwrap();
    let home = tmp.path();
    let ssh_dir = home.join(".ssh");
    std::fs::create_dir_all(&ssh_dir).unwrap();
    std::fs::write(
        ssh_dir.join("config"),
        "Host smoke-${HOME}-test\n  HostName 10.99.0.1\n  User testuser\n",
    )
    .unwrap();

    let audit_log = home.join(".purple").join("mcp-audit.log");

    let mut child = sandboxed(home)
        .args([
            "--config",
            "${HOME}/.ssh/config",
            "mcp",
            "--read-only",
            "--audit-log",
            "${HOME}/.purple/mcp-audit.log",
        ])
        .spawn()
        .expect("Failed to start purple mcp");

    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": {
                "protocolVersion": "2024-11-05",
                "capabilities": {},
                "clientInfo": {"name": "test", "version": "1.0"}
            }
        }),
    );
    assert_eq!(resp["result"]["serverInfo"]["name"], "purple");

    send_notification(
        &mut stdin,
        &serde_json::json!({"jsonrpc": "2.0", "method": "notifications/initialized"}),
    );

    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {"name": "list_hosts", "arguments": {}}
        }),
    );

    let result = &resp["result"];
    assert_ne!(
        result["isError"].as_bool(),
        Some(true),
        "literal ${{HOME}} arg must expand to real home; got error: {result}"
    );
    let text = result["content"][0]["text"].as_str().unwrap();
    let hosts: Vec<serde_json::Value> = serde_json::from_str(text).unwrap();
    assert_eq!(
        hosts.len(),
        1,
        "expected the single seeded host, got: {text}"
    );
    assert_eq!(hosts[0]["hostname"], "10.99.0.1");

    drop(stdin);
    child.wait().unwrap();

    assert!(
        audit_log.exists(),
        "audit log path with literal ${{HOME}} must expand and write to: {}",
        audit_log.display()
    );
}

#[test]
fn mcp_e2e_stateless_discover_then_a_change_waits_for_approval() {
    let home = tempfile::tempdir().unwrap();
    let mut child = sandboxed(home.path())
        .args([
            "--config",
            "tests/fixtures/mcp_test_config",
            "mcp",
            "--approval-wait",
            "0",
        ])
        .spawn()
        .expect("Failed to start purple mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let meta = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientInfo": {"name": "e2e", "version": "1"},
        "io.modelcontextprotocol/clientCapabilities": {}
    });

    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": "discover-1",
            "method": "server/discover",
            "params": {"_meta": meta}
        }),
    );
    assert_eq!(resp["id"], "discover-1");
    assert_eq!(resp["result"]["resultType"], "complete");
    assert_eq!(resp["result"]["supportedVersions"][0], "2026-07-28");

    let command = "systemctl restart nginx";
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "tools/call",
            "params": {
                "_meta": meta,
                "name": "run_command",
                "arguments": {"alias": "web-1", "command": command}
            }
        }),
    );
    assert_eq!(resp["result"]["isError"], true);
    let text = resp["result"]["content"][0]["text"].as_str().unwrap();
    assert!(text.contains("purple has not run this on web-1"));
    assert!(text.contains("purple mcp approve"));

    drop(stdin);
    child.wait().unwrap();

    let audit = home.path().join(".purple").join("mcp-audit.log");
    let log = std::fs::read_to_string(audit).unwrap();
    let first = log.lines().next().unwrap();
    let entry: serde_json::Value = serde_json::from_str(first).unwrap();
    assert_eq!(entry["decision"], "waiting");
    assert_eq!(entry["client"], "e2e");
    assert_eq!(entry["args"]["command"], command);

    // `purple mcp approve` shows the request and takes the answer.
    let mut approve = sandboxed(home.path())
        .args(["mcp", "approve"])
        .spawn()
        .expect("Failed to start purple mcp approve");
    approve.stdin.take().unwrap().write_all(b"y\n").unwrap();
    let output = approve.wait_with_output().unwrap();
    assert!(output.status.success());
    let shown = String::from_utf8(output.stdout).unwrap();
    assert!(shown.contains("e2e asks:"), "{shown}");
    assert!(shown.contains("Run this on web-1?"), "{shown}");
    assert!(shown.contains(command), "{shown}");
    assert!(shown.contains("Approved."), "{shown}");

    let approvals = home.path().join(".purple").join("mcp-approvals");
    let files: Vec<_> = std::fs::read_dir(approvals).unwrap().flatten().collect();
    assert_eq!(files.len(), 1);
    let stored = std::fs::read_to_string(files[0].path()).unwrap();
    let request: serde_json::Value = serde_json::from_str(&stored).unwrap();
    assert_eq!(request["status"], "approved");

    // With nothing open it says so.
    let again = sandboxed(home.path())
        .args(["mcp", "approve"])
        .stdin(Stdio::null())
        .output()
        .unwrap();
    let shown = String::from_utf8(again.stdout).unwrap();
    assert_eq!(shown.trim(), "No request waits for approval.");
}

#[test]
fn mcp_e2e_unknown_method_gets_an_error_and_the_server_stays_up() {
    let home = tempfile::tempdir().unwrap();
    let mut child = sandboxed(home.path())
        .args(["--config", "tests/fixtures/mcp_test_config", "mcp"])
        .spawn()
        .expect("Failed to start purple mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());

    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "no/such"}),
    );
    assert_eq!(resp["error"]["code"], -32601);

    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    assert_eq!(resp["result"]["tools"].as_array().unwrap().len(), 6);

    drop(stdin);
    child.wait().unwrap();
}
