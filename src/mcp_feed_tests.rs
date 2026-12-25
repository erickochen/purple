use super::*;

const RAN: &str = r#"{"ts":"2026-11-09T14:32:00Z","tool":"run_command","args":{"alias":"web-1","command":"df -h"},"outcome":"allowed","reason":null,"decision":"ran","client":"Cursor","severity":"ReadOnly","limit":"read-only","tag":"prod"}"#;
const DENIED: &str = r#"{"ts":"2026-11-09T14:33:02Z","tool":"run_command","args":{"alias":"web-1","command":"systemctl restart nginx"},"outcome":"denied","reason":"read-only limit","decision":"denied","client":"Cursor","severity":"WritesState","category":"Service","limit":"read-only","tag":"prod"}"#;
/// A record as purple 3.x wrote it.
const OLD: &str = r#"{"args":{"alias":"db-1"},"outcome":"allowed","reason":null,"tool":"get_host","ts":"2026-11-09T13:51:27Z"}"#;

fn log_with(lines: &[&str]) -> (tempfile::TempDir, std::path::PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-audit.log");
    let mut body = lines.join("\n");
    body.push('\n');
    std::fs::write(&path, body).unwrap();
    (dir, path)
}

fn read(path: &Path) -> Feed {
    read_tail(path, AI_FEED_TAIL_BYTES, AI_FEED_MAX_ROWS)
}

#[test]
fn a_missing_or_empty_log_is_an_empty_feed() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(read(&dir.path().join("none.log")), Feed::default());
    let (_dir, path) = log_with(&[]);
    assert_eq!(read(&path), Feed::default());
}

#[test]
fn rows_come_newest_first_with_every_field() {
    let (_dir, path) = log_with(&[RAN, DENIED]);
    let feed = read(&path);
    assert!(!feed.cut);
    assert_eq!(feed.rows.len(), 2);
    let denied = &feed.rows[0];
    assert_eq!(denied.ts, "2026-11-09T14:33:02Z");
    assert_eq!(denied.tool, "run_command");
    assert_eq!(denied.host.as_deref(), Some("web-1"));
    assert_eq!(denied.command.as_deref(), Some("systemctl restart nginx"));
    assert_eq!(denied.summary(), "systemctl restart nginx");
    assert_eq!(denied.client.as_deref(), Some("Cursor"));
    assert_eq!(denied.decision, "denied");
    assert_eq!(denied.reason.as_deref(), Some("read-only limit"));
    assert_eq!(denied.severity.as_deref(), Some("WritesState"));
    assert_eq!(denied.limit.as_deref(), Some("read-only"));
    assert_eq!(denied.tag.as_deref(), Some("prod"));
    assert_eq!(feed.rows[1].decision, "ran");
    assert_eq!(feed.rows[1].reason, None);
    assert_eq!(feed.rows[0].at - feed.rows[1].at, 62);
}

#[test]
fn a_record_without_a_decision_takes_one_from_its_outcome() {
    let denied = OLD.replace("allowed", "denied");
    let failed = OLD.replace("allowed", "error");
    let (_dir, path) = log_with(&[OLD, &denied, &failed]);
    let decisions: Vec<String> = read(&path)
        .rows
        .into_iter()
        .map(|row| row.decision)
        .collect();
    assert_eq!(decisions, ["rejected", "denied", "ran"]);
}

#[test]
fn a_container_call_is_summed_up_by_its_action_and_container() {
    let call = r#"{"ts":"2026-11-09T14:40:00Z","tool":"container_action","args":{"alias":"web-1","container_id":"nginx","action":"restart"},"outcome":"allowed","reason":null,"decision":"ran","client":"Cursor","severity":"WritesState"}"#;
    let list = r#"{"ts":"2026-11-09T14:41:00Z","tool":"list_containers","args":{"alias":"web-1"},"outcome":"allowed","reason":null,"decision":"ran","client":"Cursor","severity":"ReadOnly"}"#;
    let (_dir, path) = log_with(&[call, list]);
    let feed = read(&path);
    assert_eq!(feed.rows[1].summary(), "restart nginx");
    assert_eq!(feed.rows[0].summary(), "list_containers");
}

#[test]
fn a_record_without_a_command_is_summed_up_by_its_tool() {
    let (_dir, path) = log_with(&[OLD]);
    let row = &read(&path).rows[0];
    assert_eq!(row.command, None);
    assert_eq!(row.summary(), "get_host");
    assert_eq!(row.client, None);
}

#[test]
fn lines_that_are_no_record_are_skipped() {
    let (_dir, path) = log_with(&[RAN, "not json", "", "{\"tool\":1}", "[1,2]", DENIED]);
    assert_eq!(read(&path).rows.len(), 2);
}

#[test]
fn only_the_newest_rows_are_kept() {
    let lines: Vec<String> = (0..10)
        .map(|i| RAN.replace("df -h", &format!("echo {i}")))
        .collect();
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (_dir, path) = log_with(&refs);
    let feed = read_tail(&path, AI_FEED_TAIL_BYTES, 3);
    assert!(feed.cut);
    let commands: Vec<&str> = feed.rows.iter().map(FeedRow::summary).collect();
    assert_eq!(commands, ["echo 9", "echo 8", "echo 7"]);
}

#[test]
fn a_read_that_starts_inside_a_record_drops_that_record() {
    let (_dir, path) = log_with(&[RAN, DENIED, OLD]);
    // Room for the last record plus a part of the one before it.
    let tail = OLD.len() as u64 + 1 + 40;
    let feed = read_tail(&path, tail, AI_FEED_MAX_ROWS);
    assert!(feed.cut);
    assert_eq!(feed.rows.len(), 1);
    assert_eq!(feed.rows[0].tool, "get_host");
}

#[test]
fn a_read_that_starts_exactly_at_a_record_keeps_that_record() {
    let (_dir, path) = log_with(&[RAN, DENIED, OLD]);
    // Room for the last two records and their line breaks, to the byte.
    let tail = (DENIED.len() + 1 + OLD.len() + 1) as u64;
    let feed = read_tail(&path, tail, AI_FEED_MAX_ROWS);
    assert!(feed.cut);
    let tools: Vec<&str> = feed.rows.iter().map(FeedRow::summary).collect();
    assert_eq!(tools, ["get_host", "systemctl restart nginx"]);

    // One byte less begins inside the first of the two.
    let feed = read_tail(&path, tail - 1, AI_FEED_MAX_ROWS);
    assert_eq!(feed.rows.len(), 1);
}

#[test]
fn a_log_with_windows_line_ends_reads_the_same() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-audit.log");
    std::fs::write(&path, format!("{RAN}\r\n{DENIED}\r\n")).unwrap();
    assert_eq!(read(&path).rows.len(), 2);
}

#[test]
fn a_redacted_command_is_shown_as_the_log_holds_it() {
    let hidden = RAN.replace("df -h", "<redacted>");
    let (_dir, path) = log_with(&[&hidden]);
    assert_eq!(read(&path).rows[0].summary(), "<redacted>");
}

#[test]
fn control_characters_never_reach_a_row() {
    let line = RAN
        .replace("df -h", "echo \\u001b[2J\\u202e hidden")
        .replace("web-1", "web\\u0007-1");
    let (_dir, path) = log_with(&[&line]);
    let row = &read(&path).rows[0];
    for field in [row.summary(), row.host.as_deref().unwrap()] {
        assert!(
            field.chars().all(|c| !c.is_control() && c != '\u{202e}'),
            "{field:?}"
        );
    }
    assert!(row.summary().contains("hidden"));
}

#[test]
fn times_parse_to_seconds_since_the_epoch() {
    assert_eq!(parse_ts("1970-01-01T00:00:00Z"), Some(0));
    assert_eq!(parse_ts("1970-01-02T00:00:01Z"), Some(86_401));
    assert_eq!(parse_ts("2000-03-01T00:00:00Z"), Some(951_868_800));
    assert_eq!(parse_ts("2026-11-09T14:33:02Z"), Some(1_794_234_782));
    assert_eq!(parse_ts("2024-02-29T12:00:00Z"), Some(1_709_208_000));
    for bad in [
        "",
        "2026-11-09",
        "2026-11-09T14:33:02",
        "2026-13-09T14:33:02Z",
        "2026-11-09T24:00:00Z",
        "1969-12-31T23:59:59Z",
        // Parts no real time has, sized to break the arithmetic.
        "999999999999999999-01-01T00:00:00Z",
        "10000-01-01T00:00:00Z",
        "2026-11-09T14:33:18446744073709551615Z",
        "2026-11-09T14:33:61Z",
        "-2026-11-09T14:33:02Z",
        "yesterday",
    ] {
        assert_eq!(parse_ts(bad), None, "{bad}");
    }
}

#[test]
fn a_time_that_cannot_be_read_keeps_the_row() {
    let odd = RAN.replace("2026-11-09T14:32:00Z", "sometime");
    let (_dir, path) = log_with(&[&odd]);
    let row = &read(&path).rows[0];
    assert_eq!(row.at, 0);
    assert_eq!(row.ts, "sometime");
}

#[test]
fn the_feed_reads_what_the_server_writes() {
    use crate::mcp::{AuditEntry, AuditLog, AuditOutcome};
    use crate::mcp_policy::Limit;
    use crate::snippet_impact::{Category, Severity};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mcp-audit.log");
    let log = AuditLog::open(&path).unwrap();
    let args = serde_json::json!({"alias": "web-1", "command": "systemctl restart nginx"});
    log.record(&AuditEntry {
        tool: "run_command",
        args: &args,
        outcome: AuditOutcome::Denied,
        reason: Some("read-only limit"),
        decision: crate::mcp::DECISION_DENIED,
        client: Some("Cursor".into()),
        severity: Some(Severity::WritesState),
        category: Some(Category::Service),
        limit: Some(Limit::ReadOnly),
        tag: Some("prod".into()),
        log_commands: true,
    });
    let hidden = serde_json::json!({"alias": "db-1", "command": "psql -c 'select 1'"});
    log.record(&AuditEntry {
        log_commands: false,
        ..AuditEntry::basic("run_command", &hidden, AuditOutcome::Allowed)
    });
    let listing = serde_json::json!({});
    log.record(&AuditEntry::basic(
        "list_hosts",
        &listing,
        AuditOutcome::Allowed,
    ));

    let feed = read(&path);
    assert_eq!(feed.rows.len(), 3);
    let denied = &feed.rows[2];
    assert_eq!(denied.host.as_deref(), Some("web-1"));
    assert_eq!(denied.summary(), "systemctl restart nginx");
    assert_eq!(denied.decision, "denied");
    assert_eq!(denied.reason.as_deref(), Some("read-only limit"));
    assert_eq!(denied.client.as_deref(), Some("Cursor"));
    assert_eq!(denied.tag.as_deref(), Some("prod"));
    // The limit and the verdict come back as values the tab can put in words.
    assert_eq!(
        denied.limit.as_deref().and_then(Limit::parse),
        Some(Limit::ReadOnly)
    );
    assert_eq!(
        crate::messages::ai::severity_words(denied.severity.as_deref().unwrap()),
        "changes the host"
    );
    assert!(denied.at > 0, "the server's time parses");

    assert_eq!(feed.rows[1].summary(), "<redacted>");
    assert_eq!(feed.rows[1].decision, "ran");
    assert_eq!(feed.rows[0].summary(), "list_hosts");
    assert_eq!(feed.rows[0].host, None);
}

#[test]
fn every_severity_the_server_can_write_has_its_words() {
    use crate::snippet_impact::Severity;
    for severity in [
        Severity::ReadOnly,
        Severity::WritesState,
        Severity::Elevated,
        Severity::Critical,
    ] {
        let name = format!("{severity:?}");
        assert_ne!(
            crate::messages::ai::severity_words(&name),
            name,
            "{name} is shown in words"
        );
    }
    assert_eq!(crate::messages::ai::severity_words("NewOne"), "NewOne");
}

#[test]
fn a_result_and_its_reason_are_shown_in_words() {
    use crate::mcp_policy::DenyReason;
    use crate::messages::ai::{decision_words, reason_words};
    // A limit blocks. Only the user declines.
    assert_eq!(decision_words(crate::mcp::DECISION_DENIED), "blocked");
    assert_eq!(decision_words(crate::mcp::DECISION_DECLINED), "declined");
    assert_eq!(decision_words("something new"), "something new");
    // Every reason a limit writes reads as a sentence part, not as a log value.
    for reason in [
        DenyReason::ReadOnlyLimit,
        DenyReason::ReadOnlyFlag,
        DenyReason::CannotAsk,
    ] {
        let words = reason_words(reason.as_str()).expect("it has words");
        assert_ne!(words, reason.as_str());
    }
    // A reason that repeats the result is left out.
    assert_eq!(reason_words(DenyReason::Paused.as_str()), None);
    assert_eq!(reason_words("declined"), None);
    assert_eq!(reason_words("something new"), Some("something new"));
}
