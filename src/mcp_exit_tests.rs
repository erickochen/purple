use super::*;

const SSH_FAILED: i32 = 255;

/// What ssh prints before anything else when it does not keep host keys.
const KEY_ADDED: &str =
    "Warning: Permanently added '[127.0.0.1]:2222' (ED25519) to the list of known hosts.\r\n";

/// Checks the end of an exit 255 with and without the line about a host key.
fn ends_as(end: SshEnd, stdout: &str, stderr: &str) {
    assert_eq!(ssh_end(SSH_FAILED, stdout, stderr), end, "{stderr:?}");
    let warned = format!("{KEY_ADDED}{stderr}");
    assert_eq!(ssh_end(SSH_FAILED, stdout, &warned), end, "{warned:?}");
}

#[test]
fn every_other_exit_code_is_that_of_the_command() {
    let refused = "ssh: connect to host 10.0.0.9 port 22: Connection refused\r\n";
    for code in [-1, 0, 1, 7, 254] {
        assert_eq!(ssh_end(code, "", ""), SshEnd::Exit(code));
        assert_eq!(ssh_end(code, "", refused), SshEnd::Exit(code));
    }
}

#[test]
fn a_command_that_exits_255_itself_has_no_connection_error() {
    ends_as(SshEnd::NoExitCode, "", "own error text\n");
    ends_as(SshEnd::NoExitCode, "some output\n", "");
}

#[test]
fn a_command_ended_by_a_signal_has_no_connection_error() {
    ends_as(SshEnd::NoExitCode, "", "");
}

#[test]
fn a_connection_cut_during_the_command_is_dropped() {
    let closed = "Connection to 127.0.0.1 closed by remote host.\r\n";
    ends_as(SshEnd::Dropped, "the output so far\n", closed);
    ends_as(SshEnd::Dropped, "", closed);
    let silent = "Timeout, server 127.0.0.1 not responding.\r\n";
    ends_as(SshEnd::Dropped, "the output so far\n", silent);
    let reset = "Read from remote host 127.0.0.1: Connection reset by peer\r\n";
    ends_as(SshEnd::Dropped, "the output so far\n", reset);
    let pipe = "client_loop: send disconnect: Broken pipe\r\n";
    ends_as(
        SshEnd::Dropped,
        "the output so far\n",
        &format!("{reset}{pipe}"),
    );
}

#[test]
fn a_drop_behind_unfinished_text_of_the_command_is_seen() {
    for end in [
        "Connection to 127.0.0.1 closed by remote host.\r\n",
        "Timeout, server 127.0.0.1 not responding.\r\n",
        "Read from remote host 127.0.0.1: Connection reset by peer\r\n",
        "client_loop: ssh_packet_write_poll: Connection to 127.0.0.1 port 2222: Broken pipe\r\n",
    ] {
        ends_as(SshEnd::Dropped, "", &format!("progress 50%{end}"));
        ends_as(SshEnd::Dropped, "", &format!("10%\r20%\r{end}"));
    }
}

#[test]
fn a_drop_is_seen_through_the_closing_log_lines() {
    // ssh prints the last two at LogLevel VERBOSE.
    let stderr = "Read from remote host 127.0.0.1: Connection reset by peer\r\n\
                  Transferred: sent 3772, received 3580 bytes, in 0.0 seconds\r\n\
                  Bytes per second: sent 152176.5, received 144430.5\r\n";
    ends_as(SshEnd::Dropped, "", stderr);
}

#[test]
fn an_error_ssh_gives_before_and_during_a_command_claims_nothing() {
    for stderr in [
        "ssh_dispatch_run_fatal: Connection to 127.0.0.1 port 2222: Connection corrupted\r\n",
        "Received disconnect from 127.0.0.1 port 2222:2: Timeout\r\nDisconnected from 127.0.0.1 port 2222\r\n",
        "Connection reset by 127.0.0.1 port 2222\r\n",
        "Connection to db timed out\n",
    ] {
        ends_as(SshEnd::NoExitCode, "", stderr);
    }
}

#[test]
fn a_connection_that_drops_after_a_refusal_of_the_command_is_dropped() {
    // The command runs ssh itself, prints why that failed and then loses its
    // own connection.
    for refusal in [
        "ops@10.0.0.9: Permission denied (publickey).\r\n",
        "ssh: connect to host 10.0.0.9 port 22: Connection refused\r\n",
    ] {
        for end in [
            "Connection to 127.0.0.1 closed by remote host.\r\n",
            "Timeout, server 127.0.0.1 not responding.\r\n",
            "Read from remote host 127.0.0.1: Connection reset by peer\r\n",
        ] {
            ends_as(SshEnd::Dropped, "", &format!("{refusal}{end}"));
        }
    }
}

#[test]
fn a_jump_host_that_fails_first_is_not_reached() {
    // ssh prints the line about the host behind the jump host last.
    let closed = "Connection closed by UNKNOWN port 65535\r\n";
    for jump in [
        "Host key verification failed.\r\n",
        "Connection to jump closed by remote host.\r\n",
        "Timeout, server jump not responding.\r\n",
        "Read from remote host jump: Connection reset by peer\r\n",
    ] {
        ends_as(SshEnd::NotReached, "", &format!("{jump}{closed}"));
    }
}

#[test]
fn a_known_connection_error_means_the_host_was_not_reached() {
    for stderr in [
        "Permission denied (publickey).\r\n",
        "ops@10.0.0.5: Permission denied (publickey,password).\r\n",
        "Host key verification failed.\r\n",
        "Host key verification failed.\r\nConnection closed by UNKNOWN port 65535\r\n",
        "Cannot execute command-line and remote command.\r\n",
        "ssh: connect to host 127.0.0.1 port 1: Connection refused\r\n",
        "ssh: connect to host 10.0.0.5 port 22: Connection reset by peer\r\n",
        "ssh: Could not resolve hostname web: nodename nor servname provided\r\n",
        "kex_exchange_identification: Connection closed by remote host\r\nConnection closed by 127.0.0.1 port 2222\r\n",
        "Connection closed by 127.0.0.1 port 39222\r\n",
        "Connection to 127.0.0.1 port 2222 timed out\r\n",
        "Connection timed out during banner exchange\r\nConnection to 127.0.0.1 port 2222 timed out\r\n",
        "Unable to negotiate with 127.0.0.1 port 2222: no matching cipher found. Their offer: x\r\n",
        "Bad owner or permissions on /home/u/.ssh/config\r\n",
        "/home/u/.ssh/config: line 4: Bad configuration option: bogus\r\n/home/u/.ssh/config: terminating, 1 bad configuration options\r\n",
        "Connection to jump closed by remote host.\r\nkex_exchange_identification: Connection closed by remote host\r\n",
    ] {
        ends_as(SshEnd::NotReached, "", stderr);
        // Output means the command started, so the line is its own.
        ends_as(SshEnd::NoExitCode, "step 1\n", stderr);
    }
}

#[test]
fn a_connection_error_counts_only_at_the_start_of_a_line() {
    for stderr in [
        "deploy: Host key verification failed.\n",
        "see ssh: connect to host db port 22: Connection refused\n",
        "sh: /srv/run: Permission denied\n",
        "git: cannot open x: Permission denied (publickey).\n",
        "app@v2: Permission denied (os error 13)\n",
        "Permission denied (os error 13)\n",
        "curl: (7) Connection refused\n",
    ] {
        ends_as(SshEnd::NoExitCode, "", stderr);
    }
}
