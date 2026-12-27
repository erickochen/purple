#![cfg(unix)]

use super::*;
use std::os::unix::fs::PermissionsExt;
use std::sync::OnceLock;

/// Where the stand-in clients find `sleep`.
const SYSTEM_PATH: &str = "/usr/bin:/bin";
/// Closes one recorded call in the capture file.
const CALL_END: &str = "<end>";
/// Room for a stand-in to start on a busy machine.
const TEST_TIMEOUT: Duration = Duration::from_secs(20);
const SERVER: &str = "/opt/bin/purple";

// One stand-in per client, written once and driven by variables per test. A
// script written per test races on a busy text file under parallel spawns.
const STAND_IN: &str = "#!/bin/sh\n\
name=${0##*/}\n\
key=$2\n\
[ \"$name\" = code ] && key=add\n\
if [ -n \"$MOCK_CAPTURE\" ]; then\n\
  { printf '%s\\n' \"$name\"; for a in \"$@\"; do printf '%s\\n' \"$a\"; done; \
printf '%s\\n' '<end>'; } >>\"$MOCK_CAPTURE\"\n\
fi\n\
if [ -n \"$MOCK_SLEEP\" ]; then sleep \"$MOCK_SLEEP\"; fi\n\
eval \"out=\\${MOCK_${name}_${key}_STDOUT}\"\n\
eval \"err=\\${MOCK_${name}_${key}_STDERR}\"\n\
eval \"code=\\${MOCK_${name}_${key}_EXIT:-0}\"\n\
printf '%s' \"$out\"\n\
printf '%s' \"$err\" >&2\n\
exit \"$code\"\n";

fn stand_in_root() -> &'static Path {
    static ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();
    ROOT.get_or_init(|| {
        let root = tempfile::tempdir().expect("create stand-in dir");
        for name in ["claude", "codex", "code"] {
            let dir = root.path().join(name);
            std::fs::create_dir(&dir).expect("create client dir");
            let script = dir.join(name);
            std::fs::write(&script, STAND_IN).expect("write stand-in");
            std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
                .expect("chmod stand-in");
        }
        root
    })
    .path()
}

/// An environment whose `PATH` holds the named stand-ins.
fn env_with(home: &Path, programs: &[&str]) -> Env {
    let mut path: Vec<String> = programs
        .iter()
        .map(|name| stand_in_root().join(name).display().to_string())
        .collect();
    path.push(SYSTEM_PATH.to_string());
    Env::for_test(home)
        .with_var("PATH", path.join(":"))
        .with_var("MOCK_CAPTURE", home.join("calls").display().to_string())
}

fn ctx<'a>(env: &'a Env) -> Context<'a> {
    Context {
        env,
        os: Os::MacOs,
        running: Path::new(SERVER),
        timeout: TEST_TIMEOUT,
        // A test never opens the real desktop app.
        desktop: None,
    }
}

/// Every call the stand-ins recorded: the program, then its arguments.
fn calls(home: &Path) -> Vec<Vec<String>> {
    let text = std::fs::read_to_string(home.join("calls")).unwrap_or_default();
    let mut all = Vec::new();
    let mut one = Vec::new();
    for line in text.lines() {
        if line == CALL_END {
            all.push(std::mem::take(&mut one));
        } else {
            one.push(line.to_string());
        }
    }
    all
}

fn call(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_string()).collect()
}

fn executable(path: &Path) {
    std::fs::write(path, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn desktop_file(home: &Path) -> PathBuf {
    config_file(ClientId::ClaudeDesktop, home, Os::MacOs).unwrap()
}

fn cursor_file(home: &Path) -> PathBuf {
    config_file(ClientId::Cursor, home, Os::MacOs).unwrap()
}

fn ledger_of(home: &Path) -> Ledger {
    load_ledger(&Env::for_test(home).paths().unwrap().mcp_clients())
}

// ── The path rule ───────────────────────────────────────────────

#[test]
fn find_on_path_returns_the_first_executable() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("a"), dir.path().join("b"));
    std::fs::create_dir_all(&first).unwrap();
    std::fs::create_dir_all(&second).unwrap();
    executable(&second.join("tool"));
    let env = Env::for_test(dir.path())
        .with_var("PATH", format!("{}:{}", first.display(), second.display()));
    assert_eq!(find_on_path(&env, "tool"), Some(second.join("tool")));
    executable(&first.join("tool"));
    assert_eq!(find_on_path(&env, "tool"), Some(first.join("tool")));
}

#[test]
fn find_on_path_skips_what_cannot_run() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("folder")).unwrap();
    std::fs::write(dir.path().join("plain"), "text").unwrap();
    let env = Env::for_test(dir.path()).with_var("PATH", dir.path().display().to_string());
    assert_eq!(find_on_path(&env, "folder"), None);
    assert_eq!(find_on_path(&env, "plain"), None);
    assert_eq!(find_on_path(&env, "missing"), None);
}

#[test]
fn find_on_path_without_a_path() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(find_on_path(&Env::for_test(dir.path()), "tool"), None);
    let empty = Env::for_test(dir.path()).with_var("PATH", "");
    assert_eq!(find_on_path(&empty, "tool"), None);
}

#[test]
fn server_path_keeps_a_link_to_the_running_binary() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("Cellar 1.2").join("purple");
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    executable(&real);
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(&real, bin.join("purple")).unwrap();
    let env = Env::for_test(dir.path()).with_var("PATH", bin.display().to_string());
    assert_eq!(server_path(&env, &real), bin.join("purple"));
}

#[test]
fn server_path_is_the_running_binary_when_path_holds_another() {
    let dir = tempfile::tempdir().unwrap();
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    executable(&bin.join("purple"));
    let running = dir.path().join("target dir").join("purple");
    std::fs::create_dir_all(running.parent().unwrap()).unwrap();
    executable(&running);
    let env = Env::for_test(dir.path()).with_var("PATH", bin.display().to_string());
    assert_eq!(server_path(&env, &running), running);
    assert_eq!(server_path(&Env::for_test(dir.path()), &running), running);
}

// ── The client table ────────────────────────────────────────────

#[test]
fn every_client_round_trips_through_its_name() {
    for id in ClientId::ALL {
        assert_eq!(ClientId::parse(id.as_str()), Some(id));
        assert_eq!(id.row().id, id, "table order matches the variants");
        assert!(!id.label().is_empty());
    }
    assert_eq!(ClientId::parse("Cursor"), None);
    assert_eq!(ClientId::parse(""), None);
    assert_eq!(
        ClientId::ClaudeCli.label(),
        messages::ai::CLIENT_LABEL_CLAUDE_CLI
    );
}

#[test]
fn config_files_per_system() {
    let home = Path::new("/home/u");
    let mac = config_file(ClientId::ClaudeDesktop, home, Os::MacOs).unwrap();
    assert!(mac.starts_with("/home/u/Library/Application Support"));
    assert!(mac.ends_with("claude_desktop_config.json"));
    let other = config_file(ClientId::ClaudeDesktop, home, Os::Other).unwrap();
    assert!(other.starts_with("/home/u/.config"));
    assert_eq!(
        mac.parent().unwrap().file_name(),
        other.parent().unwrap().file_name()
    );
    assert_eq!(
        config_file(ClientId::Cursor, home, Os::Other),
        Some(PathBuf::from("/home/u/.cursor/mcp.json"))
    );
    for id in [ClientId::ClaudeCli, ClientId::Codex, ClientId::VsCode] {
        assert_eq!(config_file(id, home, Os::MacOs), None);
    }
}

#[test]
fn found_follows_the_command_or_the_config_directory() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["codex"]);
    let ctx = ctx(&env);
    assert!(is_found(&ctx, ClientId::Codex));
    assert!(!is_found(&ctx, ClientId::ClaudeCli));
    assert!(!is_found(&ctx, ClientId::VsCode));
    assert!(!is_found(&ctx, ClientId::Cursor));
    assert!(!is_found(&ctx, ClientId::ClaudeDesktop));
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    std::fs::create_dir_all(desktop_file(home.path()).parent().unwrap()).unwrap();
    assert!(is_found(&ctx, ClientId::Cursor));
    assert!(is_found(&ctx, ClientId::ClaudeDesktop));
    assert_eq!(
        found_clients(&ctx),
        vec![ClientId::ClaudeDesktop, ClientId::Codex, ClientId::Cursor]
    );
}

#[test]
fn the_fragment_is_json_with_the_absolute_path() {
    let value: Value = serde_json::from_str(&fragment("/opt/my bin/purple")).unwrap();
    let entry = &value["mcpServers"]["purple"];
    assert_eq!(entry["command"], "/opt/my bin/purple");
    assert_eq!(entry["args"], json!(["mcp"]));
}

// ── Running a client command ────────────────────────────────────

#[test]
fn run_client_returns_code_and_output() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["codex"])
        .with_var("MOCK_codex_get_STDOUT", "hello")
        .with_var("MOCK_codex_get_STDERR", "bad thing")
        .with_var("MOCK_codex_get_EXIT", "3");
    let ran = run_client(&ctx(&env), "codex", &call(&["mcp", "get"])).unwrap();
    assert_eq!(
        ran,
        Ran {
            code: Some(3),
            stdout: "hello".into(),
            stderr: "bad thing".into()
        }
    );
    let ok = run_client(&ctx(&env), "codex", &call(&["mcp", "add"])).unwrap();
    assert_eq!(ok.code, Some(0));
}

#[test]
fn run_client_reports_a_missing_program() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &[]);
    assert_eq!(
        run_client(&ctx(&env), "codex", &call(&["mcp"])),
        Err(RunError::NotFound)
    );
}

#[test]
fn run_client_stops_at_the_deadline() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["codex"]).with_var("MOCK_SLEEP", "30");
    let mut ctx = ctx(&env);
    ctx.timeout = Duration::from_millis(300);
    let started = Instant::now();
    assert_eq!(
        run_client(&ctx, "codex", &call(&["mcp", "get"])),
        Err(RunError::TimedOut)
    );
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn run_client_passes_arguments_unchanged() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["codex"]);
    let args = call(&["mcp", "get", "two words", "it's \"quoted\"", "$HOME;ls"]);
    run_client(&ctx(&env), "codex", &args).unwrap();
    let mut expected = vec!["codex".to_string()];
    expected.extend(args);
    assert_eq!(calls(home.path()), vec![expected]);
}

// ── Command clients ─────────────────────────────────────────────

#[test]
fn claude_install_adds_when_there_is_no_entry() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["claude"]).with_var("MOCK_claude_get_EXIT", "1");
    let (server, results) = install(&ctx(&env), &[ClientId::ClaudeCli]).unwrap();
    assert_eq!(server, SERVER);
    assert_eq!(
        results,
        vec![(
            ClientId::ClaudeCli,
            Ok(Installed {
                change: Change::Added,
                note: None
            })
        )]
    );
    assert_eq!(
        calls(home.path()),
        vec![
            call(&["claude", "mcp", "get", "purple"]),
            call(&[
                "claude", "mcp", "add", "--scope", "user", "purple", "--", SERVER, "mcp"
            ]),
        ]
    );
    assert_eq!(ledger_of(home.path()).clients["claude"].path, SERVER);
}

#[test]
fn claude_install_removes_an_existing_entry_first() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["claude"]);
    let (_, results) = install(&ctx(&env), &[ClientId::ClaudeCli]).unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Updated);
    let seen: Vec<String> = calls(home.path()).iter().map(|c| c[2].clone()).collect();
    assert_eq!(seen, ["get", "remove", "add"]);
    assert_eq!(
        calls(home.path())[1],
        call(&["claude", "mcp", "remove", "-s", "user", "purple"])
    );
}

#[test]
fn a_refusing_client_surfaces_what_it_said() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["claude"])
        .with_var("MOCK_claude_get_EXIT", "1")
        .with_var("MOCK_claude_add_EXIT", "1")
        .with_var("MOCK_claude_add_STDERR", "config is\nlocked");
    let (_, results) = install(&ctx(&env), &[ClientId::ClaudeCli]).unwrap();
    assert_eq!(
        results[0].1,
        Err(InstallError::Client("config is locked".into()))
    );
    assert!(ledger_of(home.path()).clients.is_empty());
}

#[test]
fn codex_and_vscode_install_with_their_own_arguments() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["codex", "code"]).with_var("MOCK_codex_get_EXIT", "1");
    let (_, results) = install(&ctx(&env), &[ClientId::Codex, ClientId::VsCode]).unwrap();
    assert_eq!(
        results[0].1,
        Ok(Installed {
            change: Change::Added,
            note: Some(messages::ai::CLIENT_NOTE_CODEX)
        })
    );
    assert!(results[1].1.is_ok());
    let seen = calls(home.path());
    assert_eq!(seen[0], call(&["codex", "mcp", "get", "purple", "--json"]));
    assert_eq!(
        seen[1],
        call(&["codex", "mcp", "add", "purple", "--", SERVER, "mcp"])
    );
    assert_eq!(seen[2][..2], call(&["code", "--add-mcp"]));
    let entry: Value = serde_json::from_str(&seen[2][2]).unwrap();
    assert_eq!(
        entry,
        json!({"name": "purple", "type": "stdio", "command": SERVER, "args": ["mcp"]})
    );
    assert_eq!(seen[2].len(), 3);
    assert_eq!(seen.len(), 3);
    let ledger = ledger_of(home.path());
    assert!(ledger.clients.contains_key("codex"));
    assert!(ledger.clients.contains_key("vscode"));
}

#[test]
fn codex_status_reads_the_path_from_the_client() {
    let home = tempfile::tempdir().unwrap();
    let json_for = |path: &str| format!("{{\"transport\":{{\"command\":\"{path}\"}}}}");
    let codex = |env: &Env| {
        status(&ctx(env))
            .into_iter()
            .find(|state| state.id == ClientId::Codex)
            .unwrap()
            .connected
    };
    let same =
        env_with(home.path(), &["codex"]).with_var("MOCK_codex_get_STDOUT", json_for(SERVER));
    assert_eq!(codex(&same), Connected::Yes);
    let other = env_with(home.path(), &["codex"])
        .with_var("MOCK_codex_get_STDOUT", json_for("/old/purple"));
    assert_eq!(codex(&other), Connected::StalePath);
    let absent = env_with(home.path(), &["codex"]).with_var("MOCK_codex_get_EXIT", "1");
    assert_eq!(codex(&absent), Connected::No);
    assert_eq!(
        calls(home.path())[0],
        call(&["codex", "mcp", "get", "purple", "--json"])
    );
}

#[test]
fn status_asks_the_client_before_the_ledger() {
    let home = tempfile::tempdir().unwrap();
    let ledger_file = Env::for_test(home.path()).paths().unwrap().mcp_clients();
    let mut ledger = Ledger::default();
    ledger.clients.insert(
        "claude".into(),
        Entry {
            path: SERVER.into(),
            connected_at: 1,
        },
    );
    save_ledger(&ledger_file, &ledger).unwrap();
    let claude = |env: &Env| status(&ctx(env))[0].clone();

    let gone = env_with(home.path(), &["claude"]).with_var("MOCK_claude_get_EXIT", "1");
    assert_eq!(claude(&gone).connected, Connected::No);

    std::fs::remove_file(&ledger_file).unwrap();
    let present = env_with(home.path(), &["claude"]);
    assert_eq!(claude(&present).connected, Connected::Yes);
    assert!(claude(&present).found);

    let missing = env_with(home.path(), &[]);
    assert_eq!(claude(&missing).connected, Connected::No);
    assert!(!claude(&missing).found);
    assert!(!ledger_file.exists(), "status writes nothing");
}

#[test]
fn vscode_status_reads_the_ledger() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["code"]);
    let vscode = |ctx: &Context| status(ctx)[ClientId::VsCode as usize].connected;
    assert_eq!(vscode(&ctx(&env)), Connected::No);
    install(&ctx(&env), &[ClientId::VsCode]).unwrap();
    assert_eq!(vscode(&ctx(&env)), Connected::Yes);
    let mut moved = ctx(&env);
    moved.running = Path::new("/elsewhere/purple");
    assert_eq!(vscode(&moved), Connected::StalePath);
}

#[test]
fn command_clients_uninstall() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["claude", "codex", "code"]).with_var(
        "MOCK_codex_get_STDOUT",
        r#"{"transport":{"command":"/old/purple","args":["mcp"],"env":null,"env_vars":[],"cwd":null}}"#,
    );
    let all = [ClientId::ClaudeCli, ClientId::Codex, ClientId::VsCode];
    let (_, installed) = install(&ctx(&env), &all).unwrap();
    assert_eq!(installed[1].1.as_ref().unwrap().change, Change::Updated);
    std::fs::remove_file(home.path().join("calls")).unwrap();
    let results = uninstall(&ctx(&env), &all).unwrap();
    assert_eq!(results[0].1, Ok(Removed::Removed));
    assert_eq!(results[1].1, Ok(Removed::Removed));
    assert_eq!(
        results[2].1,
        Ok(Removed::Manual(messages::ai::CLIENT_REMOVE_VSCODE))
    );
    assert_eq!(
        calls(home.path()),
        vec![
            call(&["claude", "mcp", "get", "purple"]),
            call(&["claude", "mcp", "remove", "-s", "user", "purple"]),
            call(&["codex", "mcp", "get", "purple"]),
            call(&["codex", "mcp", "remove", "purple"]),
        ]
    );
    assert!(ledger_of(home.path()).clients.is_empty());
}

#[test]
fn uninstall_of_an_absent_or_refused_entry() {
    let home = tempfile::tempdir().unwrap();
    let absent = env_with(home.path(), &["claude", "codex"])
        .with_var("MOCK_claude_get_EXIT", "1")
        .with_var("MOCK_codex_get_EXIT", "1");
    let results = uninstall(&ctx(&absent), &[ClientId::ClaudeCli, ClientId::Codex]).unwrap();
    assert_eq!(results[0].1, Ok(Removed::Absent));
    assert_eq!(results[1].1, Ok(Removed::Absent));

    let refusing = env_with(home.path(), &["claude"])
        .with_var("MOCK_claude_remove_EXIT", "1")
        .with_var("MOCK_claude_remove_STDOUT", "not in user scope");
    install(&ctx(&refusing), &[ClientId::ClaudeCli]).unwrap();
    let results = uninstall(&ctx(&refusing), &[ClientId::ClaudeCli]).unwrap();
    assert_eq!(
        results[0].1,
        Err(InstallError::Client("not in user scope".into()))
    );
    assert!(
        ledger_of(home.path()).clients.contains_key("claude"),
        "a failed removal keeps the row"
    );

    let missing = env_with(home.path(), &[]);
    let results = uninstall(&ctx(&missing), &[ClientId::Codex]).unwrap();
    assert_eq!(results[0].1, Err(InstallError::NotFound));
}

// ── File clients ────────────────────────────────────────────────

fn read_json(file: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
}

#[test]
fn a_missing_file_starts_with_the_entry_alone() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mcp.json");
    assert_eq!(
        write_entry(&file, ClientId::ClaudeDesktop, SERVER),
        Ok(Change::Added)
    );
    assert_eq!(
        read_json(&file),
        json!({"mcpServers": {"purple": {"command": SERVER, "args": ["mcp"]}}})
    );
    assert!(!backup_path(&file).exists());
    assert!(std::fs::read_to_string(&file).unwrap().ends_with("}\n"));
}

#[test]
fn an_empty_file_counts_as_no_content() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mcp.json");
    std::fs::write(&file, " \n").unwrap();
    assert_eq!(
        write_entry(&file, ClientId::Cursor, SERVER),
        Ok(Change::Added)
    );
    assert_eq!(
        read_json(&file)["mcpServers"]["purple"],
        json!({"type": "stdio", "command": SERVER, "args": ["mcp"]})
    );
}

#[test]
fn other_keys_keep_their_value_and_their_order() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    let before = r#"{"zeta": {"deep": [1, 2]}, "mcpServers": {"zed": {"command": "z"}, "alpha": {"command": "a", "env": {"K": "v"}}}, "alpha": true}"#;
    std::fs::write(&file, before).unwrap();
    assert_eq!(
        write_entry(&file, ClientId::ClaudeDesktop, SERVER),
        Ok(Change::Added)
    );
    let text = std::fs::read_to_string(&file).unwrap();
    let position = |needle: &str| text.find(needle).unwrap_or_else(|| panic!("{needle} kept"));
    assert!(position("\"zeta\"") < position("\"mcpServers\""));
    assert!(position("\"zed\"") < position("\"alpha\": {"));
    assert!(position("\"alpha\": {") < position("\"purple\""));
    assert!(position("\"purple\"") < position("\"alpha\": true"));
    let mut expected: Value = serde_json::from_str(before).unwrap();
    expected["mcpServers"]["purple"] = json!({"command": SERVER, "args": ["mcp"]});
    assert_eq!(read_json(&file), expected);
    assert_eq!(std::fs::read_to_string(backup_path(&file)).unwrap(), before);
}

#[test]
fn an_entry_under_another_path_is_updated_in_place() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    std::fs::write(
        &file,
        r#"{"mcpServers": {"purple": {"command": "/old/purple", "args": ["mcp"], "env": {"A": "b"}}, "next": {}}}"#,
    )
    .unwrap();
    assert_eq!(
        write_entry(&file, ClientId::ClaudeDesktop, SERVER),
        Ok(Change::Updated)
    );
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.find("\"purple\"").unwrap() < text.find("\"next\"").unwrap());
    assert_eq!(
        read_json(&file)["mcpServers"]["purple"],
        json!({"command": SERVER, "args": ["mcp"], "env": {"A": "b"}})
    );
}

#[test]
fn an_entry_of_another_shape_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let entries = [
        r#"{"command": "/x/purple", "args": ["mcp", "--read-only"]}"#,
        r#"{"command": "/x/purple", "args": []}"#,
        r#"{"url": "https://example.com/mcp"}"#,
        r#""a string""#,
    ];
    for (index, entry) in entries.into_iter().enumerate() {
        let file = dir.path().join(format!("{index}.json"));
        let body = format!(r#"{{"mcpServers": {{"purple": {entry}}}}}"#);
        std::fs::write(&file, &body).unwrap();
        assert_eq!(
            write_entry(&file, ClientId::Cursor, SERVER),
            Err(FileError::Conflict),
            "{entry}"
        );
        assert_eq!(std::fs::read_to_string(&file).unwrap(), body);
        assert!(!backup_path(&file).exists());
        assert_eq!(remove_entry(&file), Ok(Removed::Removed));
    }
}

#[test]
fn command_clients_leave_an_entry_with_extra_arguments_alone() {
    let home = tempfile::tempdir().unwrap();
    let env = env_with(home.path(), &["claude", "codex"])
        .with_var(
            "MOCK_claude_get_STDOUT",
            "purple:\n  Type: stdio\n  Command: /x/purple\n  Args: mcp --read-only\n",
        )
        .with_var(
            "MOCK_codex_get_STDOUT",
            r#"{"transport":{"command":"/x/purple","args":["mcp","--read-only"]}}"#,
        );
    let ids = [ClientId::ClaudeCli, ClientId::Codex];
    let (_, results) = install(&ctx(&env), &ids).unwrap();
    assert_eq!(results[0].1, Err(InstallError::Conflict));
    assert_eq!(results[1].1, Err(InstallError::Conflict));
    let seen: Vec<String> = calls(home.path()).iter().map(|c| c[2].clone()).collect();
    assert_eq!(seen, ["get", "get"], "nothing was removed or added");
    assert!(ledger_of(home.path()).clients.is_empty());

    assert!(claude_entry_is_plain("purple:\n  Args: mcp\n"));
    assert!(claude_entry_is_plain("purple:\n  Command: /x\n"));
    assert!(!claude_entry_is_plain("  Args: mcp --approval-wait 5"));
    // The shapes below are what the client prints for each kind of entry.
    let stdio = "purple:\n  Scope: User config\n  Type: stdio\n  Command: /p\n  Args: mcp\n  Environment:\n\nTo remove this server, run: x\n";
    assert!(claude_entry_is_plain(stdio));
    assert!(!claude_entry_is_plain(
        "purple:\n  Type: stdio\n  Command: /p\n  Args: mcp\n  Environment:\n    A=b\n\nTo remove\n"
    ));
    assert!(!claude_entry_is_plain(
        "purple:\n  Type: http\n  URL: https://example.com/mcp\n\nTo remove\n"
    ));
    assert!(!claude_entry_is_plain(
        "purple:\n  URL: https://example.com\n"
    ));
}

#[test]
fn a_codex_entry_with_its_own_settings_is_left_alone() {
    let plain = json!({"type": "stdio", "command": "/p", "args": ["mcp"],
        "env": null, "env_vars": [], "cwd": null});
    assert!(codex_transport_is_plain(&plain));
    for (key, value) in [
        ("env", json!({"A": "b"})),
        ("env_vars", json!(["HOME"])),
        ("cwd", json!("/srv")),
        ("args", json!(["mcp", "--read-only"])),
        ("url", json!("https://example.com")),
    ] {
        let mut custom = plain.clone();
        custom[key] = value;
        assert!(!codex_transport_is_plain(&custom), "{key}");
    }
}

#[test]
fn a_codex_answer_that_cannot_be_read_changes_nothing() {
    let home = tempfile::tempdir().unwrap();
    for answer in ["", "not json", "{\"name\":\"purple\"}"] {
        let env = env_with(home.path(), &["codex"]).with_var("MOCK_codex_get_STDOUT", answer);
        let (_, results) = install(&ctx(&env), &[ClientId::Codex]).unwrap();
        assert!(matches!(results[0].1, Err(InstallError::Io(_))), "{answer}");
        assert_eq!(
            status(&ctx(&env))[ClientId::Codex as usize].connected,
            Connected::Unknown
        );
    }
    let added = calls(home.path()).iter().any(|c| c[2] == "add");
    assert!(!added);
}

#[test]
fn server_path_takes_the_first_absolute_entry() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("cellar").join("purple");
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    executable(&real);
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    std::os::unix::fs::symlink(&real, bin.join("purple")).unwrap();
    // `target/debug` may hold a purple of its own. It is relative, so the
    // link behind it decides.
    let env = Env::for_test(dir.path()).with_var("PATH", format!("target/debug:{}", bin.display()));
    assert_eq!(server_path(&env, &real), bin.join("purple"));
}

#[test]
fn an_entry_that_was_already_right_gets_no_ledger_row() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    std::fs::write(
        cursor_file(home.path()),
        format!(
            r#"{{"mcpServers": {{"purple": {{"type": "stdio", "command": "{SERVER}", "args": ["mcp"]}}}}}}"#
        ),
    )
    .unwrap();
    let env = env_with(home.path(), &[]);
    let (_, results) = install(&ctx(&env), &[ClientId::Cursor]).unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Unchanged);
    assert!(ledger_clients(&env).is_empty());
}

#[test]
fn a_ledger_that_cannot_be_saved_is_reported() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    let ledger_file = Env::for_test(home.path()).paths().unwrap().mcp_clients();
    std::fs::create_dir_all(ledger_file.join("in the way")).unwrap();
    let env = env_with(home.path(), &[]);
    let (_, results) = install(&ctx(&env), &[ClientId::Cursor]).unwrap();
    assert!(matches!(results[0].1, Err(InstallError::LedgerNotSaved(_))));
    assert_eq!(
        check_entry(&cursor_file(home.path()), SERVER),
        Connected::Yes
    );
}

#[test]
fn server_path_ignores_a_relative_path_entry() {
    let dir = tempfile::tempdir().unwrap();
    let running = dir.path().join("purple");
    executable(&running);
    // A relative entry resolves against the working directory of the test
    // run, where `src` holds no purple, so the absolute one decides.
    let env = Env::for_test(dir.path()).with_var("PATH", format!("src:{}", dir.path().display()));
    assert_eq!(server_path(&env, &running), running);
    let relative = PathBuf::from("target/debug/purple");
    let only_relative = Env::for_test(dir.path()).with_var("PATH", "target/debug");
    assert_eq!(server_path(&only_relative, &running), running);
    assert!(
        find_on_path(&only_relative, "purple").is_none_or(|found| found == relative),
        "the lookup itself may still see it"
    );
}

#[test]
fn server_path_of_a_replaced_binary() {
    let dir = tempfile::tempdir().unwrap();
    let gone = dir.path().join("old").join("purple (deleted)");
    assert_eq!(
        server_path(&Env::for_test(dir.path()), &gone),
        dir.path().join("old").join("purple")
    );
    let bin = dir.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    executable(&bin.join("purple"));
    let env = Env::for_test(dir.path()).with_var("PATH", bin.display().to_string());
    assert_eq!(server_path(&env, &gone), bin.join("purple"));
}

#[test]
fn a_chain_of_links_to_a_missing_file_keeps_every_link() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (dir.path().join("mcp.json"), dir.path().join("second.json"));
    std::os::unix::fs::symlink("second.json", &first).unwrap();
    std::os::unix::fs::symlink("real.json", &second).unwrap();
    assert_eq!(
        write_entry(&first, ClientId::Cursor, SERVER),
        Ok(Change::Added)
    );
    assert!(std::fs::symlink_metadata(&first).unwrap().is_symlink());
    assert!(std::fs::symlink_metadata(&second).unwrap().is_symlink());
    assert!(dir.path().join("real.json").is_file());
}

#[test]
fn the_same_entry_again_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    let body = format!(r#"{{"mcpServers":{{"purple":{{"args":["mcp"],"command":"{SERVER}"}}}}}}"#);
    std::fs::write(&file, &body).unwrap();
    assert_eq!(
        write_entry(&file, ClientId::ClaudeDesktop, SERVER),
        Ok(Change::Unchanged)
    );
    assert_eq!(std::fs::read_to_string(&file).unwrap(), body);
    assert!(!backup_path(&file).exists());
}

#[test]
fn a_file_that_is_not_a_json_object_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        ("{ // a comment\n}", FileError::Unparseable),
        ("{\"mcpServers\": ", FileError::Unparseable),
        ("[1, 2]", FileError::NotAnObject),
        ("{\"mcpServers\": \"none\"}", FileError::NotAnObject),
    ];
    for (index, (body, error)) in cases.into_iter().enumerate() {
        let file = dir.path().join(format!("{index}.json"));
        std::fs::write(&file, body).unwrap();
        assert_eq!(write_entry(&file, ClientId::Cursor, SERVER), Err(error));
        assert_eq!(std::fs::read_to_string(&file).unwrap(), body);
        assert!(!backup_path(&file).exists());
        assert_eq!(
            check_entry(&file, SERVER),
            if index == 3 {
                Connected::No
            } else {
                Connected::Unknown
            }
        );
    }
    let file = dir.path().join("3.json");
    assert_eq!(remove_entry(&file), Err(FileError::NotAnObject));
}

#[test]
fn the_backup_holds_the_first_content() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    std::fs::write(&file, "{\"first\": 1}").unwrap();
    write_entry(&file, ClientId::Cursor, SERVER).unwrap();
    write_entry(&file, ClientId::Cursor, "/another/purple").unwrap();
    remove_entry(&file).unwrap();
    assert_eq!(
        std::fs::read_to_string(backup_path(&file)).unwrap(),
        "{\"first\": 1}"
    );
}

#[test]
fn a_linked_config_keeps_its_link() {
    let dir = tempfile::tempdir().unwrap();
    let real = dir.path().join("dotfiles").join("mcp.json");
    std::fs::create_dir_all(real.parent().unwrap()).unwrap();
    std::fs::write(&real, "{\"kept\": true}").unwrap();
    let link = dir.path().join("mcp.json");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    write_entry(&link, ClientId::Cursor, SERVER).unwrap();
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(read_json(&real)["kept"], true);
    assert_eq!(read_json(&real)["mcpServers"]["purple"]["command"], SERVER);
    assert!(backup_path(&real).exists());
}

#[test]
fn a_link_to_a_missing_file_is_written_at_its_target() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::create_dir(dir.path().join("dotfiles")).unwrap();
    let link = dir.path().join("mcp.json");
    std::os::unix::fs::symlink("dotfiles/mcp.json", &link).unwrap();
    assert_eq!(
        write_entry(&link, ClientId::Cursor, SERVER),
        Ok(Change::Added)
    );
    assert!(std::fs::symlink_metadata(&link).unwrap().is_symlink());
    assert!(dir.path().join("dotfiles").join("mcp.json").is_file());
}

#[test]
fn the_file_mode_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    std::fs::write(&file, "{}").unwrap();
    std::fs::set_permissions(&file, std::fs::Permissions::from_mode(0o644)).unwrap();
    write_entry(&file, ClientId::Cursor, SERVER).unwrap();
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o644);
}

#[test]
fn remove_takes_the_entry_and_nothing_else() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    assert_eq!(remove_entry(&file), Ok(Removed::Absent));
    assert!(!file.exists());
    std::fs::write(&file, "{\"other\": 1}").unwrap();
    assert_eq!(remove_entry(&file), Ok(Removed::Absent));
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "{\"other\": 1}");

    std::fs::write(
        &file,
        r#"{"mcpServers": {"a": {}, "purple": {"command": "x"}, "z": {}}, "other": 1}"#,
    )
    .unwrap();
    assert_eq!(remove_entry(&file), Ok(Removed::Removed));
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.find("\"a\"").unwrap() < text.find("\"z\"").unwrap());
    assert_eq!(
        read_json(&file),
        json!({"mcpServers": {"a": {}, "z": {}}, "other": 1})
    );

    std::fs::write(&file, r#"{"mcpServers": {"purple": {}}}"#).unwrap();
    assert_eq!(remove_entry(&file), Ok(Removed::Removed));
    assert_eq!(read_json(&file), json!({"mcpServers": {}}));
}

#[test]
fn check_entry_compares_the_path() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("config.json");
    assert_eq!(check_entry(&file, SERVER), Connected::No);
    write_entry(&file, ClientId::Cursor, SERVER).unwrap();
    assert_eq!(check_entry(&file, SERVER), Connected::Yes);
    assert_eq!(check_entry(&file, "/new/purple"), Connected::StalePath);
}

// ── The ledger ──────────────────────────────────────────────────

#[test]
fn the_ledger_round_trips() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("state").join("mcp-clients.json");
    assert_eq!(load_ledger(&file), Ledger::default());
    let mut ledger = Ledger::default();
    ledger.clients.insert(
        "cursor".into(),
        Entry {
            path: SERVER.into(),
            connected_at: 42,
        },
    );
    save_ledger(&file, &ledger).unwrap();
    assert_eq!(load_ledger(&file), ledger);
    let mode = std::fs::metadata(&file).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600);
}

#[test]
fn an_unreadable_ledger_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("mcp-clients.json");
    std::fs::write(&file, "not json").unwrap();
    assert_eq!(load_ledger(&file), Ledger::default());
}

#[test]
fn a_client_this_version_does_not_know_stays_in_the_ledger() {
    let home = tempfile::tempdir().unwrap();
    let ledger_file = Env::for_test(home.path()).paths().unwrap().mcp_clients();
    std::fs::create_dir_all(ledger_file.parent().unwrap()).unwrap();
    std::fs::write(
        &ledger_file,
        r#"{"clients": {"future": {"path": "/p", "connected_at": 7}}}"#,
    )
    .unwrap();
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    let env = env_with(home.path(), &[]);
    install(&ctx(&env), &[ClientId::Cursor]).unwrap();
    let ledger = ledger_of(home.path());
    assert_eq!(ledger.clients["future"].connected_at, 7);
    assert!(ledger.clients.contains_key("cursor"));
    assert_eq!(ledger_clients(&env), vec![ClientId::Cursor]);
}

// ── The three operations ────────────────────────────────────────

#[test]
fn one_failing_client_does_not_stop_the_others() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    std::fs::write(cursor_file(home.path()), "{ broken").unwrap();
    std::fs::create_dir_all(desktop_file(home.path()).parent().unwrap()).unwrap();
    let env = env_with(home.path(), &[]);
    let ids = [ClientId::Cursor, ClientId::Codex, ClientId::ClaudeDesktop];
    let (_, results) = install(&ctx(&env), &ids).unwrap();
    assert_eq!(
        results[0].1,
        Err(InstallError::Unreadable(cursor_file(home.path())))
    );
    assert_eq!(results[1].1, Err(InstallError::NotFound));
    assert_eq!(
        results[2].1,
        Ok(Installed {
            change: Change::Added,
            note: Some(messages::ai::CLIENT_NOTE_CLAUDE_DESKTOP)
        })
    );
    let names: Vec<String> = ledger_of(home.path()).clients.into_keys().collect();
    assert_eq!(names, ["claude-desktop"]);
    assert_eq!(
        std::fs::read_to_string(cursor_file(home.path())).unwrap(),
        "{ broken"
    );
}

#[test]
fn file_clients_install_report_and_uninstall() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    let env = env_with(home.path(), &[]);
    let cursor = |ctx: &Context| status(ctx)[ClientId::Cursor as usize].clone();
    assert_eq!(cursor(&ctx(&env)).connected, Connected::No);

    install(&ctx(&env), &[ClientId::Cursor]).unwrap();
    assert_eq!(cursor(&ctx(&env)).connected, Connected::Yes);
    let first = ledger_of(home.path()).clients["cursor"].clone();

    let (_, again) = install(&ctx(&env), &[ClientId::Cursor]).unwrap();
    assert_eq!(again[0].1.as_ref().unwrap().change, Change::Unchanged);
    assert_eq!(ledger_of(home.path()).clients["cursor"], first);

    let results = uninstall(&ctx(&env), &[ClientId::Cursor]).unwrap();
    assert_eq!(results[0].1, Ok(Removed::Removed));
    assert_eq!(cursor(&ctx(&env)).connected, Connected::No);
    assert!(ledger_of(home.path()).clients.is_empty());
    assert_eq!(
        uninstall(&ctx(&env), &[ClientId::Cursor]).unwrap()[0].1,
        Ok(Removed::Absent)
    );
}

#[test]
fn an_entry_made_outside_purple_reads_as_connected() {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir(home.path().join(".cursor")).unwrap();
    std::fs::write(
        cursor_file(home.path()),
        format!(r#"{{"mcpServers": {{"purple": {{"command": "{SERVER}"}}}}}}"#),
    )
    .unwrap();
    let env = env_with(home.path(), &[]);
    assert_eq!(
        status(&ctx(&env))[ClientId::Cursor as usize].connected,
        Connected::Yes
    );
    assert!(ledger_clients(&env).is_empty());
}

#[test]
fn without_a_home_nothing_is_changed() {
    let env = Env::empty();
    let ctx = ctx(&env);
    assert_eq!(install(&ctx, &[ClientId::Cursor]), Err(NoStateDir));
    assert_eq!(uninstall(&ctx, &[ClientId::Cursor]), Err(NoStateDir));
    let states = status(&ctx);
    assert_eq!(states.len(), ClientId::ALL.len());
    assert!(
        states
            .iter()
            .all(|s| !s.found && s.connected == Connected::No)
    );
}

// ── The desktop app ─────────────────────────────────────────────

/// A stand-in for the opener. It records its arguments and, when told to,
/// puts the files in place that the app writes after the user agrees.
const OPENER: &str = "#!/bin/sh\n\
{ printf 'open\\n'; for a in \"$@\"; do printf '%s\\n' \"$a\"; done; \
printf '%s\\n' '<end>'; } >>\"$MOCK_CAPTURE\"\n\
[ -n \"$MOCK_INSTALLS_FROM\" ] && cp -R \"$MOCK_INSTALLS_FROM/.\" \"$MOCK_INSTALLS_TO\"\n\
exit \"${MOCK_open_EXIT:-0}\"\n";

fn opener() -> PathBuf {
    static ROOT: OnceLock<tempfile::TempDir> = OnceLock::new();
    let root = ROOT.get_or_init(|| {
        let root = tempfile::tempdir().expect("create opener dir");
        let script = root.path().join("open");
        std::fs::write(&script, OPENER).expect("write opener");
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755))
            .expect("chmod opener");
        root
    });
    root.path().join("open")
}

/// A home with the directory of the desktop app in it.
fn desktop_home() -> tempfile::TempDir {
    let home = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(desktop_file(home.path()).parent().unwrap()).unwrap();
    home
}

fn app_dir(home: &Path) -> PathBuf {
    desktop_file(home).parent().unwrap().to_path_buf()
}

/// An environment in which the user agrees to the dialog.
fn agreeing_env(home: &Path) -> Env {
    let staged = home.join("staged");
    let manifest = mcp_bundle::offered_manifest(SERVER);
    mcp_bundle::place(&staged, "local.purple", &manifest, true);
    env_with(home, &[])
        .with_var("MOCK_INSTALLS_FROM", staged.display().to_string())
        .with_var("MOCK_INSTALLS_TO", app_dir(home).display().to_string())
}

fn desktop_ctx<'a>(env: &'a Env, wait: Duration) -> Context<'a> {
    let mut ctx = ctx(env);
    ctx.desktop = Some(DesktopOpener {
        program: opener(),
        wait,
    });
    ctx
}

fn desktop_state(ctx: &Context) -> Connected {
    status(ctx)[ClientId::ClaudeDesktop as usize].connected
}

const DESKTOP: [ClientId; 1] = [ClientId::ClaudeDesktop];

#[test]
fn the_desktop_app_connects_through_a_bundle() {
    let home = desktop_home();
    let env = agreeing_env(home.path());
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    assert!(asks_in_desktop(&ctx, &DESKTOP));
    assert!(!asks_in_desktop(&ctx, &[ClientId::Cursor]));
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    // The app loads a bundle at once, so there is no restart note.
    let expected = Installed {
        change: Change::Added,
        note: None,
    };
    assert_eq!(results[0].1, Ok(expected));
    let bundle = bundle_file(&ctx).unwrap();
    assert_eq!(
        calls(home.path()),
        vec![call(&["open", "-a", DESKTOP_APP, bundle.to_str().unwrap()])]
    );
    assert!(!bundle.exists(), "the bundle file is cleaned up");
    assert!(!desktop_file(home.path()).exists(), "no config entry");
    assert_eq!(desktop_state(&ctx), Connected::Yes);
    assert!(
        ledger_of(home.path())
            .clients
            .contains_key("claude-desktop")
    );

    // A second run finds the bundle in place and opens nothing.
    assert!(!asks_in_desktop(&ctx, &DESKTOP));
    let (_, again) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(again[0].1.as_ref().unwrap().change, Change::Unchanged);
    assert_eq!(calls(home.path()).len(), 1);
}

#[test]
fn a_bundle_takes_the_place_of_the_config_entry() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    std::fs::write(&config, r#"{"mcpServers": {"other": {}}, "kept": 1}"#).unwrap();
    write_entry(&config, ClientId::ClaudeDesktop, SERVER).unwrap();
    let env = agreeing_env(home.path());
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Updated);
    assert_eq!(
        read_json(&config),
        json!({"mcpServers": {"other": {}}, "kept": 1})
    );
}

#[test]
fn an_unanswered_dialog_leaves_the_old_connection_in_place() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    write_entry(&config, ClientId::ClaudeDesktop, SERVER).unwrap();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let expected = Installed {
        change: Change::Offered { connected: true },
        note: Some(messages::ai::CLIENT_NOTE_DESKTOP_AGAIN),
    };
    assert_eq!(results[0].1, Ok(expected));
    assert_eq!(check_entry(&config, SERVER), Connected::Yes);
    assert!(
        bundle_file(&ctx).unwrap().exists(),
        "the app still has to read the bundle"
    );

    // The user agrees later. The state says so and the next run clears the
    // entry.
    let manifest = mcp_bundle::offered_manifest(SERVER);
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &manifest, true);
    assert_eq!(desktop_state(&ctx), Connected::Twice);
    let (_, later) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(later[0].1.as_ref().unwrap().change, Change::Updated);
    assert_eq!(check_entry(&config, SERVER), Connected::No);
    assert!(!bundle_file(&ctx).unwrap().exists());
}

#[test]
fn a_bundle_that_does_not_open_falls_back_to_the_config_file() {
    let home = desktop_home();
    let env = env_with(home.path(), &[]).with_var("MOCK_open_EXIT", "1");
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let expected = Installed {
        change: Change::Added,
        note: Some(messages::ai::CLIENT_NOTE_CLAUDE_DESKTOP),
    };
    assert_eq!(results[0].1, Ok(expected));
    assert_eq!(
        check_entry(&desktop_file(home.path()), SERVER),
        Connected::Yes
    );

    // With an older bundle in the app an entry would start purple twice.
    let home = desktop_home();
    let env = env_with(home.path(), &[]).with_var("MOCK_open_EXIT", "1");
    let old = mcp_bundle::offered_manifest("/old/purple");
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &old, true);
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    assert_eq!(desktop_state(&ctx), Connected::StalePath);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert!(matches!(results[0].1, Err(InstallError::Io(_))));
    assert!(!desktop_file(home.path()).exists());
}

#[test]
fn a_desktop_entry_of_another_shape_is_left_alone() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    let body =
        r#"{"mcpServers": {"purple": {"command": "/x/purple", "args": ["mcp", "--read-only"]}}}"#;
    std::fs::write(&config, body).unwrap();
    let env = agreeing_env(home.path());
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1, Err(InstallError::Conflict));
    assert!(calls(home.path()).is_empty(), "nothing was opened");
    assert_eq!(std::fs::read_to_string(&config).unwrap(), body);
}

#[test]
fn without_an_opener_a_bundle_in_the_app_decides() {
    let home = desktop_home();
    let env = env_with(home.path(), &[]);
    let ctx = ctx(&env);
    let dir = app_dir(home.path());
    let change = |ctx: &Context| install(ctx, &DESKTOP).unwrap().1.remove(0).1;

    mcp_bundle::place(
        &dir,
        "local.purple",
        &mcp_bundle::offered_manifest(SERVER),
        true,
    );
    assert_eq!(change(&ctx).unwrap().change, Change::Unchanged);
    let other = mcp_bundle::offered_manifest("/other/purple");
    mcp_bundle::place(&dir, "local.purple", &other, true);
    assert_eq!(change(&ctx), Err(InstallError::OtherBundle));
    // A bundle that is off starts nothing, so the entry goes in.
    mcp_bundle::place(&dir, "local.purple", &other, false);
    assert_eq!(desktop_state(&ctx), Connected::No);
    assert_eq!(change(&ctx).unwrap().change, Change::Added);
    assert_eq!(desktop_state(&ctx), Connected::Yes);
}

#[test]
fn removing_a_bundle_takes_steps_in_the_app() {
    let home = desktop_home();
    let env = agreeing_env(home.path());
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    install(&ctx, &DESKTOP).unwrap();
    let config = desktop_file(home.path());
    write_entry(&config, ClientId::ClaudeDesktop, SERVER).unwrap();
    let results = uninstall(&ctx, &DESKTOP).unwrap();
    let steps = Removed::Manual(messages::ai::CLIENT_REMOVE_CLAUDE_DESKTOP);
    assert_eq!(results[0].1, Ok(steps));
    assert_eq!(check_entry(&config, SERVER), Connected::No);
    // On the list until the user has followed the steps.
    assert_eq!(ledger_clients(ctx.env), DESKTOP);
    std::fs::remove_dir_all(app_dir(home.path()).join("Claude Extensions")).unwrap();
    assert_eq!(uninstall(&ctx, &DESKTOP).unwrap()[0].1, Ok(Removed::Absent));
    assert!(ledger_clients(ctx.env).is_empty());
}

#[test]
fn the_wait_ends_when_the_user_agrees() {
    let home = desktop_home();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let bundle = bundle_file(&ctx).unwrap();
    let app = app_dir(home.path());
    let user = std::thread::spawn(move || {
        while !bundle.exists() {
            std::thread::sleep(CLIENT_POLL_INTERVAL);
        }
        // Past the first look, so the wait itself is what finds it.
        std::thread::sleep(DESKTOP_POLL_INTERVAL * 2);
        let manifest = mcp_bundle::offered_manifest(SERVER);
        mcp_bundle::place(&app, "local.purple", &manifest, true);
    });
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    user.join().unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Added);
}

#[test]
fn an_outdated_version_shows_until_the_bundle_is_replaced() {
    let home = desktop_home();
    let current = env!("CARGO_PKG_VERSION");
    let mut older = mcp_bundle::offered_manifest(SERVER);
    older["version"] = json!("0.0.1");
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &older, true);
    let env = agreeing_env(home.path());
    let mut ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let shown = |ctx: &Context| outdated_desktop_version(ctx, current);
    assert_eq!(shown(&ctx).as_deref(), Some("0.0.1"));
    assert_eq!(outdated_desktop_version(&ctx, "0.0.1"), None);

    // Without a way to open the bundle there is nothing to offer.
    let opener = ctx.desktop.take();
    assert_eq!(shown(&ctx), None);
    ctx.desktop = opener;

    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Updated);
    assert_eq!(shown(&ctx), None);
    assert_eq!(desktop_state(&ctx), Connected::Yes);
}

#[test]
fn an_outdated_version_is_silent_for_a_bundle_purple_cannot_update() {
    let current = env!("CARGO_PKG_VERSION");
    let mut older = mcp_bundle::offered_manifest(SERVER);
    older["version"] = json!("0.0.1");
    let mut elsewhere = mcp_bundle::offered_manifest("/elsewhere/purple");
    elsewhere["version"] = json!("0.0.1");
    for (manifest, enabled) in [(&older, false), (&elsewhere, true)] {
        let home = desktop_home();
        mcp_bundle::place(&app_dir(home.path()), "local.purple", manifest, enabled);
        let env = env_with(home.path(), &[]);
        let ctx = desktop_ctx(&env, Duration::ZERO);
        assert_eq!(outdated_desktop_version(&ctx, current), None);
    }

    // An entry with keys of its own makes connecting again a conflict.
    let home = desktop_home();
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &older, true);
    let entry = json!({"mcpServers": {"purple": {
        "command": SERVER, "args": ["mcp"], "env": {"A": "b"}
    }}});
    std::fs::write(desktop_file(home.path()), entry.to_string()).unwrap();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    assert_eq!(outdated_desktop_version(&ctx, current), None);
}

#[test]
fn an_older_bundle_keeps_working_when_the_new_one_is_not_taken() {
    let home = desktop_home();
    let mut older = mcp_bundle::offered_manifest(SERVER);
    older["version"] = json!("0.0.1");
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &older, true);
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    assert_eq!(desktop_state(&ctx), Connected::Outdated);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let change = results[0].1.as_ref().unwrap().change;
    assert_eq!(change, Change::Offered { connected: true });

    // The app does not open: that is said, and the older bundle stays.
    let env = env_with(home.path(), &[]).with_var("MOCK_open_EXIT", "1");
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let not_opened = InstallError::Io(messages::ai::DESKTOP_NOT_OPENED.to_string());
    assert_eq!(results[0].1, Err(not_opened));
    assert_eq!(desktop_state(&ctx), Connected::Outdated);
    assert!(!desktop_file(home.path()).exists());
}

#[test]
fn an_entry_with_keys_of_its_own_stays_in_the_config_file() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    let body = r#"{"mcpServers": {"purple": {"command": "/old/purple", "args": ["mcp"], "env": {"A": "b"}}}}"#;
    std::fs::write(&config, body).unwrap();
    let env = agreeing_env(home.path());
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    assert!(!asks_in_desktop(&ctx, &DESKTOP));
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Updated);
    assert!(calls(home.path()).is_empty(), "nothing was opened");
    let entry = &read_json(&config)["mcpServers"]["purple"];
    assert_eq!(entry["command"], SERVER);
    assert_eq!(entry["env"], json!({"A": "b"}));

    // Beside a bundle that is on, purple does not choose between the two.
    let manifest = mcp_bundle::offered_manifest(SERVER);
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &manifest, true);
    let before = std::fs::read(&config).unwrap();
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1, Err(InstallError::Conflict));
    assert_eq!(std::fs::read(&config).unwrap(), before);
}

#[test]
fn a_release_bundle_is_left_alone() {
    let home = desktop_home();
    let mut release = mcp_bundle::offered_manifest(SERVER);
    release["server"]["mcp_config"]["command"] = json!("${__dirname}/server/purple");
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &release, true);
    let env = agreeing_env(home.path());
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1, Err(InstallError::OtherBundle));
    assert!(calls(home.path()).is_empty(), "nothing was opened");
}

#[test]
fn a_bundle_that_is_off_blocks_nothing() {
    let home = desktop_home();
    let manifest = mcp_bundle::offered_manifest(SERVER);
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &manifest, false);
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let expected = Installed {
        change: Change::Offered { connected: false },
        note: Some(messages::ai::CLIENT_NOTE_DESKTOP_OFF),
    };
    assert_eq!(results[0].1, Ok(expected));

    let env = env_with(home.path(), &[]).with_var("MOCK_open_EXIT", "1");
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert_eq!(results[0].1.as_ref().unwrap().change, Change::Added);

    // A second bundle that is on is the one that counts.
    remove_entry(&desktop_file(home.path())).unwrap();
    mcp_bundle::place(&app_dir(home.path()), "z.purple", &manifest, true);
    assert_eq!(desktop_state(&ctx), Connected::Yes);
}

#[test]
fn the_desktop_app_is_connected_last() {
    let home = desktop_home();
    std::fs::create_dir_all(home.path().join(".cursor")).unwrap();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    let (_, results) = install(&ctx, &[ClientId::ClaudeDesktop, ClientId::Cursor]).unwrap();
    let order: Vec<ClientId> = results.iter().map(|(id, _)| *id).collect();
    assert_eq!(order, [ClientId::Cursor, ClientId::ClaudeDesktop]);
}

#[test]
fn an_older_bundle_beside_an_entry_still_counts_as_connected() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    write_entry(&config, ClientId::ClaudeDesktop, SERVER).unwrap();
    let mut older = mcp_bundle::offered_manifest(SERVER);
    older["version"] = json!("0.0.1");
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &older, true);
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    assert_eq!(desktop_state(&ctx), Connected::Twice);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let change = results[0].1.as_ref().unwrap().change;
    assert_eq!(change, Change::Offered { connected: true });

    // The app does not open: nothing changes, so a next run can finish it.
    let env = env_with(home.path(), &[]).with_var("MOCK_open_EXIT", "1");
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    assert!(matches!(results[0].1, Err(InstallError::Io(_))));
    assert_eq!(desktop_state(&ctx), Connected::Twice);
}

#[test]
fn a_run_during_the_wait_keeps_its_place_in_the_ledger() {
    let home = desktop_home();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, TEST_TIMEOUT);
    let ledger = env.paths().unwrap().mcp_clients();
    let app = app_dir(home.path());
    let other = std::thread::spawn(move || {
        // The offer is on record while the dialog is still open.
        while !load_ledger(&ledger).clients.contains_key("claude-desktop") {
            std::thread::sleep(CLIENT_POLL_INTERVAL);
        }
        let mut next = load_ledger(&ledger);
        let entry = next.clients["claude-desktop"].clone();
        next.clients.insert("vscode".to_string(), entry);
        save_ledger(&ledger, &next).unwrap();
        let manifest = mcp_bundle::offered_manifest(SERVER);
        mcp_bundle::place(&app, "local.purple", &manifest, true);
    });
    install(&ctx, &DESKTOP).unwrap();
    other.join().unwrap();
    let clients = ledger_of(home.path()).clients;
    let names: Vec<&str> = clients.keys().map(String::as_str).collect();
    assert_eq!(names, ["claude-desktop", "vscode"]);
}

#[test]
fn a_bundle_can_be_removed_beside_an_unreadable_config() {
    let home = desktop_home();
    std::fs::write(desktop_file(home.path()), "{ not json").unwrap();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    let results = uninstall(&ctx, &DESKTOP).unwrap();
    assert!(matches!(results[0].1, Err(InstallError::Unreadable(_))));
    let manifest = mcp_bundle::offered_manifest(SERVER);
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &manifest, true);
    let steps = Removed::Manual(messages::ai::CLIENT_REMOVE_CLAUDE_DESKTOP);
    assert_eq!(uninstall(&ctx, &DESKTOP).unwrap()[0].1, Ok(steps));
}

#[test]
fn an_unanswered_dialog_brings_an_old_path_up_to_date() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    write_entry(&config, ClientId::ClaudeDesktop, "/old/purple").unwrap();
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    assert_eq!(desktop_state(&ctx), Connected::StalePath);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let change = results[0].1.as_ref().unwrap().change;
    assert_eq!(change, Change::Offered { connected: true });
    assert_eq!(desktop_state(&ctx), Connected::Yes);
}

#[test]
fn an_old_path_stays_when_an_older_bundle_does_the_work() {
    let home = desktop_home();
    let config = desktop_file(home.path());
    write_entry(&config, ClientId::ClaudeDesktop, "/old/purple").unwrap();
    let before = std::fs::read(&config).unwrap();
    let mut older = mcp_bundle::offered_manifest(SERVER);
    older["version"] = json!("0.0.1");
    mcp_bundle::place(&app_dir(home.path()), "local.purple", &older, true);
    let env = env_with(home.path(), &[]);
    let ctx = desktop_ctx(&env, Duration::ZERO);
    let (_, results) = install(&ctx, &DESKTOP).unwrap();
    let change = results[0].1.as_ref().unwrap().change;
    assert_eq!(change, Change::Offered { connected: true });
    assert_eq!(std::fs::read(&config).unwrap(), before);
}

#[test]
fn the_clients_stand_in_name_order_and_the_table_follows() {
    let labels: Vec<&str> = ClientId::ALL.iter().map(|id| id.label()).collect();
    let mut sorted = labels.clone();
    sorted.sort_by_key(|label| label.to_lowercase());
    assert_eq!(labels, sorted);
    // A client finds its own row, which the lookup by position relies on.
    for (index, id) in ClientId::ALL.into_iter().enumerate() {
        assert_eq!(id as usize, index);
        assert_eq!(TABLE[index].id, id);
    }
}
