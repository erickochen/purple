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

/// Names what set the limit: a tag or the default.
fn scope(tag: Option<&str>) -> String {
    match tag {
        Some(tag) => format!("Tag {tag}"),
        None => "The default limit".to_string(),
    }
}

pub fn denied_read_only(host: &str, verdict: &str, tag: Option<&str>) -> String {
    format!(
        "purple did not run this on {host}. Verdict: {verdict}. \
         {} is set to {}. Change the limit in the AI tab of purple.",
        scope(tag),
        LIMIT_READ_ONLY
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
        "purple did not run this on {host}. Verdict: {verdict}. \
         {} is set to {limit}. \
         That needs your approval and this client cannot ask for it. \
         Raise the limit in the AI tab of purple.",
        scope(tag)
    )
}

pub fn ask_prompt(
    host: &str,
    subject: &str,
    verdict: &str,
    tag: Option<&str>,
    limit: &str,
) -> String {
    format!(
        "Run this on {host}?\n\n{subject}\n\n\
         Verdict: {verdict}. {} is set to {limit}.",
        scope(tag)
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
        "inspect only runs commands that read. Verdict: {verdict}. \
         Rewrite it as a plain read, or use run_command when it has to \
         change the host."
    )
}
