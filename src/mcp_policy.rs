//! Limits for the MCP server: one limit per tag.

use std::collections::BTreeMap;
use std::path::Path;

use log::{debug, warn};

use crate::messages;
use crate::snippet_impact::Severity;

/// How far a client goes on a host without a question. Ordered from
/// strictest to loosest. Each name says when purple asks.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Limit {
    /// Reading runs. A change is denied.
    ReadOnly,
    /// Every change asks.
    AskAlways,
    /// Everything runs.
    NeverAsk,
}

impl Limit {
    pub const ALL: [Limit; 3] = [Limit::ReadOnly, Limit::AskAlways, Limit::NeverAsk];

    /// The value written to the policy file.
    pub fn as_str(self) -> &'static str {
        match self {
            Limit::ReadOnly => "read-only",
            Limit::AskAlways => "ask-always",
            Limit::NeverAsk => "never-ask",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        Limit::ALL.into_iter().find(|s| s.as_str() == value)
    }

    /// The label shown to the user.
    pub fn label(self) -> &'static str {
        match self {
            Limit::ReadOnly => messages::ai::LIMIT_READ_ONLY,
            Limit::AskAlways => messages::ai::LIMIT_ASK_ALWAYS,
            Limit::NeverAsk => messages::ai::LIMIT_NEVER_ASK,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DenyReason {
    /// The limit of the host is read only.
    ReadOnlyLimit,
    Paused,
    ReadOnlyFlag,
    CannotAsk,
}

impl DenyReason {
    /// The value of the `reason` field in the audit log.
    pub fn as_str(self) -> &'static str {
        match self {
            DenyReason::ReadOnlyLimit => "read-only limit",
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
    pub default: Limit,
    pub paused: bool,
    pub log_commands: bool,
    pub tags: BTreeMap<String, Limit>,
}

impl Default for Policy {
    fn default() -> Self {
        Self {
            default: Limit::AskAlways,
            paused: false,
            log_commands: true,
            tags: BTreeMap::new(),
        }
    }
}

impl Policy {
    /// The limit for a host plus the tag that set it. `None` means the
    /// default limit applied.
    pub fn limit_for(&self, host_tags: &[String]) -> (Limit, Option<String>) {
        let mut best: Option<(Limit, &String)> = None;
        for tag in host_tags {
            let Some(limit) = self.tags.get(tag) else {
                continue;
            };
            let stricter = match best {
                Some((current, _)) => *limit < current,
                None => true,
            };
            if stricter {
                best = Some((*limit, tag));
            }
        }
        match best {
            Some((limit, tag)) => (limit, Some(tag.clone())),
            None => (self.default, None),
        }
    }

    /// The limit for one host. A possible tag counts only when it makes the
    /// limit stricter, so a block purple cannot decide never loosens one.
    pub fn limit_for_host(&self, tags: &HostTags) -> (Limit, Option<String>) {
        let (mut limit, mut by) = self.limit_for(&tags.certain);
        for tag in &tags.possible {
            if let Some(found) = self.tags.get(tag)
                && *found < limit
            {
                limit = *found;
                by = Some(tag.clone());
            }
        }
        (limit, by)
    }
}

/// The tags a limit is matched on for one host.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostTags {
    /// Own tags, provider tags and tags from blocks that apply.
    pub certain: Vec<String>,
    /// Tags from Match blocks that may apply.
    pub possible: Vec<String>,
}

impl HostTags {
    /// The tags of every block that carries `alias`, joined. ssh merges
    /// those blocks, so a tag on any of them counts. `None` without such a
    /// block.
    pub fn of_alias<'a>(
        entries: impl IntoIterator<Item = &'a crate::ssh_config::model::HostEntry>,
        alias: &str,
    ) -> Option<Self> {
        let mut found = false;
        let mut tags = Self::default();
        // ssh reads `Host "web"` as the block of `web`, quotes removed. A
        // name passed with quotes is the name of no host.
        let named =
            |written: &str| crate::ssh_config::pattern::unquote_pattern_token(written) == alias;
        for entry in entries.into_iter().filter(|e| named(&e.alias)) {
            found = true;
            for tag in entry.limit_tags() {
                if !tags.certain.contains(&tag) {
                    tags.certain.push(tag);
                }
            }
            for tag in &entry.possible_tags {
                if !tags.possible.contains(tag) {
                    tags.possible.push(tag.clone());
                }
            }
        }
        tags.possible.retain(|tag| !tags.certain.contains(tag));
        found.then_some(tags)
    }

    /// True when the host carries or may carry `tag`.
    pub fn carries(&self, tag: &str) -> bool {
        self.certain
            .iter()
            .chain(self.possible.iter())
            .any(|own| own == tag)
    }
}

/// What happens to a call of `severity` on a host with `limit`. A read
/// always runs. How severe a change is plays no part: the limit decides.
pub fn decide(
    limit: Limit,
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
    match limit {
        Limit::NeverAsk => Outcome::Run,
        Limit::ReadOnly => Outcome::Deny(DenyReason::ReadOnlyLimit),
        Limit::AskAlways if client_can_ask => Outcome::Ask,
        Limit::AskAlways => Outcome::Deny(DenyReason::CannotAsk),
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

fn limit_value(token: &Token, line: usize) -> Result<Limit, String> {
    match token {
        Token::Str(text) => Limit::parse(text).ok_or_else(|| format!("line {line}: unknown limit")),
        Token::Bare(_) => Err(format!("line {line}: limit must be quoted")),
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
            // A tag listed twice keeps its strictest limit.
            let limit = limit_value(&token, number)?;
            policy
                .tags
                .entry(key)
                .and_modify(|current| *current = limit.min(*current))
                .or_insert(limit);
            continue;
        }
        match key.as_str() {
            "default" if seen_default => {
                policy.default = limit_value(&token, number)?.min(policy.default);
            }
            "default" => {
                policy.default = limit_value(&token, number)?;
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
        for (tag, limit) in &policy.tags {
            out.push_str(&format!("{} = {}\n", quote(tag), quote(limit.as_str())));
        }
    }
    out
}

impl Loaded {
    /// The policy for a file that cannot be used: every host is read only.
    fn read_only() -> Self {
        Self {
            policy: Policy {
                default: Limit::ReadOnly,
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
            return Loaded::read_only();
        }
    };
    match parse(&content) {
        Ok(policy) => Loaded {
            policy,
            unreadable: false,
        },
        Err(e) => {
            warn!("[config] MCP policy {} not parsed: {e}", path.display());
            Loaded::read_only()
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
