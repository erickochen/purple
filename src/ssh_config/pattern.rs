//! OpenSSH host-pattern matching.
//!
//! Implements `Host` keyword wildcard semantics: `*`, `?` and `!pattern`
//! negation. Brackets are plain characters, as in OpenSSH.
//! All functions here are pure and own no state.

/// Is this a pattern line and not one concrete host? A bracket counts too,
/// although it matches as a plain character.
pub fn is_host_pattern(pattern: &str) -> bool {
    pattern.contains('*')
        || pattern.contains('?')
        || pattern.contains('[')
        || pattern.starts_with('!')
        || pattern.contains(' ')
        || pattern.contains('\t')
}

/// The patterns on a `Host` line. OpenSSH separates them with spaces and
/// tabs only, so any other whitespace stays inside a pattern. A space or tab
/// inside single or double quotes does not separate.
pub fn host_pattern_tokens(host_pattern: &str) -> impl Iterator<Item = &str> {
    let mut open: Option<char> = None;
    host_pattern
        .split(move |c: char| {
            match open {
                Some(quote) if c == quote => open = None,
                None if c == '"' || c == '\'' => open = Some(c),
                _ => {}
            }
            open.is_none() && (c == ' ' || c == '\t')
        })
        .filter(|token| !token.is_empty())
}

/// Match a text string against an SSH host pattern.
/// Supports `*` (any sequence), `?` (single char) and `!pattern` (negation).
/// Brackets match themselves.
pub fn ssh_pattern_match(pattern: &str, text: &str) -> bool {
    if let Some(rest) = pattern.strip_prefix('!') {
        return !match_glob(rest, text);
    }
    match_glob(pattern, text)
}

/// Core matcher without negation prefix handling.
/// Empty text only matches empty pattern.
fn match_glob(pattern: &str, text: &str) -> bool {
    if text.is_empty() {
        return pattern.is_empty();
    }
    if pattern.is_empty() {
        return false;
    }
    wildcard_match(pattern, text)
}

/// A Host pattern token without its quotes. OpenSSH reads `Host "alpha"`,
/// `Host 'alpha'` and `Host al"ph"a` all as `alpha`. A quote of one kind is
/// plain text inside quotes of the other kind.
pub fn unquote_pattern_token(token: &str) -> std::borrow::Cow<'_, str> {
    if !token.contains(['"', '\'']) {
        return std::borrow::Cow::Borrowed(token);
    }
    let mut plain = String::with_capacity(token.len());
    let mut open: Option<char> = None;
    for c in token.chars() {
        match open {
            Some(quote) if c == quote => open = None,
            None if c == '"' || c == '\'' => open = Some(c),
            _ => plain.push(c),
        }
    }
    std::borrow::Cow::Owned(plain)
}

/// Check whether a `Host` pattern matches a given alias.
/// OpenSSH `Host` keyword matches only against the target alias typed on the
/// command line, never against the resolved HostName.
pub fn host_pattern_matches(host_pattern: &str, alias: &str) -> bool {
    let patterns: Vec<&str> = host_pattern_tokens(host_pattern).collect();
    if patterns.is_empty() {
        return false;
    }

    let mut any_positive_match = false;
    for pat in &patterns {
        let pat = unquote_pattern_token(pat);
        if let Some(neg) = pat.strip_prefix('!') {
            if match_glob(neg, alias) {
                return false;
            }
        } else if ssh_pattern_match(&pat, alias) {
            any_positive_match = true;
        }
    }

    any_positive_match
}

/// Match `text` against a comma-separated pattern list, the form `Match`
/// criteria use. A matching `!` entry excludes, otherwise one hit is enough.
/// Only `*` and `?` are wildcards here, as in OpenSSH. `fold_case` compares
/// ASCII case-insensitively, which ssh does for host names.
pub fn pattern_list_matches(list: &str, text: &str, fold_case: bool) -> bool {
    let text = if fold_case {
        text.to_ascii_lowercase()
    } else {
        text.to_string()
    };
    let mut any_positive = false;
    for pat in list.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let pat = if fold_case {
            pat.to_ascii_lowercase()
        } else {
            pat.to_string()
        };
        if let Some(neg) = pat.strip_prefix('!') {
            if wildcard_match(neg, &text) {
                return false;
            }
        } else if wildcard_match(&pat, &text) {
            any_positive = true;
        }
    }
    any_positive
}

/// `*` and `?` matching with star backtracking. Brackets match themselves.
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let pat: Vec<char> = pattern.chars().collect();
    let txt: Vec<char> = text.chars().collect();
    let (mut pi, mut ti) = (0, 0);
    let mut star: Option<(usize, usize)> = None;
    while ti < txt.len() {
        if pi < pat.len() && pat[pi] == '*' {
            star = Some((pi, ti));
            pi += 1;
        } else if pi < pat.len() && (pat[pi] == '?' || pat[pi] == txt[ti]) {
            pi += 1;
            ti += 1;
        } else if let Some((spi, sti)) = star {
            pi = spi + 1;
            ti = sti + 1;
            star = Some((spi, sti + 1));
        } else {
            return false;
        }
    }
    pat[pi..].iter().all(|&c| c == '*')
}

/// Returns true if any hop in a (possibly comma-separated) ProxyJump value
/// matches the given alias. Strips optional `user@` prefix and `:port`
/// suffix from each hop before comparing. Handles IPv6 bracket notation
/// `[addr]:port`. Used to detect self-referencing loops.
pub fn proxy_jump_contains_self(proxy_jump: &str, alias: &str) -> bool {
    proxy_jump.split(',').any(|hop| {
        let h = hop.trim();
        // Strip optional user@ prefix (take everything after the first @).
        let h = h.split_once('@').map_or(h, |(_, host)| host);
        // Strip optional :port suffix. Handle [IPv6]:port bracket notation.
        let h = if let Some(bracketed) = h.strip_prefix('[') {
            bracketed.split_once(']').map_or(h, |(host, _)| host)
        } else {
            h.rsplit_once(':').map_or(h, |(host, _)| host)
        };
        h == alias
    })
}

/// Fill the fields that are still empty from one source, first match wins.
/// A self-referencing ProxyJump is assigned on purpose so the UI can warn.
pub(super) fn apply_first_match_values(
    proxy_jump: &mut String,
    user: &mut String,
    identity_file: &mut String,
    src_proxy_jump: &str,
    src_user: &str,
    src_identity_file: &str,
) {
    if proxy_jump.is_empty() && !src_proxy_jump.is_empty() {
        src_proxy_jump.clone_into(proxy_jump);
    }
    if user.is_empty() && !src_user.is_empty() {
        src_user.clone_into(user);
    }
    if identity_file.is_empty() && !src_identity_file.is_empty() {
        src_identity_file.clone_into(identity_file);
    }
}
