//! Reads the tail of the MCP audit log into rows for the AI tab.

use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use log::debug;
use serde_json::Value;

use crate::mcp_approvals::printable;

/// How much of the log the tab reads. A record with a command runs to about
/// 300 bytes and one without to about 100, so this holds well over
/// `AI_FEED_MAX_ROWS` records.
pub const AI_FEED_TAIL_BYTES: u64 = 256 * 1024;
/// How many rows the tab keeps. Enough to scroll back through a long session.
pub const AI_FEED_MAX_ROWS: usize = 500;

const SECS_PER_DAY: u64 = 86_400;
const SECS_PER_HOUR: u64 = 3_600;
const SECS_PER_MINUTE: u64 = 60;
/// The last year a four digit time can name.
const YEAR_MAX: i64 = 9999;

/// One call from the audit log.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct FeedRow {
    /// The time as the log holds it, in UTC.
    pub ts: String,
    /// The same time in seconds since the epoch. 0 when it could not be read.
    pub at: u64,
    pub tool: String,
    pub host: Option<String>,
    pub command: Option<String>,
    /// The command as the log holds it, for the clipboard alone. Never
    /// drawn. `None` when the log holds no command text.
    pub raw_command: Option<String>,
    pub client: Option<String>,
    pub decision: String,
    pub reason: Option<String>,
    pub severity: Option<String>,
    pub limit: Option<String>,
    pub tag: Option<String>,
    /// The exit code of the command on the host.
    pub exit: Option<i32>,
    /// How long the call took on the host, in milliseconds.
    pub ms: Option<u64>,
    /// The log says the call ended in an error.
    pub errored: bool,
    /// The question this call raised is still open. The log does not know:
    /// the page sets it from the requests that wait.
    pub still_waiting: bool,
}

/// The exit code ssh gives when it did not reach the host.
pub const EXIT_SSH_FAILED: i32 = 255;

/// How a call ended, as the tab shows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CallResult {
    /// Ran on the host with exit code 0. Also a run from before the log
    /// held an exit code.
    Clean,
    /// Ran on the host and ended with this exit code.
    Failed(i32),
    /// Ended with the exit code ssh also gives when it cannot connect.
    SshFailed,
    /// Went to the host and no answer of the command came back.
    NoAnswer,
    /// Ended in an error without an exit code that says so, such as a host
    /// purple does not know or a listing it could not read.
    Errored,
    /// Refused by a limit.
    Blocked,
    Declined,
    Waiting,
    /// Asked for a yes or no earlier. The question is answered or gone.
    Asked,
    Paused,
    /// Ended before a command went to the host.
    Rejected,
    /// Answered from the SSH config alone.
    Lookup,
    /// A decision this version does not know.
    Unknown,
}

impl FeedRow {
    /// How the call ended.
    pub fn result(&self) -> CallResult {
        use crate::mcp;
        match self.decision.as_str() {
            mcp::DECISION_RAN | mcp::DECISION_APPROVED => match (self.exit, self.ms) {
                // The host answered and purple could not use the answer.
                (Some(0), _) | (None, None) if self.errored => CallResult::Errored,
                _ if !self.reaches_host() => CallResult::Lookup,
                (Some(0), _) | (None, None) => CallResult::Clean,
                (Some(EXIT_SSH_FAILED), _) => CallResult::SshFailed,
                (None, Some(_)) => CallResult::NoAnswer,
                (Some(code), _) => CallResult::Failed(code),
            },
            mcp::DECISION_DENIED => CallResult::Blocked,
            mcp::DECISION_DECLINED => CallResult::Declined,
            mcp::DECISION_WAITING if self.still_waiting => CallResult::Waiting,
            mcp::DECISION_WAITING => CallResult::Asked,
            mcp::DECISION_PAUSED => CallResult::Paused,
            mcp::DECISION_REJECTED => CallResult::Rejected,
            _ => CallResult::Unknown,
        }
    }

    /// True for a call that did not run cleanly: one that was blocked or
    /// declined, one that waits and one that failed on the host.
    pub fn needs_a_look(&self) -> bool {
        !matches!(
            self.result(),
            CallResult::Clean
                | CallResult::Lookup
                | CallResult::Rejected
                | CallResult::Asked
                | CallResult::Unknown
        )
    }

    /// What the call did, in a few words: its command when it has one,
    /// otherwise the tool.
    pub fn summary(&self) -> &str {
        self.command.as_deref().unwrap_or(&self.tool)
    }

    /// True when this call raised the question `request` holds: the same
    /// tool on the same host, with the same command when the log kept it.
    /// The log holds a command with its secrets masked, so the command of
    /// the request is masked before the two are compared.
    pub fn raised(&self, request: &crate::mcp_approvals::Request) -> bool {
        let arg = |key: &str| request.args.get(key).and_then(Value::as_str);
        let same_subject = if self.is_shell() {
            self.raw_command.as_deref().is_none_or(|logged| {
                arg("command").map(crate::mcp::mask_secrets).as_deref() == Some(logged)
            })
        } else {
            let asked = arg("action")
                .zip(arg("container_id"))
                .map(|(action, container)| crate::messages::ai::container_call(action, container));
            self.command == asked
        };
        self.decision == crate::mcp::DECISION_WAITING
            && self.tool == request.tool
            && self.host.as_deref() == Some(request.host())
            && same_subject
    }

    /// True when both are the same call, whatever they say about waiting.
    pub fn same_as(&self, other: &FeedRow) -> bool {
        FeedRow {
            still_waiting: other.still_waiting,
            ..self.clone()
        } == *other
    }

    /// True when the call carries a shell command for the host.
    pub fn is_shell(&self) -> bool {
        SHELL_TOOLS.contains(&self.tool.as_str())
    }

    /// False for a tool that answers from the SSH config alone.
    pub fn reaches_host(&self) -> bool {
        !crate::mcp::LOCAL_TOOLS.contains(&self.tool.as_str())
    }
}

/// The outcome the log gives a call that ended in an error.
const OUTCOME_ERROR: &str = "error";

/// The tools that run a command the client wrote.
const SHELL_TOOLS: [&str; 3] = ["run_command", "inspect", "inspect_hosts"];

/// The newest calls first.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Feed {
    pub rows: Vec<FeedRow>,
    /// The log holds more than was read.
    pub cut: bool,
}

/// Seconds since the epoch for a `YYYY-MM-DDTHH:MM:SSZ` time.
pub fn parse_ts(ts: &str) -> Option<u64> {
    let (date, time) = ts.strip_suffix('Z')?.split_once('T')?;
    let mut date = date.split('-').map(|part| part.parse::<i64>().ok());
    let (year, month, day) = (date.next()??, date.next()??, date.next()??);
    let mut time = time.split(':').map(|part| part.parse::<u64>().ok());
    let (hour, minute, second) = (time.next()??, time.next()??, time.next()??);
    // Another process can write the log, so every part is bounded before the
    // arithmetic. 60 is a leap second.
    let in_range = (1970..=YEAR_MAX).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour <= 23
        && minute <= 59
        && second <= 60;
    if !in_range {
        return None;
    }
    // Days from the civil date, counted from 1970-01-01.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted_month = (month + 9) % 12;
    let day_of_year = (153 * shifted_month + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    let days = era * 146_097 + day_of_era - 719_468;
    let days = u64::try_from(days).ok()?;
    Some(days * SECS_PER_DAY + hour * SECS_PER_HOUR + minute * SECS_PER_MINUTE + second)
}

fn text(value: &Value, key: &str) -> Option<String> {
    value.get(key)?.as_str().map(printable)
}

/// A decision for a record written before the log had one.
fn decision_from_outcome(outcome: Option<&str>) -> &'static str {
    match outcome {
        Some("allowed") => crate::mcp::DECISION_RAN,
        // An error came from a call that was let through.
        Some(OUTCOME_ERROR) => crate::mcp::DECISION_RAN,
        Some("denied") => crate::mcp::DECISION_DENIED,
        _ => crate::mcp::DECISION_REJECTED,
    }
}

fn parse_row(line: &str) -> Option<FeedRow> {
    let value: Value = serde_json::from_str(line).ok()?;
    let tool = text(&value, "tool")?;
    let ts = text(&value, "ts")?;
    let args = value.get("args");
    let arg = |key: &str| args.and_then(|args| text(args, key));
    let outcome = value.get("outcome").and_then(Value::as_str);
    Some(FeedRow {
        at: parse_ts(&ts).unwrap_or(0),
        ts,
        tool,
        host: arg("alias"),
        command: arg("command").or_else(|| container_summary(&arg)),
        raw_command: args
            .and_then(|args| args.get("command"))
            .and_then(Value::as_str)
            .filter(|command| !crate::mcp::is_redacted(command))
            .map(str::to_string),
        // A log written before purple knew the client shows its label too.
        client: text(&value, "client").map(|name| {
            crate::mcp_protocol::known_client_label(&name).map_or(name, str::to_string)
        }),
        decision: text(&value, "decision")
            .unwrap_or_else(|| decision_from_outcome(outcome).to_string()),
        reason: text(&value, "reason"),
        severity: text(&value, "severity"),
        limit: text(&value, "limit"),
        tag: text(&value, "tag"),
        exit: value
            .get("exit")
            .and_then(Value::as_i64)
            .and_then(|code| i32::try_from(code).ok()),
        ms: value.get("ms").and_then(Value::as_u64),
        errored: outcome == Some(OUTCOME_ERROR),
        still_waiting: false,
    })
}

/// What a container call did, such as `restart web`: its action and the
/// container it named.
fn container_summary(arg: &dyn Fn(&str) -> Option<String>) -> Option<String> {
    let action = arg("action")?;
    let container = arg("container_id")?;
    Some(crate::messages::ai::container_call(&action, &container))
}

/// Reads at most the last `max_bytes` of the log and keeps the newest
/// `max_rows` calls. A line that is not a record is skipped. A missing log is
/// an empty feed.
pub fn read_tail(path: &Path, max_bytes: u64, max_rows: usize) -> Feed {
    let (mut rows, mut cut, read) = tail_rows(path, max_bytes);
    // A log that was set aside a moment ago holds few calls. The file it
    // was moved to fills the room that is left, so the list is not empty.
    let left = max_bytes.saturating_sub(read);
    if !cut && left > 0 && rows.len() < max_rows {
        let (mut older, older_cut, _) = tail_rows(&crate::mcp::audit_backup_path(path), left);
        older.append(&mut rows);
        rows = older;
        cut = older_cut;
    }
    // The older file was not read because the list is full: it holds more.
    let older_left_out = rows.len() >= max_rows
        && std::fs::metadata(crate::mcp::audit_backup_path(path)).is_ok_and(|meta| meta.len() > 0);
    cut = cut || older_left_out || rows.len() > max_rows;
    if rows.len() > max_rows {
        rows.drain(..rows.len() - max_rows);
    }
    rows.reverse();
    if cut {
        debug!(
            "[purple] MCP feed: showing the newest {} calls of {}",
            rows.len(),
            path.display()
        );
    }
    Feed { rows, cut }
}

/// The calls in the last `max_bytes` of one file, oldest first, whether the
/// file holds more than that and how many bytes it holds. A missing file
/// has no calls.
fn tail_rows(path: &Path, max_bytes: u64) -> (Vec<FeedRow>, bool, u64) {
    let Ok(mut file) = std::fs::File::open(path) else {
        return (Vec::new(), false, 0);
    };
    let length = file.metadata().map(|meta| meta.len()).unwrap_or(0);
    let start = length.saturating_sub(max_bytes);
    // One byte early: when that byte ends a line, the first whole record is
    // kept and only an empty piece is dropped below.
    let from = start.saturating_sub(1);
    let mut bytes = Vec::new();
    if file.seek(SeekFrom::Start(from)).is_err() || file.read_to_end(&mut bytes).is_err() {
        return (Vec::new(), false, 0);
    }
    let content = String::from_utf8_lossy(&bytes);
    let mut lines = content.split('\n');
    if start > 0 {
        // Up to the first line break the read is the tail of a record.
        lines.next();
    }
    (lines.filter_map(parse_row).collect(), start > 0, length)
}

#[cfg(test)]
#[path = "mcp_feed_tests.rs"]
mod tests;
