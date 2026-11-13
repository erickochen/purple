//! End-to-end tests for `purple mcp install`, `uninstall` and `status`.
//!
//! Spawns the real binary against a temp HOME with stand-in clients on PATH,
//! so no real client and no real config is touched.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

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

/// A stand-in that records its arguments and exits with the code its
/// variable names: `MOCK_<subcommand>_EXIT`.
const STAND_IN: &str = "#!/bin/sh\n\
printf '%s\\n' \"${0##*/} $*\" >>\"$MOCK_CAPTURE\"\n\
eval \"code=\\${MOCK_$2_EXIT:-0}\"\n\
exit \"$code\"\n";

struct Fixture {
    root: tempfile::TempDir,
}

impl Fixture {
    /// A temp HOME holding a Cursor directory plus a `codex` stand-in.
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let fixture = Self { root };
        std::fs::create_dir_all(fixture.home().join(".cursor")).unwrap();
        std::fs::create_dir_all(fixture.bin()).unwrap();
        let codex = fixture.bin().join("codex");
        std::fs::write(&codex, STAND_IN).unwrap();
        std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
        fixture
    }

    fn home(&self) -> PathBuf {
        self.root.path().join("home")
    }

    fn bin(&self) -> PathBuf {
        self.root.path().join("bin")
    }

    fn calls(&self) -> String {
        std::fs::read_to_string(self.root.path().join("calls")).unwrap_or_default()
    }

    fn cursor_config(&self) -> PathBuf {
        self.home().join(".cursor").join("mcp.json")
    }

    fn run(&self, vars: &[(&str, &str)], args: &[&str]) -> Output {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_purple"));
        cmd.env_clear()
            .env("HOME", self.home())
            .env("PATH", format!("{}:/usr/bin:/bin", self.bin().display()))
            .env("MOCK_CAPTURE", self.root.path().join("calls"))
            .arg("mcp")
            .args(args);
        for var in LAYOUT_VARS {
            cmd.env_remove(var);
        }
        for (key, value) in vars {
            cmd.env(key, value);
        }
        cmd.output().expect("failed to spawn purple binary")
    }
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn row<'a>(text: &'a str, client: &str) -> &'a str {
    text.lines()
        .find(|line| line.split_whitespace().next() == Some(client))
        .unwrap_or_else(|| panic!("no row for {client} in:\n{text}"))
}

fn written_path(file: &Path) -> String {
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
    value["mcpServers"]["purple"]["command"]
        .as_str()
        .unwrap()
        .to_string()
}

#[test]
fn e2e_install_status_and_uninstall() {
    let fixture = Fixture::new();
    let absent = [("MOCK_get_EXIT", "1")];

    let before = fixture.run(&absent, &["status"]);
    assert!(before.status.success());
    let text = stdout(&before);
    assert!(row(&text, "cursor").contains("not connected"));
    assert!(row(&text, "codex").contains("not connected"));
    assert!(row(&text, "claude").contains("not found"));
    assert!(row(&text, "vscode").contains("not found"));

    let install = fixture.run(&absent, &["install", "--all"]);
    assert!(install.status.success(), "{}", stderr(&install));
    let text = stdout(&install);
    assert!(text.contains("Connected Cursor."));
    assert!(text.contains("Connected Codex CLI."));
    assert!(text.contains("mcp_elicitations"), "the Codex note follows");

    let binary = written_path(&fixture.cursor_config());
    assert_eq!(
        std::fs::canonicalize(&binary).unwrap(),
        std::fs::canonicalize(env!("CARGO_BIN_EXE_purple")).unwrap()
    );
    assert!(
        fixture
            .calls()
            .contains(&format!("codex mcp add purple -- {binary} mcp"))
    );
    assert!(fixture.home().join(".purple/mcp-clients.json").is_file());

    let after = fixture.run(&[], &["status"]);
    let text = stdout(&after);
    assert!(row(&text, "cursor").ends_with("connected"));
    assert!(!row(&text, "cursor").contains("not connected"));

    let uninstall = fixture.run(&[], &["uninstall", "--all"]);
    assert!(uninstall.status.success(), "{}", stderr(&uninstall));
    let text = stdout(&uninstall);
    assert!(text.contains("Removed purple from Cursor."));
    assert!(text.contains("Removed purple from Codex CLI."));
    assert!(fixture.calls().contains("codex mcp remove purple"));
    let ledger = std::fs::read_to_string(fixture.home().join(".purple/mcp-clients.json")).unwrap();
    assert!(!ledger.contains("cursor") && !ledger.contains("codex"));

    let nothing = fixture.run(&[], &["uninstall", "--all"]);
    assert!(nothing.status.success());
    assert!(stdout(&nothing).contains("has not connected any AI client"));
}

#[test]
fn e2e_install_without_a_client_lists_them_and_changes_nothing() {
    let fixture = Fixture::new();
    let output = fixture.run(&[("MOCK_get_EXIT", "1")], &["install"]);
    assert!(output.status.success());
    let text = stdout(&output);
    assert!(row(&text, "cursor").contains("found"));
    assert!(text.contains("purple mcp install <client>"));
    assert!(text.contains("\"mcpServers\""), "the fragment is shown");
    assert!(!fixture.cursor_config().exists());
    assert!(!fixture.calls().contains("mcp add"));
}

#[test]
fn e2e_failures_set_the_exit_code_after_every_client_had_its_turn() {
    let fixture = Fixture::new();
    std::fs::write(fixture.cursor_config(), "{ not json").unwrap();
    let absent = [("MOCK_get_EXIT", "1")];
    let output = fixture.run(&absent, &["install", "cursor", "claude", "codex"]);
    assert!(!output.status.success());
    let errors = stderr(&output);
    assert!(errors.contains("is not JSON purple can change"));
    assert!(errors.contains("\"mcpServers\""), "the fragment is shown");
    assert!(errors.contains("is not on this machine"));
    assert!(errors.contains("2 client(s) could not be changed."));
    assert!(stdout(&output).contains("Connected Codex CLI."));
    assert_eq!(
        std::fs::read_to_string(fixture.cursor_config()).unwrap(),
        "{ not json"
    );

    let unknown = fixture.run(&[], &["install", "emacs"]);
    assert!(!unknown.status.success());
    assert!(stderr(&unknown).contains("Unknown client 'emacs'"));
    assert!(stderr(&unknown).contains("claude-desktop"));
}
