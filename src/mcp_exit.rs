//! Reads what ssh gave back: the exit code of the command or a connection
//! that failed.

use crate::connection::{is_closing_log_line, is_ssh_transport_failure, session_end};
use crate::mcp_hint;

/// How one run of ssh ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SshEnd {
    /// The command's own exit code.
    Exit(i32),
    /// ssh did not reach the host.
    NotReached,
    /// The connection dropped while the command ran.
    Dropped,
    /// Exit code 255 without a known connection error. ssh can also fail
    /// without a message, so the command may have run or not.
    NoExitCode,
}

/// The start and the end of what ssh prints last when an open connection is
/// gone. ssh prints nothing with `client_loop` in front before a session.
const DROPPED: [(&str, &str); 4] = [
    ("Connection to ", " closed by remote host."),
    ("Timeout, server ", " not responding."),
    ("Read from remote host ", ""),
    ("client_loop: ", ""),
];

/// Tells how ssh ended. ssh gives 255 for its own failures and a command can
/// give 255 too, so that code is read together with both streams. A dropped
/// connection goes first, since the command may still run then. Output on
/// stdout means that the command started.
pub(crate) fn ssh_end(exit: i32, stdout: &str, stderr: &str) -> SshEnd {
    if !is_ssh_transport_failure(exit) {
        SshEnd::Exit(exit)
    } else if session_end(stderr).is_some() || connection_broke(stderr) {
        SshEnd::Dropped
    } else if stdout.is_empty() && mcp_hint::has_connection_error(stderr) {
        SshEnd::NotReached
    } else {
        SshEnd::NoExitCode
    }
}

/// Looks in the last line of ssh, also behind text of the command that has no
/// line end, such as a progress bar.
fn connection_broke(stderr: &str) -> bool {
    let mut lines = stderr.lines().rev().map(str::trim);
    let last = lines.find(|line| !line.is_empty() && !is_closing_log_line(line));
    last.is_some_and(|line| {
        DROPPED
            .iter()
            .any(|(start, end)| line.find(start).is_some_and(|at| line[at..].ends_with(end)))
    })
}

#[cfg(test)]
#[path = "mcp_exit_tests.rs"]
mod tests;
