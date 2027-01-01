//! Runs the MCP server against a real sshd in Docker and checks that settings
//! in the user's ssh config do not change what a call means.
//!
//! These tests are ignored by default. They need Docker and an `ssh` of
//! release 8.7 or later. Run them by hand, one at a time:
//!
//! `cargo test --test mcp_ssh_config_manual -- --ignored --test-threads=1`
//!
//! Each test removes its container. The image stays, so a next run starts
//! sooner. `docker rmi purple-mcp-sshd` removes it.
#![cfg(unix)]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const IMAGE: &str = "purple-mcp-sshd";

const DOCKERFILE: &str = "FROM debian:stable-slim\n\
    RUN apt-get update && apt-get install -y --no-install-recommends openssh-server\n\
    RUN mkdir -p /run/sshd /root/.ssh && chmod 700 /root/.ssh\n";

/// Far over what a container or a call takes here.
const PATIENCE: Duration = Duration::from_secs(60);

/// How often a wait looks again.
const POLL_PAUSE: Duration = Duration::from_millis(50);

/// Seconds one call gets. A call that hangs ends with a timeout error.
const CALL_TIMEOUT_SECS: u64 = 20;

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

fn docker(args: &[&str]) -> Output {
    Command::new("docker").args(args).output().unwrap()
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).trim().to_string()
}

fn wait_until(what: &str, mut holds: impl FnMut() -> bool) {
    let deadline = Instant::now() + PATIENCE;
    while !holds() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(POLL_PAUSE);
    }
}

/// A throwaway sshd with a key of its own. The container goes on drop.
struct Sshd {
    container: String,
    port: u16,
    dir: tempfile::TempDir,
}

impl Drop for Sshd {
    fn drop(&mut self) {
        docker(&["rm", "-f", &self.container]);
    }
}

/// What a call gave, without the line ssh prints about a new host key.
#[derive(Debug, PartialEq)]
struct Ran {
    exit: i64,
    stdout: String,
    stderr: String,
}

impl Sshd {
    /// `None` when Docker does not run, which skips the test.
    fn start() -> Option<Self> {
        let info = Command::new("docker").arg("info").output();
        if !info.is_ok_and(|output| output.status.success()) {
            eprintln!("skipped: Docker is not available");
            return None;
        }
        let mut build = Command::new("docker")
            .args(["build", "-q", "-t", IMAGE, "-"])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let mut input = build.stdin.take().unwrap();
        input.write_all(DOCKERFILE.as_bytes()).unwrap();
        drop(input);
        assert!(build.wait().unwrap().success(), "the image builds");

        let dir = tempfile::tempdir().unwrap();
        let key = dir.path().join("key");
        let made = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-f"])
            .arg(&key)
            .status()
            .unwrap();
        assert!(made.success());
        let public = std::fs::read_to_string(key.with_extension("pub")).unwrap();
        let public = format!("KEY={}", public.trim());
        let serve = "echo \"$KEY\" > /root/.ssh/authorized_keys && exec /usr/sbin/sshd -D -e";
        let ports = "127.0.0.1::22";
        let run = docker(&[
            "run", "-d", "-e", &public, "-p", ports, IMAGE, "sh", "-c", serve,
        ]);
        assert!(run.status.success(), "{}", text(&run.stderr));
        let mut sshd = Self {
            container: text(&run.stdout),
            port: 0,
            dir,
        };
        let address = text(&docker(&["port", &sshd.container, "22/tcp"]).stdout);
        sshd.port = address.rsplit(':').next().unwrap().parse().unwrap();
        wait_until("sshd answers", || sshd.answers());
        Some(sshd)
    }

    /// Docker accepts the connection before sshd listens, so this waits for
    /// the first bytes of sshd itself.
    fn answers(&self) -> bool {
        let mut greeting = [0u8; 4];
        TcpStream::connect(("127.0.0.1", self.port))
            .and_then(|mut stream| {
                stream.set_read_timeout(Some(PATIENCE))?;
                stream.read_exact(&mut greeting)
            })
            .is_ok()
            && &greeting == b"SSH-"
    }

    fn home(&self) -> &Path {
        self.dir.path()
    }

    /// Writes an ssh config whose one host block holds `setting`.
    fn config_with(&self, setting: &str) -> PathBuf {
        let path = self.home().join("config");
        let key = self.home().join("key");
        let block = format!(
            "Host box\n  HostName 127.0.0.1\n  Port {}\n  User root\n  IdentityFile {}\n  \
             IdentitiesOnly yes\n  StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n{setting}\n",
            self.port,
            key.display()
        );
        std::fs::write(&path, block).unwrap();
        path
    }

    /// Runs `command` through the MCP server and returns the tool result.
    fn call(&self, setting: &str, command: &str) -> Value {
        let config = self.config_with(setting);
        let purple = self.home().join(".purple");
        std::fs::create_dir_all(&purple).unwrap();
        std::fs::write(purple.join("mcp-policy.toml"), "default = \"never-ask\"\n").unwrap();
        let mut server = Command::new(env!("CARGO_BIN_EXE_purple"));
        for var in LAYOUT_VARS {
            server.env_remove(var);
        }
        let mut child = server
            .env("HOME", self.home())
            .arg("--config")
            .arg(config)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let arguments = json!({"alias": "box", "command": command, "timeout": CALL_TIMEOUT_SECS});
        let request = json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "tools/call",
            "params": {"name": "run_command", "arguments": arguments}
        });
        // The input stays open until the answer is read.
        let mut stdin = child.stdin.take().unwrap();
        writeln!(stdin, "{request}").unwrap();
        let mut answer = String::new();
        let stdout = child.stdout.take().unwrap();
        std::io::BufRead::read_line(&mut std::io::BufReader::new(stdout), &mut answer).unwrap();
        drop(stdin);
        child.wait().unwrap();
        serde_json::from_str::<Value>(&answer).unwrap()["result"].clone()
    }

    /// The exit code and the streams of a call that gave a result.
    fn run(&self, setting: &str, command: &str) -> Ran {
        let result = self.call(setting, command);
        assert!(result.get("isError").is_none(), "{result}");
        let output = output_of(&result);
        let stderr = output["stderr"].as_str().unwrap();
        let own = |line: &&str| !line.starts_with("Warning: Permanently added ");
        Ran {
            exit: output["exit_code"].as_i64().unwrap(),
            stdout: output["stdout"].as_str().unwrap().to_string(),
            stderr: stderr.split_inclusive('\n').filter(own).collect(),
        }
    }

    fn in_container(&self, script: &str) -> bool {
        docker(&["exec", &self.container, "sh", "-c", script])
            .status
            .success()
    }
}

fn output_of(result: &Value) -> Value {
    serde_json::from_str(result["content"][0]["text"].as_str().unwrap()).unwrap()
}

/// Writes to both streams and ends with 7.
const BOTH_STREAMS: &str = "echo out; echo err >&2; exit 7";

/// Checks that a host block with `setting` gives what a plain one gives.
fn gives_clean_streams_with(setting: &str) {
    let Some(sshd) = Sshd::start() else {
        return;
    };
    let clean = Ran {
        exit: 7,
        stdout: "out\n".into(),
        stderr: "err\n".into(),
    };
    assert_eq!(sshd.run(setting, BOTH_STREAMS), clean);
}

#[test]
#[ignore = "needs Docker"]
fn a_plain_host_gives_its_exit_code_and_streams() {
    gives_clean_streams_with("");
}

#[test]
#[ignore = "needs Docker"]
fn fork_after_authentication_keeps_the_exit_code() {
    gives_clean_streams_with("  ForkAfterAuthentication yes");
}

#[test]
#[ignore = "needs Docker"]
fn a_remote_command_gives_way_to_the_command_of_the_call() {
    gives_clean_streams_with("  RemoteCommand echo from-config");
}

#[test]
#[ignore = "needs Docker"]
fn a_forced_terminal_does_not_join_the_streams() {
    gives_clean_streams_with("  RequestTTY force");
}

#[test]
#[ignore = "needs Docker"]
fn session_type_none_still_runs_the_command() {
    gives_clean_streams_with("  SessionType none");
}

#[test]
#[ignore = "needs Docker"]
fn a_local_command_does_not_run() {
    gives_clean_streams_with("  PermitLocalCommand yes\n  LocalCommand echo from-config");
}

#[test]
#[ignore = "needs Docker"]
fn a_forward_on_a_port_in_use_is_left_out() {
    let taken = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = taken.local_addr().unwrap().port();
    gives_clean_streams_with(&format!("  LocalForward 127.0.0.1:{port} 127.0.0.1:80"));
}

#[test]
#[ignore = "needs Docker"]
fn a_call_does_not_become_a_shared_connection() {
    let Some(sshd) = Sshd::start() else {
        return;
    };
    // A socket path has a low maximum length, so it gets a short directory.
    let sockets = tempfile::tempdir_in("/tmp").unwrap();
    let socket = sockets.path().join("s");
    let setting = format!("  ControlMaster auto\n  ControlPath {}", socket.display());
    let stays = "touch /tmp/runs; while [ ! -e /tmp/go ]; do sleep 0.1; done; echo done";
    std::thread::scope(|scope| {
        let call = scope.spawn(|| sshd.run(&setting, stays));
        wait_until("the command runs", || {
            sshd.in_container("test -e /tmp/runs")
        });
        let shared = socket.exists();
        assert!(sshd.in_container("touch /tmp/go"));
        assert_eq!(call.join().unwrap().stdout, "done\n");
        assert!(!shared, "no socket while the call ran");
    });
}

#[test]
#[ignore = "needs Docker"]
fn an_exit_code_255_is_told_from_a_lost_connection() {
    let Some(sshd) = Sshd::start() else {
        return;
    };
    for command in [
        "echo own error text >&2; exit 255",
        "kill -9 $$",
        "echo output; exit 255",
    ] {
        let result = sshd.call("", command);
        assert!(result.get("isError").is_none(), "{result}");
        let output = output_of(&result);
        assert_eq!(output["exit_code"], 255, "{command}");
        let hint = output["hint"].as_str().unwrap();
        assert!(hint.starts_with("Exit code 255 came without"), "{hint}");
    }
    // The pause lets the output reach the client before sshd goes.
    let lost = sshd.call("", "echo so far; sleep 1; kill -9 $PPID");
    assert_eq!(lost["isError"], true, "{lost}");
    let said = lost["content"][0]["text"].as_str().unwrap();
    assert!(said.starts_with("The connection to the host was lost"));
    assert!(said.contains("\nstdout:\nso far\n"), "{said}");
    assert!(said.contains("closed by remote host."), "{said}");
    // The line of ssh follows text without a line end.
    let lost = sshd.call("", "printf 'progress 50%%' >&2; sleep 1; kill -9 $PPID");
    assert_eq!(lost["isError"], true, "{lost}");
    let said = lost["content"][0]["text"].as_str().unwrap();
    assert!(said.contains("progress 50%Connection to "), "{said}");
}
