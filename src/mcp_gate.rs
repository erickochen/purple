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
const COMMAND_TOOLS: [&str; 2] = ["run_command", "inspect"];

fn describe(finding: &Finding) -> String {
    use messages::snippet as text;
    match finding.category {
        Category::Destructive => text::impact_destructive(&finding.subject),
        Category::Irreversible => text::impact_irreversible(&finding.subject),
        Category::Privilege => text::IMPACT_PRIVILEGE.to_string(),
        Category::RemoteExec => text::IMPACT_REMOTE_EXEC.to_string(),
        Category::Service => text::impact_service(&finding.subject),
        Category::Availability => text::IMPACT_AVAILABILITY.to_string(),
        Category::Package => text::impact_package(&finding.subject),
        Category::Redirect => text::impact_redirect(&finding.subject),
        Category::Secrets => text::IMPACT_SECRETS.to_string(),
        Category::Unknown => text::impact_unknown(&finding.subject),
    }
}

/// Names one part of a command the read test refused.
fn describe_not_read(reason: &NotRead) -> String {
    use messages::ai as text;
    let syntax = match reason {
        NotRead::Command(name) => return text::not_read_command(name),
        NotRead::Form(name) => return text::not_read_form(name),
        NotRead::Wildcard(name) => return text::not_read_wildcard(name),
        NotRead::History => text::SYNTAX_HISTORY,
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
        return Some(Verdict {
            severity: Severity::WritesState,
            category: Some(Category::Service),
            text: messages::ai::VERDICT_CONTAINER_ACTION.to_string(),
        });
    }
    if !COMMAND_TOOLS.contains(&tool) {
        return None;
    }
    let command = args.get("command").and_then(Value::as_str)?;
    let impact = analyze_command(command);
    let worst = impact.callouts().first().copied();
    // A command passes as reading only when the strict test agrees.
    if impact.verdict() == Severity::ReadOnly
        && let Err(reasons) = crate::mcp_reads::check(command)
    {
        let reasons: Vec<String> = reasons.iter().map(describe_not_read).collect();
        return Some(Verdict {
            severity: Severity::WritesState,
            category: Some(Category::Unknown),
            text: messages::ai::not_a_known_read(&reasons),
        });
    }
    Some(Verdict {
        severity: impact.verdict(),
        category: worst.map(|f| f.category),
        text: worst.map(describe).unwrap_or_default(),
    })
}

/// The user tags plus the provider tags of a host. `None` when the config
/// or the host is not found.
pub(crate) fn host_tags(
    alias: &str,
    config_path: &Path,
    env: &crate::runtime::env::Env,
) -> Option<Vec<String>> {
    if !config_path.exists() {
        return None;
    }
    let config = SshConfigFile::parse_with_env(config_path, env).ok()?;
    let entries = config.host_entries();
    let entry = entries.iter().find(|e| e.alias == alias)?;
    let mut tags = entry.tags.clone();
    tags.extend(entry.provider_tags.iter().cloned());
    Some(tags)
}

/// Binds an approval to one exact call. A retry with other arguments gets
/// another value.
pub(crate) fn ask_state(key: &[u8], tool: &str, args: &Value) -> String {
    let mut mac = Hmac::<Sha256>::new_from_slice(key)
        .expect("Hmac::<Sha256>::new_from_slice accepts any key length (RFC 2104)");
    mac.update(tool.as_bytes());
    mac.update(b"\n");
    mac.update(args.to_string().as_bytes());
    mac.finalize()
        .into_bytes()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

#[cfg(test)]
#[path = "mcp_gate_tests.rs"]
mod tests;
