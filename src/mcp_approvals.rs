//! Approval requests that wait for an answer outside the client. The MCP
//! server writes one file per request. The TUI or `purple mcp approve`
//! writes the answer into it.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::{debug, warn};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::mcp_policy::Limit;
use crate::messages;

/// How long a call waits for an answer by default. Stays under the 60
/// seconds after which MCP clients give up on a request by default.
pub const DEFAULT_WAIT_SECS: u64 = 45;
/// How often a waiting call looks at its request file.
const POLL_INTERVAL: Duration = Duration::from_millis(250);
/// Ten minutes to use an answer.
const ANSWER_TTL_SECS: u64 = 600;
/// One hour to answer a request.
const REQUEST_TTL_SECS: u64 = 3600;
/// A call that rejoins a request past this age gives it a fresh hour.
const REQUEST_REFRESH_SECS: u64 = REQUEST_TTL_SECS / 2;
const REQUEST_EXTENSION: &str = "json";
/// A request file a server took to use its answer.
const CLAIM_EXTENSION: &str = "claim";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Approved,
    Declined,
}

/// One call that waits for a yes or no.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Request {
    pub id: String,
    pub tool: String,
    pub args: Value,
    /// The SSH config the server runs with.
    pub config: String,
    pub verdict: String,
    /// The file value of the limit that decided.
    pub limit: String,
    pub tag: Option<String>,
    pub client: Option<String>,
    /// Seconds since the epoch.
    pub created: u64,
    pub status: Status,
    pub answered: Option<u64>,
}

impl Request {
    /// A pending request for one call.
    pub fn open(tool: &str, args: &Value, config: &Path, now: u64) -> Self {
        let config = config.to_string_lossy().into_owned();
        Self {
            id: request_id(tool, args, &config),
            tool: tool.to_string(),
            args: args.clone(),
            config,
            verdict: String::new(),
            limit: String::new(),
            tag: None,
            client: None,
            created: now,
            status: Status::Pending,
            answered: None,
        }
    }

    fn expired(&self, now: u64) -> bool {
        match (self.status, self.answered) {
            (Status::Pending, _) => now.saturating_sub(self.created) > REQUEST_TTL_SECS,
            (_, Some(at)) => now.saturating_sub(at) > ANSWER_TTL_SECS,
            (_, None) => true,
        }
    }

    /// True when the id belongs to this tool, these arguments and this
    /// config. What a user reads comes from the same three.
    fn intact(&self) -> bool {
        self.id == request_id(&self.tool, &self.args, &self.config)
    }

    pub fn host(&self) -> &str {
        text_arg(&self.args, "alias")
    }

    /// The command or the container action, in one line.
    pub fn subject(&self) -> String {
        subject_of(&self.tool, &self.args)
    }

    /// The question as the user reads it, safe to print.
    pub fn prompt(&self) -> String {
        let limit = match Limit::parse(&self.limit) {
            Some(limit) => limit.label().to_string(),
            None => printable(&self.limit),
        };
        let tag = self.tag.as_deref().map(printable);
        messages::ai::ask_prompt(
            &printable(self.host()),
            &printable(&self.subject()),
            &printable(&self.verdict),
            tag.as_deref(),
            &limit,
        )
    }
}

fn text_arg<'a>(args: &'a Value, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// What a call does, in one line: its command or its container action.
pub fn subject_of(tool: &str, args: &Value) -> String {
    if tool == "container_action" {
        let action = text_arg(args, "action");
        format!("{action} container {}", text_arg(args, "container_id"))
    } else {
        text_arg(args, "command").to_string()
    }
}

/// True for a character that moves, hides or reorders text on a terminal.
fn rewrites_the_screen(c: char) -> bool {
    c.is_control()
        || matches!(
            c,
            '\u{ad}'
                | '\u{34f}'
                | '\u{61c}'
                | '\u{115f}'..='\u{1160}'
                | '\u{180e}'
                | '\u{200b}'..='\u{200f}'
                | '\u{2028}'..='\u{202e}'
                | '\u{2060}'..='\u{2069}'
                | '\u{3164}'
                | '\u{fe00}'..='\u{fe0f}'
                | '\u{feff}'
                | '\u{fff9}'..='\u{fffb}'
                | '\u{e0000}'..='\u{e007f}'
                | '\u{e0100}'..='\u{e01ef}'
        )
}

/// `text` with every such character written out as an escape, so a line
/// on screen is the line that runs.
pub fn printable(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if rewrites_the_screen(c) {
            out.extend(c.escape_default());
        } else {
            out.push(c);
        }
    }
    out
}

pub fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// The same call under the same config gets the same id across restarts
/// of the server.
pub fn request_id(tool: &str, args: &Value, config: &str) -> String {
    let mut hasher = Sha256::new();
    for part in [tool, &args.to_string(), config] {
        hasher.update(part.as_bytes());
        hasher.update(b"\n");
    }
    hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn file_of(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.{REQUEST_EXTENSION}"))
}

/// Makes the directory and keeps it to its owner. Best effort: a write
/// into it reports what goes wrong.
fn ensure_private(dir: &Path) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        const OWNER_ONLY: u32 = 0o700;
        const MODE_BITS: u32 = 0o777;
        let private =
            std::fs::metadata(dir).is_ok_and(|m| m.permissions().mode() & MODE_BITS == OWNER_ONLY);
        if private {
            return;
        }
        match std::fs::set_permissions(dir, std::fs::Permissions::from_mode(OWNER_ONLY)) {
            Ok(()) => debug!(
                "[purple] MCP approvals directory made private: {}",
                dir.display()
            ),
            Err(e) => warn!(
                "[config] MCP approvals directory {} not made private: {e}",
                dir.display()
            ),
        }
    }
}

fn save(dir: &Path, request: &Request) -> std::io::Result<()> {
    let body = serde_json::to_vec_pretty(request).map_err(std::io::Error::other)?;
    ensure_private(dir);
    let result = crate::fs_util::atomic_write(&file_of(dir, &request.id), &body);
    match &result {
        Ok(()) => {
            debug!(
                "[purple] MCP approval request saved: tool={} status={:?}",
                request.tool, request.status
            );
        }
        Err(e) => warn!(
            "[config] MCP approval request not saved in {}: {e}",
            dir.display()
        ),
    }
    result
}

fn read(path: &Path) -> Option<Request> {
    let content = std::fs::read(path).ok()?;
    serde_json::from_slice(&content).ok()
}

/// The request stored under `id`, when its content matches that id.
fn load(dir: &Path, id: &str) -> Option<Request> {
    read(&file_of(dir, id)).filter(|r| r.id == id && r.intact())
}

fn remove(path: &Path) {
    match std::fs::remove_file(path) {
        Ok(()) => debug!("[purple] MCP approval file removed: {}", path.display()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
        Err(e) => warn!(
            "[config] MCP approval file {} not removed: {e}",
            path.display()
        ),
    }
}

/// True when a file was last written longer ago than an answer lasts.
fn older_than_an_answer(path: &Path) -> bool {
    let age = std::fs::metadata(path)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|at| at.elapsed().ok());
    age.is_some_and(|age| age.as_secs() > ANSWER_TTL_SECS)
}

/// Every request in `dir` that can be read, oldest first. Expired ones are
/// removed on the way.
fn all(dir: &Path, now: u64) -> Vec<Request> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut requests = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        let extension = path.extension().and_then(|e| e.to_str());
        if extension == Some(CLAIM_EXTENSION) && older_than_an_answer(&path) {
            remove(&path);
            continue;
        }
        if extension != Some(REQUEST_EXTENSION) {
            continue;
        }
        let Some(id) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let Some(request) = load(dir, id) else {
            continue;
        };
        if request.expired(now) {
            debug!("[purple] MCP approval request expired: {id}");
            remove(&path);
        } else {
            requests.push(request);
        }
    }
    requests.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    requests
}

/// The requests that wait for an answer, oldest first.
pub fn open_requests(dir: &Path, now: u64) -> Vec<Request> {
    all(dir, now)
        .into_iter()
        .filter(|r| r.status == Status::Pending)
        .collect()
}

/// Writes a yes or no into an open request. False when the request is
/// answered, expired or gone.
pub fn answer(dir: &Path, id: &str, approve: bool, now: u64) -> std::io::Result<bool> {
    let Some(mut request) = load(dir, id).filter(|r| r.status == Status::Pending) else {
        return Ok(false);
    };
    if request.expired(now) {
        remove(&file_of(dir, id));
        return Ok(false);
    }
    request.status = if approve {
        Status::Approved
    } else {
        Status::Declined
    };
    request.answered = Some(now);
    save(dir, &request)?;
    Ok(true)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Waited {
    Approved,
    Declined,
    /// No answer within the wait. The request stays open.
    Waiting,
    /// The client gave up on the call. The request stays open and an
    /// answer stays unused.
    Abandoned,
}

/// Uses an answer that is there. An answer counts once, also when two
/// servers look at the same request: the rename lets one of them through.
fn take_answer(dir: &Path, id: &str, now: u64) -> Option<Waited> {
    let seen = load(dir, id).filter(|r| !r.expired(now))?;
    if seen.status == Status::Pending {
        return None;
    }
    let request_file = file_of(dir, id);
    let claim = dir.join(format!("{id}.{}.{CLAIM_EXTENSION}", std::process::id()));
    std::fs::rename(&request_file, &claim).ok()?;
    let claimed = read(&claim).filter(|r| r.id == id && r.intact() && !r.expired(now));
    let waited = match claimed.map(|r| r.status) {
        Some(Status::Approved) => Waited::Approved,
        Some(Status::Declined) => Waited::Declined,
        // The file changed under the rename. Put it back for the next look.
        _ => {
            put_back(&claim, &request_file);
            return None;
        }
    };
    remove(&claim);
    Some(waited)
}

/// Returns a claimed file to its place, unless a newer request sits there.
fn put_back(claim: &Path, request_file: &Path) {
    if request_file.exists() {
        remove(claim);
    } else if let Err(e) = std::fs::rename(claim, request_file) {
        warn!(
            "[config] MCP approval request {} not put back: {e}",
            request_file.display()
        );
    }
}

/// Makes sure `request` is open. An answer that is there stays. A pending
/// request past its refresh age is replaced by `request`.
fn keep_open(dir: &Path, request: &Request, now: u64) -> std::io::Result<()> {
    let id = &request.id;
    let Some(stored) = load(dir, id).filter(|r| !r.expired(now)) else {
        return save(dir, request);
    };
    let old = now.saturating_sub(stored.created) > REQUEST_REFRESH_SECS;
    if stored.status != Status::Pending || !old {
        return Ok(());
    }
    // Take the file first, so an answer written right now is not lost.
    let request_file = file_of(dir, id);
    let claim = dir.join(format!("{id}.{}.{CLAIM_EXTENSION}", std::process::id()));
    if std::fs::rename(&request_file, &claim).is_err() {
        return Ok(());
    }
    if read(&claim).is_some_and(|r| r.status == Status::Pending) {
        remove(&claim);
        return save(dir, request);
    }
    put_back(&claim, &request_file);
    Ok(())
}

/// Opens `request` unless it is open, then waits up to `wait` for its
/// answer. `abandoned` tells whether the client gave up on the call. `None`
/// when the request could not be written.
pub(crate) fn await_answer(
    dir: &Path,
    request: &Request,
    wait: Duration,
    abandoned: &mut dyn FnMut() -> bool,
) -> Option<Waited> {
    let id = &request.id;
    let deadline = Instant::now() + wait;
    loop {
        let now = unix_now();
        let gone = abandoned();
        if !gone && let Some(answer) = take_answer(dir, id, now) {
            return Some(answer);
        }
        // The request is open before the call returns for any reason, so
        // there is always something to answer.
        keep_open(dir, request, now).ok()?;
        if gone {
            debug!("[purple] MCP call abandoned while it waited for approval: {id}");
            return Some(Waited::Abandoned);
        }
        if Instant::now() >= deadline {
            debug!("[purple] MCP approval request open after the wait: {id}");
            return Some(Waited::Waiting);
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Shows each open request and reads a yes or no for it. Returns how many
/// were answered. Stops when the input ends. `clock` gives the time of
/// each answer.
pub fn review(
    dir: &Path,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    clock: &dyn Fn() -> u64,
) -> std::io::Result<usize> {
    use messages::cli as text;
    let open = open_requests(dir, clock());
    if open.is_empty() {
        writeln!(out, "{}", text::MCP_APPROVE_NONE)?;
        return Ok(0);
    }
    let mut answered = 0;
    for request in &open {
        let client = request.client.as_deref().map(printable);
        writeln!(out, "{}", text::mcp_approve_header(client.as_deref()))?;
        writeln!(out, "{}\n", request.prompt())?;
        let approve = loop {
            write!(out, "{}", text::MCP_APPROVE_PROMPT)?;
            out.flush()?;
            let mut line = String::new();
            if input.read_line(&mut line)? == 0 {
                return Ok(answered);
            }
            match line.trim().to_ascii_lowercase().as_str() {
                "y" | "yes" => break true,
                "n" | "no" => break false,
                _ => continue,
            }
        };
        if answer(dir, &request.id, approve, clock())? {
            answered += 1;
            let done = if approve {
                text::MCP_APPROVE_APPROVED
            } else {
                text::MCP_APPROVE_DECLINED
            };
            writeln!(out, "{done}\n")?;
        } else {
            writeln!(out, "{}\n", text::MCP_APPROVE_GONE)?;
        }
    }
    Ok(answered)
}

#[cfg(test)]
#[path = "mcp_approvals_tests.rs"]
mod tests;
