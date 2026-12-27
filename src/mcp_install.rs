//! Connects purple to AI clients. One row per client says how it is found,
//! connected, removed and checked. Nothing here prints: callers turn the
//! results into text.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use log::{debug, warn};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::fs_util;
use crate::mcp_bundle;
use crate::messages;
use crate::runtime::env::Env;

/// The name purple registers under in every client.
pub const SERVER_NAME: &str = "purple";
/// The one argument of the entry: `<path> mcp`.
const SERVER_ARG: &str = "mcp";
/// The key both file clients keep their servers under.
const SERVERS_KEY: &str = "mcpServers";
/// Appended to a config file name for the copy made before the first change.
const BACKUP_SUFFIX: &str = ".purple-backup";
/// The measured client calls end within a second. The rest is room for a
/// slow health check.
pub const CLIENT_COMMAND_TIMEOUT: Duration = Duration::from_secs(15);
/// How often a running client command is checked.
const CLIENT_POLL_INTERVAL: Duration = Duration::from_millis(25);
/// How long output is collected after the client exited.
const OUTPUT_GRACE: Duration = Duration::from_secs(2);
/// The directory the desktop app keeps its config in.
const DESKTOP_DIR: &str = concat!("Cl", "aude");
const DESKTOP_CONFIG: &str = "claude_desktop_config.json";
/// The name macOS opens the desktop app by.
const DESKTOP_APP: &str = concat!("Cl", "aude");
const MACOS_OPEN: &str = "/usr/bin/open";
/// Room to read the install dialog of the desktop app and answer it.
const DESKTOP_CONFIRM_WAIT: Duration = Duration::from_secs(90);
/// How often purple looks whether the bundle was installed.
const DESKTOP_POLL_INTERVAL: Duration = Duration::from_millis(250);
const CURSOR_DIR: &str = ".cursor";
const CURSOR_CONFIG: &str = "mcp.json";
/// What Linux appends to the path of a running binary whose file is gone.
const REPLACED_BINARY_MARK: &str = " (deleted)";
/// The bundle file purple hands to the desktop app.
const BUNDLE_NAME: &str = "purple.mcpb";
/// How many links in a row a config path may pass through.
const LINK_HOPS_MAX: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ClientId {
    ClaudeCli,
    Codex,
    VsCode,
    ClaudeDesktop,
    Cursor,
}

/// How purple reaches a client.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Route {
    /// Through the client's own command.
    Command(&'static str),
    /// By writing the client's config file.
    File,
}

struct Row {
    id: ClientId,
    name: &'static str,
    label: &'static str,
    route: Route,
    note: Option<&'static str>,
}

const TABLE: [Row; 5] = [
    Row {
        id: ClientId::ClaudeCli,
        name: "claude",
        label: messages::ai::CLIENT_LABEL_CLAUDE_CLI,
        route: Route::Command("claude"),
        note: None,
    },
    Row {
        id: ClientId::Codex,
        name: "codex",
        label: messages::ai::CLIENT_LABEL_CODEX,
        route: Route::Command("codex"),
        note: Some(messages::ai::CLIENT_NOTE_CODEX),
    },
    Row {
        id: ClientId::VsCode,
        name: "vscode",
        label: messages::ai::CLIENT_LABEL_VSCODE,
        route: Route::Command("code"),
        note: None,
    },
    Row {
        id: ClientId::ClaudeDesktop,
        name: "claude-desktop",
        label: messages::ai::CLIENT_LABEL_CLAUDE_DESKTOP,
        route: Route::File,
        note: Some(messages::ai::CLIENT_NOTE_CLAUDE_DESKTOP),
    },
    Row {
        id: ClientId::Cursor,
        name: "cursor",
        label: messages::ai::CLIENT_LABEL_CURSOR,
        route: Route::File,
        note: Some(messages::ai::CLIENT_NOTE_CURSOR),
    },
];

impl ClientId {
    pub const ALL: [ClientId; 5] = [
        ClientId::ClaudeCli,
        ClientId::Codex,
        ClientId::VsCode,
        ClientId::ClaudeDesktop,
        ClientId::Cursor,
    ];

    fn row(self) -> &'static Row {
        // The table holds every variant, in the order of `ALL`.
        &TABLE[self as usize]
    }

    /// The name used on the command line and in the ledger.
    pub fn as_str(self) -> &'static str {
        self.row().name
    }

    pub fn parse(name: &str) -> Option<Self> {
        TABLE.iter().find(|row| row.name == name).map(|row| row.id)
    }

    pub fn label(self) -> &'static str {
        self.row().label
    }

    /// What the user has to know after connecting this client.
    pub fn note(self) -> Option<&'static str> {
        self.row().note
    }

    fn program(self) -> Option<&'static str> {
        match self.row().route {
            Route::Command(program) => Some(program),
            Route::File => None,
        }
    }
}

/// The system a config path is resolved for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    MacOs,
    Other,
}

impl Os {
    pub fn current() -> Self {
        if cfg!(target_os = "macos") {
            Os::MacOs
        } else {
            Os::Other
        }
    }
}

/// What one operation works with.
pub struct Context<'a> {
    pub env: &'a Env,
    pub os: Os,
    /// The purple binary that is running now.
    pub running: &'a Path,
    pub timeout: Duration,
    /// How the desktop app is handed a bundle. `None` means purple writes
    /// its config file.
    pub desktop: Option<DesktopOpener>,
}

/// Opens a bundle in the desktop app and waits for the user to install it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DesktopOpener {
    pub program: PathBuf,
    pub wait: Duration,
}

impl DesktopOpener {
    /// The opener of this system, where the app takes bundles this way.
    fn current() -> Option<Self> {
        (Os::current() == Os::MacOs).then(|| Self {
            program: PathBuf::from(MACOS_OPEN),
            wait: DESKTOP_CONFIRM_WAIT,
        })
    }
}

impl<'a> Context<'a> {
    pub fn new(env: &'a Env, running: &'a Path) -> Self {
        Self {
            env,
            os: Os::current(),
            running,
            timeout: CLIENT_COMMAND_TIMEOUT,
            desktop: DesktopOpener::current(),
        }
    }
}

/// The path of the running binary.
pub fn running_binary() -> std::io::Result<PathBuf> {
    std::env::current_exe()
}

#[cfg(unix)]
fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    const ANY_EXECUTE_BIT: u32 = 0o111;
    std::fs::metadata(path)
        .map(|meta| meta.is_file() && meta.permissions().mode() & ANY_EXECUTE_BIT != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(path: &Path) -> bool {
    path.is_file()
}

/// The first executable file named `program` on the `PATH` of `env`.
pub fn find_on_path(env: &Env, program: &str) -> Option<PathBuf> {
    path_candidates(env, program).find(|candidate| is_executable(candidate))
}

/// Where `program` would sit in each directory on the `PATH` of `env`.
fn path_candidates<'a>(env: &'a Env, program: &'a str) -> impl Iterator<Item = PathBuf> + 'a {
    env.var("PATH")
        .into_iter()
        .flat_map(std::env::split_paths)
        .filter(|dir| !dir.as_os_str().is_empty())
        .map(move |dir| dir.join(program))
}

/// The path written into a client. The `PATH` entry for purple when it is the
/// running binary, so a stable link stays in place of a versioned path.
pub fn server_path(env: &Env, running: &Path) -> PathBuf {
    // A relative `PATH` entry means nothing to a client started elsewhere.
    let on_path = path_candidates(env, SERVER_NAME)
        .filter(|candidate| candidate.is_absolute())
        .find(|candidate| is_executable(candidate));
    if !running.exists() {
        // Linux marks the path of a replaced binary. The file on `PATH` is
        // its successor.
        let text = running.to_string_lossy();
        let plain = text.strip_suffix(REPLACED_BINARY_MARK).unwrap_or(&text);
        return on_path.unwrap_or_else(|| PathBuf::from(plain));
    }
    let Some(on_path) = on_path else {
        return running.to_path_buf();
    };
    match (
        std::fs::canonicalize(&on_path),
        std::fs::canonicalize(running),
    ) {
        (Ok(a), Ok(b)) if a == b => on_path,
        _ => running.to_path_buf(),
    }
}

/// The config file of a file client. `None` for a command client.
pub fn config_file(id: ClientId, home: &Path, os: Os) -> Option<PathBuf> {
    match id {
        ClientId::ClaudeDesktop => {
            let base = match os {
                Os::MacOs => home.join("Library").join("Application Support"),
                Os::Other => home.join(".config"),
            };
            Some(base.join(DESKTOP_DIR).join(DESKTOP_CONFIG))
        }
        ClientId::Cursor => Some(home.join(CURSOR_DIR).join(CURSOR_CONFIG)),
        ClientId::ClaudeCli | ClientId::Codex | ClientId::VsCode => None,
    }
}

fn client_file(ctx: &Context, id: ClientId) -> Option<PathBuf> {
    let home = ctx.env.paths()?.home();
    config_file(id, home, ctx.os)
}

/// Whether the client is on this machine.
pub fn is_found(ctx: &Context, id: ClientId) -> bool {
    match id.program() {
        Some(program) => find_on_path(ctx.env, program).is_some(),
        None => client_file(ctx, id)
            .and_then(|file| file.parent().map(Path::is_dir))
            .unwrap_or(false),
    }
}

/// The JSON a user pastes into a client purple does not connect itself.
pub fn fragment(server: &str) -> String {
    let value = json!({
        SERVERS_KEY: { SERVER_NAME: { "command": server, "args": [SERVER_ARG] } }
    });
    serde_json::to_string_pretty(&value).unwrap_or_default()
}

// ── Client commands ─────────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
pub struct Ran {
    pub code: Option<i32>,
    pub stdout: String,
    pub stderr: String,
}

impl Ran {
    fn ok(&self) -> bool {
        self.code == Some(0)
    }

    /// What the client said about a failure, on one line.
    fn complaint(&self) -> String {
        let text = if self.stderr.trim().is_empty() {
            &self.stdout
        } else {
            &self.stderr
        };
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

#[derive(Debug, PartialEq, Eq)]
pub enum RunError {
    NotFound,
    TimedOut,
    Io(String),
}

fn drain(pipe: Option<impl Read + Send + 'static>) -> mpsc::Receiver<String> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        if let Some(mut pipe) = pipe {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            text = String::from_utf8_lossy(&bytes).into_owned();
        }
        let _ = tx.send(text);
    });
    rx
}

/// Kills the client plus everything in its process group, then reaps it.
fn kill_group(child: &mut std::process::Child) {
    #[cfg(unix)]
    {
        let group = child.id() as libc::pid_t;
        if group > 0 {
            // SAFETY: plain syscall on a group we started; a stale id only
            // yields ESRCH.
            unsafe {
                libc::kill(-group, libc::SIGKILL);
            }
        }
    }
    let _ = child.kill();
    let _ = child.wait();
}

/// Runs one client command with an argument list and stdin closed. Kills it
/// at the deadline.
pub fn run_client(ctx: &Context, program: &str, args: &[String]) -> Result<Ran, RunError> {
    let Some(binary) = find_on_path(ctx.env, program) else {
        return Err(RunError::NotFound);
    };
    run_binary(ctx, &binary, program, args)
}

/// [`run_client`] with the file to start given by the caller. `program` is
/// its name in the log.
fn run_binary(
    ctx: &Context,
    binary: &Path,
    program: &str,
    args: &[String],
) -> Result<Ran, RunError> {
    let mut command = ctx.env.command(&binary.to_string_lossy());
    command
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    // A group of its own, so the deadline reaches what the client started.
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let mut child = command.spawn().map_err(|e| {
        warn!("[external] MCP client command failed to start: {program}: {e}");
        RunError::Io(e.to_string())
    })?;
    let stdout = drain(child.stdout.take());
    let stderr = drain(child.stderr.take());
    let deadline = Instant::now() + ctx.timeout;
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if Instant::now() >= deadline => {
                kill_group(&mut child);
                warn!(
                    "[external] MCP client command timed out after {}s: {program}",
                    ctx.timeout.as_secs()
                );
                return Err(RunError::TimedOut);
            }
            Ok(None) => std::thread::sleep(CLIENT_POLL_INTERVAL),
            Err(e) => {
                kill_group(&mut child);
                warn!("[external] MCP client command could not be awaited: {program}: {e}");
                return Err(RunError::Io(e.to_string()));
            }
        }
    };
    let ran = Ran {
        code: status.code(),
        stdout: stdout.recv_timeout(OUTPUT_GRACE).unwrap_or_default(),
        stderr: stderr.recv_timeout(OUTPUT_GRACE).unwrap_or_default(),
    };
    debug!(
        "[purple] MCP client command: {program} {} -> {:?}",
        args.first().map(String::as_str).unwrap_or_default(),
        ran.code
    );
    Ok(ran)
}

fn words(list: &[&str]) -> Vec<String> {
    list.iter().map(|word| (*word).to_string()).collect()
}

/// Where a client stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Connected {
    Yes,
    No,
    /// The desktop app starts this purple and shows another version of it.
    Outdated,
    /// Connected under a path other than the one purple would write now.
    StalePath,
    /// The desktop app holds a bundle and a config entry. Connecting again
    /// takes the entry out.
    Twice,
    /// The client could not be asked.
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Added,
    Updated,
    Unchanged,
    /// The desktop app shows the bundle. The user has not installed it yet.
    /// `connected` tells whether an earlier connection still works.
    Offered {
        connected: bool,
    },
}

#[derive(Debug, PartialEq, Eq)]
pub enum InstallError {
    /// The client is not on this machine.
    NotFound,
    /// The client refused. Holds what it said.
    Client(String),
    TimedOut,
    /// The config file is not JSON purple can change. The caller shows the
    /// fragment.
    Unreadable(PathBuf),
    /// The client holds a purple entry of another shape, such as one with
    /// extra arguments. It is left as it is.
    Conflict,
    /// The desktop app holds a purple bundle from elsewhere, such as a
    /// release. It is left as it is.
    OtherBundle,
    /// The client is connected but the ledger could not be saved.
    LedgerNotSaved(String),
    Io(String),
}

impl From<RunError> for InstallError {
    fn from(error: RunError) -> Self {
        match error {
            RunError::NotFound => InstallError::NotFound,
            RunError::TimedOut => InstallError::TimedOut,
            RunError::Io(text) => InstallError::Io(text),
        }
    }
}

fn refused(program: &str, ran: &Ran) -> InstallError {
    warn!(
        "[external] MCP client refused: {program} exit={:?}: {}",
        ran.code,
        ran.complaint()
    );
    InstallError::Client(ran.complaint())
}

fn claude_entry(ctx: &Context) -> Result<Option<Ran>, RunError> {
    let ran = run_client(ctx, "claude", &words(&["mcp", "get", SERVER_NAME]))?;
    Ok(ran.ok().then_some(ran))
}

fn claude_has_entry(ctx: &Context) -> Result<bool, RunError> {
    Ok(claude_entry(ctx)?.is_some())
}

/// Whether the entry `claude mcp get` printed is a stdio server with no
/// arguments beyond `mcp` and no variables of its own.
fn claude_entry_is_plain(printed: &str) -> bool {
    let lines: Vec<&str> = printed.lines().map(str::trim).collect();
    // Every value printed under `name`.
    let field = |name: &'static str| -> Vec<&str> {
        lines
            .iter()
            .filter_map(|line| line.strip_prefix(name))
            .map(str::trim)
            .collect()
    };
    let stdio = field("Type:").iter().all(|kind| *kind == "stdio");
    let no_url = field("URL:").is_empty();
    let plain_args = field("Args:").iter().all(|args| *args == SERVER_ARG);
    // The variables follow their heading, one per line, up to a blank line.
    let no_variables = lines
        .iter()
        .position(|line| *line == "Environment:")
        .and_then(|heading| lines.get(heading + 1))
        .is_none_or(|next| next.is_empty());
    stdio && no_url && plain_args && no_variables
}

/// Whether the `transport` of a codex entry is a plain `<path> mcp` with no
/// variables and no working directory of its own.
fn codex_transport_is_plain(transport: &Value) -> bool {
    let unset = |key: &str| match transport.get(key) {
        None | Some(Value::Null) => true,
        Some(Value::Array(list)) => list.is_empty(),
        Some(Value::Object(map)) => map.is_empty(),
        Some(_) => false,
    };
    is_plain_entry(transport) && unset("env") && unset("env_vars") && unset("cwd")
}

/// The codex entry when there is one, as `codex mcp get --json` prints it.
fn codex_entry(ctx: &Context) -> Result<Option<Value>, RunError> {
    let args = words(&["mcp", "get", SERVER_NAME, "--json"]);
    let ran = run_client(ctx, "codex", &args)?;
    if !ran.ok() {
        return Ok(None);
    }
    match serde_json::from_str::<Value>(&ran.stdout) {
        Ok(entry) if entry.get("transport").is_some() => Ok(Some(entry)),
        _ => {
            warn!("[external] MCP client answer not understood: codex mcp get --json");
            Err(RunError::Io(ran.complaint()))
        }
    }
}

fn connect_command(ctx: &Context, id: ClientId, server: &str) -> Result<Change, InstallError> {
    match id {
        ClientId::ClaudeCli => {
            // `add` refuses an entry that exists. It is taken out first.
            let entry = claude_entry(ctx)?;
            if entry
                .as_ref()
                .is_some_and(|ran| !claude_entry_is_plain(&ran.stdout))
            {
                return Err(InstallError::Conflict);
            }
            let existed = entry.is_some();
            if existed {
                let args = words(&["mcp", "remove", "-s", "user", SERVER_NAME]);
                let removed = run_client(ctx, "claude", &args)?;
                if !removed.ok() {
                    debug!(
                        "[purple] MCP client entry outside the user scope: {}",
                        removed.complaint()
                    );
                }
            }
            let args = words(&[
                "mcp",
                "add",
                "--scope",
                "user",
                SERVER_NAME,
                "--",
                server,
                SERVER_ARG,
            ]);
            let ran = run_client(ctx, "claude", &args)?;
            if !ran.ok() {
                return Err(refused("claude", &ran));
            }
            Ok(if existed {
                Change::Updated
            } else {
                Change::Added
            })
        }
        ClientId::Codex => {
            let entry = codex_entry(ctx)?;
            let transport = entry.as_ref().and_then(|entry| entry.get("transport"));
            if transport.is_some_and(|transport| !codex_transport_is_plain(transport)) {
                return Err(InstallError::Conflict);
            }
            let args = words(&["mcp", "add", SERVER_NAME, "--", server, SERVER_ARG]);
            let ran = run_client(ctx, "codex", &args)?;
            if !ran.ok() {
                return Err(refused("codex", &ran));
            }
            Ok(if entry.is_some() {
                Change::Updated
            } else {
                Change::Added
            })
        }
        ClientId::VsCode => {
            let entry = json!({
                "name": SERVER_NAME,
                "type": "stdio",
                "command": server,
                "args": [SERVER_ARG],
            });
            let args = vec!["--add-mcp".to_string(), entry.to_string()];
            let ran = run_client(ctx, "code", &args)?;
            if !ran.ok() {
                return Err(refused("code", &ran));
            }
            Ok(Change::Added)
        }
        ClientId::ClaudeDesktop | ClientId::Cursor => Err(InstallError::NotFound),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Removed {
    Removed,
    /// There was no entry.
    Absent,
    /// The client has no way to remove from outside. The user follows steps.
    Manual(&'static str),
}

fn remove_command(ctx: &Context, id: ClientId) -> Result<Removed, InstallError> {
    match id {
        ClientId::ClaudeCli => {
            if !claude_has_entry(ctx)? {
                return Ok(Removed::Absent);
            }
            let args = words(&["mcp", "remove", "-s", "user", SERVER_NAME]);
            let ran = run_client(ctx, "claude", &args)?;
            if !ran.ok() {
                return Err(refused("claude", &ran));
            }
            Ok(Removed::Removed)
        }
        ClientId::Codex => {
            let get = words(&["mcp", "get", SERVER_NAME]);
            if !run_client(ctx, "codex", &get)?.ok() {
                return Ok(Removed::Absent);
            }
            let ran = run_client(ctx, "codex", &words(&["mcp", "remove", SERVER_NAME]))?;
            if !ran.ok() {
                return Err(refused("codex", &ran));
            }
            Ok(Removed::Removed)
        }
        ClientId::VsCode => Ok(Removed::Manual(messages::ai::CLIENT_REMOVE_VSCODE)),
        ClientId::ClaudeDesktop | ClientId::Cursor => Err(InstallError::NotFound),
    }
}

fn check_command(ctx: &Context, id: ClientId, server: &str) -> Option<Connected> {
    match id {
        ClientId::ClaudeCli => Some(match claude_has_entry(ctx) {
            Ok(true) => Connected::Yes,
            Ok(false) => Connected::No,
            Err(_) => Connected::Unknown,
        }),
        ClientId::Codex => {
            let entry = match codex_entry(ctx) {
                Ok(Some(entry)) => entry,
                Ok(None) => return Some(Connected::No),
                Err(_) => return Some(Connected::Unknown),
            };
            let command = entry.pointer("/transport/command").and_then(Value::as_str);
            Some(match command {
                Some(path) if path != server => Connected::StalePath,
                _ => Connected::Yes,
            })
        }
        // VS Code offers no check. The ledger decides.
        ClientId::VsCode | ClientId::ClaudeDesktop | ClientId::Cursor => None,
    }
}

// ── Client config files ─────────────────────────────────────────

#[derive(Debug, PartialEq, Eq)]
pub enum FileError {
    /// Not JSON.
    Unparseable,
    /// The top level is not a JSON object. The same holds for the servers key.
    NotAnObject,
    /// The purple entry has another shape than `<path> mcp`.
    Conflict,
    Io(String),
}

/// Whether an entry is one purple may rewrite: an object that starts a
/// command with no arguments beyond `mcp`.
fn is_plain_entry(entry: &Value) -> bool {
    let Some(entry) = entry.as_object() else {
        return false;
    };
    let plain_args = entry
        .get("args")
        .is_none_or(|args| *args == json!([SERVER_ARG]));
    plain_args && !entry.contains_key("url")
}

/// The file a write lands in: the target of a link. The link itself stays.
fn link_target(file: &Path) -> PathBuf {
    if let Ok(resolved) = std::fs::canonicalize(file) {
        return resolved;
    }
    // The chain ends at a file that is not there yet. Walk it by hand.
    let mut current = file.to_path_buf();
    for _ in 0..LINK_HOPS_MAX {
        let Ok(target) = std::fs::read_link(&current) else {
            break;
        };
        current = if target.is_absolute() {
            target
        } else {
            current.parent().unwrap_or(Path::new("")).join(target)
        };
    }
    current
}

/// The bytes on disk, when the file exists, plus its top-level object.
type Root = (Option<Vec<u8>>, Map<String, Value>);

fn read_root(file: &Path) -> Result<Root, FileError> {
    let bytes = match std::fs::read(file) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, Map::new())),
        Err(e) => return Err(FileError::Io(e.to_string())),
    };
    if bytes.iter().all(u8::is_ascii_whitespace) {
        return Ok((Some(bytes), Map::new()));
    }
    match serde_json::from_slice::<Value>(&bytes) {
        Ok(Value::Object(root)) => Ok((Some(bytes), root)),
        Ok(_) => Err(FileError::NotAnObject),
        Err(_) => Err(FileError::Unparseable),
    }
}

fn backup_path(file: &Path) -> PathBuf {
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(BACKUP_SUFFIX);
    file.with_file_name(name)
}

/// Writes the changed root. The first change keeps a copy of what was there.
fn write_root(
    file: &Path,
    original: Option<&[u8]>,
    root: Map<String, Value>,
) -> Result<(), FileError> {
    let io = |e: std::io::Error| {
        warn!(
            "[config] MCP client config not written: {}: {e}",
            file.display()
        );
        FileError::Io(e.to_string())
    };
    let backup = backup_path(file);
    if let Some(original) = original
        && !backup.exists()
    {
        fs_util::atomic_write(&backup, original).map_err(io)?;
        debug!("[purple] MCP client config backup: {}", backup.display());
    }
    let mut body = serde_json::to_string_pretty(&Value::Object(root))
        .map_err(|e| FileError::Io(e.to_string()))?;
    body.push('\n');
    fs_util::atomic_write(file, body.as_bytes()).map_err(io)
}

fn entry_fields(id: ClientId, server: &str) -> Vec<(&'static str, Value)> {
    let mut fields = Vec::new();
    if id == ClientId::Cursor {
        fields.push(("type", json!("stdio")));
    }
    fields.push(("command", json!(server)));
    fields.push(("args", json!([SERVER_ARG])));
    fields
}

/// Sets the purple entry in a client config and leaves every other key as it
/// is. A file purple cannot read as a JSON object is never written.
pub fn write_entry(file: &Path, id: ClientId, server: &str) -> Result<Change, FileError> {
    let file = link_target(file);
    let (original, mut root) = read_root(&file)?;
    let servers = root
        .entry(SERVERS_KEY)
        .or_insert_with(|| Value::Object(Map::new()));
    let Some(servers) = servers.as_object_mut() else {
        return Err(FileError::NotAnObject);
    };
    let existed = servers.contains_key(SERVER_NAME);
    let mut entry = match servers.get(SERVER_NAME) {
        Some(entry) if !is_plain_entry(entry) => return Err(FileError::Conflict),
        Some(Value::Object(entry)) => entry.clone(),
        _ => Map::new(),
    };
    let before = entry.clone();
    for (key, value) in entry_fields(id, server) {
        entry.insert(key.to_string(), value);
    }
    if existed && entry == before {
        return Ok(Change::Unchanged);
    }
    servers.insert(SERVER_NAME.to_string(), Value::Object(entry));
    write_root(&file, original.as_deref(), root)?;
    let change = if existed {
        Change::Updated
    } else {
        Change::Added
    };
    debug!(
        "[purple] MCP client config written: {} entry={SERVER_NAME} change={change:?} path={server}",
        file.display()
    );
    Ok(change)
}

/// Takes the purple entry out of a client config.
pub fn remove_entry(file: &Path) -> Result<Removed, FileError> {
    let file = link_target(file);
    let (original, mut root) = read_root(&file)?;
    let Some(servers) = root.get_mut(SERVERS_KEY) else {
        return Ok(Removed::Absent);
    };
    let Some(servers) = servers.as_object_mut() else {
        return Err(FileError::NotAnObject);
    };
    if servers.shift_remove(SERVER_NAME).is_none() {
        return Ok(Removed::Absent);
    }
    write_root(&file, original.as_deref(), root)?;
    debug!(
        "[purple] MCP client config written: {} entry={SERVER_NAME} removed",
        file.display()
    );
    Ok(Removed::Removed)
}

/// Where the purple entry in a client config stands.
pub fn check_entry(file: &Path, server: &str) -> Connected {
    let Ok((_, root)) = read_root(file) else {
        return Connected::Unknown;
    };
    let Some(entry) = root.get(SERVERS_KEY).and_then(|s| s.get(SERVER_NAME)) else {
        return Connected::No;
    };
    match entry.get("command").and_then(Value::as_str) {
        Some(path) if path == server => Connected::Yes,
        _ => Connected::StalePath,
    }
}

// ── The desktop app ─────────────────────────────────────────────

/// Where purple keeps the bundle while the app shows it.
fn bundle_file(ctx: &Context) -> Option<PathBuf> {
    Some(ctx.env.paths()?.cache_dir().join(BUNDLE_NAME))
}

/// The bundle the app holds, given its config file. With more than one, the
/// one that is on and fits best counts.
fn desktop_bundle(config: &Path, server: &str) -> Option<mcp_bundle::Installed> {
    let args = [SERVER_ARG];
    mcp_bundle::installed(config.parent()?)
        .into_iter()
        .max_by_key(|bundle| {
            (
                bundle.enabled,
                bundle.starts(server, &args),
                bundle.is_current(server, &args),
            )
        })
}

/// Whether connecting these clients can open a dialog on this system.
pub fn may_ask_in_desktop(ids: &[ClientId]) -> bool {
    Os::current() == Os::MacOs && ids.contains(&ClientId::ClaudeDesktop)
}

/// Whether connecting these clients opens a dialog in the desktop app.
pub fn asks_in_desktop(ctx: &Context, ids: &[ClientId]) -> bool {
    ids.contains(&ClientId::ClaudeDesktop)
        && is_found(ctx, ClientId::ClaudeDesktop)
        && client_file(ctx, ClientId::ClaudeDesktop).is_some_and(|config| {
            desktop_plan(ctx, &config, &server_text(ctx)) == DesktopPlan::Offer
        })
}

/// How purple connects the desktop app.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DesktopPlan {
    /// A bundle that is on does the work already.
    Current,
    /// The user installs a bundle in the app.
    Offer,
    /// purple writes the config entry.
    File,
    /// The user shaped the config entry by hand. It stays.
    Conflict,
    /// The app holds a bundle purple did not make for this machine. It stays.
    OtherBundle,
}

fn desktop_plan(ctx: &Context, config: &Path, server: &str) -> DesktopPlan {
    let args = [SERVER_ARG];
    let can_open = ctx.desktop.is_some() && bundle_file(ctx).is_some();
    let own_entry = has_own_entry(config);
    match desktop_bundle(config, server).filter(|bundle| bundle.enabled) {
        // An entry with keys of its own keeps them only in the file.
        None if own_entry || !can_open => DesktopPlan::File,
        None => DesktopPlan::Offer,
        // An entry beside a bundle that is on would start purple twice.
        Some(_) if own_entry => DesktopPlan::Conflict,
        Some(bundle) if bundle.is_current(server, &args) => DesktopPlan::Current,
        Some(bundle) if !can_open && bundle.starts(server, &args) => DesktopPlan::Current,
        // A release bundle carries its own binary and settings.
        Some(bundle) if !can_open || !bundle.starts_installed(&args) => DesktopPlan::OtherBundle,
        Some(_) => DesktopPlan::Offer,
    }
}

/// Deletes the bundle file purple made for the app.
fn drop_bundle_file(ctx: &Context) {
    if let Some(file) = bundle_file(ctx)
        && std::fs::remove_file(&file).is_ok()
    {
        debug!("[purple] MCP bundle file removed: {}", file.display());
    }
}

/// Ends an offer: the bundle does the work, so the config entry and the
/// bundle file go. A leftover is logged and does not undo the connection.
fn finish_bundle(ctx: &Context, config: &Path) -> Removed {
    drop_bundle_file(ctx);
    // The user may have shaped the entry while the dialog was open.
    if has_own_entry(config) {
        return Removed::Absent;
    }
    match remove_entry(config) {
        Ok(removed) => removed,
        Err(e) => {
            warn!(
                "[config] MCP client config entry left beside the bundle: {}: {e:?}",
                config.display()
            );
            Removed::Absent
        }
    }
}

/// Whether the config holds a purple entry with something in it that purple
/// did not write, such as other arguments or an `env`.
fn has_own_entry(config: &Path) -> bool {
    const WRITTEN: [&str; 3] = ["type", "command", "args"];
    read_root(config).is_ok_and(|(_, root)| {
        root.get(SERVERS_KEY)
            .and_then(|servers| servers.get(SERVER_NAME))
            .is_some_and(|entry| {
                let extra = entry
                    .as_object()
                    .is_some_and(|fields| fields.keys().any(|key| !WRITTEN.contains(&&**key)));
                extra || !is_plain_entry(entry)
            })
    })
}

/// Connects the desktop app with a bundle, which carries the description, the
/// icon and the links the app shows. The config file is the fallback.
fn connect_desktop(ctx: &Context, config: &Path, server: &str) -> Result<Change, InstallError> {
    let by_file =
        || write_entry(config, ClientId::ClaudeDesktop, server).map_err(|e| file_error(config, e));
    let keep_bundle = || match finish_bundle(ctx, config) {
        Removed::Removed => Change::Updated,
        _ => Change::Unchanged,
    };
    let plan = desktop_plan(ctx, config, server);
    debug!("[purple] MCP desktop app plan: {plan:?}");
    match plan {
        DesktopPlan::File => return by_file(),
        DesktopPlan::Conflict => return Err(InstallError::Conflict),
        DesktopPlan::OtherBundle => return Err(InstallError::OtherBundle),
        DesktopPlan::Current => return Ok(keep_bundle()),
        DesktopPlan::Offer => {}
    }
    // The plan only offers a bundle when both are there.
    let (Some(opener), Some(file)) = (ctx.desktop.as_ref(), bundle_file(ctx)) else {
        return by_file();
    };
    let present = desktop_bundle(config, server).filter(|bundle| bundle.enabled);
    let opened = match mcp_bundle::write(&file, server, &[SERVER_ARG]) {
        Ok(()) => {
            let args = vec![
                "-a".to_string(),
                DESKTOP_APP.to_string(),
                file.to_string_lossy().into_owned(),
            ];
            run_binary(ctx, &opener.program, "open", &args).is_ok_and(|ran| ran.ok())
        }
        Err(_) => false,
    };
    if !opened {
        debug!("[purple] MCP bundle not opened, present={present:?}");
        drop_bundle_file(ctx);
        return match present {
            None => by_file(),
            // The bundle in the app stays as it is, so nothing was updated.
            Some(_) => Err(InstallError::Io(
                messages::ai::DESKTOP_NOT_OPENED.to_string(),
            )),
        };
    }
    // Noted before the wait: the user can stop purple and still accept. A
    // failure to save comes back when the run ends.
    let _ = record(ctx, ClientId::ClaudeDesktop, server);
    let deadline = Instant::now() + opener.wait;
    loop {
        let installed = desktop_bundle(config, server)
            .is_some_and(|bundle| bundle.is_current(server, &[SERVER_ARG]));
        if installed {
            let replaced = finish_bundle(ctx, config) == Removed::Removed;
            debug!("[purple] MCP bundle installed by the desktop app: path={server}");
            return Ok(if replaced || present.is_some() {
                Change::Updated
            } else {
                Change::Added
            });
        }
        if Instant::now() >= deadline {
            debug!("[purple] MCP bundle offered, not installed yet: path={server}");
            // Something has to work until the user agrees. Without a bundle
            // that does, an old path in the entry is brought up to date. A
            // failure is logged by the write.
            let bundle_works = desktop_bundle(config, server)
                .is_some_and(|b| b.enabled && b.starts(server, &[SERVER_ARG]));
            let stale = check_entry(config, server) == Connected::StalePath;
            if stale && !bundle_works && !has_own_entry(config) {
                let _ = by_file();
            }
            let still = check_desktop(config, server);
            return Ok(Change::Offered {
                connected: !matches!(still, Connected::No | Connected::Unknown),
            });
        }
        std::thread::sleep(DESKTOP_POLL_INTERVAL);
    }
}

/// Where purple stands in the desktop app. A bundle that is on counts before
/// the config file.
fn check_desktop(config: &Path, server: &str) -> Connected {
    let entry = check_entry(config, server);
    match desktop_bundle(config, server).filter(|bundle| bundle.enabled) {
        None => entry,
        Some(_) if matches!(entry, Connected::Yes | Connected::StalePath) => Connected::Twice,
        Some(bundle) if bundle.is_current(server, &[SERVER_ARG]) => Connected::Yes,
        Some(bundle) if bundle.starts(server, &[SERVER_ARG]) => Connected::Outdated,
        Some(_) => Connected::StalePath,
    }
}

/// The purple version the desktop app shows, when it is not `version` and
/// connecting again can update it.
pub fn outdated_desktop_version(ctx: &Context, version: &str) -> Option<String> {
    let config = client_file(ctx, ClientId::ClaudeDesktop)?;
    if ctx.desktop.is_none() || has_own_entry(&config) {
        return None;
    }
    let server = server_text(ctx);
    let bundle = desktop_bundle(&config, &server)?;
    let outdated =
        bundle.enabled && bundle.starts(&server, &[SERVER_ARG]) && bundle.version != version;
    outdated.then_some(bundle.version)
}

/// Takes the config entry out. The app has no way to remove a bundle from
/// outside, so the user follows steps for that.
fn remove_desktop(ctx: &Context, config: &Path) -> Result<Removed, InstallError> {
    drop_bundle_file(ctx);
    let removed = remove_entry(config).map_err(|e| file_error(config, e));
    let bundle = desktop_bundle(config, &server_text(ctx));
    match removed {
        // The entry is still there, so that comes first.
        Err(InstallError::Io(e)) => Err(InstallError::Io(e)),
        _ if bundle.is_some() => Ok(Removed::Manual(messages::ai::CLIENT_REMOVE_CLAUDE_DESKTOP)),
        removed => removed,
    }
}

// ── The ledger ──────────────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub path: String,
    pub connected_at: u64,
}

/// The clients purple connected. Keyed by client name.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Ledger {
    #[serde(default)]
    pub clients: BTreeMap<String, Entry>,
}

/// A missing or unreadable file is an empty ledger.
pub fn load_ledger(path: &Path) -> Ledger {
    let bytes = match std::fs::read(path) {
        Ok(bytes) => bytes,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ledger::default(),
        Err(e) => {
            warn!(
                "[config] MCP client ledger unreadable: {}: {e}",
                path.display()
            );
            return Ledger::default();
        }
    };
    serde_json::from_slice(&bytes).unwrap_or_else(|e| {
        warn!(
            "[config] MCP client ledger unreadable: {}: {e}",
            path.display()
        );
        Ledger::default()
    })
}

pub fn save_ledger(path: &Path, ledger: &Ledger) -> std::io::Result<()> {
    match fs_util::write_json_pretty(path, ledger) {
        Ok(()) => {
            let names: Vec<&str> = ledger.clients.keys().map(String::as_str).collect();
            debug!("[purple] MCP client ledger saved: [{}]", names.join(" "));
            Ok(())
        }
        Err(e) => {
            warn!(
                "[config] MCP client ledger not saved: {}: {e}",
                path.display()
            );
            Err(e)
        }
    }
}

// ── The three operations ────────────────────────────────────────

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientState {
    pub id: ClientId,
    pub found: bool,
    pub connected: Connected,
}

/// The state directory is unknown. There is no ledger to keep.
#[derive(Debug, PartialEq, Eq)]
pub struct NoStateDir;

fn ledger_path(ctx: &Context) -> Option<PathBuf> {
    ctx.env.paths().map(|paths| paths.mcp_clients())
}

fn server_text(ctx: &Context) -> String {
    server_path(ctx.env, ctx.running)
        .to_string_lossy()
        .into_owned()
}

fn connected(ctx: &Context, id: ClientId, found: bool, server: &str, ledger: &Ledger) -> Connected {
    if let Some(file) = client_file(ctx, id) {
        return match id {
            ClientId::ClaudeDesktop => check_desktop(&file, server),
            _ => check_entry(&file, server),
        };
    }
    if !found {
        return Connected::No;
    }
    if let Some(answer) = check_command(ctx, id, server) {
        return answer;
    }
    match ledger.clients.get(id.as_str()) {
        Some(entry) if entry.path == server => Connected::Yes,
        Some(_) => Connected::StalePath,
        None => Connected::No,
    }
}

/// One row per client in table order. Reads only.
pub fn status(ctx: &Context) -> Vec<ClientState> {
    let ledger = ledger_path(ctx)
        .map(|path| load_ledger(&path))
        .unwrap_or_default();
    let server = server_text(ctx);
    ClientId::ALL
        .into_iter()
        .map(|id| {
            let found = is_found(ctx, id);
            ClientState {
                id,
                found,
                connected: connected(ctx, id, found, &server, &ledger),
            }
        })
        .collect()
}

/// The clients on this machine in table order.
pub fn found_clients(ctx: &Context) -> Vec<ClientId> {
    ClientId::ALL
        .into_iter()
        .filter(|id| is_found(ctx, *id))
        .collect()
}

/// The clients the ledger holds in table order.
pub fn ledger_clients(env: &Env) -> Vec<ClientId> {
    let ledger = env
        .paths()
        .map(|paths| load_ledger(&paths.mcp_clients()))
        .unwrap_or_default();
    ClientId::ALL
        .into_iter()
        .filter(|id| ledger.clients.contains_key(id.as_str()))
        .collect()
}

#[derive(Debug, PartialEq, Eq)]
pub struct Installed {
    pub change: Change,
    pub note: Option<&'static str>,
}

fn file_error(file: &Path, error: FileError) -> InstallError {
    match error {
        FileError::Unparseable | FileError::NotAnObject => {
            warn!(
                "[config] MCP client config left alone, not a JSON object: {}",
                file.display()
            );
            InstallError::Unreadable(file.to_path_buf())
        }
        FileError::Conflict => InstallError::Conflict,
        FileError::Io(text) => InstallError::Io(text),
    }
}

fn connect_one(ctx: &Context, id: ClientId, server: &str) -> Result<Change, InstallError> {
    if !is_found(ctx, id) {
        return Err(InstallError::NotFound);
    }
    match client_file(ctx, id) {
        Some(file) if id == ClientId::ClaudeDesktop => connect_desktop(ctx, &file, server),
        Some(file) => write_entry(&file, id, server).map_err(|e| file_error(&file, e)),
        None => connect_command(ctx, id, server),
    }
}

/// What the user does next. The desktop app loads a bundle by itself, so its
/// restart note is for a config entry only.
fn next_step(ctx: &Context, id: ClientId, change: Change) -> Option<&'static str> {
    let bundle = || desktop_bundle(&client_file(ctx, id)?, &server_text(ctx));
    match change {
        Change::Offered { .. } if bundle().is_some_and(|b| !b.enabled) => {
            Some(messages::ai::CLIENT_NOTE_DESKTOP_OFF)
        }
        Change::Offered { connected: true } => Some(messages::ai::CLIENT_NOTE_DESKTOP_AGAIN),
        Change::Offered { connected: false } => Some(messages::ai::CLIENT_NOTE_DESKTOP_OFFERED),
        _ if id == ClientId::ClaudeDesktop && bundle().is_some_and(|b| b.enabled) => None,
        _ => id.note(),
    }
}

/// What `install` hands back: the path it wrote plus one result per client.
pub type InstallReport = (String, Vec<(ClientId, Result<Installed, InstallError>)>);

/// Notes in the ledger that purple connected a client. Reads the file again
/// each time, since another run can change it during a wait.
fn record(ctx: &Context, id: ClientId, server: &str) -> Result<(), InstallError> {
    let Some(file) = ledger_path(ctx) else {
        return Ok(());
    };
    let mut ledger = load_ledger(&file);
    let known = ledger.clients.get(id.as_str());
    if known.is_some_and(|entry| entry.path == server) {
        return Ok(());
    }
    let entry = Entry {
        path: server.to_string(),
        connected_at: crate::mcp_approvals::unix_now(),
    };
    ledger.clients.insert(id.as_str().to_string(), entry);
    save_ledger(&file, &ledger).map_err(|e| InstallError::LedgerNotSaved(e.to_string()))
}

/// Connects each client in turn. One failing client never stops the others.
/// The desktop app comes last, because it can wait for the user.
pub fn install(ctx: &Context, ids: &[ClientId]) -> Result<InstallReport, NoStateDir> {
    ledger_path(ctx).ok_or(NoStateDir)?;
    let server = server_text(ctx);
    let mut results = Vec::new();
    let mut ids = ids.to_vec();
    ids.sort_by_key(|id| *id == ClientId::ClaudeDesktop);
    for id in ids {
        let result = connect_one(ctx, id, &server).and_then(|change| {
            debug!(
                "[purple] MCP client install: {} change={change:?} path={server}",
                id.as_str()
            );
            // An entry that was already right is not one purple made. An offer
            // counts: the user can accept it after this run.
            if change != Change::Unchanged {
                record(ctx, id, &server)?;
            }
            Ok(Installed {
                change,
                note: next_step(ctx, id, change),
            })
        });
        results.push((id, result));
    }
    Ok((server, results))
}

fn remove_one(ctx: &Context, id: ClientId) -> Result<Removed, InstallError> {
    match client_file(ctx, id) {
        Some(file) if id == ClientId::ClaudeDesktop => remove_desktop(ctx, &file),
        Some(file) => remove_entry(&file).map_err(|e| file_error(&file, e)),
        None if !is_found(ctx, id) => Err(InstallError::NotFound),
        None => remove_command(ctx, id),
    }
}

/// One result per client that `uninstall` handled.
pub type UninstallReport = Vec<(ClientId, Result<Removed, InstallError>)>;

/// Removes purple from each client in turn.
pub fn uninstall(ctx: &Context, ids: &[ClientId]) -> Result<UninstallReport, NoStateDir> {
    let ledger_file = ledger_path(ctx).ok_or(NoStateDir)?;
    let mut results = Vec::new();
    for &id in ids {
        let result = remove_one(ctx, id).and_then(|removed| {
            debug!(
                "[purple] MCP client removed: {} result={removed:?}",
                id.as_str()
            );
            // The bundle works until the user removes it in the app, so the
            // desktop app stays on the list.
            let still_there =
                id == ClientId::ClaudeDesktop && matches!(removed, Removed::Manual(_));
            // Read here, since another run can change the file meanwhile.
            let mut ledger = load_ledger(&ledger_file);
            if !still_there && ledger.clients.remove(id.as_str()).is_some() {
                save_ledger(&ledger_file, &ledger)
                    .map_err(|e| InstallError::LedgerNotSaved(e.to_string()))?;
            }
            Ok(removed)
        });
        results.push((id, result));
    }
    Ok(results)
}

#[cfg(test)]
#[path = "mcp_install_tests.rs"]
mod tests;
