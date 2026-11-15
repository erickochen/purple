//! Text for the MCP limits: labels, denials and questions.

pub const LIMIT_READ_ONLY: &str = "Read only";
pub const LIMIT_ASK_ALWAYS: &str = "Ask always";
pub const LIMIT_ASK_IF_RISKY: &str = "Ask if risky";
pub const LIMIT_ASK_IF_DESTRUCTIVE: &str = "Ask if destructive";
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
pub const LIMIT_HINT_ASK_IF_RISKY: &str = "Asks before root, a service stop or data loss.";
pub const LIMIT_HINT_ASK_IF_DESTRUCTIVE: &str = "Asks only before data loss or a reboot.";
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

pub fn approval_title(client: Option<&str>) -> String {
    format!("{} asks", client.unwrap_or(APPROVAL_CLIENT_UNNAMED))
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

pub const CONNECT_TITLE: &str = "Connect an AI client";
pub const CONNECT_NONE_CHECKED: &str = "Check at least one client with Space.";
pub const CONNECTING: &str = "Connecting...";
pub const CONNECT_DONE: &str = "Connecting finished.";
pub const CONNECT_NOT_INSTALLED: &str = "not installed";
pub const CONNECT_EXPLAINER: &str = "Enter connects every checked client. A connected one is \
     set up again. Nothing here disconnects.";
pub const CLIENTS_CONNECTED: &str = "Connected:";

pub fn connect_not_started(error: &str) -> String {
    format!("Connecting could not start: {error}")
}
pub const CONNECT_FAILED_SEE_OVERLAY: &str =
    "A client could not be connected. Press c on the AI tab.";
pub const DEMO_CONNECT_DISABLED: &str = "Demo mode. Connecting is disabled.";
pub const CONNECT_CHECKING: &str = "checking";
pub const FRAGMENT_COPIED: &str = "Copied the config for other clients to the clipboard.";
pub const CLIENTS_NONE: &str = "No client connected";
pub const CLIENTS_CHECKING: &str = "Checking clients";
pub const AI_ACTIVE: &str = "AI active";
pub const AI_PAUSED: &str = "AI paused";

pub fn fragment_copy_failed(error: &str) -> String {
    format!("Could not copy to the clipboard: {error}")
}

pub const DECIDING_TAG_GONE: &str = "The tag that decided has no limit of its own by now.";
pub const DETAIL_TITLE: &str = "Call";
pub const DETAIL_NONE: &str = "(none)";
pub const DETAIL_ALL_OTHER_HOSTS: &str = "none, the limit for all other hosts decided";
pub const DETAIL_LABEL_HOST: &str = "Host";
pub const DETAIL_LABEL_CLIENT: &str = "Client";
pub const DETAIL_LABEL_TIME: &str = "Time";
pub const DETAIL_LABEL_RESULT: &str = "Result";
pub const DETAIL_LABEL_EFFECT: &str = "Effect";
pub const DETAIL_LABEL_LIMIT: &str = "Limit";
pub const DETAIL_LABEL_TAG: &str = "Tag";

pub const ACTIVITY_HEADER_AGE: &str = "AGE";
pub const ACTIVITY_HEADER_HOST: &str = "HOST";
pub const ACTIVITY_HEADER_COMMAND: &str = "COMMAND";
pub const ACTIVITY_HEADER_RESULT: &str = "RESULT";

/// What happened to a call, as the activity list shows it. `decision` is the
/// word the audit log holds. A word this version does not know is shown as
/// it is.
pub fn decision_words(decision: &str) -> &str {
    match decision {
        "denied" => "blocked",
        other => other,
    }
}

/// Why a call ended as it did, in words. `None` when the reason says no
/// more than the result beside it.
pub fn reason_words(reason: &str) -> Option<&str> {
    Some(match reason {
        "declined" | "paused" => return None,
        "read-only limit" => "the limit is Read only",
        "read-only mode" => "purple runs in read-only mode",
        "cannot ask" => "the client cannot ask",
        "not read-only" => "inspect only reads",
        "policy unreadable" => "the limits file cannot be read",
        "client left" => "the client left",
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

pub const ACTIVITY_TITLE_ALL: &str = "Activity";
pub const ACTIVITY_EMPTY: &str = "No calls yet. Try asking your AI client:";
pub const ACTIVITY_EXAMPLES: [&str; 3] = [
    "Which of my hosts is low on disk space?",
    "What changed on web-1 in the last hour?",
    "Is nginx running everywhere it should?",
];

pub fn activity_title(tag: &str) -> String {
    format!("Activity: {tag}")
}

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
pub const SYNTAX_HISTORY: &str = "a ! or ^ outside single quotes";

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

pub fn waiting_for_approval(host: &str) -> String {
    format!(
        "purple has not run this on {host}. It waits for the user's approval. \
         Ask the user to run `purple mcp approve` in a terminal, then call \
         this tool again with the same arguments."
    )
}

pub fn declined(host: &str) -> String {
    format!("purple did not run this on {host}. You declined it.")
}

pub fn inspect_refused(verdict: &str) -> String {
    format!(
        "inspect only runs commands that read. Reason: {verdict}. \
         Rewrite it as a plain read, or use run_command when it has to \
         change the host."
    )
}
