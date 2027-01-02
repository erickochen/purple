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
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Output, Stdio};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

const IMAGE: &str = "purple-mcp-sshd";

const DOCKERFILE: &str = "FROM debian:stable-slim\n\
    RUN apt-get update && apt-get install -y --no-install-recommends openssh-server\n\
    RUN mkdir -p /run/sshd /root/.ssh && chmod 700 /root/.ssh\n";

/// What a container runs: an sshd that lets in the key in `KEY`.
const SERVE: &str = "echo \"$KEY\" > /root/.ssh/authorized_keys && exec /usr/sbin/sshd -D -e";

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
        let ports = "127.0.0.1::22";
        let run = docker(&[
            "run", "-d", "-e", &public, "-p", ports, IMAGE, "sh", "-c", SERVE,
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

    /// A host block for `alias` with the key of this sshd plus `setting`.
    fn block(&self, alias: &str, host: &str, port: u16, setting: &str) -> String {
        format!(
            "Host {alias}\n  HostName {host}\n  Port {port}\n  User root\n  IdentityFile {}\n  \
             IdentitiesOnly yes\n  StrictHostKeyChecking no\n  UserKnownHostsFile /dev/null\n{setting}\n",
            self.home().join("key").display()
        )
    }

    /// Writes an ssh config whose one host block holds `setting`.
    fn config_with(&self, setting: &str) -> PathBuf {
        let path = self.home().join("config");
        std::fs::write(&path, self.block("box", "127.0.0.1", self.port, setting)).unwrap();
        path
    }

    /// Runs `command` through the MCP server and returns the tool result.
    fn call(&self, setting: &str, command: &str) -> Value {
        self.call_on(&self.config_with(setting), command, CALL_TIMEOUT_SECS)
    }

    /// Runs `command` on `box` of `config` with a timeout of its own.
    fn call_on(&self, config: &Path, command: &str, timeout_secs: u64) -> Value {
        ask(self.server(config, None), command, timeout_secs)
    }

    /// Starts the MCP server in a session of its own, with pipes. `terminal`
    /// is its controlling terminal, if any.
    fn server(&self, config: &Path, terminal: Option<&OwnedFd>) -> Child {
        let purple = self.home().join(".purple");
        std::fs::create_dir_all(&purple).unwrap();
        std::fs::write(purple.join("mcp-policy.toml"), "default = \"never-ask\"\n").unwrap();
        let mut server = Command::new(env!("CARGO_BIN_EXE_purple"));
        for var in LAYOUT_VARS {
            server.env_remove(var);
        }
        let terminal = terminal.map(AsRawFd::as_raw_fd);
        // SAFETY: both calls may run between fork and exec and take plain
        // integers.
        unsafe {
            server.pre_exec(move || {
                libc::setsid();
                if let Some(terminal) = terminal {
                    take_terminal(terminal);
                }
                Ok(())
            });
        }
        server
            .env("HOME", self.home())
            .arg("--config")
            .arg(config)
            .arg("mcp")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap()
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
        in_container(&self.container, script).status.success()
    }

    /// The ssh processes of this test. Each has its directory in its
    /// arguments.
    fn ssh_processes(&self) -> String {
        let pattern = format!("^ssh .*{}", self.home().display());
        let found = Command::new("pgrep").args(["-f", &pattern]).output();
        text(&found.unwrap().stdout)
    }
}

/// Runs `command` on `box` through `server` and ends the server. Returns the
/// tool result.
fn ask(mut server: Child, command: &str, timeout_secs: u64) -> Value {
    let arguments = json!({"alias": "box", "command": command, "timeout": timeout_secs});
    let request = json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "tools/call",
        "params": {"name": "run_command", "arguments": arguments}
    });
    // The input stays open until the answer is read.
    let mut stdin = server.stdin.take().unwrap();
    writeln!(stdin, "{request}").unwrap();
    let mut answer = String::new();
    let stdout = server.stdout.take().unwrap();
    std::io::BufRead::read_line(&mut std::io::BufReader::new(stdout), &mut answer).unwrap();
    drop(stdin);
    server.wait().unwrap();
    serde_json::from_str::<Value>(&answer).unwrap()["result"].clone()
}

/// Makes `terminal` the controlling terminal of a process that leads a
/// session. The request is a number of another type on each system.
#[allow(clippy::useless_conversion)]
fn take_terminal(terminal: RawFd) {
    // SAFETY: this request takes plain integers.
    unsafe {
        libc::ioctl(terminal, libc::TIOCSCTTY.into(), 0);
    }
}

/// Opens a terminal: the side a person sees and the side programs use.
fn open_terminal() -> [OwnedFd; 2] {
    let (mut seen, mut used) = (-1, -1);
    let none = std::ptr::null_mut();
    // SAFETY: openpty() fills both numbers. The name and the settings may be
    // null. Each number is an open file that has no other owner.
    unsafe {
        let opened = libc::openpty(&mut seen, &mut used, none, none.cast(), none.cast());
        assert_eq!(opened, 0);
        [seen, used].map(|fd| OwnedFd::from_raw_fd(fd))
    }
}

/// The state and the group of a process, as `ps` shows them.
fn state_and_group(pid: &str) -> (String, String) {
    let look = Command::new("ps")
        .args(["-o", "stat=,pgid=", "-p", pid])
        .output();
    let shown = text(&look.unwrap().stdout);
    let (state, group) = shown.split_once(char::is_whitespace).unwrap();
    (state.to_string(), group.trim().to_string())
}

fn in_container(container: &str, script: &str) -> Output {
    docker(&["exec", container, "sh", "-c", script])
}

/// An sshd with a published port in front of one that only it reaches, on a
/// Docker network of their own. All of it goes on drop.
struct Jump {
    sshd: Sshd,
    network: String,
    /// The container behind it.
    target: String,
    /// A socket path has a low maximum length, so it gets a short directory.
    sockets: tempfile::TempDir,
}

impl Drop for Jump {
    fn drop(&mut self) {
        docker(&["rm", "-f", &self.target]);
        docker(&["rm", "-f", &self.sshd.container]);
        docker(&["network", "rm", &self.network]);
    }
}

/// The name of the host the calls are for.
const TARGET: &str = "target";

/// The port of sshd inside a container.
const SSH_PORT: u16 = 22;

/// A port in the jump host that takes a connection and never says a word.
const SILENT_PORT: u16 = 2022;

/// A command that notes that it runs and waits until the test lets it go.
const STAYS: &str = "touch /tmp/runs; while [ ! -e /tmp/go ]; do sleep 0.1; done; echo done";

/// Seconds for a call that has to end on its timeout.
const SHORT_TIMEOUT_SECS: u64 = 5;

fn jump_pair() -> Option<Jump> {
    let sshd = Sshd::start()?;
    let network = format!("purple-mcp-{}", &sshd.container[..12]);
    assert!(docker(&["network", "create", &network]).status.success());
    let mut jump = Jump {
        sshd,
        network,
        target: String::new(),
        sockets: tempfile::tempdir_in("/tmp").unwrap(),
    };
    let joined = docker(&["network", "connect", &jump.network, &jump.sshd.container]);
    assert!(joined.status.success(), "{}", text(&joined.stderr));
    let public = std::fs::read_to_string(jump.sshd.home().join("key.pub")).unwrap();
    let public = format!("KEY={}", public.trim());
    let run = docker(&[
        "run",
        "-d",
        "-e",
        &public,
        "--network",
        &jump.network,
        "--network-alias",
        TARGET,
        IMAGE,
        "sh",
        "-c",
        SERVE,
    ]);
    assert!(run.status.success(), "{}", text(&run.stderr));
    jump.target = text(&run.stdout);
    let knock =
        format!("perl -MIO::Socket::INET -e 'IO::Socket::INET->new(\"{TARGET}:22\") or exit 1'");
    wait_until("sshd behind the jump host answers", || {
        jump.sshd.in_container(&knock)
    });
    Some(jump)
}

impl Jump {
    /// Settings that let a jump host keep a shared connection.
    fn shares(&self) -> String {
        let socket = self.sockets.path().join("j");
        format!("  ControlMaster auto\n  ControlPath {}", socket.display())
    }

    /// A config in which `box` is the target behind the jump host `jump`,
    /// which has `setting`.
    fn config(&self, setting: &str) -> String {
        let jump = self
            .sshd
            .block("jump", "127.0.0.1", self.sshd.port, setting);
        let target = self.sshd.block("box", TARGET, SSH_PORT, "  ProxyJump jump");
        format!("{jump}{target}")
    }

    fn write(&self, name: &str, config: &str) -> PathBuf {
        let path = self.sshd.home().join(name);
        std::fs::write(&path, config).unwrap();
        path
    }

    fn in_target(&self, script: &str) -> bool {
        in_container(&self.target, script).status.success()
    }

    /// Runs ssh itself, as the user does.
    fn user_ssh(&self, config: &Path, args: &[&str]) -> Output {
        let mut ssh = Command::new("ssh");
        ssh.arg("-F").arg(config).args(args).stdin(Stdio::null());
        ssh.output().unwrap()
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

#[test]
#[ignore = "needs Docker"]
fn a_proxy_command_that_ignores_term_is_gone_after_a_timeout() {
    let Some(sshd) = Sshd::start() else {
        return;
    };
    for (name, stderr) in [("held", ""), ("redirected", " 2>/dev/null")] {
        let note = sshd.home().join(name);
        let script = sshd.home().join("stays.sh");
        let stays = "trap '' TERM HUP PIPE\necho $$ > \"$1\"\nwhile :; do sleep 0.1; done\n";
        std::fs::write(&script, stays).unwrap();
        let (script, shown) = (script.display(), note.display());
        let config = sshd.config_with(&format!("  ProxyCommand sh {script} {shown}{stderr}"));
        let result = sshd.call_on(&config, "true", SHORT_TIMEOUT_SECS);
        assert!(result["isError"] == true, "{result}");
        let pid = std::fs::read_to_string(&note).unwrap();
        let alive = || {
            let mut look = Command::new("kill");
            look.args(["-0", pid.trim()]).stderr(Stdio::null());
            look.status().unwrap().success()
        };
        // The system reaps it, so it can take a moment to disappear.
        std::thread::sleep(Duration::from_secs(1));
        let left = alive();
        if left {
            end_process(pid.trim());
        }
        assert!(!left, "{name}");
    }
}

fn end_process(pid: &str) {
    Command::new("kill").args(["-9", pid]).status().unwrap();
}

#[test]
#[ignore = "needs Docker"]
fn a_stopped_jump_call_leaves_no_ssh_to_the_jump_host() {
    let Some(jump) = jump_pair() else {
        return;
    };
    let silent = format!(
        "perl -MIO::Socket::INET -e '$s = IO::Socket::INET->new(Listen => 5, LocalPort => {SILENT_PORT}); \
         while ($c = $s->accept) {{ push @held, $c }}'"
    );
    docker(&["exec", "-d", &jump.sshd.container, "sh", "-c", &silent]);
    let sshd = &jump.sshd;
    let config = [
        sshd.block("jump", "127.0.0.1", sshd.port, ""),
        sshd.block("box", "127.0.0.1", SILENT_PORT, "  ProxyJump jump"),
    ];
    let config = jump.write("config", &config.concat());
    std::thread::scope(|scope| {
        let call = scope.spawn(|| sshd.call_on(&config, "true", SHORT_TIMEOUT_SECS));
        wait_until("both ssh processes run", || {
            sshd.ssh_processes().lines().count() == 2
        });
        assert_eq!(call.join().unwrap()["isError"], true);
    });
    std::thread::sleep(Duration::from_secs(1));
    let left = sshd.ssh_processes();
    left.lines().for_each(end_process);
    assert_eq!(left, "");
}

#[test]
#[ignore = "needs Docker"]
fn a_persisted_master_survives_a_stopped_call() {
    let Some(jump) = jump_pair() else {
        return;
    };
    let setting = format!("{}\n  ControlPersist 60", jump.shares());
    let config = jump.write("config", &jump.config(&setting));
    assert!(jump.user_ssh(&config, &["jump", "true"]).status.success());
    let result = jump.sshd.call_on(&config, STAYS, SHORT_TIMEOUT_SECS);
    assert_eq!(result["isError"], true, "{result}");
    assert!(
        jump.in_target("test -e /tmp/runs"),
        "the call used the jump host"
    );
    let check = jump.user_ssh(&config, &["-O", "check", "jump"]);
    let again = jump.user_ssh(&config, &["jump", "echo still"]);
    jump.user_ssh(&config, &["-O", "exit", "jump"]);
    assert!(check.status.success(), "{}", text(&check.stderr));
    assert_eq!(text(&again.stdout), "still");
}

impl Jump {
    /// The logins the jump host accepted so far.
    fn logins(&self) -> usize {
        let log = docker(&["logs", &self.sshd.container]);
        let log = [log.stdout, log.stderr].map(|part| text(&part)).concat();
        log.matches("Accepted publickey").count()
    }
}

#[test]
#[ignore = "needs Docker"]
fn a_call_uses_a_master_the_user_opened_to_the_jump_host() {
    let Some(jump) = jump_pair() else {
        return;
    };
    let config = jump.write("config", &jump.config(&jump.shares()));
    let mut master = Command::new("ssh");
    master.arg("-F").arg(&config).args(["-N", "jump"]);
    let mut master = master.stdin(Stdio::null()).spawn().unwrap();
    let socket = jump.sockets.path().join("j");
    wait_until("the master is up", || socket.exists());
    let before = jump.logins();
    std::thread::scope(|scope| {
        let call = scope.spawn(|| jump.sshd.call_on(&config, STAYS, CALL_TIMEOUT_SECS));
        wait_until("the command runs", || jump.in_target("test -e /tmp/runs"));
        assert_eq!(jump.logins(), before, "the call opened no login of its own");
        assert!(jump.in_target("touch /tmp/go"));
        assert_eq!(output_of(&call.join().unwrap())["stdout"], "done\n");
    });
    let check = jump.user_ssh(&config, &["-O", "check", "jump"]);
    let (_, _) = (master.kill(), master.wait());
    assert!(check.status.success(), "{}", text(&check.stderr));
}

#[test]
#[ignore = "needs Docker"]
fn a_jump_host_that_persists_keeps_its_connection_for_the_next_call() {
    let Some(jump) = jump_pair() else {
        return;
    };
    let setting = format!("{}\n  ControlPersist 60", jump.shares());
    let config = jump.write("config", &jump.config(&setting));
    let call = || {
        let result = jump.sshd.call_on(&config, "echo here", CALL_TIMEOUT_SECS);
        assert_eq!(output_of(&result)["stdout"], "here\n", "{result}");
        let check = jump.user_ssh(&config, &["-O", "check", "jump"]);
        assert!(check.status.success(), "{}", text(&check.stderr));
        jump.logins()
    };
    let (first, second) = (call(), call());
    jump.user_ssh(&config, &["-O", "exit", "jump"]);
    assert_eq!((first, second), (1, 1), "both calls use one login");
}

/// The end of the question of ssh about a host key it does not know.
const KEY_QUESTION: &str = "[fingerprint])?";

impl Jump {
    /// A config whose jump host has a key nobody accepted yet.
    fn config_that_asks(&self) -> PathBuf {
        let known = self.sshd.home().join("known_hosts");
        let asks = format!(
            "Host jump\n  StrictHostKeyChecking ask\n  UserKnownHostsFile {}\n",
            known.display()
        );
        self.write("config", &format!("{asks}{}", self.config("")))
    }
}

#[test]
#[ignore = "needs Docker"]
fn a_jump_host_asks_on_the_terminal_the_server_has() {
    let Some(jump) = jump_pair() else {
        return;
    };
    let config = jump.config_that_asks();
    let [seen, used] = open_terminal();
    let server = jump.sshd.server(&config, Some(&used));
    let server_group = server.id().to_string();
    let mut seen = std::fs::File::from(seen);
    std::thread::scope(|scope| {
        let call = scope.spawn(|| ask(server, "echo here", CALL_TIMEOUT_SECS));
        // A question that does not show ends the call, which ends the read.
        let (shown, screen) = std::sync::mpsc::channel();
        let mut reader = seen.try_clone().unwrap();
        scope.spawn(move || {
            let mut part = [0u8; 256];
            while let Ok(count @ 1..) = reader.read(&mut part) {
                if shown.send(text(&part[..count])).is_err() {
                    return;
                }
            }
        });
        let mut all = String::new();
        while !all.contains(KEY_QUESTION) {
            all += &screen.recv_timeout(PATIENCE).expect("the question shows");
        }
        let running = jump.sshd.ssh_processes();
        assert_eq!(running.lines().count(), 2, "{running}");
        for pid in running.lines() {
            let (state, group) = state_and_group(pid);
            assert!(!state.starts_with('T'), "{state}");
            assert_eq!(group, server_group);
        }
        seen.write_all(b"yes\n").unwrap();
        let result = call.join().unwrap();
        assert_eq!(output_of(&result)["stdout"], "here\n", "{result}");
        // The reader ends with the terminal.
        drop(screen);
        drop(used);
    });
}

#[test]
#[ignore = "needs Docker"]
fn without_a_terminal_ssh_has_a_group_of_its_own() {
    let Some(jump) = jump_pair() else {
        return;
    };
    let config = jump.write("config", &jump.config(""));
    let server = jump.sshd.server(&config, None);
    let server_group = server.id().to_string();
    std::thread::scope(|scope| {
        let call = scope.spawn(|| ask(server, STAYS, CALL_TIMEOUT_SECS));
        wait_until("the command runs", || jump.in_target("test -e /tmp/runs"));
        let running = jump.sshd.ssh_processes();
        let groups: Vec<String> = running.lines().map(|pid| state_and_group(pid).1).collect();
        assert_eq!(groups.len(), 2, "{running}");
        assert_eq!(groups[0], groups[1], "ssh and its jump share one group");
        assert_ne!(groups[0], server_group);
        assert!(jump.in_target("touch /tmp/go"));
        assert_eq!(output_of(&call.join().unwrap())["stdout"], "done\n");
    });
}
