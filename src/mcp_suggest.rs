//! Finds the host names closest to a name that is not in the config, so a
//! client that mistyped an alias can correct itself.

use std::net::IpAddr;

/// How many names come back.
pub(crate) const CLOSEST_MAX: usize = 3;

/// A longer name is not compared. No alias is this long, and the
/// comparison below costs more with every character.
const NAME_MAX_CHARS: usize = 128;

/// A name shorter than this only counts as part of another name when the
/// two are equal. One or two characters sit inside almost every name.
const PART_MIN_CHARS: usize = 3;

/// Names shorter than this must be equal: one edit would be half the name.
const EDIT_MIN_CHARS: usize = 3;
/// Names up to this length may differ by one edit.
const ONE_EDIT_CHARS: usize = 5;
/// Longer names may differ by this many edits at least.
const EDITS_MIN: usize = 2;
/// One more edit is allowed for every this many characters.
const CHARS_PER_EDIT: usize = 4;
/// The most edits any name may differ by.
const EDITS_MAX: usize = 4;

/// The edits a name of `chars` characters may be away from a host name.
fn edits_allowed(chars: usize) -> usize {
    if chars < EDIT_MIN_CHARS {
        return 0;
    }
    if chars <= ONE_EDIT_CHARS {
        return 1;
    }
    (chars / CHARS_PER_EDIT).clamp(EDITS_MIN, EDITS_MAX)
}

/// The edits that turn `a` into `b`. One edit adds a character, drops one,
/// replaces one or swaps two that sit next to each other.
fn edit_distance(a: &[char], b: &[char]) -> usize {
    let mut before: Vec<usize> = vec![0; b.len() + 1];
    let mut above: Vec<usize> = (0..=b.len()).collect();
    let mut row: Vec<usize> = vec![0; b.len() + 1];
    for i in 1..=a.len() {
        row[0] = i;
        for j in 1..=b.len() {
            let replace = above[j - 1] + usize::from(a[i - 1] != b[j - 1]);
            row[j] = replace.min(above[j] + 1).min(row[j - 1] + 1);
            if i > 1 && j > 1 && a[i - 1] == b[j - 2] && a[i - 2] == b[j - 1] {
                row[j] = row[j].min(before[j - 2] + 1);
            }
        }
        std::mem::swap(&mut before, &mut above);
        std::mem::swap(&mut above, &mut row);
    }
    above[b.len()]
}

/// What kind of name the client asked for.
enum Wanted {
    /// An address. It only matches a host with that same address, since
    /// one digit off is another machine.
    Address(IpAddr),
    /// Digits and dots that are no address, such as the start of one. It
    /// matches the addresses that start with it.
    Numbers,
    Name,
}

/// How close a host name is: its rank, then how much the two names differ
/// in length. Lower is closer. An equal name has rank 0, a name one edit
/// off or one that holds the other has rank 1.
type Closeness = (usize, usize);

const EQUAL: Closeness = (0, 0);
/// The rank of a name that holds the other one.
const HOLDS_RANK: usize = 1;

/// The part of a name before its first dot, with the rest.
fn label(name: &[char]) -> (&[char], &[char]) {
    let dot = name.iter().position(|c| *c == '.').unwrap_or(name.len());
    name.split_at(dot)
}

/// True when `part` opens or closes `whole` as a word of its own: the
/// character next to it is no letter and no digit.
fn is_word_at_an_end(whole: &[char], part: &[char]) -> bool {
    let rest = whole.len() - part.len();
    let opens = whole.starts_with(part) && !whole[part.len()].is_alphanumeric();
    let closes = whole.ends_with(part) && !whole[rest - 1].is_alphanumeric();
    opens || closes
}

/// How close `name` is to `wanted`, or `None` when the two are not close.
/// Both are lowercase.
fn closeness(wanted: &[char], kind: &Wanted, name: &str) -> Option<Closeness> {
    let lower: Vec<char> = name.to_lowercase().chars().collect();
    let name = lower.as_slice();
    if name.len() > NAME_MAX_CHARS {
        return None;
    }
    if wanted == name {
        return Some(EQUAL);
    }
    match kind {
        Wanted::Address(address) => {
            let text: String = name.iter().collect();
            (text.parse::<IpAddr>().ok()? == *address).then_some(EQUAL)
        }
        Wanted::Numbers => {
            let starts = wanted.len() >= PART_MIN_CHARS && name.starts_with(wanted);
            starts.then(|| (HOLDS_RANK, name.len() - wanted.len()))
        }
        Wanted::Name => {
            if wanted.len() >= PART_MIN_CHARS
                && wanted.len() < name.len()
                && name.windows(wanted.len()).any(|w| w == wanted)
            {
                return Some((HOLDS_RANK, name.len() - wanted.len()));
            }
            if name.len() >= PART_MIN_CHARS
                && name.len() < wanted.len()
                && is_word_at_an_end(wanted, name)
            {
                return Some((HOLDS_RANK, wanted.len() - name.len()));
            }
            // Only the part before the first dot may differ, so a shared
            // domain does not make two hosts look alike.
            let (wanted_label, wanted_rest) = label(wanted);
            let (name_label, name_rest) = label(name);
            if wanted_rest != name_rest {
                return None;
            }
            let edits = edit_distance(wanted_label, name_label);
            let shorter = wanted_label.len().min(name_label.len());
            (edits <= edits_allowed(shorter)).then_some((edits, 0))
        }
    }
}

/// The aliases closest to `wanted`, nearest first. Each host is one alias
/// with the names it answers to. Hosts equally close keep their order.
pub(crate) fn closest<'a>(
    wanted: &str,
    hosts: impl IntoIterator<Item = (&'a str, [&'a str; 2])>,
) -> Vec<String> {
    let kind = match wanted.parse::<IpAddr>() {
        Ok(address) => Wanted::Address(address),
        Err(_) if wanted.chars().all(|c| c.is_ascii_digit() || c == '.') => Wanted::Numbers,
        Err(_) => Wanted::Name,
    };
    let wanted: Vec<char> = wanted.to_lowercase().chars().collect();
    if wanted.is_empty() || wanted.len() > NAME_MAX_CHARS {
        return Vec::new();
    }
    let mut found: Vec<(Closeness, &str)> = Vec::new();
    for (alias, names) in hosts {
        let nearest = names
            .iter()
            .filter_map(|n| closeness(&wanted, &kind, n))
            .min();
        // An alias in several blocks counts once.
        if let Some(nearest) = nearest
            && !found.iter().any(|(_, known)| *known == alias)
        {
            found.push((nearest, alias));
        }
    }
    found.sort_by_key(|(nearest, _)| *nearest);
    // A host with that very name makes the near misses noise.
    if found.first().is_some_and(|(nearest, _)| *nearest == EQUAL) {
        found.retain(|(nearest, _)| *nearest == EQUAL);
    }
    found.truncate(CLOSEST_MAX);
    found
        .into_iter()
        .map(|(_, alias)| alias.to_string())
        .collect()
}

#[cfg(test)]
#[path = "mcp_suggest_tests.rs"]
mod tests;
