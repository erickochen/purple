//! What to do about an ssh connection that failed, for the client that asked.

use crate::mcp_exit::{SshEnd, ssh_end};
use crate::messages::ai as text;

/// The lines ssh prints for each failure with advice: how the line starts,
/// what it holds and the advice for it. The first match counts: a changed
/// host key also prints the general line.
const HINTS: [(&str, &str, &str); 13] = [
    (
        "@",
        "REMOTE HOST IDENTIFICATION HAS CHANGED",
        text::HINT_HOST_KEY_CHANGED,
    ),
    (
        "Host key verification failed",
        "",
        text::HINT_HOST_KEY_UNKNOWN,
    ),
    (
        "Received disconnect from ",
        "Too many authentication failures",
        text::HINT_TOO_MANY_KEYS,
    ),
    // ssh ends this line with a period, which a command that could not open
    // a file does not.
    (LOGIN_REFUSED, ").", text::HINT_LOGIN_REFUSED),
    (
        "ssh: Could not resolve hostname ",
        "",
        text::HINT_NAME_UNKNOWN,
    ),
    (CONNECT, "Connection refused", text::HINT_CONNECTION_REFUSED),
    (CONNECT, "Connection timed out", text::HINT_UNREACHABLE),
    (CONNECT, "Operation timed out", text::HINT_UNREACHABLE),
    (CONNECT, "No route to host", text::HINT_UNREACHABLE),
    (CONNECT, "Network is unreachable", text::HINT_UNREACHABLE),
    // A jump host that works says this about the host behind it.
    (FORWARD, "Connection refused", text::HINT_CONNECTION_REFUSED),
    (FORWARD, "timed out", text::HINT_UNREACHABLE),
    (FORWARD, "No route to host", text::HINT_UNREACHABLE),
];
const LOGIN_REFUSED: &str = "Permission denied (";
const CONNECT: &str = "ssh: connect to host ";
const FORWARD: &str = "channel 0: open failed: connect failed: ";
/// What ssh prints when the connection to a jump host is gone.
const JUMP_CLOSED: &str = "Connection closed by UNKNOWN port 65535";

/// The start and the parts of the lines ssh prints for a failure without
/// advice. Each comes before the command starts. A line ssh also prints in an
/// open session, such as `Connection reset by`, does not belong here.
const OTHER_FAILURES: [(&str, &[&str]); 10] = [
    ("Cannot execute command-line and remote command.", &[]),
    (CONNECT, &[]),
    ("kex_exchange_identification: ", &[]),
    ("ssh_exchange_identification: ", &[]),
    ("Connection closed by ", &[" port "]),
    ("Connection to ", &[" port ", " timed out"]),
    ("Connection timed out during banner exchange", &[]),
    ("Unable to negotiate with ", &[]),
    ("Bad owner or permissions on ", &[]),
    // Follows the path of the config file.
    ("/", &[" bad configuration options"]),
];

/// True when a line of `stderr` starts with `start` and contains all of
/// `holds`. The `user@host: ` ssh puts in front of a refused login is no part
/// of the line.
fn says(stderr: &str, start: &str, holds: &[&str]) -> bool {
    stderr.lines().any(|line| {
        let said = match line.split_once(": ") {
            Some((who, said)) if is_login(who) && said.starts_with(LOGIN_REFUSED) => said,
            _ => line,
        };
        said.starts_with(start) && holds.iter().all(|part| said.contains(part))
    })
}

fn is_login(who: &str) -> bool {
    who.contains('@') && !who.contains(char::is_whitespace)
}

/// True when ssh printed an error it only gives before a command starts.
pub(crate) fn has_connection_error(stderr: &str) -> bool {
    let advised = HINTS
        .iter()
        .any(|(start, holds, _)| says(stderr, start, &[holds]));
    advised
        || OTHER_FAILURES
            .iter()
            .any(|(start, holds)| says(stderr, start, holds))
}

/// The advice for a failed ssh connection. An exit code 255 without a failed
/// connection gets a note that says so. `None` in every other case.
pub(crate) fn for_exit(exit_code: i32, stdout: &str, stderr: &str) -> Option<String> {
    match ssh_end(exit_code, stdout, stderr) {
        SshEnd::NotReached => advice(stderr),
        SshEnd::NoExitCode => Some(text::HINT_NO_EXIT_CODE.to_string()),
        SshEnd::Exit(_) | SshEnd::Dropped => None,
    }
}

fn advice(stderr: &str) -> Option<String> {
    let (start, _, hint) = HINTS
        .iter()
        .find(|(start, holds, _)| says(stderr, start, &[holds]))?;
    if *start != FORWARD && says(stderr, JUMP_CLOSED, &[]) {
        return Some(format!("{} {hint}", text::HINT_JUMP_HOST));
    }
    Some(hint.to_string())
}

/// The `hint` of a command that came back with its output. A failed
/// connection can also be one the command made itself, so that is said with
/// and without advice.
pub(crate) fn for_command(exit_code: i32, stdout: &str, stderr: &str) -> Option<String> {
    let hint = for_exit(exit_code, stdout, stderr);
    if ssh_end(exit_code, stdout, stderr) != SshEnd::NotReached {
        return hint;
    }
    let nested = text::HINT_NESTED_SSH;
    Some(hint.map_or_else(|| nested.to_string(), |hint| format!("{hint} {nested}")))
}

/// `message` with the advice behind it when there is one.
pub(crate) fn with_hint(message: String, exit_code: i32, stdout: &str, stderr: &str) -> String {
    match for_exit(exit_code, stdout, stderr) {
        Some(hint) => format!("{message}\n{hint}"),
        None => message,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SSH_FAILED: i32 = 255;

    #[test]
    fn each_known_failure_has_its_own_advice() {
        let cases = [
            (
                "ops@10.0.0.5: Permission denied (publickey).\r\n",
                text::HINT_LOGIN_REFUSED,
            ),
            (
                "Received disconnect from 10.0.0.5 port 22:2: Too many authentication failures\r\n",
                text::HINT_TOO_MANY_KEYS,
            ),
            (
                "Host key verification failed.\r\n",
                text::HINT_HOST_KEY_UNKNOWN,
            ),
            (
                "@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\r\nHost key verification failed.\r\n",
                text::HINT_HOST_KEY_CHANGED,
            ),
            (
                "ssh: Could not resolve hostname web: nodename nor servname provided\r\n",
                text::HINT_NAME_UNKNOWN,
            ),
            (
                "ssh: connect to host 127.0.0.1 port 1: Connection refused\r\n",
                text::HINT_CONNECTION_REFUSED,
            ),
            (
                "ssh: connect to host 10.0.0.5 port 22: Operation timed out\r\n",
                text::HINT_UNREACHABLE,
            ),
            (
                "ssh: connect to host 10.0.0.5 port 22: Connection timed out\r\n",
                text::HINT_UNREACHABLE,
            ),
            (
                "ssh: connect to host 10.0.0.5 port 22: No route to host\r\n",
                text::HINT_UNREACHABLE,
            ),
            (
                "ssh: connect to host 10.0.0.5 port 22: Network is unreachable\r\n",
                text::HINT_UNREACHABLE,
            ),
            (
                "channel 0: open failed: connect failed: Connection refused\r\nstdio forwarding failed\r\nConnection closed by UNKNOWN port 65535\r\n",
                text::HINT_CONNECTION_REFUSED,
            ),
        ];
        for (stderr, hint) in cases {
            let given = for_exit(SSH_FAILED, "", stderr);
            assert_eq!(given.as_deref(), Some(hint), "{stderr}");
        }
    }

    #[test]
    fn a_failing_jump_host_is_named_as_the_one_to_look_at() {
        let closed = "Connection closed by UNKNOWN port 65535\r\n";
        for (line, hint) in [
            (
                "ssh: connect to host 127.0.0.1 port 1: Connection refused\r\n",
                text::HINT_CONNECTION_REFUSED,
            ),
            (
                "ops@jump: Permission denied (publickey).\r\n",
                text::HINT_LOGIN_REFUSED,
            ),
        ] {
            let given = for_exit(SSH_FAILED, "", &format!("{line}{closed}")).unwrap();
            assert_eq!(given, format!("{} {hint}", text::HINT_JUMP_HOST));
        }
    }

    #[test]
    fn a_command_that_failed_on_the_host_gets_no_advice() {
        let refused = "ssh: connect to host 10.0.0.9 port 22: Connection refused\r\n";
        for code in [0, 1, 7, 254] {
            assert_eq!(for_exit(code, "", refused), None, "{code}");
        }
        let note = Some(text::HINT_NO_EXIT_CODE.to_string());
        // The command gave output, so the connection was there.
        assert_eq!(for_exit(SSH_FAILED, "step 1\n", refused), note);
        for other in [
            "",
            "something else\n",
            "curl: (7) Connection refused\n",
            "sh: /srv/run: Permission denied\n",
        ] {
            assert_eq!(for_exit(SSH_FAILED, "", other), note, "{other}");
            assert_eq!(for_command(SSH_FAILED, "", other), note, "{other}");
        }
    }

    #[test]
    fn a_connection_error_without_advice_is_known_all_the_same() {
        let closed = "Connection closed by 10.0.0.9 port 22\r\n";
        assert!(has_connection_error(closed));
        assert_eq!(for_exit(SSH_FAILED, "", closed), None);
        // The command can have made that connection itself.
        let nested = Some(text::HINT_NESTED_SSH.to_string());
        assert_eq!(for_command(SSH_FAILED, "", closed), nested);
    }

    #[test]
    fn a_dropped_connection_gets_no_advice() {
        let closed = "Connection to 10.0.0.5 closed by remote host.\r\n";
        assert_eq!(for_exit(SSH_FAILED, "step 1\n", closed), None);
    }

    #[test]
    fn a_connection_the_command_made_itself_is_named_as_a_cause() {
        let refused = "ssh: connect to host 10.0.0.9 port 22: Connection refused\r\n";
        let given = for_command(SSH_FAILED, "", refused).unwrap();
        assert!(given.starts_with(text::HINT_CONNECTION_REFUSED));
        assert!(given.ends_with(text::HINT_NESTED_SSH));
    }

    #[test]
    fn the_advice_follows_the_message() {
        let refused = "ssh: connect to host 10.0.0.9 port 22: Connection refused\r\n";
        assert_eq!(with_hint("Failed".into(), 1, "", refused), "Failed");
        assert_eq!(
            with_hint("Failed".into(), SSH_FAILED, "", refused),
            format!("Failed\n{}", text::HINT_CONNECTION_REFUSED)
        );
    }
}
