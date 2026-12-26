//! The reading forms of tools that show certificates, updates, memory, disks
//! and services on Linux, macOS and BSD.

use super::{
    after_leading, first_in, long_name, no_options, only_options, options_known, options_within,
};

/// What `openssl x509` can show of a certificate.
const X509_SHOWS: &[&str] = &[
    "-noout",
    "-enddate",
    "-startdate",
    "-dates",
    "-subject",
    "-issuer",
    "-serial",
    "-fingerprint",
    "-sha256",
    "-sha1",
    "-text",
    "-modulus",
    "-pubkey",
    "-ocsp_uri",
    "-hash",
    "-purpose",
];
const X509_VALUED: &[&str] = &[
    "-in",
    "-inform",
    "-checkend",
    "-checkhost",
    "-ext",
    "-nameopt",
    "-dateopt",
];
/// Not `-quiet` or `-ign_eof`: they keep the connection open.
const S_CLIENT_FLAGS: &[&str] = &[
    "-showcerts",
    "-brief",
    "-status",
    "-tls1_2",
    "-tls1_3",
    "-verify_return_error",
];
const S_CLIENT_VALUED: &[&str] = &["-connect", "-servername", "-starttls", "-alpn"];
const VERIFY_VALUED: &[&str] = &["-CAfile", "-untrusted"];
const REQUEST_SHOWS: &[&str] = &["-noout", "-text", "-subject"];
const REVOCATION_SHOWS: &[&str] = &["-noout", "-text", "-issuer", "-lastupdate", "-nextupdate"];

/// Reads a certificate from a file, a pipe or a TLS service.
fn openssl_reads(args: &[&str]) -> bool {
    match args {
        ["version", rest @ ..] => whole_options_known(rest, &["-a"], &[], is_plain_value),
        ["x509", rest @ ..] => whole_options_known(rest, X509_SHOWS, X509_VALUED, is_plain_value),
        ["s_client", rest @ ..] => {
            rest.contains(&"-connect")
                && whole_options_known(rest, S_CLIENT_FLAGS, S_CLIENT_VALUED, is_host_and_port)
        }
        ["verify", rest @ ..] => {
            let (files, options): (Vec<&str>, Vec<&str>) = split_operands(rest, VERIFY_VALUED);
            files.iter().all(|file| is_plain_value(file))
                && whole_options_known(&options, &[], VERIFY_VALUED, is_plain_value)
        }
        // Without a file to read, `req` starts a new request.
        ["req", rest @ ..] => {
            rest.contains(&"-in")
                && whole_options_known(rest, REQUEST_SHOWS, &["-in"], is_plain_value)
        }
        ["crl", rest @ ..] => whole_options_known(rest, REVOCATION_SHOWS, &["-in"], is_plain_value),
        _ => false,
    }
}

/// The trailing arguments behind the options, then the options themselves.
fn split_operands<'a>(args: &[&'a str], valued: &[&str]) -> (Vec<&'a str>, Vec<&'a str>) {
    let mut at = 0;
    while args.get(at).is_some_and(|arg| valued.contains(arg)) {
        at += 2;
    }
    let at = at.min(args.len());
    (args[at..].to_vec(), args[..at].to_vec())
}

/// For tools with long options behind a single dash. Each argument has to
/// be in `flags` or stand in `valued` with a value that `value_fits`.
fn whole_options_known(
    args: &[&str],
    flags: &[&str],
    valued: &[&str],
    value_fits: impl Fn(&str) -> bool,
) -> bool {
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        // tcsh leaves the 2 of `2>/dev/null` behind as an argument. openssl
        // itself stops at a stray number.
        let number = !arg.is_empty() && arg.chars().all(|c| c.is_ascii_digit());
        let known = number
            || flags.contains(arg)
            || (valued.contains(arg) && rest.next().is_some_and(|value| value_fits(value)));
        if !known {
            return false;
        }
    }
    true
}

/// False for an option and for a value with a colon, which openssl can take
/// as an address to fetch from.
fn is_plain_value(value: &str) -> bool {
    !value.starts_with('-') && !value.contains(':')
}

/// True for a host name or an address. A port may follow.
fn is_host_and_port(value: &str) -> bool {
    let plain =
        |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '[' | ']');
    value.chars().all(plain)
        && value.starts_with(|c: char| c.is_ascii_alphanumeric() || matches!(c, '[' | ':'))
}

/// True for a command that sends its input to another machine.
pub(super) fn sends_its_input(head: &str, args: &[&str]) -> bool {
    head == "openssl" && args.first() == Some(&"s_client")
}

/// True for a command that has nothing of the host to pass on.
pub(super) fn says_nothing(words: &[String]) -> bool {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    matches!(words[..], ["true"] | ["echo"] | ["echo", "Q"])
}

const YUM_READS: &[&str] = &[
    "list",
    "info",
    "search",
    "repolist",
    "provides",
    "check-update",
    "check-upgrade",
    "updateinfo",
];
const YUM_OPTIONS: &[&str] = &[
    "--installed",
    "--available",
    "--upgrades",
    "--updates",
    "--security",
    "--all",
    "--showduplicates",
    "-q",
    "--quiet",
];
const RESTART_OPTIONS: &[&str] = &["-r", "--reboothint", "-s", "--services"];
const ZYPPER_OPTIONS: &[&str] = &["-n", "--non-interactive", "-q", "--quiet", "--no-refresh"];
const ZYPPER_READS: &[&str] = &[
    "list-updates",
    "lu",
    "list-patches",
    "lp",
    "patch-check",
    "pchk",
    "needs-rebooting",
    "repos",
    "lr",
    "search",
    "se",
    "info",
    "if",
];
const APK_LIST_OPTIONS: &[&str] = &["-u", "--upgradeable", "-I", "--installed"];
const APT_MARK_READS: &[&str] = &["showhold", "showmanual", "showauto"];
/// No `-F` for audit: it fetches a new database.
const PKG_AUDIT_FLAGS: &str = "qr";
const PKG_INFO_FLAGS: &str = "aABbDdefIklOpqRrsCgix";
const PKG_VERSION_FLAGS: &str = "IPRhoqvU";
const PKG_VERSION_VALUED: &str = "lL";

fn update_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "yum" | "dnf" => match after_leading(args, &["-q", "--quiet"]) {
            ["needs-restarting", rest @ ..] => rest.iter().all(|a| RESTART_OPTIONS.contains(a)),
            verb => first_in(verb, YUM_READS) && only_options(verb, YUM_OPTIONS),
        },
        "needs-restarting" => args.iter().all(|a| RESTART_OPTIONS.contains(a)),
        "zypper" => match after_leading(args, ZYPPER_OPTIONS) {
            [verb, rest @ ..] => ZYPPER_READS.contains(verb) && no_options(rest),
            [] => false,
        },
        "apk" => match args {
            ["list", rest @ ..] => only_options(rest, APK_LIST_OPTIONS),
            _ => first_in(args, &["info", "version"]) && no_options(args),
        },
        "apt-mark" => first_in(args, APT_MARK_READS) && no_options(args),
        "softwareupdate" => matches!(args, ["-l" | "--list" | "--history"]),
        // On a host without pkg this stops with an error, because there is
        // no terminal to confirm its installation on.
        "pkg" => match args {
            ["info", rest @ ..] => options_within(rest, PKG_INFO_FLAGS, &[]),
            ["version", rest @ ..] => {
                options_known(rest, PKG_VERSION_FLAGS, PKG_VERSION_VALUED, &[])
            }
            ["audit", rest @ ..] => options_within(rest, PKG_AUDIT_FLAGS, &[]),
            _ => false,
        },
        "pkg_info" => args.iter().all(|a| matches!(*a, "-a" | "-q")),
        "syspatch" => matches!(args, ["-c" | "-l"]),
        _ => return None,
    })
}

/// No `-c`: zpool runs a script with it.
const ZPOOL_FLAGS: &str = "DigLpPstvxH";
const ZPOOL_VALUED: &str = "oT";
const ZFS_FLAGS: &str = "rHp";
const ZFS_VALUED: &str = "dosSt";
const SMARTCTL_OPTIONS: &[&str] = &[
    "-H",
    "--health",
    "-a",
    "--all",
    "-i",
    "--info",
    "-A",
    "--attributes",
    "-x",
    "--xall",
    "-d",
    "--scan",
];
const DISKUTIL_OPTIONS: &[&str] = &["-plist", "-all"];
const PROFILER_OPTIONS: &[&str] = &["-json", "-xml", "-listDataTypes", "-detailLevel"];

fn hardware_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        // With an option it puts pressure on the memory.
        "memory_pressure" => args.is_empty(),
        "swapctl" => matches!(args, ["-l" | "-s" | "-lk" | "-sk"]),
        "zpool" => {
            first_in(args, &["status", "list", "get"])
                && options_known(args, ZPOOL_FLAGS, ZPOOL_VALUED, &[])
        }
        "zfs" => {
            first_in(args, &["list", "get"]) && options_known(args, ZFS_FLAGS, ZFS_VALUED, &[])
        }
        "smartctl" => only_options(args, SMARTCTL_OPTIONS),
        "diskutil" => match args {
            ["list" | "info" | "listFilesystems", rest @ ..] | ["apfs", "list", rest @ ..] => {
                only_options(rest, DISKUTIL_OPTIONS)
            }
            _ => false,
        },
        "system_profiler" => only_options(args, PROFILER_OPTIONS),
        _ => return None,
    })
}

const FIREWALL_LONGS: &[&str] = &[
    "--state",
    "--permanent",
    "--zone",
    "--list-all",
    "--list-all-zones",
    "--list-ports",
    "--list-services",
    "--list-rich-rules",
    "--list-interfaces",
    "--list-sources",
    "--list-forward-ports",
    "--get-active-zones",
    "--get-default-zone",
    "--get-zones",
    "--get-services",
    "--info-zone",
    "--info-service",
];
const LOG_SHOW_LONGS: &[&str] = &[
    "--last",
    "--start",
    "--end",
    "--predicate",
    "--process",
    "--style",
    "--info",
    "--debug",
    "--no-pager",
];
const LAUNCHCTL_READS: &[&str] = &["list", "print", "print-disabled"];
const RCCTL_READS: &[&str] = &["ls", "check", "get", "getdef"];
const RC_STATUS_FLAGS: &str = "aclmrsSuC";
const RC_STATUS_LONGS: &[&str] = &[
    "--all",
    "--crashed",
    "--list",
    "--manual",
    "--servicelist",
    "--unused",
    "--nocolor",
];

fn service_tool_reads(head: &str, args: &[&str]) -> Option<bool> {
    Some(match head {
        "launchctl" => first_in(args, LAUNCHCTL_READS) && no_options(args),
        "rcctl" => first_in(args, RCCTL_READS) && no_options(args),
        "rc-status" => options_within(args, RC_STATUS_FLAGS, RC_STATUS_LONGS),
        "firewall-cmd" => !args.is_empty() && options_within(args, "", FIREWALL_LONGS),
        // Only with its path. zsh has a `log` of its own and Android has one
        // that writes a log line.
        "/usr/bin/log" => match args {
            ["show", rest @ ..] => {
                // Without a start it shows every line the system kept.
                rest.iter()
                    .filter_map(|a| long_name(a))
                    .any(|a| matches!(a, "--last" | "--start"))
                    && options_within(rest, "", LOG_SHOW_LONGS)
            }
            _ => false,
        },
        _ => return None,
    })
}

/// Whether one of these tools reads with these arguments. `None` when the
/// tool is not one of them.
pub(super) fn reads(head: &str, args: &[&str]) -> Option<bool> {
    if head == "openssl" {
        return Some(openssl_reads(args));
    }
    update_tool_reads(head, args)
        .or_else(|| hardware_tool_reads(head, args))
        .or_else(|| service_tool_reads(head, args))
}

#[cfg(test)]
#[path = "mcp_reads_system_tests.rs"]
mod tests;
