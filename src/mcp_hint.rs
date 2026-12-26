//! What to do about an ssh connection that failed, for the client that asked.

use crate::messages::ai as text;

/// The lines ssh prints for each known failure: how the line starts, what it
/// holds and the advice for it. The first match counts: a changed host key
/// also prints the general line.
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
    // Follows `user@host`, so it has no fixed start.
    ("", ": Permission denied (", text::HINT_LOGIN_REFUSED),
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
const CONNECT: &str = "ssh: connect to host ";
const FORWARD: &str = "channel 0: open failed: connect failed: ";
/// What ssh prints when the connection to a jump host is gone.
const JUMP_CLOSED: &str = "Connection closed by UNKNOWN port 65535";

/// The advice for a failed ssh connection. `None` when the command itself
/// failed or the reason is not a known one.
pub(crate) fn for_exit(exit_code: i32, stdout: &str, stderr: &str) -> Option<String> {
    use crate::connection::{SshExitClass, classify_ssh_exit};
    if !matches!(classify_ssh_exit(exit_code), SshExitClass::TransportFailure) {
        return None;
    }
    // Every known failure comes before the command starts.
    if !stdout.is_empty() {
        return None;
    }
    let (start, _, hint) = HINTS.iter().find(|(start, holds, _)| {
        stderr
            .lines()
            .any(|line| line.starts_with(start) && line.contains(holds))
    })?;
    if *start != FORWARD && stderr.contains(JUMP_CLOSED) {
        return Some(format!("{} {hint}", text::HINT_JUMP_HOST));
    }
    Some(hint.to_string())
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
        // The command gave output, so the connection was there.
        assert_eq!(for_exit(SSH_FAILED, "step 1\n", refused), None);
        for other in [
            "something else\n",
            "curl: (7) Connection refused\n",
            "sh: /srv/run: Permission denied\n",
        ] {
            assert_eq!(for_exit(SSH_FAILED, "", other), None, "{other}");
        }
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
