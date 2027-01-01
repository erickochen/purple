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
    assert_eq!(tools.len(), 7);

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
    let listing: serde_json::Value = serde_json::from_str(text).unwrap();
    let hosts = listing["hosts"].as_array().unwrap();
    assert_eq!(hosts.len(), 2);
    assert_eq!(hosts[0]["alias"], "web-1");
    assert_eq!(listing["total"], 2);
    // The handshake above asked for a revision without structured results.
    assert!(resp["result"].get("structuredContent").is_none());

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

// A client can start purple with a literal `${HOME}` in its arguments. The
// server expands it and reads the config at that path.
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
    let listing: serde_json::Value = serde_json::from_str(text).unwrap();
    let hosts = listing["hosts"].as_array().unwrap();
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
    assert_eq!(shown.trim(), "No call is waiting.");
}

/// Far over what any step takes on a loaded machine and far under the life
/// of the stand-in for ssh.
#[cfg(unix)]
const PATIENCE: std::time::Duration = std::time::Duration::from_secs(60);

/// How often a waiting test looks again.
#[cfg(unix)]
const POLL_PAUSE: std::time::Duration = std::time::Duration::from_millis(10);

#[cfg(unix)]
fn wait_until(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + PATIENCE;
    while !holds() {
        assert!(std::time::Instant::now() < deadline, "{what}");
        std::thread::sleep(POLL_PAUSE);
    }
}

/// Writes a stand-in for ssh into `dir`. For a call it notes its process id
/// in the file `pid` beside it and stays. Without `-F` it ends at once.
#[cfg(unix)]
fn write_ssh_that_stays(dir: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("ssh");
    let pid_file = dir.join("pid");
    let note = pid_file.display();
    let text = format!(
        "#!/bin/sh\n\
         [ \"$1\" = -F ] || exit 0\n\
         echo $$ > '{note}.new' && mv '{note}.new' '{note}'\n\
         exec sleep 600\n"
    );
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A script run right after it is written can be busy on Linux.
    wait_until("the stand-in starts", || {
        Command::new(&script).output().is_ok()
    });
    pid_file
}

#[cfg(unix)]
fn is_alive(pid: &str) -> bool {
    Command::new("kill")
        .args(["-0", pid])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

/// Ends the server when a test fails halfway.
#[cfg(unix)]
struct Server(std::process::Child);

#[cfg(unix)]
impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the server with the programs in `programs` in front of the others.
/// Returns it with its input and what it sends.
#[cfg(unix)]
fn start_with(
    programs: &std::path::Path,
    home: &std::path::Path,
) -> (
    Server,
    std::process::ChildStdin,
    std::sync::mpsc::Receiver<serde_json::Value>,
) {
    let mut path = vec![programs.to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let child = sandboxed(home)
        .args(["--config", "tests/fixtures/mcp_test_config", "mcp"])
        .env("PATH", std::env::join_paths(path).unwrap())
        .spawn()
        .expect("Failed to start purple mcp");
    let mut server = Server(child);
    let stdin = server.0.stdin.take().unwrap();
    let stdout = BufReader::new(server.0.stdout.take().unwrap());
    // Read on a thread, so a message that does not come fails the test.
    let (sender, messages) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for line in stdout.lines().map_while(Result::ok) {
            let message: serde_json::Value = serde_json::from_str(&line).unwrap();
            if sender.send(message).is_err() {
                return;
            }
        }
    });
    (server, stdin, messages)
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_ping_is_answered_while_ssh_runs() {
    let home = tempfile::tempdir().unwrap();
    let programs = tempfile::tempdir().unwrap();
    let pid_file = write_ssh_that_stays(programs.path());
    let (mut server, mut stdin, messages) = start_with(programs.path(), home.path());
    let mut send = |id: i64, method: &str, params: serde_json::Value| {
        let message = serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        });
        send_notification(&mut stdin, &message);
    };
    let handshake = serde_json::json!({"protocolVersion": "2025-11-25", "capabilities": {}});
    send(1, "initialize", handshake);
    assert_eq!(messages.recv_timeout(PATIENCE).unwrap()["id"], 1);
    let call = serde_json::json!({
        "name": "run_command",
        "arguments": {"alias": "web-1", "command": "uptime", "timeout": 300}
    });
    send(2, "tools/call", call);
    wait_until("ssh runs", || pid_file.exists());
    send(3, "ping", serde_json::json!({}));
    let pong = messages.recv_timeout(PATIENCE).expect("an answer");
    assert_eq!(
        pong,
        serde_json::json!({"jsonrpc": "2.0", "id": 3, "result": {}})
    );
    drop(stdin);
    assert_eq!(messages.recv_timeout(PATIENCE).unwrap()["id"], 2);
    assert!(messages.recv_timeout(PATIENCE).is_err(), "nothing follows");
    assert!(server.0.wait().unwrap().success());
}

#[test]
fn mcp_e2e_a_subscription_ends_with_a_result_when_the_input_closes() {
    let home = tempfile::tempdir().unwrap();
    let mut child = sandboxed(home.path())
        .args(["--config", "tests/fixtures/mcp_test_config", "mcp"])
        .spawn()
        .expect("Failed to start purple mcp");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let meta = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {}
    });
    let resp = send_and_receive(
        &mut stdin,
        &mut stdout,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": "sub-1",
            "method": "subscriptions/listen",
            "params": {"_meta": meta, "notifications": {"toolsListChanged": true}}
        }),
    );
    assert_eq!(resp["method"], "notifications/subscriptions/acknowledged");
    assert_eq!(resp["params"]["notifications"], serde_json::json!({}));
    drop(stdin);
    let rest: Vec<serde_json::Value> = stdout
        .lines()
        .map(|line| serde_json::from_str(&line.unwrap()).unwrap())
        .collect();
    assert_eq!(rest.len(), 2, "{rest:?}");
    let (cancel, end) = (&rest[0], &rest[1]);
    assert_eq!(
        cancel["method"],
        concat!("notifications/cancel", "led"),
        "{cancel}"
    );
    assert_eq!(cancel["params"]["requestId"], "sub-1");
    assert_eq!(end["id"], "sub-1");
    assert_eq!(end["result"]["resultType"], "complete");
    assert!(child.wait().unwrap().success());
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_cancel_ends_ssh_and_gets_no_response() {
    let home = tempfile::tempdir().unwrap();
    let programs = tempfile::tempdir().unwrap();
    let pid_file = write_ssh_that_stays(programs.path());
    let (mut server, mut stdin, messages) = start_with(programs.path(), home.path());

    send_notification(
        &mut stdin,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {
                "name": "run_command",
                "arguments": {"alias": "web-1", "command": "uptime", "timeout": 300}
            }
        }),
    );
    wait_until("ssh runs", || pid_file.exists());
    let pid = std::fs::read_to_string(&pid_file).unwrap();
    let pid = pid.trim();
    assert!(is_alive(pid));

    let canceled = concat!("notifications/cancel", "led");
    send_notification(
        &mut stdin,
        &serde_json::json!({
            "jsonrpc": "2.0",
            "method": canceled,
            "params": {"requestId": 1, "reason": "test"}
        }),
    );
    send_notification(
        &mut stdin,
        &serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"}),
    );
    wait_until("ssh is gone", || !is_alive(pid));
    let reply = messages.recv_timeout(PATIENCE).expect("an answer");
    assert_eq!(reply["id"], 2, "the canceled call gets no response");
    assert_eq!(reply["result"]["tools"].as_array().unwrap().len(), 7);

    drop(stdin);
    let end = messages.recv_timeout(PATIENCE);
    let closed = std::sync::mpsc::RecvTimeoutError::Disconnected;
    assert_eq!(end, Err(closed), "nothing follows");
    assert!(server.0.wait().unwrap().success());

    let audit = home.path().join(".purple").join("mcp-audit.log");
    let log = std::fs::read_to_string(audit).unwrap();
    let entry: serde_json::Value = serde_json::from_str(log.trim()).unwrap();
    assert_eq!(entry["outcome"], "error");
    assert_eq!(entry["decision"], "ran");
    assert_eq!(entry["reason"], "client left");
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
    assert_eq!(resp["result"]["tools"].as_array().unwrap().len(), 7);

    drop(stdin);
    child.wait().unwrap();
}
