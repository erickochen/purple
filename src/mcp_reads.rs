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
    /// A `!` or an unquoted `^`, which some shells rewrite.
    History,
    /// A character outside ASCII outside quotes. fish reads some of them
    /// as a space between words.
    NonAscii,
    /// The command is not on the list.
    Command(String),
    /// The command is on the list, this use of it is not.
    Form(String),
    /// The command has rules for its arguments and one is a wildcard.
    Wildcard(String),
    /// The command sends its input to another machine and gets some here.
    Fed(String),
}

#[path = "mcp_reads_system.rs"]
mod system;

/// One command of a pipeline or a list.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Stage {
    words: Vec<String>,
    /// True when an argument holds an unquoted `*`, `?` or `[`. The shell
    /// turns that into words the rules never see.
    wildcard: bool,
    /// Indexes of the words made of digits that stand right before a
    /// redirect. sh drops such a word as a descriptor, tcsh keeps it as an
    /// argument, so the rules judge the stage both ways.
    descriptors: Vec<usize>,
    /// True when a pipe or a file gives this command input. A pipe from a
    /// command that says nothing does not count.
    fed: bool,
}

impl Stage {
    /// The stage as sh runs it: without the words it reads as descriptors.
    fn without_descriptors(&self) -> Stage {
        let words = self.words.iter().enumerate();
        Stage {
            words: words
                .filter(|(index, _)| !self.descriptors.contains(index))
                .map(|(_, word)| word.clone())
                .collect(),
            wildcard: self.wildcard,
            descriptors: Vec::new(),
            fed: self.fed,
        }
    }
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
    let mut descriptors: Vec<usize> = Vec::new();
    let mut fed = false;
    let mut i = 0;

    // Ends the word in front of a redirect and notes it when sh would read
    // it as a descriptor.
    macro_rules! end_word_before_redirect {
        () => {
            if in_word && !word.is_empty() && word.chars().all(|c| c.is_ascii_digit()) {
                descriptors.push(words.len());
            }
            end_word!();
        };
    }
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
                descriptors: std::mem::take(&mut descriptors),
                fed: std::mem::take(&mut fed),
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
                // fish reads two backslashes inside single quotes as one.
                if inner.windows(2).any(|pair| pair == ['\\', '\\']) {
                    return Err(NotRead::Backslash);
                }
                // csh and tcsh expand history inside single quotes too.
                if inner.contains(&'!') {
                    return Err(NotRead::History);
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
                let silent = done.last().is_some_and(|s| system::says_nothing(&s.words));
                fed = next != Some('|') && !silent;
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
            '>' => {
                end_word_before_redirect!();
                i = skip_output(&chars, i).unwrap_or_else(|| refuse_redirect(&chars, i, problems));
            }
            '<' => {
                end_word_before_redirect!();
                fed |= plain_word(&chars, i + 1).0 != NULL_DEVICE;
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
            _ if !c.is_ascii() => return Err(NotRead::NonAscii),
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
    done.push(Stage {
        words,
        wildcard,
        descriptors,
        fed,
    });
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
    // zsh reads `<1-9>` as a pattern for file names made of digits.
    if chars.get(end) == Some(&'>') {
        return None;
    }
    let plain = !target.is_empty()
        && !target.chars().any(|c| {
            matches!(
                c,
                '\'' | '"' | '$' | '`' | '\\' | '(' | ')' | '!' | '^' | '#'
            )
        });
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
    "pstree",
    "lscpu",
    "lsblk",
    "lsusb",
    "lsmod",
    "traceroute",
    "tracepath",
    "host",
    "getent",
    "md5sum",
    "sha256sum",
    "sha1sum",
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
    "findmnt",
    "lsattr",
    "getfacl",
    "namei",
    "seq",
    "sleep",
    "dpkg-query",
    "lsb_release",
    "getenforce",
    "sestatus",
    "vm_stat",
    "sw_vers",
    "swapinfo",
    "sockstat",
    "freebsd-version",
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

/// True when every option is a known one. Digits pass in a short cluster.
fn options_within(args: &[&str], shorts: &str, longs: &[&str]) -> bool {
    options_known(args, shorts, "", longs)
}

/// Like `options_within`, with short options that take a value. The rest
/// of the word after a `valued` letter is that value. A long option has to
/// match in full, so one cut short fails.
fn options_known(args: &[&str], flags: &str, valued: &str, longs: &[&str]) -> bool {
    args.iter().all(|arg| {
        if let Some(name) = long_name(arg) {
            return longs.contains(&name);
        }
        let Some(letters) = cluster(arg) else {
            return true;
        };
        for letter in letters.chars() {
            if valued.contains(letter) {
                return true;
            }
            if !letter.is_ascii_digit() && !flags.contains(letter) {
                return false;
            }
        }
        true
    })
}

/// True when no word follows the first operand. `uniq` takes a second
/// operand as the file to write, a word with a leading dash too.
fn nothing_after_first_operand(args: &[&str]) -> bool {
    let first = args.iter().position(|a| *a == "-" || !a.starts_with('-'));
    first.is_none_or(|at| at + 1 == args.len())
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

// Each tool below passes with its listed options alone. An option that
// names an output file, a program or another host is on none of the lists.
const SORT_FLAGS: &str = "bdfghiMnRrVcCmsuz";
const SORT_VALUED: &str = "kt";
const SORT_LONGS: &[&str] = &[
    "--ignore-leading-blanks",
    "--dictionary-order",
    "--ignore-case",
    "--general-numeric-sort",
    "--human-numeric-sort",
    "--ignore-nonprinting",
    "--month-sort",
    "--numeric-sort",
    "--random-sort",
    "--reverse",
    "--version-sort",
    "--check",
    "--merge",
    "--stable",
    "--unique",
    "--zero-terminated",
    "--key",
    "--field-separator",
    "--sort",
];

const UNIQ_FLAGS: &str = "cdDiuz";
const UNIQ_VALUED: &str = "fsw";
const UNIQ_LONGS: &[&str] = &[
    "--count",
    "--repeated",
    "--ignore-case",
    "--unique",
    "--zero-terminated",
    "--skip-fields",
    "--skip-chars",
    "--check-chars",
];

const FILE_FLAGS: &str = "bLhiIkNnprs0";
const FILE_LONGS: &[&str] = &[
    "--brief",
    "--dereference",
    "--no-dereference",
    "--mime",
    "--mime-type",
    "--mime-encoding",
    "--keep-going",
    "--no-pad",
    "--raw",
    "--special-files",
    "--print0",
];

/// No `-L`: on some systems it sends a signal to each match.
const PGREP_FLAGS: &str = "aclfnovxiw";
const PGREP_VALUED: &str = "dGgPstUu";

const SENSORS_FLAGS: &str = "Afuj";
const SENSORS_LONGS: &[&str] = &["--no-adapter", "--fahrenheit"];

const SS_FLAGS: &str = "HOnraloempTistudwxS46";
const SS_VALUED: &str = "fA";
const SS_LONGS: &[&str] = &[
    "--no-header",
    "--oneline",
    "--numeric",
    "--resolve",
    "--all",
    "--listening",
    "--options",
    "--extended",
    "--memory",
    "--processes",
    "--threads",
    "--info",
    "--summary",
    "--tcp",
    "--udp",
    "--dccp",
    "--raw",
    "--unix",
    "--sctp",
    "--ipv4",
    "--ipv6",
    "--family",
    "--query",
];

const LSOF_FLAGS: &str = "nPtlRbwUNa";
const LSOF_VALUED: &str = "ipucdgsF";

const LSPCI_FLAGS: &str = "vknmtD";
const LSPCI_VALUED: &str = "ds";

const PING_FLAGS: &str = "46nqDav";
const PING_VALUED: &str = "cWwtI";

const DATE_OPTIONS: &[&str] = &["-u", "--utc", "--universal", "-R", "--rfc-email"];
const DATE_PREFIXES: &[&str] = &["+", "-I", "--iso-8601", "--rfc-3339"];

/// busybox takes a second `+` word as the time to set, so one is the most.
fn date_reads(args: &[&str]) -> bool {
    let formats = args.iter().filter(|a| a.starts_with('+')).count();
    formats <= 1
        && args
            .iter()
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
    "maddress", "netns",
];
const IP_READ_VERBS: &[&str] = &["show", "list", "ls", "lst", "get"];

fn ip_reads(args: &[&str]) -> bool {
    match after_leading(args, IP_OPTIONS) {
        [object] => IP_OBJECTS.contains(object),
        [object, verb, ..] => IP_OBJECTS.contains(object) && IP_READ_VERBS.contains(verb),
        [] => false,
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

/// The options a container read may carry. Any other option fails: podman
/// takes its global ones, such as `--root` and `--runtime`, behind the
/// subcommand too.
const CONTAINER_SHORT_OPTIONS: &str = "aqnlsft";
const CONTAINER_LONG_OPTIONS: &[&str] = &[
    "--all",
    "--quiet",
    "--last",
    "--latest",
    "--size",
    "--no-trunc",
    "--format",
    "--filter",
    "--follow",
    "--tail",
    "--timestamps",
    "--since",
    "--until",
    "--details",
    "--digests",
    "--type",
    "--no-stream",
    "--human",
    "--services",
    "--status",
    "--no-color",
    "--no-log-prefix",
];

fn container_tool_reads(args: &[&str]) -> bool {
    match args {
        _ if !options_within(args, CONTAINER_SHORT_OPTIONS, CONTAINER_LONG_OPTIONS) => false,
        [sub, ..] if CONTAINER_READS.contains(sub) => true,
        [group, sub, ..] => CONTAINER_GROUP_READS
            .iter()
            .any(|(name, subs)| name == group && subs.contains(sub)),
        _ => false,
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

/// The options a read with a systemd tool may carry. `-H` and `-M` are
/// left out: they reach another host or a container.
const SYSTEMD_FLAGS: &str = "alqr";
const SYSTEMD_VALUED: &str = "pPtno";
const SYSTEMD_LONGS: &[&str] = &[
    "--no-pager",
    "--user",
    "--system",
    "--full",
    "--all",
    "--no-legend",
    "--legend",
    "--plain",
    "--failed",
    "--property",
    "--value",
    "--type",
    "--state",
    "--lines",
    "--output",
    "--quiet",
    "--reverse",
    "--after",
    "--before",
    "--recursive",
    "--with-dependencies",
    "--show-types",
    "--timestamp",
];

/// True when a systemd tool carries only the options of a read.
fn systemd_options(args: &[&str]) -> bool {
    options_known(args, SYSTEMD_FLAGS, SYSTEMD_VALUED, SYSTEMD_LONGS)
}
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
    "is-system-running",
];

const JOURNALCTL_FLAGS: &str = "ferxbkaqmlN";
const JOURNALCTL_VALUED: &str = "unpSUotg";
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

/// The journalctl options whose value is a time and stands in the next word.
const JOURNALCTL_TIME_OPTIONS: &[&str] = &["--since", "--until", "-S", "-U"];

/// True for a time counted back from now, such as `-1h` or `-30min`.
fn is_relative_time(word: &str) -> bool {
    let Some(rest) = word.strip_prefix('-') else {
        return false;
    };
    let digits = rest.chars().take_while(char::is_ascii_digit).count();
    let unit = &rest[digits..];
    digits > 0 && unit.chars().all(|c| c.is_ascii_lowercase())
}

/// The arguments without a relative time behind a time option. journalctl
/// takes that word as the value, so it is no option cluster.
fn without_relative_times<'a>(args: &[&'a str]) -> Vec<&'a str> {
    let mut kept = Vec::with_capacity(args.len());
    let mut after_time_option = false;
    for arg in args {
        if !(after_time_option && is_relative_time(arg)) {
            kept.push(*arg);
        }
        after_time_option = JOURNALCTL_TIME_OPTIONS.contains(arg);
    }
    kept
}

const DMESG_FLAGS: &str = "THhkuxLwWrJetd";
const DMESG_VALUED: &str = "lf";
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
/// What starts an rpm macro.
const RPM_MACRO_SIGN: char = '%';
/// The letters of a `pacman -Q` query.
const PACMAN_QUERY: &str = "Qcdegiklmnoqstu";

fn package_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "apt" => first_in(args, PACKAGE_READS) && only_options(args, PACKAGE_LIST_OPTIONS),
        "apt-cache" => first_in(args, APT_CACHE_READS) && no_options(args),
        "dpkg" => match args.split_first() {
            Some((mode, rest)) => DPKG_READS.contains(mode) && no_options(rest),
            None => false,
        },
        "rpm" => match args.split_first() {
            Some((mode, rest)) => {
                let query = cluster(mode).is_some_and(|letters| {
                    letters.starts_with('q') && letters.chars().all(|l| RPM_QUERY.contains(l))
                });
                // rpm expands a macro in an operand, and `%(...)` runs a
                // shell command.
                let macro_free = !rest.iter().any(|a| a.contains(RPM_MACRO_SIGN));
                query && no_options(rest) && macro_free
            }
            None => false,
        },
        "snap" => first_in(args, SNAP_READS) && no_options(args),
        "pacman" => match args.split_first() {
            Some((mode, rest)) => {
                let query = cluster(mode).is_some_and(|letters| {
                    letters.starts_with('Q') && letters.chars().all(|l| PACMAN_QUERY.contains(l))
                });
                query && no_options(rest)
            }
            None => false,
        },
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
/// What may follow a chronyc report: more detail or every source.
const CHRONYC_OPTIONS: &[&str] = &["-v", "-a"];
const SYSCTL_SHORTS: &str = "anNe";
const SYSCTL_LONGS: &[&str] = &["--all", "--values", "--names", "--ignore"];
const IFCONFIG_OPTIONS: &[&str] = &["-a", "-s", "-v"];

/// No `-i`: on some systems it makes top take kill commands from its input.
const TOP_FLAGS: &str = "bnHcSsdpuowl";
/// No `-z`: on some systems it resets the counters it shows.
const NETSTAT_FLAGS: &str = "antulprisegWvwx46CbdmhfIL";
const NETSTAT_LONGS: &[&str] = &[
    "--route",
    "--interfaces",
    "--groups",
    "--statistics",
    "--numeric",
    "--listening",
    "--all",
    "--tcp",
    "--udp",
    "--raw",
    "--unix",
    "--programs",
    "--extend",
    "--wide",
];

/// True for a plain unit name. A path would name a program to run.
fn is_service_name(name: &str) -> bool {
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | '@');
    name.chars().all(plain) && name.starts_with(|c: char| c.is_ascii_alphanumeric())
}

fn system_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "systemctl" => {
            none_or_first_in(after_leading(args, SYSTEMCTL_OPTIONS), SYSTEMCTL_READS)
                && systemd_options(args)
        }
        "service" => match args {
            [name, "status"] => is_service_name(name),
            // No `-R`: on some systems it restarts every service.
            other => matches!(other, ["--status-all" | "-e" | "-l"]),
        },
        "journalctl" => options_known(
            &without_relative_times(args),
            JOURNALCTL_FLAGS,
            JOURNALCTL_VALUED,
            JOURNALCTL_LONGS,
        ),
        "dmesg" => options_known(args, DMESG_FLAGS, DMESG_VALUED, DMESG_LONGS),
        "sensors" => options_within(args, SENSORS_FLAGS, SENSORS_LONGS),
        "crontab" => matches!(args, ["-l"] | ["-l", "-u", _] | ["-u", _, "-l"]),
        "timedatectl" => none_or_first_in(args, TIMEDATECTL_READS) && systemd_options(args),
        "hostnamectl" => none_or_first_in(args, &["status"]) && systemd_options(args),
        "loginctl" => none_or_first_in(args, LOGINCTL_READS) && systemd_options(args),
        "resolvectl" => none_or_first_in(args, RESOLVECTL_READS) && systemd_options(args),
        // chronyc joins its arguments into one command, so every word counts.
        "chronyc" => match args {
            [verb] => CHRONYC_READS.contains(verb),
            [verb, option] => CHRONYC_READS.contains(verb) && CHRONYC_OPTIONS.contains(option),
            _ => false,
        },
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

/// No `-f`: it sends each line of a file as a question.
const DIG_FLAGS: &str = "46imruvh";
const DIG_VALUED: &str = "bcpqtx";

fn network_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "dig" => options_known(args, DIG_FLAGS, DIG_VALUED, &[]),
        "ip" => ip_reads(args),
        // No interface name: asking for one by name can load a kernel module.
        "ifconfig" => args.iter().all(|a| IFCONFIG_OPTIONS.contains(a)),
        "netstat" => options_within(args, NETSTAT_FLAGS, NETSTAT_LONGS),
        "top" => options_within(args, TOP_FLAGS, &[]),
        "ss" => options_known(args, SS_FLAGS, SS_VALUED, SS_LONGS),
        "hostname" => args.iter().all(|a| HOSTNAME_OPTIONS.contains(a)),
        "lsof" => options_known(args, LSOF_FLAGS, LSOF_VALUED, &[]),
        "lspci" => options_known(args, LSPCI_FLAGS, LSPCI_VALUED, &[]),
        "ping" | "ping6" => options_known(args, PING_FLAGS, PING_VALUED, &[]),
        "ufw" => first_in(args, &["status"]),
        "iptables" | "ip6tables" => {
            options_within(args, IPTABLES_SHORTS, IPTABLES_LONGS)
                && (has_short(args, "LS") || has_long(args, &["--list"]))
        }
        // nft joins its arguments and splits them again at each `;`.
        "nft" => match after_leading(args, NFT_OPTIONS) {
            ["list", rest @ ..] => no_options(rest) && !args.iter().any(|a| a.contains(';')),
            _ => false,
        },
        _ => return None,
    })
}

fn text_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "sort" => options_known(args, SORT_FLAGS, SORT_VALUED, SORT_LONGS),
        "uniq" => {
            options_known(args, UNIQ_FLAGS, UNIQ_VALUED, UNIQ_LONGS)
                && nothing_after_first_operand(args)
        }
        "file" => options_within(args, FILE_FLAGS, FILE_LONGS),
        "pgrep" => options_known(args, PGREP_FLAGS, PGREP_VALUED, &[]),
        // No options: on some systems one names a file for the checksum.
        "cksum" => no_options(args),
        "date" => date_reads(args),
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
        "docker" | "podman" => return Some(container_tool_reads(args)),
        "docker-compose" => {
            let known = options_within(args, CONTAINER_SHORT_OPTIONS, CONTAINER_LONG_OPTIONS);
            return Some(known && first_in(args, COMPOSE_READS));
        }
        _ => {}
    }
    text_tool_reads(head, args)
        .or_else(|| system_tool_reads(head, args))
        .or_else(|| network_tool_reads(head, args))
        .or_else(|| package_tool_reads(head, args))
        .or_else(|| system::reads(head, args))
}

/// True when this one command is a known reading form.
pub(crate) fn is_read_form(head: &str, args: &[String]) -> bool {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    listed_form_reads(head, &args) == Some(true)
}

/// Passes when one stage is a known reading form, both as tcsh runs it
/// and as sh runs it.
fn check_stage(stage: &Stage) -> Result<(), NotRead> {
    check_words(stage)?;
    if stage.descriptors.is_empty() {
        return Ok(());
    }
    check_words(&stage.without_descriptors())
}

/// Passes when the words of one stage are a known reading form.
fn check_words(stage: &Stage) -> Result<(), NotRead> {
    let (head, args) = stage.words.split_first().ok_or(NotRead::Empty)?;
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match listed_form_reads(head, &args) {
        Some(true) if stage.wildcard && !FREE.contains(&head.as_str()) => {
            Err(NotRead::Wildcard(head.clone()))
        }
        Some(true) if stage.fed && system::sends_its_input(head, &args) => {
            Err(NotRead::Fed(head.clone()))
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
