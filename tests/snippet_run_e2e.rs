//! End-to-end tests for `purple snippet run`: parameter values and exit codes.
//!
//! Spawns the real binary against a temp HOME with a stand-in `ssh` first on
//! `PATH`. `handle_snippet_command` ends a refused or failed run through
//! `std::process::exit`, which a unit test cannot observe, so the exit status,
//! the output and the commands the stand-in received are the assertions here.

#![cfg(unix)]

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::{Command, Output};

fn purple_bin() -> &'static str {
    env!("CARGO_BIN_EXE_purple")
}

/// Stand-in for `ssh`. A call of the form `-- <alias> <command>` appends the
/// command to `$FAKE_SSH_LOG`; any other call does nothing. A host whose alias
/// starts with `bad` exits with 3.
const FAKE_SSH: &str = r#"#!/bin/sh
alias=""
command=""
prev=""
before=""
for arg in "$@"; do
    if [ "$prev" = "--" ]; then alias="$arg"; fi
    if [ "$before" = "--" ]; then command="$arg"; fi
    before="$prev"
    prev="$arg"
done
[ -n "$command" ] || exit 0
printf '%s\n' "$command" >> "$FAKE_SSH_LOG"
case "$alias" in
    bad*) echo "boom on $alias" >&2; exit 3 ;;
esac
echo "ok on $alias"
"#;

struct Fixture {
    home: tempfile::TempDir,
    bin_dir: tempfile::TempDir,
    ssh_config: PathBuf,
    ssh_log: PathBuf,
}

fn setup(hosts: &[&str], snippets: &str) -> Fixture {
    let home = tempfile::Builder::new()
        .prefix("purple_snippet_home_")
        .tempdir()
        .unwrap();
    let bin_dir = tempfile::Builder::new()
        .prefix("purple_snippet_bin_")
        .tempdir()
        .unwrap();
    let fake_ssh = bin_dir.path().join("ssh");
    std::fs::write(&fake_ssh, FAKE_SSH).unwrap();
    std::fs::set_permissions(&fake_ssh, std::fs::Permissions::from_mode(0o755)).unwrap();

    let ssh_config = home.path().join("ssh_config");
    let blocks: String = hosts
        .iter()
        .map(|h| format!("Host {h}\n    HostName {h}.example.com\n\n"))
        .collect();
    std::fs::write(&ssh_config, blocks).unwrap();

    let purple_dir = home.path().join(".purple");
    std::fs::create_dir_all(&purple_dir).unwrap();
    std::fs::write(purple_dir.join("snippets"), snippets).unwrap();

    let ssh_log = home.path().join("ssh.log");
    Fixture {
        home,
        bin_dir,
        ssh_config,
        ssh_log,
    }
}

fn snippet_run(fixture: &Fixture, args: &[&str]) -> Output {
    let path = format!(
        "{}:{}",
        fixture.bin_dir.path().display(),
        std::env::var("PATH").unwrap_or_default()
    );
    Command::new(purple_bin())
        .env_clear()
        .env("HOME", fixture.home.path())
        .env("PATH", path)
        .env("FAKE_SSH_LOG", &fixture.ssh_log)
        .arg("--config")
        .arg(&fixture.ssh_config)
        .arg("snippet")
        .arg("run")
        .args(args)
        .output()
        .expect("failed to spawn purple binary")
}

fn sent_commands(fixture: &Fixture) -> Vec<String> {
    std::fs::read_to_string(&fixture.ssh_log)
        .unwrap_or_default()
        .lines()
        .map(str::to_string)
        .collect()
}

const PARAM_SNIPPET: &str = "[clean]\ncommand=rm -rf /srv/{{app}}/{{dir:tmp}}\n";
const PLAIN_SNIPPET: &str = "[up]\ncommand=uptime\n";

#[test]
fn e2e_run_refuses_a_param_without_a_value() {
    let fixture = setup(&["web1"], PARAM_SNIPPET);
    let output = snippet_run(&fixture, &["clean", "web1"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(stderr.contains("app"), "param not named: {stderr}");
    assert!(stderr.contains("--param"), "flag not named: {stderr}");
    assert!(
        sent_commands(&fixture).is_empty(),
        "ssh ran: {:?}",
        sent_commands(&fixture)
    );
}

#[test]
fn e2e_run_substitutes_param_values_and_defaults() {
    let fixture = setup(&["web1"], PARAM_SNIPPET);
    let output = snippet_run(&fixture, &["clean", "web1", "--param", "app=shop"]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(sent_commands(&fixture), vec!["rm -rf /srv/'shop'/'tmp'"]);
}

#[test]
fn e2e_run_refuses_an_unknown_param() {
    let fixture = setup(&["web1"], PARAM_SNIPPET);
    let output = snippet_run(
        &fixture,
        &["clean", "web1", "--param", "app=shop", "--param", "ap=x"],
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(stderr.contains("'ap'"), "param not named: {stderr}");
    assert!(sent_commands(&fixture).is_empty());
}

#[test]
fn e2e_sequential_run_fails_when_a_host_fails() {
    let fixture = setup(&["web1", "bad1", "web2"], PLAIN_SNIPPET);
    let output = snippet_run(&fixture, &["up", "--all"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("[bad1] Exited with code 3."),
        "exit code not shown: {stderr}"
    );
    assert!(stderr.contains("1 of 3 hosts failed."), "stderr: {stderr}");
    // A failed host does not stop the hosts after it.
    assert_eq!(sent_commands(&fixture).len(), 3);
}

#[test]
fn e2e_parallel_run_fails_and_shows_the_exit_code() {
    let fixture = setup(&["web1", "bad1", "bad2"], PLAIN_SNIPPET);
    let output = snippet_run(&fixture, &["up", "--all", "--parallel"]);
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(output.status.code(), Some(1), "stderr: {stderr}");
    assert!(
        stderr.contains("[bad1] Exited with code 3."),
        "exit code not shown: {stderr}"
    );
    assert!(stderr.contains("[bad2] Exited with code 3."), "{stderr}");
    assert!(stderr.contains("2 of 3 hosts failed."), "stderr: {stderr}");
}

#[test]
fn e2e_multi_host_run_succeeds_when_every_host_succeeds() {
    let fixture = setup(&["web1", "web2"], PLAIN_SNIPPET);
    for extra in [&[][..], &["--parallel"][..]] {
        let mut args = vec!["up", "--all"];
        args.extend_from_slice(extra);
        let output = snippet_run(&fixture, &args);
        assert!(
            output.status.success(),
            "args {args:?} stderr: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
}
