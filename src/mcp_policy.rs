//! Limits for the MCP server: one stand per tag.

use std::collections::BTreeMap;
use std::path::Path;

use log::{debug, warn};

use crate::messages;
use crate::snippet_impact::Severity;

/// How far a client goes on a host without a question. Ordered from
/// strictest to loosest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Stand {
    Locked,
    Look,
    Change,
    Sudo,
    All,
}

impl Stand {
    pub const ALL: [Stand; 5] = [
        Stand::Locked,
        Stand::Look,
        Stand::Change,
        Stand::Sudo,
        Stand::All,
    ];

    /// The value written to the policy file.
    pub fn as_str(self) -> &'static str {
        match self {
            Stand::Locked => "locked",
            Stand::Look => "look",
            Stand::Change => "change",
            Stand::Sudo => "sudo",
            Stand::All => "all",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Stand::ALL.into_iter().find(|s| s.as_str() == value)
    }

    /// The label shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Stand::Locked => messages::ai::STAND_LOCKED,
            Stand::Look => messages::ai::STAND_LOOK,
            Stand::Change => messages::ai::STAND_CHANGE,
            Stand::Sudo => messages::ai::STAND_SUDO,
            Stand::All => messages::ai::STAND_ALL,
        }
    }

    /// The highest severity that runs without a question.
    pub fn free_up_to(self) -> Severity {
        match self {
            Stand::Locked | Stand::Look => Severity::ReadOnly,
            Stand::Change => Severity::WritesState,
            Stand::Sudo => Severity::Elevated,
            Stand::All => Severity::Critical,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    Locked,
    Paused,
    ReadOnlyFlag,
    CannotAsk,
}

impl DenyReason {
    /// The value of the `reason` field in the audit log.
    pub fn as_str(self) -> &'static str {
        match self {
            DenyReason::Locked => "locked",
            DenyReason::Paused => "paused",
            DenyReason::ReadOnlyFlag => "read-only mode",
            DenyReason::CannotAsk => "cannot ask",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Run,
    Ask,
    Deny(DenyReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Policy {
    pub default: Stand,
    pub paused: bool,
    pub log_commands: bool,
    pub tags: BTreeMap<String, Stand>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            default: Stand::Look,
            paused: false,
            log_commands: true,
            tags: BTreeMap::new(),
        }
    }
}

impl Policy {
    /// The stand for a host plus the tag that set it. `None` means the
    /// default stand applied.
    pub fn stand_for(&self, host_tags: &[String]) -> (Stand, Option<String>) {
        let mut best: Option<(Stand, &String)> = None;
        for tag in host_tags {
            let Some(stand) = self.tags.get(tag) else {
                continue;
            };
            let stricter = match best {
                Some((current, _)) => *stand < current,
                None => true,
            };
            if stricter {
                best = Some((*stand, tag));
            }
        }
        match best {
            Some((stand, tag)) => (stand, Some(tag.clone())),
            None => (self.default, None),
        }
    }
}

/// What happens to a call of `severity` on a host with `stand`.
pub fn decide(
    stand: Stand,
    severity: Severity,
    paused: bool,
    read_only_flag: bool,
    client_can_ask: bool,
) -> Outcome {
    if severity == Severity::ReadOnly {
        return Outcome::Run;
    }
    if read_only_flag {
        return Outcome::Deny(DenyReason::ReadOnlyFlag);
    }
    if paused {
        return Outcome::Deny(DenyReason::Paused);
    }
    if severity <= stand.free_up_to() {
        return Outcome::Run;
    }
    if stand == Stand::Locked {
        return Outcome::Deny(DenyReason::Locked);
    }
    if client_can_ask {
        Outcome::Ask
    } else {
        Outcome::Deny(DenyReason::CannotAsk)
    }
}

const FILE_HEADER: &str = "# Managed by purple. Edit in the AI tab.";
const TAGS_SECTION: &str = "[tags]";

/// A policy as read from disk. `unreadable` is true when the file exists
/// but could not be used, so the defaults apply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    pub policy: Policy,
    pub unreadable: bool,
}

enum Token {
    Str(String),
    Bare(String),
}

/// Reads up to the closing quote. Returns the unescaped text and the rest.
fn read_quoted(input: &str) -> Option<(String, &str)> {
    let mut out = String::new();
    let mut chars = input.char_indices();
    while let Some((i, c)) = chars.next() {
        match c {
            '"' => return Some((out, &input[i + 1..])),
            '\\' => match chars.next()?.1 {
                '"' => out.push('"'),
                '\\' => out.push('\\'),
                _ => return None,
            },
            _ => out.push(c),
        }
    }
    None
}

fn split_pair(line: &str) -> Option<(String, Token)> {
    let (key, rest) = if let Some(after) = line.strip_prefix('"') {
        read_quoted(after)?
    } else {
        let eq = line.find('=')?;
        (line[..eq].trim().to_string(), &line[eq..])
    };
    if key.is_empty() {
        return None;
    }
    let rest = rest.trim_start().strip_prefix('=')?.trim();
    if let Some(after) = rest.strip_prefix('"') {
        let (text, tail) = read_quoted(after)?;
        let tail = tail.trim();
        if !tail.is_empty() && !tail.starts_with('#') {
            return None;
        }
        return Some((key, Token::Str(text)));
    }
    let bare = rest.split('#').next().unwrap_or_default().trim();
    if bare.is_empty() {
        return None;
    }
    Some((key, Token::Bare(bare.to_string())))
}

fn stand_value(token: &Token, line: usize) -> Result<Stand, String> {
    match token {
        Token::Str(text) => Stand::parse(text).ok_or_else(|| format!("line {line}: unknown stand")),
        Token::Bare(_) => Err(format!("line {line}: stand must be quoted")),
    }
}

fn bool_value(token: &Token, line: usize) -> Result<bool, String> {
    match token {
        Token::Bare(text) if text == "true" => Ok(true),
        Token::Bare(text) if text == "false" => Ok(false),
        _ => Err(format!("line {line}: expected true or false")),
    }
}

pub fn parse(content: &str) -> Result<Policy, String> {
    let mut policy = Policy::default();
    let mut in_tags = false;
    let mut seen_default = false;
    for (index, raw) in content.lines().enumerate() {
        let number = index + 1;
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if line == TAGS_SECTION {
            in_tags = true;
            continue;
        }
        if line.starts_with('[') {
            return Err(format!("line {number}: unknown section"));
        }
        let (key, token) =
            split_pair(line).ok_or_else(|| format!("line {number}: expected key = value"))?;
        if in_tags {
            // A tag listed twice keeps its strictest stand.
            let stand = stand_value(&token, number)?;
            policy
                .tags
                .entry(key)
                .and_modify(|current| *current = stand.min(*current))
                .or_insert(stand);
            continue;
        }
        match key.as_str() {
            "default" if seen_default => {
                policy.default = stand_value(&token, number)?.min(policy.default);
            }
            "default" => {
                policy.default = stand_value(&token, number)?;
                seen_default = true;
            }
            // Listed twice, one `true` is enough to pause.
            "paused" => policy.paused |= bool_value(&token, number)?,
            "log_commands" => policy.log_commands = bool_value(&token, number)?,
            _ => return Err(format!("line {number}: unknown key")),
        }
    }
    Ok(policy)
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

pub fn serialize(policy: &Policy) -> String {
    let mut out = String::new();
    out.push_str(FILE_HEADER);
    out.push('\n');
    out.push_str(&format!("default = {}\n", quote(policy.default.as_str())));
    out.push_str(&format!("paused = {}\n", policy.paused));
    out.push_str(&format!("log_commands = {}\n", policy.log_commands));
    if !policy.tags.is_empty() {
        out.push('\n');
        out.push_str(TAGS_SECTION);
        out.push('\n');
        for (tag, stand) in &policy.tags {
            out.push_str(&format!("{} = {}\n", quote(tag), quote(stand.as_str())));
        }
    }
    out
}

impl Loaded {
    /// The policy for a file that cannot be used: every host is locked.
    fn locked() -> Self {
        Self {
            policy: Policy {
                default: Stand::Locked,
                ..Policy::default()
            },
            unreadable: true,
        }
    }
}

/// Reads the policy. A missing file is the default policy. A file that
/// cannot be used locks every host and is flagged as unreadable.
pub fn load(path: &Path) -> Loaded {
    let content = match std::fs::read_to_string(path) {
        Ok(content) => content,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return Loaded {
                policy: Policy::default(),
                unreadable: false,
            };
        }
        Err(e) => {
            warn!("[config] MCP policy {} not read: {e}", path.display());
            return Loaded::locked();
        }
    };
    match parse(&content) {
        Ok(policy) => Loaded {
            policy,
            unreadable: false,
        },
        Err(e) => {
            warn!("[config] MCP policy {} not parsed: {e}", path.display());
            Loaded::locked()
        }
    }
}

pub fn save(path: &Path, policy: &Policy) -> std::io::Result<()> {
    let result = crate::fs_util::atomic_write(path, serialize(policy).as_bytes());
    match &result {
        Ok(()) => debug!(
            "[purple] MCP policy saved: default={} paused={} log_commands={} tags={}",
            policy.default.as_str(),
            policy.paused,
            policy.log_commands,
            policy.tags.len()
        ),
        Err(e) => warn!("[config] MCP policy {} not saved: {e}", path.display()),
    }
    result
}

#[cfg(test)]
#[path = "mcp_policy_tests.rs"]
mod tests;
