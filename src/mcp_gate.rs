//! Turns an MCP tool call into a verdict the policy can judge.

use std::path::Path;

use hmac::{Hmac, Mac};
use serde_json::Value;
use sha2::Sha256;

use crate::mcp_reads::NotRead;
use crate::messages;
use crate::snippet_impact::{Category, Finding, Severity, analyze_command};
use crate::ssh_config::model::SshConfigFile;

/// How severe a call is plus one line that says why.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Verdict {
    pub(crate) severity: Severity,
    pub(crate) category: Option<Category>,
    pub(crate) text: String,
}

const READ_TOOLS: [&str; 3] = ["list_hosts", "get_host", "list_containers"];
const COMMAND_TOOLS: [&str; 3] = ["run_command", "inspect", "inspect_hosts"];

/// The effects a reason always names: data is deleted or overwritten, or
/// purple does not know the command.
const ALWAYS_NAMED: [Category; 4] = [
    Category::Destructive,
    Category::Irreversible,
    Category::Redirect,
    Category::Unknown,
];

/// How many parts of a command a reason names before it counts the rest.
const REASONS_NAMED: usize = 3;

/// The container actions that take a service down, like `docker stop`.
const CONTAINER_ACTIONS_THAT_STOP: [&str; 2] = ["stop", "restart"];

fn describe(finding: &Finding) -> String {
    use messages::snippet as text;
    // The subject is a part of the command, so the client chose it. Inside
    // a sentence of purple it stays one short piece.
    let subject = &crate::mcp_approvals::quoted_part(&finding.subject);
    match finding.category {
        Category::Destructive => text::impact_destructive(subject),
        Category::Irreversible => text::impact_irreversible(subject),
        Category::Privilege => text::IMPACT_PRIVILEGE.to_string(),
        Category::RemoteExec => text::IMPACT_REMOTE_EXEC.to_string(),
        Category::Service => text::impact_service(subject),
        Category::Availability => text::IMPACT_AVAILABILITY.to_string(),
        Category::Package => text::impact_package(subject),
        Category::Redirect => text::impact_redirect(subject),
        Category::Secrets => text::IMPACT_SECRETS.to_string(),
        Category::Unknown => text::impact_unknown(subject),
    }
}

/// Names one part of a command the read test refused.
fn describe_not_read(reason: &NotRead) -> String {
    use crate::mcp_approvals::quoted_part;
    use messages::ai as text;
    let syntax = match reason {
        NotRead::Command(name) => return text::not_read_command(&quoted_part(name)),
        NotRead::Form(name) => return text::not_read_form(&quoted_part(name)),
        NotRead::Wildcard(name) => return text::not_read_wildcard(&quoted_part(name)),
        NotRead::Fed(name) => return text::not_read_fed(&quoted_part(name)),
        NotRead::History => text::SYNTAX_HISTORY,
        NotRead::NonAscii => text::SYNTAX_NON_ASCII,
        NotRead::LineBreak => text::SYNTAX_LINE_BREAK,
        NotRead::Expansion => text::SYNTAX_EXPANSION,
        NotRead::Backslash => text::SYNTAX_BACKSLASH,
        NotRead::Group => text::SYNTAX_GROUP,
        NotRead::Background => text::SYNTAX_BACKGROUND,
        NotRead::Comment => text::SYNTAX_COMMENT,
        NotRead::Redirect => text::SYNTAX_REDIRECT,
        NotRead::Quote => text::SYNTAX_QUOTE,
        NotRead::Empty => text::SYNTAX_EMPTY,
    };
    text::not_read_syntax(syntax)
}

/// Names one part of a changing command purple cannot place.
fn describe_unplaced(reason: &NotRead) -> String {
    match reason {
        NotRead::Command(name) | NotRead::Form(name) | NotRead::Wildcard(name) => {
            messages::snippet::impact_unknown(&crate::mcp_approvals::quoted_part(name))
        }
        other => describe_not_read(other),
    }
}

/// The verdict for a call. `None` when the tool is unknown or a command
/// tool has no command, so the tool handler reports the bad arguments.
pub(crate) fn verdict_for(tool: &str, args: &Value) -> Option<Verdict> {
    if READ_TOOLS.contains(&tool) {
        return Some(Verdict {
            severity: Severity::ReadOnly,
            category: None,
            text: String::new(),
        });
    }
    if tool == "container_action" {
        let action = args.get("action").and_then(Value::as_str);
        let stops = action.is_some_and(|action| CONTAINER_ACTIONS_THAT_STOP.contains(&action));
        return Some(Verdict {
            severity: if stops {
                Severity::Elevated
            } else {
                Severity::WritesState
            },
            category: Some(Category::Service),
            text: messages::ai::VERDICT_CONTAINER_ACTION.to_string(),
        });
    }
    if !COMMAND_TOOLS.contains(&tool) {
        return None;
    }
    let command = args
        .get("command")
        .and_then(Value::as_str)
        .filter(|command| !command.trim().is_empty())?;
    let impact = analyze_command(command);
    let worst = impact.callouts().first().copied();
    // A command passes as reading only when the strict test agrees.
    if impact.verdict() == Severity::ReadOnly
        && let Err(reasons) = crate::mcp_reads::check(command)
    {
        // A command picks how many parts it has. The reason names the
        // first few and counts the rest.
        let mut named: Vec<String> = reasons
            .iter()
            .take(REASONS_NAMED)
            .map(describe_not_read)
            .collect();
        if reasons.len() > REASONS_NAMED {
            named.push(messages::ai::reasons_more(reasons.len() - REASONS_NAMED));
        }
        let reasons = named;
        return Some(Verdict {
            severity: Severity::WritesState,
            category: Some(Category::Unknown),
            text: messages::ai::not_a_known_read(&reasons),
        });
    }
    let named = impact
        .callouts()
        .into_iter()
        .find(|finding| ALWAYS_NAMED.contains(&finding.category));
    let unplaced = crate::mcp_reads::check(command).err();
    // The reason names the worst part. When another part loses data or is
    // unknown to purple, the reason names that one too.
    let worst_named = worst.is_some_and(|worst| ALWAYS_NAMED.contains(&worst.category));
    // A part a finding already names is placed. It is not named again.
    let has_finding = |reason: &NotRead| match reason {
        NotRead::Command(name) | NotRead::Form(name) | NotRead::Wildcard(name) => {
            impact.findings.iter().any(|finding| {
                finding
                    .subject
                    .strip_prefix(name.as_str())
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with(' '))
            })
        }
        _ => false,
    };
    let second = match (named, &unplaced) {
        _ if worst_named => None,
        (Some(named), _) => Some(describe(named)),
        (None, Some(reasons)) => reasons
            .iter()
            .find(|reason| !has_finding(reason))
            .map(describe_unplaced),
        (None, None) => None,
    };
    let text = match (worst, second) {
        (Some(worst), Some(second)) => messages::ai::two_reasons(&describe(worst), &second),
        (Some(worst), None) => describe(worst),
        (None, second) => second.unwrap_or_default(),
    };
    Some(Verdict {
        severity: impact.verdict(),
        category: worst.map(|f| f.category),
        text,
    })
}

/// The tags a limit is matched on for a host, over every block that carries
/// the alias. `None` when the config or the host is not found.
pub(crate) fn host_tags(
    alias: &str,
    config_path: &Path,
    env: &crate::runtime::env::Env,
) -> Option<crate::mcp_policy::HostTags> {
    if !config_path.exists() {
        return None;
    }
    let config = SshConfigFile::parse_with_env(config_path, env).ok()?;
    crate::mcp_policy::HostTags::of_alias(&config.host_entries(), alias)
}

/// Binds an approval to one exact call. A retry with other arguments gets
/// another value.
pub(crate) fn ask_state(key: &[u8], tool: &str, args: &Value) -> String {
    signed(key, tool, &args.to_string())
}

/// Two parts under one HMAC, as hex.
fn signed(key: &[u8], first: &str, second: &str) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .expect("Hmac::<Sha256>::new_from_slice accepts any key length (RFC 2104)");
    mac.update(first.as_bytes());
    mac.update(b"\n");
    mac.update(second.as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// How long a yes counts after its question. Time to read a command and
/// answer, and short enough that an old yes runs nothing.
pub(crate) const REQUEST_STATE_TTL_SECS: u64 = 600;

/// Stands between the time, the serial and the HMAC of a state.
const STATE_SEPARATOR: char = '.';

/// The `requestState` of question number `serial`, made at `made` in seconds
/// since 1970. `call` is the [`ask_state`] of its call. The serial keeps two
/// questions of one second apart.
pub(crate) fn request_state(key: &[u8], call: &str, made: u64, serial: u64) -> String {
    let question = format!("{made}{STATE_SEPARATOR}{serial}");
    let proof = signed(key, &question, call);
    format!("{question}{STATE_SEPARATOR}{proof}")
}

/// When `state` was made, in seconds since 1970. `None` when it was not made
/// here for `call`.
pub(crate) fn state_made_at(key: &[u8], call: &str, state: &str) -> Option<u64> {
    let (made, rest) = state.split_once(STATE_SEPARATOR)?;
    let (serial, _) = rest.split_once(STATE_SEPARATOR)?;
    let made = made.parse().ok()?;
    let serial = serial.parse().ok()?;
    (state == request_state(key, call, made, serial)).then_some(made)
}

/// True when a state made at `made` is not too old at `now`. One from after
/// `now` is not fresh either, since its age is unknown.
pub(crate) fn state_is_fresh(made: u64, now: u64) -> bool {
    now.checked_sub(made)
        .is_some_and(|age| age <= REQUEST_STATE_TTL_SECS)
}

#[cfg(test)]
#[path = "mcp_gate_tests.rs"]
mod tests;
