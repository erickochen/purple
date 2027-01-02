//! Approval requests that wait for an answer outside the client. The MCP
//! server writes one file per request. The TUI or `purple mcp approve`
//! writes the answer into it.

use std::collections::BTreeSet;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use log::{debug, warn};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::fs_util::FileLock;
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
/// What the one lock file of the directory is named after.
const LOCK_NAME: &str = "requests";
/// How long a step waits for the lock. It covers one synced write of about
/// 10 ms, so a holder that takes longer is stuck.
#[cfg(not(test))]
const LOCK_WAIT: Duration = Duration::from_secs(1);
/// In tests many such writes share one disk, which can take far longer.
#[cfg(test)]
const LOCK_WAIT: Duration = Duration::from_secs(60);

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

    /// True when the subject is a shell command, false for a container
    /// action.
    pub fn runs_command(&self) -> bool {
        self.tool != CONTAINER_ACTION_TOOL
    }

    /// The command or the container action, in one line.
    pub fn subject(&self) -> String {
        subject_of(&self.tool, &self.args)
    }

    /// The question as the dialog in purple shows it, safe to print: the
    /// question, what runs and what decided. The dialog marks every row of
    /// what runs.
    pub fn prompt(&self) -> String {
        let (host, subject, verdict, tag, limit) = self.shown_parts();
        messages::ai::ask_prompt(&host, &subject, &verdict, tag.as_deref(), &limit)
    }

    /// The same question for plain text: what runs comes last, in rows of
    /// `width` characters that each start with a mark.
    pub fn prompt_plain(&self, width: usize) -> String {
        let (host, subject, verdict, tag, limit) = self.shown_parts();
        let rows = command_rows(&subject, width);
        messages::ai::ask_prompt_plain(&host, &rows, &verdict, tag.as_deref(), &limit)
    }

    /// Host, subject, verdict, tag and limit as they are shown. The subject
    /// and the verdict hold text a client chose, so they are ASCII only.
    fn shown_parts(&self) -> (String, String, String, Option<String>, String) {
        let limit = match Limit::parse(&self.limit) {
            Some(limit) => limit.label().to_string(),
            None => printable(&self.limit),
        };
        (
            printable(self.host()),
            printable_ascii(&self.subject()),
            printable_ascii(&self.verdict),
            self.tag.as_deref().map(printable),
            limit,
        )
    }
}

fn text_arg<'a>(args: &'a Value, name: &str) -> &'a str {
    args.get(name).and_then(Value::as_str).unwrap_or_default()
}

/// The tool whose subject is a container action. Every other tool that asks
/// carries a command.
const CONTAINER_ACTION_TOOL: &str = "container_action";

/// What a call does, in one line: its command or its container action.
pub fn subject_of(tool: &str, args: &Value) -> String {
    if tool == CONTAINER_ACTION_TOOL {
        let action = text_arg(args, "action");
        format!("{action} container {}", text_arg(args, "container_id"))
    } else {
        text_arg(args, "command").to_string()
    }
}

/// The braille pattern with no dot. It draws as a blank cell and is not
/// whitespace to Unicode.
const BRAILLE_BLANK: char = '\u{2800}';

/// True for a character that moves, hides or reorders text on a terminal.
fn rewrites_the_screen(c: char) -> bool {
    c.is_control()
        // Blank on screen without being the plain space: a row of these
        // reads as an empty line.
        || (c.is_whitespace() && c != ' ')
        || c == BRAILLE_BLANK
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

/// `text` with every character outside printable ASCII written out as an
/// escape. For text a client chose: what is left takes one column per
/// character on every terminal, so a line cannot be wider, emptier or in
/// another order than it reads.
///
/// The characters that change how a shell splits a command show as a mark
/// of their own: a line break starts a new command, a tab and in some
/// shells a carriage return part two words. A mark is a form no typed text
/// can take, so the typed characters `\n`, `\t` and `\r` stay what they
/// are and never look like the real character.
pub fn printable_ascii(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            ' ' => out.push(c),
            _ if c.is_ascii_graphic() => out.push(c),
            '\n' => out.push(LINE_BREAK),
            '\t' => out.push(TAB_MARK),
            '\r' => out.push(RETURN_MARK),
            _ => out.extend(c.escape_default()),
        }
    }
    out
}

/// Stands for a line break in text a client chose. That text is shown in
/// ASCII, so no mark ever comes from the text itself.
pub const LINE_BREAK: char = '\u{21b5}';
/// Stands for a tab in text a client chose.
pub const TAB_MARK: char = '\u{21e5}';
/// Stands for a carriage return in text a client chose.
pub const RETURN_MARK: char = '\u{240d}';

/// True for a mark that stands for a character a shell splits a command
/// at.
pub fn is_split_mark(c: char) -> bool {
    c == LINE_BREAK || c == TAB_MARK || c == RETURN_MARK
}

/// True for a character purple puts into what runs to show what would not
/// show by itself. Such a mark is no part of the command.
pub fn is_mark(c: char) -> bool {
    c == EDGE_SPACE || is_split_mark(c)
}

/// The longest part of a command a sentence of purple quotes.
const QUOTED_PART_MAX: usize = 40;
/// Closes a quoted part that was cut.
const QUOTED_PART_CUT: &str = "...";
/// Stands on both sides of a quoted part.
const QUOTED_PART_QUOTE: char = '\'';

/// The characters a quoted part keeps besides letters and digits: what a
/// command name or a path is made of.
const QUOTED_PART_MARKS: &str = "._/~+-@%=,";

/// A part of a command for use inside a sentence of purple, such as
/// `'rm -rf'`: short, on one line and between quotes, so it reads as a
/// quotation and never as words of purple. It holds letters, digits,
/// `QUOTED_PART_MARKS` and single spaces. It ends at the first other
/// character and at a second space in a row. A quote ends it too, so it
/// cannot close its own quotes. The command itself is shown in full
/// elsewhere. Here it only names a part.
pub fn quoted_part(text: &str) -> String {
    let mut kept = String::new();
    let mut whole = true;
    for c in text.chars() {
        let word_character = c.is_ascii_alphanumeric() || QUOTED_PART_MARKS.contains(c);
        // One space joins two words. A second one in a row ends the part.
        let space = c == ' ' && !kept.ends_with(' ');
        if !(word_character || space) || kept.len() == QUOTED_PART_MAX {
            whole = false;
            break;
        }
        kept.push(c);
    }
    let cut = if whole { "" } else { QUOTED_PART_CUT };
    format!("{QUOTED_PART_QUOTE}{kept}{cut}{QUOTED_PART_QUOTE}")
}

/// The longest client name purple shows.
const CLIENT_NAME_MAX: usize = 40;

/// The name a client gave itself, as purple shows it: what
/// `printable_ascii` makes of it, with runs of spaces as one and cut to a
/// short length. A client picks its own name, so it must not grow into a
/// line of its own.
pub fn client_name(name: &str) -> String {
    let shown = printable_ascii(name);
    let words: Vec<&str> = shown.split(' ').filter(|word| !word.is_empty()).collect();
    let joined = words.join(" ");
    if joined.chars().count() <= CLIENT_NAME_MAX {
        return joined;
    }
    let kept: String = joined.chars().take(CLIENT_NAME_MAX).collect();
    format!("{kept}{QUOTED_PART_CUT}")
}

/// Stands in for a space at the start or the end of a row of a command,
/// where a plain space would not show. A command is shown in ASCII, so
/// this character never comes from the command itself.
pub const EDGE_SPACE: char = '\u{2423}';

/// A command as rows of exactly `width` characters, the last one shorter.
/// Nothing is left out and nothing is moved, so two commands that differ
/// never show the same rows. `command` is printable ASCII, one column per
/// character.
pub fn command_rows(command: &str, width: usize) -> Vec<String> {
    let chars: Vec<char> = command.chars().collect();
    if chars.is_empty() || width == 0 {
        return vec![command.to_string()];
    }
    chars
        .chunks(width)
        .map(|row| {
            let last = row.len() - 1;
            row.iter()
                .enumerate()
                .map(|(at, c)| match c {
                    ' ' if at == 0 || at == last => EDGE_SPACE,
                    other => *other,
                })
                .collect()
        })
        .collect()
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

/// The directories whose lock could not be taken at the last try. A waiting
/// call looks many times, so each is logged once until the lock works again.
static LOCK_WARNED: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Waits for the turn to read and change the requests in `dir`, and makes the
/// directory when it is missing. The turn ends when the value is dropped.
/// Without a lock the work goes on, so no call fails on it.
fn take_turn(dir: &Path) -> std::io::Result<FileLock> {
    take_turn_within(dir, LOCK_WAIT)
}

/// [`take_turn`] that waits for at most `wait`.
fn take_turn_within(dir: &Path, wait: Duration) -> std::io::Result<FileLock> {
    let turn = FileLock::acquire_within(&dir.join(LOCK_NAME), wait);
    note_turn(dir, &turn);
    turn
}

/// Logs a lock that could not be taken, once until the lock works again.
fn note_turn(dir: &Path, turn: &std::io::Result<FileLock>) {
    let mut warned = LOCK_WARNED.lock().unwrap_or_else(|e| e.into_inner());
    match turn {
        Ok(_) => {
            warned.remove(dir);
        }
        Err(e) => {
            if warned.insert(dir.to_path_buf()) {
                let shown = dir.display();
                warn!("[config] MCP approvals lock in {shown} not taken, going on without it: {e}");
            }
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
    let mut expired = Vec::new();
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
            expired.push(request.id);
        } else {
            requests.push(request);
        }
    }
    if !expired.is_empty() {
        requests.extend(remove_expired(dir, &expired, now));
    }
    requests.sort_by(|a, b| a.created.cmp(&b.created).then_with(|| a.id.cmp(&b.id)));
    requests
}

/// Removes the requests `ids` that are expired, all in one turn. A server can
/// put a fresh one in their place at any time, so each file is read again
/// once it is our turn. Gives back the fresh ones. The TUI lists on its
/// tick, so this tries the lock once. While another process has it nothing
/// is removed: a later listing does that.
fn remove_expired(dir: &Path, ids: &[String], now: u64) -> Vec<Request> {
    // Borrowed below, so the turn lasts until the last file is done.
    let turn = FileLock::acquire_within(&dir.join(LOCK_NAME), Duration::ZERO);
    let busy = |e: &std::io::Error| e.kind() == std::io::ErrorKind::TimedOut;
    if turn.as_ref().is_err_and(busy) {
        let count = ids.len();
        debug!("[purple] MCP approvals lock is busy, {count} expired left for a later listing");
        return Vec::new();
    }
    note_turn(dir, &turn);
    let mut fresh = Vec::new();
    for id in ids {
        let Some(request) = load(dir, id) else {
            continue;
        };
        if request.expired(now) {
            debug!("[purple] MCP approval request expired: {id}");
            remove(&file_of(dir, id));
        } else {
            fresh.push(request);
        }
    }
    fresh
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
    // The turn lasts until the answer is stored, so no server takes or
    // settles the request in between.
    let _turn = dir.exists().then(|| take_turn(dir));
    let Some(mut request) = load(dir, id) else {
        debug!("[purple] MCP approval answer dropped, no request is there: id={id}");
        return Ok(false);
    };
    if request.status != Status::Pending {
        let status = request.status;
        debug!(
            "[purple] MCP approval answer dropped, the request has one: status={status:?} id={id}"
        );
        return Ok(false);
    }
    if request.expired(now) {
        debug!("[purple] MCP approval answer dropped, the request expired: id={id}");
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
    debug!(
        "[purple] MCP approval answered: tool={} status={:?} id={id}",
        request.tool, request.status
    );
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
    let _turn = dir.exists().then(|| take_turn(dir));
    let seen = load(dir, id).filter(|r| !r.expired(now))?;
    if seen.status == Status::Pending {
        return None;
    }
    let request_file = file_of(dir, id);
    let claim = claim_of(dir, id);
    std::fs::rename(&request_file, &claim).ok()?;
    let waited = match sound_request(&claim, id, now).map(|r| r.status) {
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

/// Uses the answer the user gave in purple for the request `id`, when there
/// is one. Opens nothing and waits for nothing.
pub(crate) fn answer_given(dir: &Path, id: &str) -> Option<Waited> {
    take_answer(dir, id, unix_now())
}

/// Drops the request `id` after the client's own question settled the call,
/// so an answer left in purple cannot count for a later call. True when the
/// request held a no. The file is claimed before it is read, so no answer is
/// removed unread.
pub(crate) fn settle(dir: &Path, id: &str, now: u64) -> bool {
    let _turn = dir.exists().then(|| take_turn(dir));
    let (request_file, claim) = (file_of(dir, id), claim_of(dir, id));
    let holds_a_no = |path: &Path| {
        let held = sound_request(path, id, now);
        held.is_some_and(|request| request.status == Status::Declined)
    };
    match std::fs::rename(&request_file, &claim) {
        Ok(()) => {
            let declined = holds_a_no(&claim);
            remove(&claim);
            declined
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => false,
        // The file stays where it is. A no in it still counts.
        Err(e) => {
            warn!("[config] MCP approval request {id} not claimed: {e}");
            holds_a_no(&request_file)
        }
    }
}

/// Where this process puts the file of a request it takes.
fn claim_of(dir: &Path, id: &str) -> PathBuf {
    dir.join(format!("{id}.{}.{CLAIM_EXTENSION}", std::process::id()))
}

/// The request in the file at `path`, when it is sound and still counts.
fn sound_request(path: &Path, id: &str, now: u64) -> Option<Request> {
    read(path).filter(|r| r.id == id && r.intact() && !r.expired(now))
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
    let _turn = take_turn(dir);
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
    let claim = claim_of(dir, id);
    if std::fs::rename(&request_file, &claim).is_err() {
        return Ok(());
    }
    if read(&claim).is_some_and(|r| r.status == Status::Pending) {
        return place_fresh(&claim, &request_file, request);
    }
    put_back(&claim, &request_file);
    Ok(())
}

/// Puts `request` at `request_file` through the claimed file, unless a file
/// stands there by now. An answer written after the claim was taken stays.
fn place_fresh(claim: &Path, request_file: &Path, request: &Request) -> std::io::Result<()> {
    let body = serde_json::to_vec_pretty(request).map_err(std::io::Error::other)?;
    let placed = crate::fs_util::atomic_write(claim, &body)
        .and_then(|()| std::fs::hard_link(claim, request_file));
    match &placed {
        Ok(()) => remove(claim),
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => remove(claim),
        // No link on this file system: the claimed file goes back, so the
        // request stays open.
        Err(_) => put_back(claim, request_file),
    }
    match placed {
        Ok(()) => {
            debug!(
                "[purple] MCP approval request refreshed: tool={}",
                request.tool
            );
            Ok(())
        }
        // A link never replaces a file, so what was written there stays.
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
            debug!(
                "[purple] MCP approval request kept as answered: tool={}",
                request.tool
            );
            Ok(())
        }
        Err(e) => {
            warn!(
                "[config] MCP approval request {} not refreshed: {e}",
                request_file.display()
            );
            Err(e)
        }
    }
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

/// The widest a row of what runs gets in plain text. With its mark it
/// stays inside 80 columns.
pub const PLAIN_ROW_MAX: usize = 72;
/// The narrowest a row of what runs gets. Under it a command does not read.
const PLAIN_ROW_MIN: usize = 20;

/// How wide a row of what runs may be on a terminal of `columns` columns:
/// room for the mark plus one free column, so the terminal breaks no row by
/// itself. Without a known width it is the widest.
pub fn plain_row_width(columns: Option<u16>) -> usize {
    let Some(columns) = columns else {
        return PLAIN_ROW_MAX;
    };
    usize::from(columns)
        .saturating_sub(messages::ai::ASK_ROW_MARK.len() + 1)
        .clamp(PLAIN_ROW_MIN, PLAIN_ROW_MAX)
}

/// Shows each open request and reads a yes or no for it. Returns how many
/// were answered. Stops when the input ends. `clock` gives the time of
/// each answer. `row_width` is how wide a row of what runs may be.
pub fn review(
    dir: &Path,
    input: &mut dyn BufRead,
    out: &mut dyn Write,
    clock: &dyn Fn() -> u64,
    row_width: usize,
) -> std::io::Result<usize> {
    use messages::cli as text;
    let open = open_requests(dir, clock());
    if open.is_empty() {
        writeln!(out, "{}", text::MCP_APPROVE_NONE)?;
        return Ok(0);
    }
    let mut answered = 0;
    for request in &open {
        let client = request.client.as_deref().map(client_name);
        writeln!(out, "{}", text::mcp_approve_header(client.as_deref()))?;
        // What runs comes last, in rows the terminal does not break.
        writeln!(out, "{}\n", request.prompt_plain(row_width))?;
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
