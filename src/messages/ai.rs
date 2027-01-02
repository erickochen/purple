//! Text for the MCP limits: labels, denials and questions.

pub const LIMIT_READ_ONLY: &str = "Read only";
pub const LIMIT_ASK_ALWAYS: &str = "Ask always";
pub const LIMIT_NEVER_ASK: &str = "Never ask";

pub const CLIENT_LABEL_CLAUDE_CLI: &str = "Claude Code";
pub const CLIENT_LABEL_CLAUDE_DESKTOP: &str = "Claude Desktop";
pub const CLIENT_LABEL_CODEX: &str = "Codex CLI";
pub const CLIENT_LABEL_CURSOR: &str = "Cursor";
pub const CLIENT_LABEL_VSCODE: &str = "VS Code";

pub const CLIENT_NOTE_CODEX: &str = "To answer questions inside Codex CLI, set \
     approval_policy.granular.mcp_elicitations = true in ~/.codex/config.toml. \
     Without it purple asks you itself.";
pub const CLIENT_NOTE_CLAUDE_DESKTOP: &str =
    "Quit Claude Desktop and open it again to load purple.";
pub const CLIENT_NOTE_DESKTOP_OFFERED: &str = "Choose Install in Claude Desktop to finish. \
     No dialog there? `purple mcp install` prints the entry to add by hand.";
pub const CLIENT_NOTE_DESKTOP_AGAIN: &str = "Choose Install in Claude Desktop and then connect \
     it here once more.";
pub const CLIENT_NOTE_DESKTOP_OFF: &str = "purple is turned off in Claude Desktop. Turn it on \
     under Settings, Plugins, purple.";
pub const DESKTOP_NOT_OPENED: &str = "the app did not open the purple bundle";
pub const CLIENT_REMOVE_CLAUDE_DESKTOP: &str = "Claude Desktop removes a bundle itself. Open \
     Settings, Plugins, purple and choose Uninstall from the menu.";
pub const CLIENT_NOTE_CURSOR: &str = "Restart Cursor if purple does not show up.";
pub const CLIENT_REMOVE_VSCODE: &str = "VS Code has no command for this. Run MCP: List Servers \
     from the Command Palette, select purple and choose Uninstall.";

// ── AI tab empty state ──────────────────────────────────────────────

pub const TAB_EMPTY_AI_HEADLINE: &str = "No AI client connected yet";
pub const TAB_EMPTY_AI_EXPLAINER: &str = "Connect a client and it can read your hosts through purple. \
     Anything that changes a host asks you first.";
pub const TAB_EMPTY_AI_HINT_CONNECT: &str = "connect a client";

// ── AI tab ──────────────────────────────────────────────────────────

/// The label of the row for hosts no tag decides for.
pub const ROW_ALL_OTHER_HOSTS: &str = "All other hosts";
pub const PAUSED: &str = "AI paused. Clients can still read. Nothing changes a host.";
pub const RESUMED: &str = "AI active again.";
pub const NO_CONFIG_DIR: &str = "the purple config directory is unknown";
pub const POLICY_UNREADABLE: &str =
    "mcp-policy.toml cannot be read, so every host is read only until it is fixed.";

pub const LIMIT_HINT_READ_ONLY: &str = "Reads run. Changes are refused.";
pub const LIMIT_HINT_ASK_ALWAYS: &str = "Asks before every change.";
pub const LIMIT_HINT_NEVER_ASK: &str = "Runs everything without asking.";

pub const TAG_PICKER_TITLE: &str = "Add a limit for a tag";
pub const NO_TAGS_TO_ADD: &str = "Every tag has a limit already. Tag a host to add another.";
pub const DEFAULT_ROW_STAYS: &str = "This row covers every other host and stays.";
pub const CONFIRM_REMOVE_TITLE: &str = "Remove limit?";
pub const CONFIRM_REMOVE_DETAIL: &str =
    "Its hosts follow their other tags or the limit for all other hosts.";
/// The block title of the limits list with its row count.
pub fn limits_title(rows: usize) -> String {
    format!("Limits ({rows})")
}

/// The picker title for a tag. `None` is the row for all other hosts.
pub fn limit_picker_title(tag: Option<&str>) -> String {
    match tag {
        Some(tag) => format!("Limit for {tag}"),
        None => "Limit for all other hosts".to_string(),
    }
}

pub fn limit_changed(row: &str, from: &str, to: &str) -> String {
    format!("{row}: {from} \u{2192} {to}")
}

pub fn tag_added(tag: &str, limit: &str) -> String {
    format!("{tag} is now set to {limit}.")
}

pub fn tag_removed(tag: &str) -> String {
    format!("Removed the limit for {tag}.")
}

pub fn confirm_remove_question(tag: &str) -> String {
    format!("Remove the limit for {tag}?")
}

/// How every toast about a waiting call starts. With the key in front a
/// narrow toast never cuts it off. The toast is found again by this start.
pub const APPROVAL_KEY_HINT: &str = "Press W:";
pub const APPROVAL_CLIENT_UNNAMED: &str = "An AI client";

pub fn approval_waiting(client: Option<&str>, host: &str) -> String {
    let client = client.unwrap_or(APPROVAL_CLIENT_UNNAMED);
    format!("{APPROVAL_KEY_HINT} {client} asks to change {host}")
}

/// The title of the approval dialog. `age` is how long the call waits, such
/// as `3m`. Empty when the time is unknown.
pub fn approval_title(client: Option<&str>, age: &str) -> String {
    let client = client.unwrap_or(APPROVAL_CLIENT_UNNAMED);
    if age.is_empty() {
        format!("{client} asks")
    } else {
        format!("{client} asks ({age} ago)")
    }
}

pub fn approval_count(place: usize, total: usize) -> String {
    format!("{place} of {total} waiting")
}

pub const APPROVAL_TOO_LONG: &str = "This is too long to show in full here. Read it and answer it with \
     `purple mcp approve` in a terminal.";
pub const APPROVAL_TOO_LONG_TOAST: &str =
    "Too long to show in full. Answer it with `purple mcp approve`.";

/// What an answer did, plus how many calls still wait.
pub fn approval_answered(said: &str, left: usize) -> String {
    match left {
        0 => said.to_string(),
        n => format!("{said} {n} more waiting: press W."),
    }
}

pub fn approval_not_saved(error: &str) -> String {
    format!("The answer was not saved: {error}")
}

pub const COMMANDS_HIDDEN: &str = "Commands are hidden in the AI log from now on.";
pub const COMMANDS_SHOWN: &str = "Commands are written to the AI log again.";

/// The limit of a host with the tag that set it.
pub fn host_limit_by_tag(limit: &str, tag: &str) -> String {
    format!("{limit} ({tag})")
}

/// The limit of a host while the AI is paused.
pub fn host_limit_paused(limit: &str) -> String {
    format!("Paused ({limit})")
}

/// The title of the connect overlay, in the form of the other pickers with
/// checkboxes. `eligible` counts the clients found on this machine.
pub fn connect_title(selected: usize, total: usize, eligible: usize) -> String {
    if selected == 0 {
        format!("Connect \u{203A} Select Clients ({eligible} eligible of {total})")
    } else {
        format!("Connect \u{203A} {selected} selected of {total} ({eligible} eligible)")
    }
}

/// The note behind a client that says where it stands, such as
/// `(connected)`.
pub fn connect_note(state: &str) -> String {
    format!("({state})")
}
pub const CONNECT_NONE_CHECKED: &str = "Check at least one client with Space.";
pub const CONNECTING: &str = "Connecting...";
/// The progress line while the desktop app may show its install dialog.
pub const CONNECTING_DESKTOP: &str = "Connecting... If Claude Desktop asks, choose Install there.";
pub const CONNECT_NOT_INSTALLED: &str = "not installed";
pub const LIMITS_HEADER_LIMIT: &str = "LIMIT";
pub const LIMITS_HEADER_TAG: &str = "TAG";
pub const LIMITS_HEADER_HOSTS: &str = "HOSTS";
/// Over the sentence that says what a limit does, in a list with room.
pub const LIMITS_HEADER_DOES: &str = "WHAT IT DOES";
/// Over the age of the newest call, in a list with room.
pub const LIMITS_HEADER_LAST: &str = "LAST";

/// The rule the limits list follows, shown in its bottom border.
pub const LIMITS_RULE: &str = "strictest limit wins";

/// Closes the line about a waiting call when more calls wait behind it.
pub fn approval_more(count: usize) -> String {
    format!("+{count} more")
}

/// The reason for a question when two parts of a command count: the worst
/// one and the one that makes the limit ask.
pub fn two_reasons(worst: &str, asking: &str) -> String {
    format!("{worst}; {asking}")
}

/// A container call in the activity list, such as `restart web`.
pub fn container_call(action: &str, container: &str) -> String {
    format!("{action} {container}")
}

/// Closes the clients strip when not every client fits.
pub fn clients_more(count: usize) -> String {
    format!("+{count}")
}

/// How many clients are connected, for a title too narrow to name one.
pub fn clients_count(count: usize) -> String {
    match count {
        1 => "1 client".to_string(),
        _ => format!("{count} clients"),
    }
}

/// The title of the activity list when nothing longer fits.
pub const ACTIVITY_TITLE_SHORT: &str = "Activity";
/// The title while the problems filter is on and nothing longer fits.
pub const ACTIVITY_PROBLEMS_SHORT: &str = "problems only";

/// The toast after a connect run. The CLI line also names the command the
/// client starts. In the TUI the client name is enough.
pub fn connected(labels: &[&str]) -> String {
    format!("Connected {}.", labels.join(", "))
}

pub fn connect_not_started(error: &str) -> String {
    format!("Connecting could not start: {error}")
}
pub const CONNECT_FAILED_SEE_OVERLAY: &str =
    "A client could not be connected. Press c on the AI tab.";
pub const CONNECT_NOTE_SEE_OVERLAY: &str = "A client has a next step. Press c on the AI tab.";
pub const DEMO_CONNECT_DISABLED: &str = "Demo mode. Connecting is disabled.";
pub const CONNECT_CHECKING: &str = "checking";
pub const FRAGMENT_COPIED: &str = "Copied the config for other clients to the clipboard.";
pub const CLIENTS_NONE: &str = "No client connected";
pub const CLIENTS_CHECKING: &str = "Checking clients";
pub const CLIENTS_PAUSED: &str = "paused";

pub fn fragment_copy_failed(error: &str) -> String {
    format!("Could not copy to the clipboard: {error}")
}

pub const DECIDING_TAG_GONE: &str = "The tag that decided has no limit of its own by now.";
pub const DETAIL_TITLE: &str = "Call";
pub const DETAIL_LABEL_HOST: &str = "Host";
pub const DETAIL_LABEL_TOOL: &str = "Tool";
pub const DETAIL_LABEL_ACTION: &str = "Action";
pub const DETAIL_LABEL_CLIENT: &str = "Client";
pub const DETAIL_LABEL_TIME: &str = "Time";
pub const DETAIL_LABEL_RESULT: &str = "Result";
pub const DETAIL_LABEL_EFFECT: &str = "Effect";
pub const DETAIL_LABEL_LIMIT: &str = "Limit";

pub const ACTIVITY_HEADER_AGE: &str = "AGE";
pub const ACTIVITY_HEADER_HOST: &str = "HOST";
pub const ACTIVITY_HEADER_COMMAND: &str = "COMMAND";
pub const ACTIVITY_HEADER_TOOK: &str = "TOOK";
/// The order of the activity list, shown in its bottom border.
pub const ACTIVITY_NEWEST_FIRST: &str = "newest first";
pub const ACTIVITY_NO_MATCH: &str = "No call matches the search.";
pub const ACTIVITY_NO_PROBLEMS: &str = "No call was blocked, declined or failed.";
pub const DETAIL_LABEL_TOOK: &str = "Took";
pub const COMMAND_COPIED: &str = "Copied the command to the clipboard.";
pub const NO_COMMAND_TO_COPY: &str = "This call has no command to copy.";

/// Closes the command in the call detail when not every row fits. `rows`
/// counts the rows of the command that are left out. `can_copy` says whether
/// `y` has a command to copy. Short enough for the narrowest detail.
pub fn detail_more_rows(rows: usize, can_copy: bool) -> String {
    let left_out = match rows {
        1 => "+1 row".to_string(),
        n => format!("+{n} rows"),
    };
    if can_copy {
        format!("{left_out}. y copies the whole command.")
    } else {
        format!("{left_out} left out.")
    }
}

/// The title of the activity list: the calls of the last 24 hours and how
/// many of them were blocked or failed. `at_least` marks a count the log
/// may hold more of.
pub fn activity_page_title(calls: usize, blocked: usize, failed: usize, at_least: bool) -> String {
    let more = if at_least { "+" } else { "" };
    let mut title = format!("Activity ({calls}{more} in 24h");
    if blocked > 0 {
        title.push_str(&format!(" \u{b7} {blocked} blocked"));
    }
    if failed > 0 {
        title.push_str(&format!(" \u{b7} {failed} failed"));
    }
    title.push(')');
    title
}

/// The title of the activity list while it shows only the calls that did
/// not run cleanly.
pub fn activity_problems_title(shown: usize, total: usize) -> String {
    format!("Activity \u{2500} problems only ({shown} of {total})")
}

/// The time of a call in the detail: how long ago and the time in UTC.
/// `ts` is the time as the log holds it.
pub fn detail_time(age: &str, ts: &str) -> String {
    let utc = match ts.strip_suffix('Z') {
        Some(time) => format!("{} UTC", time.replace('T', " ")),
        None => ts.to_string(),
    };
    if age.is_empty() {
        utc
    } else {
        format!("{age} ago \u{b7} {utc}")
    }
}

/// The limit that decided a call with the tag it came from.
pub fn detail_limit(limit: &str, tag: Option<&str>) -> String {
    format!("{limit} ({})", tag.unwrap_or(DETAIL_ALL_OTHER_HOSTS))
}

/// The hosts without a tag that has a limit, inside a sentence.
const DETAIL_ALL_OTHER_HOSTS: &str = "all other hosts";

/// What happened to a call, as the activity list shows it. `decision` is the
/// word the audit log holds. A word this version does not know is shown as
/// it is.
pub fn decision_words(decision: &str) -> &str {
    match decision {
        "denied" => "blocked",
        other => other,
    }
}

/// How a call ended, in words, with what the host answered.
pub fn result_words(decision: &str, result: crate::mcp_feed::CallResult) -> String {
    use crate::mcp_feed::CallResult;
    let word = decision_words(decision);
    match result {
        CallResult::Failed(code) => format!("{word}, failed with exit code {code}"),
        CallResult::SshFailed => format!(
            "{word}, failed with exit code {}",
            crate::mcp_feed::EXIT_SSH_FAILED
        ),
        CallResult::NoAnswer => format!("{word}, failed without an answer from the host"),
        CallResult::Errored => format!("{word}, failed with an error"),
        CallResult::Waiting => "waiting for your answer".to_string(),
        CallResult::Asked => "asked for approval earlier".to_string(),
        _ => word.to_string(),
    }
}

const MS_PER_SECOND: u64 = 1_000;
const MS_PER_MINUTE: u64 = 60 * MS_PER_SECOND;
const MS_PER_HOUR: u64 = 60 * MS_PER_MINUTE;
/// Under this a duration shows a tenth of a second.
const TOOK_TENTHS_BELOW_MS: u64 = 10 * MS_PER_SECOND;
const MS_PER_TENTH: u64 = MS_PER_SECOND / 10;

/// The most hours the duration column shows as a number.
const TOOK_HOURS_MAX: u64 = 99;

/// How long a call took, short enough for a column: `40ms`, `0.4s`, `12s`,
/// `2m`, `3h`.
pub fn took(ms: u64) -> String {
    if ms / MS_PER_HOUR > TOOK_HOURS_MAX {
        format!(">{TOOK_HOURS_MAX}h")
    } else if ms < MS_PER_TENTH {
        // Under a tenth of a second `0.0s` would say nothing.
        format!("{ms}ms")
    } else if ms < TOOK_TENTHS_BELOW_MS {
        format!(
            "{}.{}s",
            ms / MS_PER_SECOND,
            ms % MS_PER_SECOND / MS_PER_TENTH
        )
    } else if ms < MS_PER_MINUTE {
        format!("{}s", ms / MS_PER_SECOND)
    } else if ms < MS_PER_HOUR {
        format!("{}m", ms / MS_PER_MINUTE)
    } else {
        format!("{}h", ms / MS_PER_HOUR)
    }
}

/// How long a call took, as the call detail shows it: `40ms`, `12.4s`,
/// `2m 5s`.
pub fn took_exact(ms: u64) -> String {
    if ms < MS_PER_TENTH {
        format!("{ms}ms")
    } else if ms < MS_PER_MINUTE {
        format!(
            "{}.{}s",
            ms / MS_PER_SECOND,
            ms % MS_PER_SECOND / MS_PER_TENTH
        )
    } else {
        format!(
            "{}m {}s",
            ms / MS_PER_MINUTE,
            ms % MS_PER_MINUTE / MS_PER_SECOND
        )
    }
}

/// The reason the log gives a call that was approved in purple itself.
const REASON_APPROVED_HERE: &str = crate::mcp::REASON_APPROVED_IN_PURPLE;

/// The result row of the call detail: how the call ended and why. A reason
/// that repeats the result is folded into it.
pub fn detail_result(
    decision: &str,
    reason: Option<&str>,
    result: crate::mcp_feed::CallResult,
) -> String {
    let words = result_words(decision, result);
    match reason {
        Some(REASON_APPROVED_HERE) => {
            words.replacen(decision_words(decision), REASON_APPROVED_HERE, 1)
        }
        Some(reason) => match reason_words(reason) {
            Some(why) => format!("{words} ({why})"),
            None => words,
        },
        None => words,
    }
}

/// Why a call ended as it did, in words. `None` when the reason says no
/// more than the result beside it.
pub fn reason_words(reason: &str) -> Option<&str> {
    Some(match reason {
        "declined" | "paused" | "needs approval" => return None,
        "read-only limit" => "the limit is Read only",
        "read-only mode" => "purple runs in read-only mode",
        "cannot ask" => "the client cannot ask",
        "not read-only" => "this tool only reads",
        "policy unreadable" => "the limits file cannot be read",
        "client left" => "the client left",
        "approved, client left" => "it was approved, then the client left",
        "time ran out" => "the time of the call ran out",
        "no worker" => "purple could not start a thread",
        "connection lost" => "the connection was lost while the command ran",
        other => other,
    })
}

/// The effect of a call in words. `severity` is the name the audit log
/// holds. A name this version does not know is shown as it is.
pub fn severity_words(severity: &str) -> &str {
    match severity {
        "ReadOnly" => "only reads",
        "WritesState" => "changes the host",
        "Elevated" => "runs as root or stops a service",
        "Critical" => "can lose data or take the host down",
        other => other,
    }
}

pub const ACTIVITY_EMPTY: &str = "No calls yet. Try asking your AI client:";
pub const ACTIVITY_EXAMPLES: [&str; 3] = [
    "Which of my hosts is low on disk space?",
    "What changed on web-1 in the last hour?",
    "Is nginx running everywhere it should?",
];

pub fn policy_not_saved(error: &str) -> String {
    format!("The limits were not saved: {error}")
}

pub const VERDICT_CONTAINER_ACTION: &str = "starts, stops or restarts a container";
const NOT_A_KNOWN_READ: &str = "purple cannot confirm that this only reads";

pub const SYNTAX_LINE_BREAK: &str = "a line break or a control character";
pub const SYNTAX_EXPANSION: &str = "a $ or backtick expansion";
pub const SYNTAX_BACKSLASH: &str = "a backslash outside single quotes";
pub const SYNTAX_GROUP: &str = "a group in ( ) or { }";
pub const SYNTAX_BACKGROUND: &str = "a single &";
pub const SYNTAX_COMMENT: &str = "a # comment";
pub const SYNTAX_REDIRECT: &str = "a redirect other than > /dev/null or < file";
pub const SYNTAX_QUOTE: &str = "an unclosed quote";
pub const SYNTAX_EMPTY: &str = "an empty command";
pub const SYNTAX_HISTORY: &str = "a ! or an unquoted ^";
pub const SYNTAX_NON_ASCII: &str = "a character outside ASCII outside quotes";

/// The command has rules for its arguments and one is an unquoted wildcard.
pub fn not_read_wildcard(name: &str) -> String {
    format!("{name} is used with an unquoted wildcard, so quote it or name the files")
}

/// The verdict for a command the read test refused, with each reason.
pub fn not_a_known_read(reasons: &[String]) -> String {
    format!("{NOT_A_KNOWN_READ}: {}", reasons.join("; "))
}

/// The command holds shell syntax the read test does not accept.
pub fn not_read_syntax(what: &str) -> String {
    format!("it uses {what}")
}

/// The command name is not on the list of reading commands.
pub fn not_read_command(name: &str) -> String {
    format!("{name} is not on its list of reading commands")
}

/// The command would send its input to another machine.
pub fn not_read_fed(name: &str) -> String {
    format!(
        "{name} sends its input to the other side and a pipe or a file gives it \
         some here, so leave that part out"
    )
}

/// The command is on the list, this option or subcommand is not.
pub fn not_read_form(name: &str) -> String {
    format!("{name} is used with an option or subcommand that is not a known read")
}

/// Names what set the limit and the limit itself: a tag or the row for all
/// other hosts.
fn set_to(tag: Option<&str>, limit: &str) -> String {
    match tag {
        Some(tag) => format!("Tag {tag} is set to {limit}"),
        None => format!("All other hosts are set to {limit}"),
    }
}

pub fn denied_read_only(host: &str, verdict: &str, tag: Option<&str>) -> String {
    format!(
        "purple did not run this on {host}. Reason: {verdict}. \
         {}. Change the limit in the AI tab of purple.",
        set_to(tag, LIMIT_READ_ONLY)
    )
}

pub fn denied_paused(host: &str) -> String {
    format!(
        "purple did not run this on {host}. AI access is paused. \
         Resume it in the AI tab of purple."
    )
}

pub fn denied_unreadable(host: &str, path: &dyn std::fmt::Display) -> String {
    format!(
        "purple did not run this on {host}. The limits file cannot be read, \
         so purple denies every change. Repair or delete {path}."
    )
}

pub fn denied_cannot_ask(host: &str, verdict: &str, tag: Option<&str>, limit: &str) -> String {
    format!(
        "purple did not run this on {host}. Reason: {verdict}. \
         {}. \
         That needs your approval and this client cannot ask for it. \
         Change the limit in the AI tab of purple.",
        set_to(tag, limit)
    )
}

/// The label in front of the reason purple asks. Line breaks in a command
/// are escaped, so a command cannot start a block of its own.
pub const ASK_WHY_LABEL: &str = "Why purple asks:";

pub fn ask_prompt(
    host: &str,
    subject: &str,
    verdict: &str,
    tag: Option<&str>,
    limit: &str,
) -> String {
    format!(
        "Run this on {host}?\n\n{subject}\n\n\
         {ASK_WHY_LABEL} {verdict}. {}.",
        set_to(tag, limit)
    )
}

/// The line above what runs in a question shown as plain text.
pub const ASK_RUNS_LABEL: &str = "What runs is everything below this line:";

/// What every row of what runs starts with in plain text: four spaces. A
/// reader of Markdown draws such rows as code, character for character.
/// A command has no way to end that. A plain reader shows them indented.
pub const ASK_ROW_MARK: &str = "    ";

/// The question for plain text. What runs comes last and every row of it
/// starts with `ASK_ROW_MARK`, so no part of a command reads as a line of
/// purple. `rows` holds what runs, cut to rows that fit the reader.
pub fn ask_prompt_plain(
    host: &str,
    rows: &[String],
    verdict: &str,
    tag: Option<&str>,
    limit: &str,
) -> String {
    let runs: Vec<String> = rows
        .iter()
        .map(|row| format!("{ASK_ROW_MARK}{row}"))
        .collect();
    format!(
        "Run this on {host}?\n\n\
         {ASK_WHY_LABEL} {verdict}. {}.\n\n\
         {ASK_RUNS_LABEL}\n\n{}",
        set_to(tag, limit),
        runs.join("\n")
    )
}

/// Closes a list of reasons that was cut short.
pub fn reasons_more(count: usize) -> String {
    format!("and {count} more")
}

/// The advice behind an ssh connection that failed, for the model to act on.
pub const HINT_LOGIN_REFUSED: &str = "The host refused the login. purple cannot type a password \
     here, so a key has to work. Ask the user to check the User and IdentityFile of this host \
     and to run `ssh-add -l` to see which keys their ssh-agent holds. A host that uses the \
     HashiCorp Vault SSH secrets engine needs a valid certificate: `purple vault sign <alias>`.";
/// Goes before the advice when a jump host is the one that failed.
pub const HINT_JUMP_HOST: &str = "This is about the jump host in front of this host, so check \
     the jump host.";
/// Goes behind the advice for a command, which can use ssh by itself.
pub const HINT_NESTED_SSH: &str = "If the command starts ssh itself, this can be about that \
     connection.";
pub const HINT_TOO_MANY_KEYS: &str = "The ssh-agent offered more keys than the host accepts. Ask \
     the user to set IdentityFile and `IdentitiesOnly yes` for this host.";
pub const HINT_HOST_KEY_UNKNOWN: &str = "The host key is not in known_hosts yet. Ask the user to \
     connect once from purple or a terminal and to check the fingerprint. Do not turn the check \
     off.";
pub const HINT_HOST_KEY_CHANGED: &str = "The host key differs from the one in known_hosts. That \
     happens after a reinstall and also when someone intercepts the connection. Ask the user to \
     verify it. Do not remove the old key for them.";
pub const HINT_NAME_UNKNOWN: &str = "The hostname does not resolve. Check the hostname with \
     get_host and ask the user whether a VPN or DNS server is needed.";
pub const HINT_CONNECTION_REFUSED: &str = "The machine answered, but nothing accepts ssh on this \
     port. Check the port with get_host. The ssh server may also be down.";
pub const HINT_UNREACHABLE: &str = "The host did not answer. It may be off, behind a firewall or \
     only reachable over a VPN or a jump host. Ask the user before trying again.";
/// The note beside an exit code 255 without a known connection error.
pub const HINT_NO_EXIT_CODE: &str = "Exit code 255 came without a connection error that purple \
     knows. The command may have returned it, a signal may have ended the command or the \
     connection failed without a message. The command may still run on the host.";

/// The error of a command whose connection dropped, with its output so far.
pub fn connection_lost(stdout: &str, stderr: &str) -> String {
    format!(
        "The connection to the host was lost while the command ran. \
         The output may be partial and the command may still run on the host.{}",
        output_so_far(stdout, stderr)
    )
}

/// The error of a container action whose connection dropped before the
/// action was sent.
pub fn connection_lost_before_action(stdout: &str, stderr: &str) -> String {
    format!(
        "The connection to the host was lost while purple looked for its container \
         runtime, so the container action was not sent.{}",
        output_so_far(stdout, stderr)
    )
}

fn output_so_far(stdout: &str, stderr: &str) -> String {
    let shown = |text: &str| match text.trim_end() {
        "" => "(empty)".to_string(),
        text => text.to_string(),
    };
    format!("\nstdout:\n{}\nstderr:\n{}", shown(stdout), shown(stderr))
}

/// A client made more calls than fit.
pub const RATE_LIMITED: &str = "Too many tool calls in a short time, so purple did not run this \
     one. Wait a second and send the same call again.";

/// The arguments of one call are over the bound.
pub fn arguments_too_large(bytes: usize, max_bytes: usize) -> String {
    format!(
        "purple did not run this. Its arguments hold {bytes} bytes and one \
         call takes {max_bytes} at most. Split the work over smaller calls."
    )
}

/// The error of a host whose connection dropped during the command.
pub const FLEET_CONNECTION_LOST: &str = "The connection to this host was lost while the command \
     ran. Its output so far is left out. The command may still run on the host. Run inspect on \
     this host to read it again.";
/// The error of a host when the system gives no thread to run it.
pub const FLEET_NO_WORKER: &str = "purple could not start a worker for this host.";
/// The error of a host when purple itself failed while it ran the command.
pub const FLEET_HOST_PANICKED: &str = "purple failed while it ran the command on this host.";

pub fn ssh_not_started(error: &impl std::fmt::Display) -> String {
    format!("Failed to spawn ssh: {error}")
}

pub fn ssh_timed_out(secs: u64) -> String {
    format!(
        "SSH command timed out after {secs} seconds. \
         The command may still run on the host."
    )
}

/// The error of a call whose command had not started when the input of the
/// server ended.
pub const SSH_NOT_STARTED_INPUT_ENDED: &str = "The input of purple closed before this command \
     started, so purple did not run it. Keep the input open until the answer is read.";

/// The error for a line that is no request in JSON.
pub const PARSE_ERROR: &str = "Parse error";

/// The error for JSON that is no request, no notification and no response.
pub const INVALID_REQUEST: &str = "Invalid request: not a JSON-RPC 2.0 message with a method, \
     and an id that is text or a number when it has one";

/// The error for an array on a revision without batches.
pub const NOT_ONE_OBJECT: &str = "Invalid request: a line holds one JSON object";

/// The error for a batch without entries.
pub const EMPTY_BATCH: &str = "Invalid request: the batch is empty";

/// The error for an `initialize` between other messages.
pub const INITIALIZE_IN_BATCH: &str = "Invalid request: initialize cannot be part of a batch";

/// A request of the stateless revision lacks a field it has to carry.
pub fn meta_key_missing(key: &str) -> String {
    format!("_meta has no {key}")
}

pub fn meta_key_not_text(key: &str) -> String {
    format!("{key} in _meta must be text")
}

pub fn meta_key_not_an_object(key: &str) -> String {
    format!("{key} in _meta must be an object")
}

pub fn meta_log_level_unknown(key: &str) -> String {
    format!("{key} in _meta is no known log level")
}

pub const TOOLS_LIST_CURSOR: &str = "unknown cursor, the tool list has one page";

pub const ARGUMENTS_NOT_AN_OBJECT: &str = "arguments must be an object";

pub const SUBSCRIPTION_WITHOUT_FILTER: &str = "notifications must be an object";

/// The reason purple gives when it ends a subscription itself.
pub const SUBSCRIPTION_INPUT_ENDED: &str = "The input of purple closed";

pub fn unknown_tool(name: &str) -> String {
    format!("Unknown tool: {name}")
}

/// Why the server ends when its input closed and an answer could not go out.
pub const CLIENT_STOPPED_READING: &str =
    "The input of purple closed and the client stopped reading the answer";

/// The reason purple gives with the cancel of its own question.
pub const QUESTION_TIMED_OUT: &str = "No answer came in time";

pub fn missing_parameter(name: &str) -> String {
    format!("Missing required parameter: {name}")
}

pub const EXPECTED_TEXT: &str = "text";
pub const EXPECTED_COUNT: &str = "a whole number of 0 or more";
pub const EXPECTED_FLAG: &str = "true or false";
pub const EXPECTED_NAMES: &str = "a list of texts";

/// A field of a tool call has another type than its schema names.
pub fn argument_of_wrong_type(field: &str, expected: &str) -> String {
    format!("purple did not run this. {field} must be {expected}.")
}

/// The error for a line the server does not read to its end.
pub fn line_too_long(max_bytes: usize) -> String {
    format!("Invalid request: one line holds more than {max_bytes} bytes")
}

/// The error of a call whose command ran when the input of the server ended.
pub const SSH_STOPPED_INPUT_ENDED: &str = "The input of purple closed while this call ran, \
     so purple stopped ssh. Keep the input open until the answer is read. \
     The command may still run on the host.";

/// A thread that reads what ssh writes ended without a result.
pub const SSH_WAITER_GONE: &str = "ssh waiter thread disconnected";

/// ssh was started, so the command can have begun on the host.
pub fn ssh_not_watched(error: &impl std::fmt::Display) -> String {
    format!(
        "purple could not start a thread to wait for ssh and stopped it: {error}. \
         The command may have started on the host."
    )
}

/// ssh was started, so the command can have begun on the host.
pub fn ssh_wait_failed(error: &impl std::fmt::Display) -> String {
    format!("Failed to wait for ssh: {error}. The command may have started on the host.")
}

pub fn waiting_for_approval(host: &str) -> String {
    format!(
        "purple has not run this on {host}. It waits for the user's approval. \
         Ask the user to press W in purple, or to run `purple mcp approve` \
         in a terminal, then call this tool again with the same arguments."
    )
}

/// The user said no. `host` is empty for a call that names no single host.
pub fn declined(host: &str) -> String {
    if host.is_empty() {
        return "purple did not run this. The user declined it.".to_string();
    }
    format!("purple did not run this on {host}. The user declined it.")
}

/// The client gave up the call while its question was open.
pub fn client_left(host: &str) -> String {
    format!("purple did not run this on {host}. The client ended the call.")
}

/// A server that only reads has no `run_command` to name.
pub fn inspect_refused(tool: &str, verdict: &str, read_only: bool) -> String {
    let otherwise = if read_only {
        ""
    } else {
        " or send it through run_command, which can ask the user first"
    };
    format!(
        "{tool} did not run this. Reason: {verdict}. Rewrite it with \
         reading commands purple knows{otherwise}."
    )
}

pub const FLEET_PICK_ONE: &str = "Give aliases or tag, one of the two.";

pub const FLEET_ALIASES_EMPTY: &str = "aliases must be a list with at least one host alias.";

pub fn fleet_command_too_large(bytes: usize, max_bytes: usize) -> String {
    format!(
        "inspect_hosts did not run this. The command takes {bytes} bytes as JSON and \
         inspect_hosts takes {max_bytes} at most. Shorten it or run it with \
         inspect on one host at a time."
    )
}

pub fn config_not_parsed(error: &impl std::fmt::Display) -> String {
    format!("Failed to parse SSH config: {error}")
}

pub fn fleet_tag_without_hosts(tag: &str) -> String {
    format!(
        "No host carries the tag {tag}. A tag must match exactly. \
         Call list_hosts to see the tags."
    )
}

pub fn fleet_too_many_hosts(count: usize, max: usize) -> String {
    format!(
        "That is {count} hosts. One call takes {max} at most. \
         Split the hosts over more calls."
    )
}

pub fn fleet_rate_limited(count: usize) -> String {
    format!(
        "purple did not run this. {count} hosts do not fit in the calls \
         this client has left right now. Wait a moment or name fewer hosts."
    )
}
