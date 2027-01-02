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
    // The lock file of the directory is no request.
    let files: Vec<_> = std::fs::read_dir(approvals)
        .unwrap()
        .flatten()
        .filter(|file| !file.path().ends_with("requests.purple_lock"))
        .collect();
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

/// Leaves one request open for the user whose home is `home`. Gives back the
/// folder of the requests and the file of this one.
#[cfg(unix)]
fn open_request_in(home: &std::path::Path) -> (std::path::PathBuf, std::path::PathBuf) {
    use purple_ssh::mcp_approvals::{Request, unix_now};
    let args = serde_json::json!({"alias": "web-1", "command": "systemctl restart nginx"});
    let config = std::path::Path::new("/cfg");
    let request = Request::open("run_command", &args, config, unix_now());
    let approvals = home.join(".purple").join("mcp-approvals");
    std::fs::create_dir_all(&approvals).unwrap();
    let file = approvals.join(format!("{}.json", request.id));
    std::fs::write(&file, serde_json::to_vec(&request).unwrap()).unwrap();
    (approvals, file)
}

/// `purple mcp approve` with its question on screen, ready for an answer.
#[cfg(unix)]
fn approve_that_asks(home: &std::path::Path) -> (std::process::Child, impl BufRead + use<>) {
    let mut approve = sandboxed(home).args(["mcp", "approve"]).spawn().unwrap();
    let mut shown = BufReader::new(approve.stdout.take().unwrap());
    let mut text = Vec::new();
    while !text.ends_with(b"[y/n] ") {
        let read = shown.read_until(b' ', &mut text).unwrap();
        assert!(read > 0, "{}", String::from_utf8_lossy(&text));
    }
    (approve, shown)
}

/// Waits for `approve` to end and gives back what it showed after its answer.
#[cfg(unix)]
fn said_after(mut approve: std::process::Child, mut shown: impl BufRead) -> String {
    wait_until("approve ended", || approve.try_wait().unwrap().is_some());
    let mut text = String::new();
    shown.read_to_string(&mut text).unwrap();
    text
}

#[cfg(unix)]
#[test]
fn two_users_who_approve_at_once_give_one_approval() {
    const RACES: usize = 10;
    let mut decided = 0;
    for race in 0..RACES {
        let home = tempfile::tempdir().unwrap();
        let (_, file) = open_request_in(home.path());
        let (mut one, one_shown) = approve_that_asks(home.path());
        let (mut other, other_shown) = approve_that_asks(home.path());
        for user in [&mut one, &mut other] {
            user.stdin.take().unwrap().write_all(b"y\n").unwrap();
        }
        let said = [said_after(one, one_shown), said_after(other, other_shown)];
        // One file holds the approval and a run uses it up, so at most one
        // run follows whatever the two were told.
        let stored = std::fs::read_to_string(&file).unwrap();
        assert!(stored.contains("\"approved\""), "race {race}: {stored}");
        // A disk that stalls longer than the wait for the lock lets both go
        // on without it. The log tells, and such a race decides nothing.
        let log = home.path().join(".purple").join("purple.log");
        let log = std::fs::read_to_string(log).unwrap();
        if log.contains("MCP approvals lock") {
            continue;
        }
        decided += 1;
        let approved = said.iter().filter(|text| text.contains("Approved."));
        assert_eq!(approved.count(), 1, "race {race}: {said:?}");
        let gone = said
            .iter()
            .filter(|text| text.contains("This call is gone."));
        assert_eq!(gone.count(), 1, "race {race}: {said:?}");
    }
    assert!(decided > 0, "no race was decided under the lock");
}

#[cfg(unix)]
#[test]
fn an_answer_is_stored_while_another_process_keeps_the_lock() {
    let home = tempfile::tempdir().unwrap();
    let (approvals, file) = open_request_in(home.path());
    let _held = purple_ssh::fs_util::FileLock::acquire(&approvals.join("requests")).unwrap();
    let (mut approve, shown) = approve_that_asks(home.path());
    approve.stdin.take().unwrap().write_all(b"y\n").unwrap();
    let said = said_after(approve, shown);
    assert!(said.contains("Approved."), "{said}");
    let stored = std::fs::read_to_string(file).unwrap();
    assert!(stored.contains("\"approved\""), "{stored}");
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

/// Bytes of answers that wait for a client that does not read. Far over what
/// a pipe holds on any system, which is 64 KiB by default.
#[cfg(unix)]
const OWED_BYTES: usize = 1024 * 1024;

/// A server with a client that stopped to read.
#[cfg(unix)]
struct Unread {
    server: Server,
    /// Open, so the server sees a slow client and not one that is gone.
    stdout: BufReader<std::process::ChildStdout>,
    /// Gives the input back once every request is in it.
    input: std::sync::mpsc::Receiver<std::process::ChildStdin>,
    /// The id of the last request. They count up from 2.
    last_id: usize,
}

/// Starts the server and reads one answer. Then sends requests until the
/// answers to them pass `OWED_BYTES`, and reads none of those.
#[cfg(unix)]
fn start_unread(home: &std::path::Path) -> Unread {
    let child = sandboxed(home)
        .args(["--config", "tests/fixtures/mcp_test_config", "mcp"])
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to start purple mcp");
    let mut server = Server(child);
    let mut stdin = server.0.stdin.take().unwrap();
    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
    let list = |id: usize| serde_json::json!({"jsonrpc": "2.0", "id": id, "method": "tools/list"});
    let first = send_and_receive(&mut stdin, &mut stdout, &list(1));
    let last_id = OWED_BYTES / first.to_string().len() + 2;
    // On a thread, so a server that stops reading does not block the test.
    let (sent, input) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for id in 2..=last_id {
            if writeln!(stdin, "{}", list(id)).is_err() {
                return;
            }
        }
        let _ = sent.send(stdin);
    });
    Unread {
        server,
        stdout,
        input,
        last_id,
    }
}

#[cfg(unix)]
#[test]
fn the_server_exits_when_its_input_ends_and_nobody_reads() {
    let home = tempfile::tempdir().unwrap();
    let mut unread = start_unread(home.path());
    let stdin = unread.input.recv_timeout(PATIENCE).expect("all requests");
    assert!(unread.server.0.try_wait().unwrap().is_none(), "it waits");
    drop(stdin);
    wait_until("the server exits", || {
        unread.server.0.try_wait().unwrap().is_some()
    });
    let status = unread.server.0.wait().unwrap();
    assert!(!status.success(), "answers were lost");
    let log = std::fs::read_to_string(home.path().join(".purple").join("purple.log")).unwrap();
    let why = purple_ssh::messages::ai::CLIENT_STOPPED_READING;
    let line = log.lines().find(|line| line.contains(why));
    assert!(line.is_some_and(|l| l.contains("[external]")), "{log}");
    drop(unread.stdout);
}

/// Short requests behind the one with the large answer.
#[cfg(unix)]
const SHORT_ANSWERS: usize = 8;
/// The large answer. At the speed of the slow reader it takes longer than the
/// grace, also without the part that fits in a pipe.
#[cfg(unix)]
const LARGE_ANSWER_BYTES: usize = 600_000;

/// Starts a server, asks for one large and some short answers and closes the
/// input. Returns the server and its output, with nothing of those read.
#[cfg(unix)]
fn start_with_closed_input(home: &std::path::Path) -> (Server, std::process::ChildStdout) {
    /// Under the default limit of one `list_hosts` call.
    const HOSTS: usize = 150;
    let tag = "x".repeat(LARGE_ANSWER_BYTES / HOSTS);
    let hosts = (0..HOSTS)
        .map(|n| format!("Host web-{n}\n    HostName 10.0.0.1\n    # purple:tags {tag}\n\n"));
    let config = home.join("ssh_config");
    std::fs::write(&config, hosts.collect::<String>()).unwrap();
    let child = sandboxed(home)
        .arg("--config")
        .arg(&config)
        .arg("mcp")
        .stderr(Stdio::null())
        .spawn()
        .expect("Failed to start purple mcp");
    let mut server = Server(child);
    let mut stdin = server.0.stdin.take().unwrap();
    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
    let request = |id: usize, method: &str, params: serde_json::Value| serde_json::json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
    // One answer first, so the server runs when the input closes.
    let ping = request(0, "ping", serde_json::json!({}));
    assert_eq!(send_and_receive(&mut stdin, &mut stdout, &ping)["id"], 0);
    let large = serde_json::json!({"name": "list_hosts", "arguments": {}});
    send_notification(&mut stdin, &request(1, "tools/call", large));
    for id in 2..2 + SHORT_ANSWERS {
        let short = request(id, "tools/list", serde_json::json!({}));
        send_notification(&mut stdin, &short);
    }
    drop(stdin);
    (server, stdout.into_inner())
}

/// Reads the output to its end, in parts with a pause before each. Checks that
/// every answer came whole and that the server ended well.
#[cfg(unix)]
fn assert_all_arrives(
    mut server: Server,
    mut stdout: std::process::ChildStdout,
    part: usize,
    pause: std::time::Duration,
) {
    use std::io::Read;
    // On a thread, so an answer that does not come fails the test.
    let (sender, received) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut all = Vec::new();
        let mut buffer = vec![0; part];
        loop {
            std::thread::sleep(pause);
            match stdout.read(&mut buffer) {
                Ok(0) | Err(_) => break,
                Ok(n) => all.extend_from_slice(&buffer[..n]),
            }
        }
        let _ = sender.send(String::from_utf8(all).unwrap());
    });
    let all = received.recv_timeout(PATIENCE * 2).expect("an end");
    let lines: Vec<&str> = all.lines().collect();
    assert!(lines[0].len() >= LARGE_ANSWER_BYTES, "{}", lines[0].len());
    for (at, line) in lines.iter().enumerate() {
        let answer: serde_json::Value = serde_json::from_str(line).expect("a whole answer");
        assert_eq!(answer["id"], at + 1);
    }
    assert_eq!(lines.len(), 1 + SHORT_ANSWERS);
    assert!(server.0.wait().unwrap().success());
}

#[cfg(unix)]
#[test]
fn a_slow_reader_gets_every_answer_after_the_input_closed() {
    /// Together 80 KB each second at most.
    const PART: usize = 4096;
    const PAUSE: std::time::Duration = std::time::Duration::from_millis(50);
    let home = tempfile::tempdir().unwrap();
    let (server, stdout) = start_with_closed_input(home.path());
    assert_all_arrives(server, stdout, PART, PAUSE);
}

#[cfg(unix)]
#[test]
fn a_reader_that_starts_late_gets_every_answer() {
    /// As much as a pipe holds, so the reading itself is fast.
    const PART: usize = 64 * 1024;
    /// Well under the five seconds of the grace, for a loaded machine.
    const LATE: std::time::Duration = std::time::Duration::from_millis(1500);
    let home = tempfile::tempdir().unwrap();
    let (server, stdout) = start_with_closed_input(home.path());
    std::thread::sleep(LATE);
    assert_all_arrives(server, stdout, PART, std::time::Duration::ZERO);
}

#[cfg(unix)]
#[test]
fn the_server_waits_for_a_slow_reader() {
    /// Over the five seconds a blocked answer gets once the input ended.
    const PAUSE: std::time::Duration = std::time::Duration::from_secs(7);
    let home = tempfile::tempdir().unwrap();
    let mut unread = start_unread(home.path());
    let stdin = unread.input.recv_timeout(PATIENCE).expect("all requests");
    std::thread::sleep(PAUSE);
    assert!(unread.server.0.try_wait().unwrap().is_none(), "it waits");
    // Read on a thread, so an answer that does not come fails the test.
    let (sender, answers) = std::sync::mpsc::channel();
    let stdout = unread.stdout;
    std::thread::spawn(move || {
        for line in stdout.lines().map_while(Result::ok) {
            let _ = sender.send(line);
        }
    });
    let mut read = 0;
    for id in 2..=unread.last_id {
        let line = answers.recv_timeout(PATIENCE).expect("an answer");
        read += line.len();
        let answer: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(answer["id"], id);
    }
    assert!(read >= OWED_BYTES, "{read} bytes fit in a pipe");
    drop(stdin);
    let end = answers.recv_timeout(PATIENCE);
    let closed = std::sync::mpsc::RecvTimeoutError::Disconnected;
    assert_eq!(end, Err(closed), "nothing follows");
    assert!(unread.server.0.wait().unwrap().success());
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

/// Writes a stand-in for ssh into `dir`. For a call it starts a helper that
/// ignores TERM, notes both process ids in the file `pids` and stays.
#[cfg(unix)]
fn write_ssh_with_a_helper(dir: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("ssh");
    let pids = dir.join("pids");
    let note = pids.display();
    let text = format!(
        "#!/bin/sh\n\
         [ \"$1\" = -F ] || exit 0\n\
         (trap '' TERM HUP INT; exec sleep 600) >/dev/null 2>&1 &\n\
         echo \"$$ $!\" > '{note}.new' && mv '{note}.new' '{note}'\n\
         exec sleep 600\n"
    );
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    wait_until("the stand-in starts", || {
        Command::new(&script).output().is_ok()
    });
    pids
}

/// Sends a signal with the program `kill`. A `target` with a minus in front
/// is a process group.
#[cfg(unix)]
fn send_signal(signal: &str, target: &str) {
    let sent = Command::new("kill")
        .args(["-s", signal, "--", target])
        .status();
    assert!(sent.unwrap().success());
}

/// The server on a temp home with `ssh` as its stand-in, leading a group of
/// its own. It ignores the signal `ignored` from the start, unless that is 0.
/// Its input is a pipe. `terminal` is its controlling terminal, if any.
#[cfg(unix)]
fn start_in_a_group(
    home: &std::path::Path,
    programs: &std::path::Path,
    ignored: libc::c_int,
    terminal: Option<&std::os::fd::OwnedFd>,
) -> Server {
    let mut command = with_programs(home, programs);
    lead_a_session(&mut command, ignored, terminal);
    Server(command.spawn().expect("Failed to start purple mcp"))
}

/// The server on a temp home where every call runs without a question, with
/// the programs in `programs` in front of the others.
#[cfg(unix)]
fn with_programs(home: &std::path::Path, programs: &std::path::Path) -> Command {
    let purple = home.join(".purple");
    std::fs::create_dir_all(&purple).unwrap();
    std::fs::write(purple.join("mcp-policy.toml"), "default = \"never-ask\"\n").unwrap();
    let mut path = vec![programs.to_path_buf()];
    path.extend(std::env::split_paths(&std::env::var_os("PATH").unwrap()));
    let mut command = sandboxed(home);
    command
        .args(["--config", "tests/fixtures/mcp_test_config", "mcp"])
        .env("PATH", std::env::join_paths(path).unwrap());
    command
}

/// Makes the program that `command` starts lead a session and a group of its
/// own. The other arguments are those of [`start_in_a_group`].
#[cfg(unix)]
fn lead_a_session(
    command: &mut Command,
    ignored: libc::c_int,
    terminal: Option<&std::os::fd::OwnedFd>,
) {
    use std::os::unix::process::CommandExt;
    let terminal = terminal.map(std::os::fd::AsRawFd::as_raw_fd);
    // A test run in the background can ignore these signals and the server
    // would inherit that. It would also share the terminal of the test run.
    // SAFETY: these calls may run between fork and exec and take plain
    // integers.
    unsafe {
        command.pre_exec(move || {
            for signal in HANDLED {
                libc::signal(signal, libc::SIG_DFL);
            }
            if ignored != 0 {
                libc::signal(ignored, libc::SIG_IGN);
            }
            libc::setsid();
            if let Some(terminal) = terminal {
                take_terminal(terminal);
            }
            Ok(())
        });
    }
}

/// Makes `terminal` the controlling terminal of a process that leads a
/// session. The request is a number of another type on each system.
#[cfg(unix)]
#[allow(clippy::useless_conversion)]
fn take_terminal(terminal: std::os::fd::RawFd) {
    // SAFETY: this request takes plain integers.
    unsafe {
        libc::ioctl(terminal, libc::TIOCSCTTY.into(), 0);
    }
}

/// The signals the server handles.
#[cfg(unix)]
const HANDLED: [libc::c_int; 4] = [libc::SIGTERM, libc::SIGINT, libc::SIGHUP, libc::SIGQUIT];

/// Opens a terminal: the side a person sees and the side programs use.
#[cfg(unix)]
fn open_terminal() -> [std::os::fd::OwnedFd; 2] {
    use std::os::fd::FromRawFd;
    let (mut seen, mut used) = (-1, -1);
    let none = std::ptr::null_mut();
    // SAFETY: openpty() fills both numbers. The name and the settings may be
    // null. Each number is an open file that has no other owner.
    unsafe {
        let opened = libc::openpty(&mut seen, &mut used, none, none.cast(), none.cast());
        assert_eq!(opened, 0);
        [seen, used].map(|fd| std::os::fd::OwnedFd::from_raw_fd(fd))
    }
}

/// The signal that ended the server. Its input stays open until then.
#[cfg(unix)]
fn ended_by(server: &mut Server) -> Option<i32> {
    use std::os::unix::process::ExitStatusExt;
    let mut status = None;
    wait_until("the server ends", || {
        status = server.0.try_wait().unwrap();
        status.is_some()
    });
    status.unwrap().signal()
}

/// How a server with a running call is ended.
#[cfg(unix)]
struct End<'a> {
    /// The signals, in order.
    signals: &'a [&'a str],
    /// What lies between two of them.
    gap: std::time::Duration,
    /// True to signal the group of the server and not the server alone.
    group: bool,
    /// True for a server with a controlling terminal.
    terminal: bool,
}

#[cfg(unix)]
impl<'a> End<'a> {
    fn on(signals: &'a [&'a str]) -> Self {
        Self {
            signals,
            gap: std::time::Duration::ZERO,
            group: false,
            terminal: false,
        }
    }
}

/// Ends the server while a call runs. Gives the signal that ended it and which
/// of ssh and its helper is left.
#[cfg(unix)]
fn end_during_a_call(end: &End) -> (Option<i32>, Vec<&'static str>) {
    let (home, programs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let note = write_ssh_with_a_helper(programs.path());
    let [_seen, used] = open_terminal();
    let terminal = end.terminal.then_some(&used);
    let mut server = start_in_a_group(home.path(), programs.path(), 0, terminal);
    let mut stdin = server.0.stdin.take().unwrap();
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": {"alias": "web-1", "command": "uptime", "timeout": 300}
        }
    });
    send_notification(&mut stdin, &call);
    wait_until("ssh runs", || note.exists());
    let pids = std::fs::read_to_string(&note).unwrap();
    let (ssh, helper) = pids.trim().split_once(' ').unwrap();
    assert!(is_alive(ssh) && is_alive(helper));

    let pid = server.0.id().to_string();
    let leader = if end.terminal { pid.as_str() } else { ssh };
    assert_eq!(group_of(ssh), leader, "the group ssh runs in");
    let target = if end.group { format!("-{pid}") } else { pid };
    for (nth, signal) in end.signals.iter().enumerate() {
        if nth > 0 {
            std::thread::sleep(end.gap);
        }
        // A server that is gone by now needs no second signal.
        let sent = Command::new("kill")
            .args(["-s", signal, "--", &target])
            .stderr(Stdio::null())
            .status();
        assert!(sent.unwrap().success() || nth > 0);
    }
    let ended = ended_by(&mut server);
    // The system reaps a process without a parent a moment later. On a
    // terminal a helper that ignores TERM stays.
    let all_ended = || has_ended(ssh) && (end.terminal || has_ended(helper));
    let gone = std::time::Instant::now() + PATIENCE;
    while std::time::Instant::now() < gone && !all_ended() {
        std::thread::sleep(POLL_PAUSE);
    }
    let mut left = Vec::new();
    for (name, pid) in [("ssh", ssh), ("helper", helper)] {
        if !has_ended(pid) {
            left.push(name);
            send_signal("KILL", pid);
        }
    }
    // A second signal ends the server before that line.
    if end.signals.len() == 1 && !left.contains(&"ssh") {
        let audit = std::fs::read_to_string(home.path().join(".purple/mcp-audit.log"));
        let entry: serde_json::Value = serde_json::from_str(audit.unwrap().trim()).unwrap();
        assert_eq!(entry["decision"], "ran", "the call keeps its audit line");
    }
    (ended, left)
}

/// True for a process that is gone or ended without being reaped. In a
/// container nobody may reap a process without a parent.
#[cfg(unix)]
fn has_ended(pid: &str) -> bool {
    match std::fs::read_to_string(format!("/proc/{pid}/stat")) {
        // The state follows the name, which stands between brackets.
        Ok(stat) => stat.rsplit(')').next().is_some_and(|s| s.starts_with(" Z")),
        Err(_) => !is_alive(pid),
    }
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_signal_for_the_server_ends_the_running_ssh() {
    for (name, signal) in [
        ("TERM", libc::SIGTERM),
        ("INT", libc::SIGINT),
        ("HUP", libc::SIGHUP),
        ("QUIT", libc::SIGQUIT),
    ] {
        let ended = end_during_a_call(&End::on(&[name]));
        assert_eq!(ended, (Some(signal), vec![]), "{name}");
    }
}

/// The group a process runs in.
#[cfg(unix)]
fn group_of(pid: &str) -> String {
    let look = Command::new("ps").args(["-o", "pgid=", "-p", pid]).output();
    String::from_utf8(look.unwrap().stdout)
        .unwrap()
        .trim()
        .to_string()
}

#[cfg(unix)]
#[test]
fn mcp_e2e_two_signals_in_a_row_leave_nothing_running() {
    const RUNS: usize = 3;
    for gap in [20, 50].map(std::time::Duration::from_millis) {
        for group in [false, true] {
            for run in 0..RUNS {
                let end = End {
                    gap,
                    group,
                    ..End::on(&["INT", "TERM"])
                };
                let (ended, left) = end_during_a_call(&end);
                assert!(ended.is_some());
                assert!(left.is_empty(), "{gap:?} {group} {run}: {left:?}");
            }
        }
    }
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_server_with_a_terminal_ends_ssh_and_leaves_its_helper() {
    let gap = std::time::Duration::from_millis(20);
    for signals in [&["TERM"][..], &["INT", "TERM"]] {
        for group in [false, true] {
            let end = End {
                gap,
                group,
                terminal: true,
                ..End::on(signals)
            };
            let (ended, left) = end_during_a_call(&end);
            assert!(ended.is_some());
            assert_eq!(left, ["helper"], "{signals:?} {group}");
        }
    }
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_signal_for_the_group_of_the_server_ends_the_running_ssh() {
    let end = End {
        group: true,
        ..End::on(&["TERM"])
    };
    let ended = end_during_a_call(&end);
    assert_eq!(ended, (Some(libc::SIGTERM), vec![]));
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_server_without_a_call_ends_on_a_signal_it_does_not_ignore() {
    let (home, programs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    // As under `nohup`.
    let mut server = start_in_a_group(home.path(), programs.path(), libc::SIGHUP, None);
    let mut stdin = server.0.stdin.take().unwrap();
    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
    // An answer shows that the server is up.
    let list = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    assert_eq!(send_and_receive(&mut stdin, &mut stdout, &list)["id"], 1);
    send_signal("HUP", &server.0.id().to_string());
    assert_eq!(send_and_receive(&mut stdin, &mut stdout, &list)["id"], 1);
    send_signal("TERM", &server.0.id().to_string());
    assert_eq!(ended_by(&mut server), Some(libc::SIGTERM));
}

/// A terminal whose window closed while the program that leads its session
/// lives on. On macOS a plain open of that terminal waits for good.
#[cfg(unix)]
#[test]
fn mcp_e2e_a_server_starts_on_a_terminal_whose_window_is_closed() {
    use std::io::Read;
    use std::os::fd::AsRawFd;
    use std::os::unix::process::CommandExt;
    let (home, programs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let [seen, used] = open_terminal();
    for side in [&seen, &used] {
        // No program of another test may keep a side open.
        // SAFETY: this request takes plain integers.
        unsafe { libc::fcntl(side.as_raw_fd(), libc::F_SETFD, libc::FD_CLOEXEC) };
    }
    let mut command = with_programs(home.path(), programs.path());
    // Its stderr is the terminal, so the server holds a side of it.
    command.stderr(used.try_clone().unwrap());
    lead_a_session(&mut command, libc::SIGHUP, Some(&used));
    let (mut taken, says_taken) = std::io::pipe().unwrap();
    let (closed, mut says_closed) = std::io::pipe().unwrap();
    let (window, says, waits) = (seen.as_raw_fd(), says_taken.as_raw_fd(), closed.as_raw_fd());
    // No shell does this waiting: one that looks at the terminal itself ends
    // the state this test is about.
    // SAFETY: these calls may run between fork and exec. The byte lives
    // through both.
    unsafe {
        command.pre_exec(move || {
            let mut byte = 0u8;
            libc::close(window);
            libc::write(says, (&raw const byte).cast(), 1);
            libc::read(waits, (&raw mut byte).cast(), 1);
            Ok(())
        });
    }
    // The window closes once the terminal is that of the server, which is
    // before `spawn` returns.
    let closes = std::thread::spawn(move || {
        taken.read_exact(&mut [0]).unwrap();
        drop((seen, used));
        says_closed.write_all(&[0]).unwrap();
    });
    let mut server = Server(command.spawn().unwrap());
    closes.join().unwrap();
    let mut stdin = server.0.stdin.take().unwrap();
    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
    let list = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    send_notification(&mut stdin, &list);
    // Read on a thread, so an answer that does not come fails the test.
    let (sender, answer) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = stdout.read_line(&mut line);
        let _ = sender.send(line);
    });
    let line = answer.recv_timeout(PATIENCE).expect("an answer");
    let answer: serde_json::Value = serde_json::from_str(&line).unwrap();
    assert_eq!(answer["id"], 1);
}

/// A server that logs everything to a stderr that nobody reads.
#[cfg(unix)]
struct Unheard {
    server: Server,
    stdin: std::process::ChildStdin,
    /// Open, so the server sees a client that does not read.
    _stdout: BufReader<std::process::ChildStdout>,
    _stderr: std::io::PipeReader,
    /// The end of stderr the server writes to.
    writer: std::io::PipeWriter,
    home: tempfile::TempDir,
    _programs: tempfile::TempDir,
    /// There once ssh runs.
    ssh_runs: std::path::PathBuf,
}

/// Starts the server and waits until it answers.
#[cfg(unix)]
fn start_unheard() -> Unheard {
    let (home, programs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let ssh_runs = write_ssh_that_stays(programs.path());
    let (stderr, writer) = std::io::pipe().unwrap();
    let mut command = with_programs(home.path(), programs.path());
    command
        .env("PURPLE_LOG", "debug")
        .stderr(writer.try_clone().unwrap());
    lead_a_session(&mut command, 0, None);
    let mut server = Server(command.spawn().expect("Failed to start purple mcp"));
    drop(command);
    let mut stdin = server.0.stdin.take().unwrap();
    let mut stdout = BufReader::new(server.0.stdout.take().unwrap());
    let list = serde_json::json!({"jsonrpc": "2.0", "id": 1, "method": "tools/list"});
    assert_eq!(send_and_receive(&mut stdin, &mut stdout, &list)["id"], 1);
    Unheard {
        server,
        stdin,
        _stdout: stdout,
        _stderr: stderr,
        writer,
        home,
        _programs: programs,
        ssh_runs,
    }
}

#[cfg(unix)]
impl Unheard {
    /// Writes to stderr until not one more byte fits. From then on a write of
    /// the server waits, as both share the settings of the pipe.
    fn fill_stderr(&mut self) {
        use std::os::fd::AsRawFd;
        let fd = self.writer.as_raw_fd();
        // SAFETY: this request takes plain integers.
        let set = |flags: libc::c_int| unsafe {
            assert_eq!(libc::fcntl(fd, libc::F_SETFL, flags), 0);
        };
        set(libc::O_NONBLOCK);
        for part in [&[b'.'; 512][..], b"."] {
            while self.writer.write(part).is_ok() {}
        }
        set(0);
    }

    /// What the log file holds. A line gets there before it goes to stderr.
    fn log(&self) -> String {
        std::fs::read_to_string(self.home.path().join(".purple/purple.log")).unwrap()
    }

    fn signal(&self, name: &str) {
        send_signal(name, &self.server.0.id().to_string());
    }
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_signal_ends_a_server_whose_stderr_nobody_reads() {
    let mut idle = start_unheard();
    idle.fill_stderr();
    idle.signal("TERM");
    assert_eq!(ended_by(&mut idle.server), Some(libc::SIGTERM));

    // This one waits in the middle of a request for its own log line.
    let mut busy = start_unheard();
    busy.fill_stderr();
    let lines = busy.log().lines().count();
    let list = serde_json::json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list"});
    send_notification(&mut busy.stdin, &list);
    wait_until("the request is logged", || {
        busy.log().lines().count() > lines
    });
    busy.signal("TERM");
    assert_eq!(ended_by(&mut busy.server), Some(libc::SIGTERM));
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_second_signal_reaches_a_server_whose_stderr_nobody_reads() {
    let mut unheard = start_unheard();
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "tools/call",
        "params": {
            "name": "run_command",
            "arguments": {"alias": "web-1", "command": "uptime", "timeout": 300}
        }
    });
    send_notification(&mut unheard.stdin, &call);
    wait_until("ssh runs", || unheard.ssh_runs.exists());
    unheard.fill_stderr();
    unheard.signal("TERM");
    wait_until("the signal is read", || {
        unheard.log().contains("ends on a signal")
    });
    unheard.signal("INT");
    let ended = ended_by(&mut unheard.server);
    // On a stalled machine the first one can be done before the second.
    assert!([Some(libc::SIGINT), Some(libc::SIGTERM)].contains(&ended));
    let ssh = std::fs::read_to_string(&unheard.ssh_runs).unwrap();
    wait_until("ssh is gone", || has_ended(ssh.trim()));
}

/// Writes a stand-in for ssh into `dir`. For a call it ignores TERM, leaves a
/// file in the folder `runs` and stays.
#[cfg(unix)]
fn write_ssh_that_ignores_term(dir: &std::path::Path) -> std::path::PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let script = dir.join("ssh");
    let runs = dir.join("runs");
    std::fs::create_dir(&runs).unwrap();
    let text = format!(
        "#!/bin/sh\n\
         [ \"$1\" = -F ] || exit 0\n\
         trap '' TERM\n\
         : > '{}'/$$\n\
         exec sleep 600\n",
        runs.display()
    );
    std::fs::write(&script, text).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    wait_until("the stand-in starts", || {
        Command::new(&script).output().is_ok()
    });
    runs
}

/// Ends a server with TERM while `tool` runs on `hosts` hosts through an ssh
/// that ignores TERM. Gives the audit lines.
#[cfg(unix)]
fn audit_after_a_slow_stop(
    tool: &str,
    arguments: &serde_json::Value,
    hosts: usize,
) -> Vec<serde_json::Value> {
    let (home, programs) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let runs = write_ssh_that_ignores_term(programs.path());
    let mut server = start_in_a_group(home.path(), programs.path(), 0, None);
    let mut stdin = server.0.stdin.take().unwrap();
    let call = serde_json::json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": tool, "arguments": arguments}
    });
    send_notification(&mut stdin, &call);
    let pids = || -> Vec<String> {
        let files = std::fs::read_dir(&runs).unwrap().flatten();
        files
            .map(|file| file.file_name().into_string().unwrap())
            .collect()
    };
    wait_until("ssh runs on every host", || pids().len() == hosts);
    send_signal("TERM", &server.0.id().to_string());
    assert_eq!(ended_by(&mut server), Some(libc::SIGTERM));
    for ssh in pids() {
        wait_until("ssh is gone", || has_ended(&ssh));
    }
    let audit = std::fs::read_to_string(home.path().join(".purple/mcp-audit.log"));
    let audit = audit.unwrap_or_default();
    audit
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_server_waits_for_an_ssh_that_ignores_term_and_writes_its_audit_line() {
    let arguments = serde_json::json!({"alias": "web-1", "command": "uptime", "timeout": 300});
    let audit = audit_after_a_slow_stop("run_command", &arguments, 1);
    assert_eq!(audit.len(), 1, "{audit:?}");
    assert_eq!(audit[0]["decision"], "ran");
}

#[cfg(unix)]
#[test]
fn mcp_e2e_a_server_waits_for_every_host_of_a_fleet_and_writes_their_audit_lines() {
    let hosts = ["db-1", "web-1"];
    let arguments = serde_json::json!({"aliases": hosts, "command": "uptime", "timeout": 30});
    let audit = audit_after_a_slow_stop("inspect_hosts", &arguments, hosts.len());
    let mut asked: Vec<_> = audit
        .iter()
        .filter_map(|line| line["args"]["alias"].as_str())
        .collect();
    asked.sort_unstable();
    assert_eq!(asked, hosts, "{audit:?}");
}
