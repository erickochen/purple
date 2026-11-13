//! The strict read test of the MCP gate. A command passes only when every
//! part of it is a known reading form. Anything else counts as a change.

/// Why a command does not pass as reading.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum NotRead {
    LineBreak,
    Expansion,
    Backslash,
    Group,
    Background,
    Comment,
    Redirect,
    Quote,
    Empty,
    /// An unquoted `!` or `^`, which some shells rewrite.
    History,
    /// The command is not on the list.
    Command(String),
    /// The command is on the list, this use of it is not.
    Form(String),
    /// The command has rules for its arguments and one is a wildcard.
    Wildcard(String),
}

/// One command of a pipeline or a list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stage {
    words: Vec<String>,
    /// True when an argument holds an unquoted `*`, `?` or `[`. The shell
    /// turns that into words the rules never see.
    wildcard: bool,
}

/// Splits a command into its stages. Fails when the command uses syntax
/// the test does not accept. A refused redirect goes into `problems` and
/// the parse goes on, so the caller can name more.
fn stages(command: &str, problems: &mut Vec<NotRead>) -> Result<Vec<Stage>, NotRead> {
    if command.chars().any(|c| c.is_control() && c != '\t') {
        return Err(NotRead::LineBreak);
    }
    let chars: Vec<char> = command.chars().collect();
    let mut done: Vec<Stage> = Vec::new();
    let mut words: Vec<String> = Vec::new();
    let mut word = String::new();
    let mut in_word = false;
    let mut wildcard = false;
    let mut i = 0;

    macro_rules! end_word {
        () => {
            if in_word {
                words.push(std::mem::take(&mut word));
                in_word = false;
            }
        };
    }
    macro_rules! end_stage {
        () => {{
            end_word!();
            if words.is_empty() {
                return Err(NotRead::Empty);
            }
            done.push(Stage {
                words: std::mem::take(&mut words),
                wildcard: std::mem::take(&mut wildcard),
            });
        }};
    }

    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        match c {
            ' ' | '\t' => {
                end_word!();
                i += 1;
            }
            '\'' => {
                let close = chars[i + 1..].iter().position(|c| *c == '\'');
                let close = close.ok_or(NotRead::Quote)?;
                let inner = &chars[i + 1..i + 1 + close];
                // Some shells read a backslash before the quote as an escape.
                if inner.last() == Some(&'\\') {
                    return Err(NotRead::Backslash);
                }
                word.extend(inner);
                in_word = true;
                i += close + 2;
            }
            '"' => {
                let close = chars[i + 1..].iter().position(|c| *c == '"');
                let close = close.ok_or(NotRead::Quote)?;
                let inner = &chars[i + 1..i + 1 + close];
                if inner.contains(&'\\') {
                    return Err(NotRead::Backslash);
                }
                if inner.iter().any(|c| matches!(c, '$' | '`')) {
                    return Err(NotRead::Expansion);
                }
                // csh and tcsh expand history inside double quotes.
                if inner.contains(&'!') {
                    return Err(NotRead::History);
                }
                word.extend(inner);
                in_word = true;
                i += close + 2;
            }
            '|' => {
                end_stage!();
                i += if next == Some('|') { 2 } else { 1 };
            }
            ';' => {
                end_stage!();
                i += 1;
            }
            '&' if next == Some('&') => {
                end_stage!();
                i += 2;
            }
            // A number before a redirect stays an argument. Shells differ on
            // when it names a descriptor, so the rules judge it as a word.
            '>' => {
                end_word!();
                i = skip_output(&chars, i).unwrap_or_else(|| refuse_redirect(&chars, i, problems));
            }
            '<' => {
                end_word!();
                i = skip_input(&chars, i).unwrap_or_else(|| refuse_redirect(&chars, i, problems));
            }
            // tcsh starts a comment at a `#` inside a word too.
            '#' => return Err(NotRead::Comment),
            '!' | '^' => return Err(NotRead::History),
            '*' | '?' | '[' => {
                wildcard = true;
                word.push(c);
                in_word = true;
                i += 1;
            }
            '$' | '`' => return Err(NotRead::Expansion),
            '\\' => return Err(NotRead::Backslash),
            '(' | ')' | '{' | '}' => return Err(NotRead::Group),
            '&' if next == Some('>') => {
                end_word!();
                i = refuse_redirect(&chars, i + 1, problems);
            }
            '&' => return Err(NotRead::Background),
            _ => {
                word.push(c);
                in_word = true;
                i += 1;
            }
        }
    }
    if in_word {
        words.push(word);
    }
    if words.is_empty() {
        return Err(NotRead::Empty);
    }
    done.push(Stage { words, wildcard });
    Ok(done)
}

/// Reads one plain word from `from`. Returns it plus the index after it.
fn plain_word(chars: &[char], mut from: usize) -> (String, usize) {
    while chars.get(from).is_some_and(|c| matches!(c, ' ' | '\t')) {
        from += 1;
    }
    let mut end = from;
    while chars
        .get(end)
        .is_some_and(|c| !matches!(c, ' ' | '\t' | '|' | '&' | ';' | '<' | '>'))
    {
        end += 1;
    }
    (chars[from..end].iter().collect(), end)
}

/// Notes a refused redirect at `at`. Returns the index after its operator
/// and target.
fn refuse_redirect(chars: &[char], at: usize, problems: &mut Vec<NotRead>) -> usize {
    if !problems.contains(&NotRead::Redirect) {
        problems.push(NotRead::Redirect);
    }
    let mut i = at + 1;
    while chars.get(i).is_some_and(|c| matches!(c, '>' | '<' | '&')) {
        i += 1;
    }
    plain_word(chars, i).1
}

const NULL_DEVICE: &str = "/dev/null";

/// Accepts an output redirect at `at` when it goes to the null device.
/// Returns the index after it.
fn skip_output(chars: &[char], at: usize) -> Option<usize> {
    let mut i = at + 1;
    if chars.get(i) == Some(&'>') {
        i += 1;
    }
    let (target, end) = plain_word(chars, i);
    (target == NULL_DEVICE).then_some(end)
}

/// Accepts a plain `< file`. Returns the index after it.
fn skip_input(chars: &[char], at: usize) -> Option<usize> {
    if matches!(chars.get(at + 1), Some('<' | '(' | '&')) {
        return None;
    }
    let (target, end) = plain_word(chars, at + 1);
    let plain = !target.is_empty()
        && !target
            .chars()
            .any(|c| matches!(c, '\'' | '"' | '$' | '`' | '\\' | '(' | ')'));
    plain.then_some(end)
}

/// Commands that read whatever their arguments are.
const FREE: &[&str] = &[
    "ls",
    "pwd",
    "cd",
    "echo",
    "cat",
    "head",
    "tail",
    "grep",
    "egrep",
    "fgrep",
    "zgrep",
    "zcat",
    "bzcat",
    "xzcat",
    "cut",
    "wc",
    "tr",
    "column",
    "true",
    "false",
    "stat",
    "which",
    "type",
    "whereis",
    "readlink",
    "realpath",
    "basename",
    "dirname",
    "du",
    "df",
    "free",
    "uptime",
    "uname",
    "whoami",
    "id",
    "groups",
    "w",
    "who",
    "last",
    "cal",
    "printenv",
    "locale",
    "ps",
    "pgrep",
    "pstree",
    "top",
    "lscpu",
    "lsblk",
    "lsusb",
    "lsmod",
    "netstat",
    "traceroute",
    "tracepath",
    "dig",
    "nslookup",
    "host",
    "getent",
    "md5sum",
    "sha256sum",
    "sha1sum",
    "cksum",
    "nl",
    "tac",
    "rev",
    "fold",
    "paste",
    "join",
    "comm",
    "cmp",
    "diff",
    "strings",
    "od",
    "hexdump",
    "jq",
    "vmstat",
    "iostat",
    "mpstat",
    "nproc",
    "arch",
    "findmnt",
    "lsattr",
    "getfacl",
    "namei",
    "seq",
    "sleep",
    "dpkg-query",
];

/// The letters of a short option cluster such as `-la`.
fn cluster(arg: &str) -> Option<&str> {
    let letters = arg.strip_prefix('-')?;
    (!letters.is_empty() && !letters.starts_with('-')).then_some(letters)
}

/// The name of a long option, without its `=value`.
fn long_name(arg: &str) -> Option<&str> {
    arg.starts_with("--")
        .then(|| arg.split('=').next().unwrap_or(arg))
}

/// True when a short cluster holds one of `letters`.
fn has_short(args: &[&str], letters: &str) -> bool {
    args.iter()
        .filter_map(|a| cluster(a))
        .any(|c| c.chars().any(|l| letters.contains(l)))
}

/// True when a long option starts with one of `prefixes`.
fn has_long(args: &[&str], prefixes: &[&str]) -> bool {
    args.iter()
        .any(|a| prefixes.iter().any(|p| a.starts_with(p)))
}

/// Like `has_long`, for programs that accept a long option cut short:
/// `--out` also counts as `--output`.
fn has_long_or_short_form(args: &[&str], names: &[&str]) -> bool {
    args.iter()
        .filter_map(|a| long_name(a))
        .filter(|name| *name != "--")
        .any(|name| {
            names
                .iter()
                .any(|full| full.starts_with(name) || name.starts_with(full))
        })
}

/// True when every option is a known one. Digits pass in a short cluster.
fn options_within(args: &[&str], shorts: &str, longs: &[&str]) -> bool {
    args.iter().all(|arg| {
        if let Some(name) = long_name(arg) {
            return longs.contains(&name);
        }
        match cluster(arg) {
            Some(letters) => letters
                .chars()
                .all(|l| l.is_ascii_digit() || shorts.contains(l)),
            None => true,
        }
    })
}

/// The arguments that are not options. A lone `-` is one, and so is every
/// argument after `--`.
fn positionals<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let end = args.iter().position(|a| *a == "--").unwrap_or(args.len());
    let before = args[..end]
        .iter()
        .filter(|a| **a == "-" || !a.starts_with('-'));
    let after = args[end..].iter().skip(1);
    before.chain(after).copied().collect()
}

/// True when no argument is an option.
fn no_options(args: &[&str]) -> bool {
    positionals(args).len() == args.len()
}

/// True when every option is one of `allowed`.
fn only_options(args: &[&str], allowed: &[&str]) -> bool {
    args.iter()
        .all(|a| allowed.contains(a) || (*a != "-" && !a.starts_with('-')))
}

const REMOTE_SHORTS: &str = "HM";
const REMOTE_LONGS: &[&str] = &["--host", "--machine"];

/// True when a systemd tool stays on this host.
fn stays_local(args: &[&str]) -> bool {
    !has_short(args, REMOTE_SHORTS) && !has_long(args, REMOTE_LONGS)
}

/// True when the first argument is one of `words`.
fn first_in(args: &[&str], words: &[&str]) -> bool {
    args.first().is_some_and(|a| words.contains(a))
}

/// True when there are no arguments or the first one is one of `words`.
fn none_or_first_in(args: &[&str], words: &[&str]) -> bool {
    args.is_empty() || first_in(args, words)
}

/// Drops the leading arguments that are in `skip`.
fn after_leading<'a, 'b>(args: &'a [&'b str], skip: &[&str]) -> &'a [&'b str] {
    let lead = args.iter().take_while(|a| skip.contains(a)).count();
    &args[lead..]
}

const FIND_ACTIONS: &[&str] = &[
    "-delete", "-exec", "-execdir", "-ok", "-okdir", "-fprint", "-fprint0", "-fprintf", "-fls",
];

const AWK_ACTIONS: &[&str] = &["system", "getline", "|", ">", "@"];

fn awk_reads(args: &[&str]) -> bool {
    let mut programs = 0;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i];
        if arg == "-F" || arg == "-v" {
            i += 2;
            continue;
        }
        if arg.starts_with("-F") {
            i += 1;
            continue;
        }
        if arg.starts_with('-') || AWK_ACTIONS.iter().any(|a| arg.contains(a)) {
            return false;
        }
        programs += 1;
        i += 1;
    }
    programs > 0
}

const SED_OPTIONS: &[&str] = &["-n", "-E", "-r", "--quiet", "--silent", "--regexp-extended"];
const SED_SUBSTITUTE_FLAGS: &str = "gpiI0123456789";
/// A substitute command splits into pattern, replacement and flags.
const SED_SUBSTITUTE_PARTS: usize = 3;

/// Drops one leading address: a line number, `$` or `/regex/`.
fn strip_sed_address(script: &str) -> Option<&str> {
    if let Some(rest) = script.strip_prefix('$') {
        return Some(rest);
    }
    if let Some(rest) = script.strip_prefix('/') {
        let close = split_unescaped(rest, '/').first()?.len();
        return rest.get(close + 1..);
    }
    Some(script.trim_start_matches(|c: char| c.is_ascii_digit()))
}

/// Splits on `delimiter` where no backslash stands before it.
fn split_unescaped(text: &str, delimiter: char) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut start = 0;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if escaped {
            escaped = false;
        } else if c == '\\' {
            escaped = true;
        } else if c == delimiter {
            parts.push(&text[start..i]);
            start = i + c.len_utf8();
        }
    }
    parts.push(&text[start..]);
    parts
}

/// True for one print, delete, quit or substitute command with an optional
/// address. A script with a write, an execute or a second command fails.
fn sed_script_reads(script: &str) -> bool {
    let Some(mut rest) = strip_sed_address(script) else {
        return false;
    };
    if let Some(second) = rest.strip_prefix(',') {
        match strip_sed_address(second) {
            Some(after) => rest = after,
            None => return false,
        }
    }
    let rest = rest.strip_prefix('!').unwrap_or(rest);
    if matches!(rest, "p" | "d" | "q" | "=") {
        return true;
    }
    let Some(body) = rest.strip_prefix('s') else {
        return false;
    };
    let Some(delimiter) = body.chars().next() else {
        return false;
    };
    if delimiter.is_alphanumeric() || matches!(delimiter, ' ' | '\\') {
        return false;
    }
    let parts = split_unescaped(&body[delimiter.len_utf8()..], delimiter);
    parts.len() == SED_SUBSTITUTE_PARTS
        && parts[SED_SUBSTITUTE_PARTS - 1]
            .chars()
            .all(|c| SED_SUBSTITUTE_FLAGS.contains(c))
}

fn sed_reads(args: &[&str]) -> bool {
    let mut scripts: Vec<&str> = Vec::new();
    let mut explicit = false;
    let mut i = 0;
    while i < args.len() {
        let arg = args[i];
        if arg == "-e" {
            let Some(script) = args.get(i + 1) else {
                return false;
            };
            scripts.push(script);
            explicit = true;
            i += 2;
            continue;
        }
        if arg.starts_with('-') {
            if !SED_OPTIONS.contains(&arg) {
                return false;
            }
        } else if !explicit && scripts.is_empty() {
            scripts.push(arg);
        }
        i += 1;
    }
    !scripts.is_empty() && scripts.iter().all(|s| sed_script_reads(s))
}

const DATE_OPTIONS: &[&str] = &["-u", "--utc", "--universal", "-R", "--rfc-email"];
const DATE_PREFIXES: &[&str] = &["+", "-I", "--iso-8601", "--rfc-3339"];

fn date_reads(args: &[&str]) -> bool {
    args.iter()
        .all(|a| DATE_OPTIONS.contains(a) || DATE_PREFIXES.iter().any(|p| a.starts_with(p)))
}

const HOSTNAME_OPTIONS: &[&str] = &[
    "-f",
    "-s",
    "-i",
    "-I",
    "-d",
    "-A",
    "--fqdn",
    "--short",
    "--ip-address",
    "--all-ip-addresses",
    "--domain",
    "--all-fqdns",
];

const IP_OPTIONS: &[&str] = &[
    "-4",
    "-6",
    "-s",
    "-d",
    "-o",
    "-br",
    "-brief",
    "-j",
    "-json",
    "-c",
    "-color",
    "-h",
    "-human",
    "-details",
    "-stats",
    "-statistics",
    "-oneline",
    "-p",
    "-pretty",
];
const IP_OBJECTS: &[&str] = &[
    "addr", "address", "a", "link", "l", "route", "r", "neigh", "neighbor", "n", "rule", "maddr",
    "maddress", "tunnel", "netns",
];
const IP_READ_VERBS: &[&str] = &["show", "list", "ls", "lst", "get"];

fn ip_reads(args: &[&str]) -> bool {
    match after_leading(args, IP_OPTIONS) {
        [object] => IP_OBJECTS.contains(object),
        [object, verb, ..] => IP_OBJECTS.contains(object) && IP_READ_VERBS.contains(verb),
        [] => false,
    }
}

const GIT_OUTPUT_OPTIONS: &[&str] = &["--output", "--ext-diff"];
const GIT_READ_SUBCOMMANDS: &[&str] = &[
    "status",
    "log",
    "diff",
    "show",
    "rev-parse",
    "rev-list",
    "describe",
    "ls-files",
    "ls-tree",
    "cat-file",
    "blame",
    "shortlog",
];
const GIT_BRANCH_OPTIONS: &[&str] = &[
    "-a",
    "-r",
    "-v",
    "-vv",
    "--list",
    "--all",
    "--remotes",
    "--show-current",
];
const GIT_CONFIG_READS: &[&str] = &["--get", "--get-all", "--list", "-l"];

fn git_reads(args: &[&str]) -> bool {
    let args = match args {
        ["-C", _, rest @ ..] => rest,
        other => other,
    };
    let args = after_leading(args, &["--no-pager"]);
    let Some((sub, rest)) = args.split_first() else {
        return false;
    };
    match *sub {
        s if GIT_READ_SUBCOMMANDS.contains(&s) => !has_long(rest, GIT_OUTPUT_OPTIONS),
        "branch" => rest.iter().all(|a| GIT_BRANCH_OPTIONS.contains(a)),
        "remote" => matches!(rest, [] | ["-v"]),
        "tag" => rest.iter().all(|a| matches!(*a, "-l" | "--list")),
        "stash" => matches!(rest, ["list"]),
        "config" => first_in(rest, GIT_CONFIG_READS),
        _ => false,
    }
}

const CONTAINER_READS: &[&str] = &[
    "ps", "images", "logs", "inspect", "top", "port", "version", "info", "stats", "history",
    "diff", "events",
];
const CONTAINER_GROUP_READS: &[(&str, &[&str])] = &[
    (
        "container",
        &[
            "ls", "list", "ps", "inspect", "logs", "top", "port", "stats", "diff",
        ],
    ),
    ("image", &["ls", "list", "inspect", "history"]),
    ("network", &["ls", "list", "inspect"]),
    ("volume", &["ls", "list", "inspect"]),
    ("system", &["df", "info", "events"]),
    ("compose", COMPOSE_READS),
];
const COMPOSE_READS: &[&str] = &["ps", "logs", "ls", "images", "top", "version"];

/// Options that write a profile to a file of the caller's choice.
const CONTAINER_PROFILE_OPTIONS: &[&str] = &["--cpu-profile", "--memory-profile"];

fn container_tool_reads(args: &[&str]) -> bool {
    match args {
        _ if has_long(args, CONTAINER_PROFILE_OPTIONS) => false,
        [sub, ..] if CONTAINER_READS.contains(sub) => true,
        [group, sub, ..] => CONTAINER_GROUP_READS
            .iter()
            .any(|(name, subs)| name == group && subs.contains(sub)),
        _ => false,
    }
}

const KUBECTL_READS: &[&str] = &[
    "get",
    "describe",
    "logs",
    "top",
    "version",
    "cluster-info",
    "api-resources",
    "api-versions",
    "explain",
];
const KUBECTL_CONFIG_READS: &[&str] = &[
    "view",
    "current-context",
    "get-contexts",
    "get-clusters",
    "get-users",
];

/// Options that write a file, plus `--raw`, which can reach any API path.
const KUBECTL_WRITING_OPTIONS: &[&str] =
    &["--output-directory", "--profile", "--cache-dir", "--raw"];

fn kubectl_reads(args: &[&str]) -> bool {
    if has_long(args, KUBECTL_WRITING_OPTIONS) {
        return false;
    }
    match args {
        ["config", sub, ..] => KUBECTL_CONFIG_READS.contains(sub),
        [sub, ..] => KUBECTL_READS.contains(sub),
        [] => false,
    }
}

const SYSTEMCTL_OPTIONS: &[&str] = &[
    "--no-pager",
    "--user",
    "--system",
    "-l",
    "--full",
    "-a",
    "--all",
    "--no-legend",
    "--plain",
    "--failed",
];
const SYSTEMCTL_READS: &[&str] = &[
    "status",
    "is-active",
    "is-enabled",
    "is-failed",
    "list-units",
    "list-unit-files",
    "list-timers",
    "list-sockets",
    "list-dependencies",
    "list-jobs",
    "show",
    "cat",
    "get-default",
];

const JOURNALCTL_SHORTS: &str = "unferxbkpSUoaqtgmlN";
const JOURNALCTL_LONGS: &[&str] = &[
    "--unit",
    "--user-unit",
    "--lines",
    "--follow",
    "--since",
    "--until",
    "--no-pager",
    "--output",
    "--output-fields",
    "--boot",
    "--priority",
    "--facility",
    "--reverse",
    "--grep",
    "--case-sensitive",
    "--identifier",
    "--dmesg",
    "--pager-end",
    "--catalog",
    "--all",
    "--full",
    "--no-full",
    "--quiet",
    "--utc",
    "--list-boots",
    "--disk-usage",
    "--user",
    "--system",
    "--no-hostname",
    "--no-tail",
];

const DMESG_SHORTS: &str = "THhkuxLwWrJeltfd";
const DMESG_LONGS: &[&str] = &[
    "--human",
    "--ctime",
    "--kernel",
    "--userspace",
    "--level",
    "--facility",
    "--follow",
    "--follow-new",
    "--reltime",
    "--nopager",
    "--color",
    "--json",
    "--decode",
    "--notime",
    "--time-format",
    "--since",
    "--until",
    "--raw",
];

const TAR_LISTS: &[&str] = &[
    "tf", "tvf", "tzf", "tzvf", "tvzf", "tjf", "tjvf", "tJf", "tJvf", "-tf", "-tvf", "-tzf",
    "-tzvf", "-tvzf", "-tjf", "-tjvf", "-tJf", "-tJvf",
];

const PACKAGE_READS: &[&str] = &["list", "show", "info", "search", "policy"];
const APT_CACHE_READS: &[&str] = &[
    "policy", "show", "search", "depends", "rdepends", "madison", "pkgnames", "showpkg", "stats",
];
const DPKG_READS: &[&str] = &[
    "-l",
    "-L",
    "-s",
    "-S",
    "-p",
    "--list",
    "--listfiles",
    "--status",
    "--search",
    "--get-selections",
    "--print-architecture",
];
const YUM_READS: &[&str] = &["list", "info", "search", "repolist", "provides"];
const SNAP_READS: &[&str] = &["list", "info", "version"];

const PACKAGE_LIST_OPTIONS: &[&str] = &[
    "--installed",
    "--upgradable",
    "--available",
    "--all-versions",
    "-a",
];
/// The letters of an `rpm -q` query. `D` and `E` are left out: they
/// evaluate a macro.
const RPM_QUERY: &str = "qailcdfRsv";

fn package_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "apt" => first_in(args, PACKAGE_READS) && only_options(args, PACKAGE_LIST_OPTIONS),
        "apt-cache" => first_in(args, APT_CACHE_READS) && no_options(args),
        "dpkg" => first_in(args, DPKG_READS),
        "rpm" => match args.split_first() {
            Some((mode, rest)) => {
                let query = cluster(mode).is_some_and(|letters| {
                    letters.starts_with('q') && letters.chars().all(|l| RPM_QUERY.contains(l))
                });
                query && no_options(rest)
            }
            None => false,
        },
        "yum" | "dnf" => first_in(args, YUM_READS) && only_options(args, PACKAGE_LIST_OPTIONS),
        "snap" | "apk" => first_in(args, SNAP_READS) && no_options(args),
        "pacman" => args.first().is_some_and(|a| a.starts_with("-Q")),
        _ => return None,
    })
}

// No table option: listing another table can load its kernel module.
const IPTABLES_SHORTS: &str = "LSnvx";
const IPTABLES_LONGS: &[&str] = &[
    "--list",
    "--list-rules",
    "--numeric",
    "--verbose",
    "--line-numbers",
];
const NFT_OPTIONS: &[&str] = &["-a", "-n", "-nn", "-s", "-j"];
const TIMEDATECTL_READS: &[&str] = &[
    "status",
    "show",
    "list-timezones",
    "timesync-status",
    "show-timesync",
];
const LOGINCTL_READS: &[&str] = &[
    "list-sessions",
    "list-users",
    "show-session",
    "show-user",
    "session-status",
    "user-status",
];
const RESOLVECTL_READS: &[&str] = &["status", "query", "statistics"];
const CHRONYC_READS: &[&str] = &[
    "tracking",
    "sources",
    "sourcestats",
    "activity",
    "ntpdata",
    "serverstats",
];
const SYSCTL_SHORTS: &str = "anNe";
const SYSCTL_LONGS: &[&str] = &["--all", "--values", "--names", "--ignore"];
const ETHTOOL_READS: &[&str] = &["-i", "-S", "-k", "-g", "-a", "-c", "-T", "-m", "-P"];
const IFCONFIG_OPTIONS: &[&str] = &["-a", "-s", "-v"];

/// True for a plain unit name. A path would name a program to run.
fn is_service_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@');
    name.chars().all(plain) && name.starts_with(|c: char| c.is_ascii_alphanumeric())
}

fn system_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "systemctl" => {
            first_in(after_leading(args, SYSTEMCTL_OPTIONS), SYSTEMCTL_READS) && stays_local(args)
        }
        "service" => match args {
            [name, "status"] => is_service_name(name),
            other => matches!(other, ["--status-all"]),
        },
        "journalctl" => options_within(args, JOURNALCTL_SHORTS, JOURNALCTL_LONGS),
        "dmesg" => options_within(args, DMESG_SHORTS, DMESG_LONGS),
        "crontab" => matches!(args, ["-l"] | ["-l", "-u", _] | ["-u", _, "-l"]),
        "timedatectl" => none_or_first_in(args, TIMEDATECTL_READS) && stays_local(args),
        "hostnamectl" => none_or_first_in(args, &["status"]) && stays_local(args),
        "loginctl" => none_or_first_in(args, LOGINCTL_READS) && stays_local(args),
        "resolvectl" => none_or_first_in(args, RESOLVECTL_READS) && stays_local(args),
        "chronyc" => first_in(args, CHRONYC_READS),
        "ntpq" => matches!(args, ["-p" | "-pn" | "-np"]),
        "sysctl" => {
            options_within(args, SYSCTL_SHORTS, SYSCTL_LONGS)
                && !args.iter().any(|a| a.contains('='))
        }
        "mount" => matches!(args, [] | ["-l"]),
        "fdisk" => match args {
            ["-l", rest @ ..] => no_options(rest),
            _ => false,
        },
        _ => return None,
    })
}

fn network_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "ip" => ip_reads(args),
        "ifconfig" => {
            let names = positionals(args);
            names.len() <= 1
                && args
                    .iter()
                    .all(|a| names.contains(a) || IFCONFIG_OPTIONS.contains(a))
        }
        "ss" => !has_short(args, "KD") && !has_long_or_short_form(args, &["--kill", "--diag"]),
        "hostname" => args.iter().all(|a| HOSTNAME_OPTIONS.contains(a)),
        "lsof" => !has_short(args, "D"),
        "lspci" => !has_short(args, "x"),
        "ping" | "ping6" => !has_short(args, "f"),
        "ethtool" => match args {
            [device] => !device.starts_with('-'),
            [option, device] => ETHTOOL_READS.contains(option) && !device.starts_with('-'),
            _ => false,
        },
        "ufw" => first_in(args, &["status"]),
        "iptables" | "ip6tables" => {
            options_within(args, IPTABLES_SHORTS, IPTABLES_LONGS)
                && (has_short(args, "LS") || has_long(args, &["--list"]))
        }
        // nft joins its arguments and splits them again at each `;`.
        "nft" => {
            first_in(after_leading(args, NFT_OPTIONS), &["list"])
                && !args.iter().any(|a| a.contains(';'))
        }
        _ => return None,
    })
}

fn text_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "sort" => {
            !has_short(args, "o")
                && !has_long_or_short_form(args, &["--output", "--compress-program"])
        }
        "uniq" => positionals(args).len() <= 1,
        // Any option with an `r` in it can turn on revert mode.
        "xxd" => {
            !args.iter().any(|a| a.starts_with('-') && a.contains('r'))
                && positionals(args).len() <= 1
        }
        "tree" => !has_short(args, "oR") && !has_long_or_short_form(args, &["--output"]),
        "file" => !has_short(args, "C") && !has_long_or_short_form(args, &["--compile"]),
        "rg" => !has_long(args, &["--pre", "--hostname-bin"]),
        "sensors" => !has_short(args, "s") && !has_long_or_short_form(args, &["--set"]),
        "find" => !args.iter().any(|a| FIND_ACTIONS.contains(a)),
        "awk" => awk_reads(args),
        "sed" => sed_reads(args),
        "date" => date_reads(args),
        "tar" => match args.split_first() {
            // A colon in the archive name makes tar reach for another host.
            Some((mode, rest)) => {
                TAR_LISTS.contains(mode)
                    && no_options(rest)
                    && !rest.iter().any(|a| a.contains(':'))
            }
            None => false,
        },
        _ => return None,
    })
}

/// Whether a listed command reads with these arguments. `None` when the
/// command is not on the list.
fn listed_form_reads(head: &str, args: &[&str]) -> Option<bool> {
    if FREE.contains(&head) {
        return Some(true);
    }
    match head {
        "git" => return Some(git_reads(args)),
        "docker" | "podman" => return Some(container_tool_reads(args)),
        "docker-compose" => return Some(first_in(args, COMPOSE_READS)),
        "kubectl" => return Some(kubectl_reads(args)),
        _ => {}
    }
    text_tool_reads(head, args)
        .or_else(|| system_tool_reads(head, args))
        .or_else(|| network_tool_reads(head, args))
        .or_else(|| package_tool_reads(head, args))
}

/// Passes when one stage is a known reading form.
fn check_stage(stage: &Stage) -> Result<(), NotRead> {
    let (head, args) = stage.words.split_first().ok_or(NotRead::Empty)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match listed_form_reads(head, &args) {
        Some(true) if stage.wildcard && !FREE.contains(&head.as_str()) => {
            Err(NotRead::Wildcard(head.clone()))
        }
        Some(true) => Ok(()),
        Some(false) => Err(NotRead::Form(head.clone())),
        None => Err(NotRead::Command(head.clone())),
    }
}

/// Passes when every stage of `command` is a known reading form. The error
/// names each part that is not, up to the first one that ends the parse.
pub(crate) fn check(command: &str) -> Result<(), Vec<NotRead>> {
    let mut problems = Vec::new();
    match stages(command, &mut problems) {
        Ok(all) => {
            for stage in &all {
                if let Err(problem) = check_stage(stage)
                    && !problems.contains(&problem)
                {
                    problems.push(problem);
                }
            }
        }
        Err(problem) => problems.push(problem),
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems)
    }
}

/// True when every stage of `command` is a known reading form.
#[cfg(test)]
pub(crate) fn reads_only(command: &str) -> bool {
    check(command).is_ok()
}

#[cfg(test)]
#[path = "mcp_reads_tests.rs"]
mod tests;
