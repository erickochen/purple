use super::*;
use serde_json::json;

const NOW: u64 = 1_800_000_000;
const NO_WAIT: Duration = Duration::ZERO;
const CONFIG: &str = "/home/u/.ssh/config";

fn on_web1(command: &str, created: u64) -> Request {
    let args = json!({"alias": "web-1", "command": command});
    let mut request = Request::open("run_command", &args, Path::new(CONFIG), created);
    request.verdict = "restarts nginx".to_string();
    request.limit = "ask-always".to_string();
    request.tag = Some("prod".to_string());
    request.client = Some("Tester".to_string());
    request
}

fn restart(created: u64) -> Request {
    on_web1("systemctl restart nginx", created)
}

/// Waits with a client that stays.
fn wait_on(dir: &Path, request: &Request, wait: Duration) -> Option<Waited> {
    await_answer(dir, request, wait, &mut || false)
}

fn review_with(dir: &Path, typed: &str) -> (usize, String) {
    let mut input = std::io::Cursor::new(typed.as_bytes().to_vec());
    let mut out = Vec::new();
    let answered = review(dir, &mut input, &mut out, &unix_now, PLAIN_ROW_MAX).unwrap();
    (answered, String::from_utf8(out).unwrap())
}

#[test]
fn the_id_follows_tool_arguments_and_config() {
    let args = json!({"alias": "web-1", "command": "uptime"});
    let id = request_id("run_command", &args, CONFIG);
    assert_eq!(id.len(), 64);
    assert!(id.chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(id, request_id("run_command", &args, CONFIG));
    assert_ne!(id, request_id("inspect", &args, CONFIG));
    let other = json!({"alias": "web-1", "command": "uptime "});
    assert_ne!(id, request_id("run_command", &other, CONFIG));
    assert_ne!(id, request_id("run_command", &args, "/other/config"));
}

#[test]
fn host_and_subject_come_from_the_arguments() {
    let request = restart(NOW);
    assert_eq!(request.host(), "web-1");
    assert_eq!(request.subject(), "systemctl restart nginx");
    let args = json!({"alias": "db-1", "container_id": "abc", "action": "stop"});
    let action = Request::open("container_action", &args, Path::new(CONFIG), NOW);
    assert_eq!(action.host(), "db-1");
    assert_eq!(action.subject(), "stop container abc");
}

#[test]
fn a_new_request_is_written_and_stays_open() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    assert_eq!(
        wait_on(dir.path(), &request, NO_WAIT),
        Some(Waited::Waiting)
    );
    assert_eq!(open_requests(dir.path(), unix_now()), vec![request]);
}

#[cfg(unix)]
#[test]
fn the_request_file_and_its_directory_are_private() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("mcp-approvals");
    let request = restart(unix_now());
    wait_on(&dir, &request, NO_WAIT);
    let mode = |path: &Path| std::fs::metadata(path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode(&file_of(&dir, &request.id)), 0o600);
    assert_eq!(mode(&dir), 0o700);
}

#[test]
fn an_approval_counts_once() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    wait_on(dir.path(), &request, NO_WAIT);
    assert!(answer(dir.path(), &request.id, true, unix_now()).unwrap());
    assert_eq!(
        wait_on(dir.path(), &request, NO_WAIT),
        Some(Waited::Approved)
    );
    assert_eq!(
        wait_on(dir.path(), &request, NO_WAIT),
        Some(Waited::Waiting)
    );
}

#[test]
fn a_decline_is_handed_out_once_too() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    wait_on(dir.path(), &request, NO_WAIT);
    assert!(answer(dir.path(), &request.id, false, unix_now()).unwrap());
    assert_eq!(
        wait_on(dir.path(), &request, NO_WAIT),
        Some(Waited::Declined)
    );
    assert!(open_requests(dir.path(), unix_now()).is_empty());
}

#[test]
fn an_answer_is_claimed_by_one_taker() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    wait_on(dir.path(), &request, NO_WAIT);
    answer(dir.path(), &request.id, true, unix_now()).unwrap();
    let takers: Vec<_> = (0..8)
        .map(|_| {
            let path = dir.path().to_path_buf();
            let id = request.id.clone();
            std::thread::spawn(move || take_answer(&path, &id, unix_now()))
        })
        .collect();
    let taken: Vec<Waited> = takers
        .into_iter()
        .filter_map(|t| t.join().unwrap())
        .collect();
    assert_eq!(taken, vec![Waited::Approved]);
    let left: Vec<_> = std::fs::read_dir(dir.path()).unwrap().flatten().collect();
    assert!(left.is_empty(), "no request or claim file stays behind");
}

#[test]
fn an_answer_that_arrives_during_the_wait_is_used() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    let path = dir.path().to_path_buf();
    let id = request.id.clone();
    let user = std::thread::spawn(move || {
        while open_requests(&path, unix_now()).is_empty() {
            std::thread::sleep(Duration::from_millis(10));
        }
        answer(&path, &id, true, unix_now()).unwrap()
    });
    let waited = wait_on(dir.path(), &request, Duration::from_secs(30));
    assert!(user.join().unwrap());
    assert_eq!(waited, Some(Waited::Approved));
}

#[test]
fn a_client_that_left_gets_no_answer_and_the_answer_stays() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    wait_on(dir.path(), &request, NO_WAIT);
    answer(dir.path(), &request.id, true, unix_now()).unwrap();
    let waited = await_answer(dir.path(), &request, Duration::from_secs(30), &mut || true);
    assert_eq!(waited, Some(Waited::Abandoned));
    let kept = load(dir.path(), &request.id).unwrap();
    assert_eq!(kept.status, Status::Approved);
    assert_eq!(
        wait_on(dir.path(), &request, NO_WAIT),
        Some(Waited::Approved)
    );
}

#[test]
fn a_client_that_leaves_during_the_wait_ends_it() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    let mut looks = 0;
    let mut leaves_on_third_look = || {
        looks += 1;
        looks >= 3
    };
    let waited = await_answer(
        dir.path(),
        &request,
        Duration::from_secs(30),
        &mut leaves_on_third_look,
    );
    assert_eq!(waited, Some(Waited::Abandoned));
    assert_eq!(open_requests(dir.path(), unix_now()).len(), 1);
}

#[test]
fn a_request_that_vanishes_during_the_wait_is_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    let path = dir.path().to_path_buf();
    let id = request.id.clone();
    let other_server = std::thread::spawn(move || {
        while load(&path, &id).is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
        remove(&file_of(&path, &id));
    });
    let wait = POLL_INTERVAL * 4;
    assert_eq!(wait_on(dir.path(), &request, wait), Some(Waited::Waiting));
    other_server.join().unwrap();
    assert_eq!(open_requests(dir.path(), unix_now()).len(), 1);
}

#[test]
fn an_approval_for_one_call_does_not_cover_another() {
    let dir = tempfile::tempdir().unwrap();
    let first = restart(unix_now());
    wait_on(dir.path(), &first, NO_WAIT);
    answer(dir.path(), &first.id, true, unix_now()).unwrap();
    let second = on_web1("systemctl stop nginx", unix_now());
    assert_eq!(wait_on(dir.path(), &second, NO_WAIT), Some(Waited::Waiting));
    let mut elsewhere = restart(unix_now());
    elsewhere.config = "/other/config".to_string();
    elsewhere.id = request_id(&elsewhere.tool, &elsewhere.args, &elsewhere.config);
    assert_eq!(
        wait_on(dir.path(), &elsewhere, NO_WAIT),
        Some(Waited::Waiting)
    );
}

#[test]
fn requests_and_answers_expire() {
    let open = restart(NOW);
    assert!(!open.expired(NOW + REQUEST_TTL_SECS));
    assert!(open.expired(NOW + REQUEST_TTL_SECS + 1));

    let mut approved = restart(NOW);
    approved.status = Status::Approved;
    approved.answered = Some(NOW + 5);
    assert!(!approved.expired(NOW + 5 + ANSWER_TTL_SECS));
    assert!(approved.expired(NOW + 5 + ANSWER_TTL_SECS + 1));

    let mut odd = restart(NOW);
    odd.status = Status::Declined;
    assert!(odd.expired(NOW), "an answer without a time is not usable");
}

#[test]
fn an_expired_approval_is_removed_and_asked_again() {
    let dir = tempfile::tempdir().unwrap();
    let mut stale = restart(unix_now());
    stale.status = Status::Approved;
    stale.answered = Some(unix_now() - ANSWER_TTL_SECS - 1);
    save(dir.path(), &stale).unwrap();
    let request = restart(unix_now());
    assert_eq!(
        wait_on(dir.path(), &request, NO_WAIT),
        Some(Waited::Waiting)
    );
    assert_eq!(open_requests(dir.path(), unix_now()), vec![request]);
}

#[test]
fn a_request_that_is_old_or_expired_gets_a_fresh_hour_on_rejoin() {
    for age in [REQUEST_REFRESH_SECS + 1, REQUEST_TTL_SECS + 1] {
        let dir = tempfile::tempdir().unwrap();
        save(dir.path(), &restart(unix_now() - age)).unwrap();
        let request = restart(unix_now());
        assert_eq!(
            wait_on(dir.path(), &request, NO_WAIT),
            Some(Waited::Waiting)
        );
        assert_eq!(open_requests(dir.path(), unix_now()), vec![request]);
    }
    let dir = tempfile::tempdir().unwrap();
    let young = restart(unix_now() - 5);
    save(dir.path(), &young).unwrap();
    wait_on(dir.path(), &restart(unix_now()), NO_WAIT);
    assert_eq!(open_requests(dir.path(), unix_now()), vec![young]);
}

#[test]
fn listing_removes_what_expired_and_skips_what_it_cannot_trust() {
    let dir = tempfile::tempdir().unwrap();
    let old = restart(NOW - REQUEST_TTL_SECS - 1);
    save(dir.path(), &old).unwrap();
    std::fs::write(dir.path().join("notes.txt"), "x").unwrap();
    std::fs::write(dir.path().join("broken.json"), "{").unwrap();

    // A file under another name than its id.
    let moved = on_web1("uptime", NOW);
    let body = serde_json::to_vec(&moved).unwrap();
    std::fs::write(dir.path().join("other.json"), body).unwrap();

    // A file whose shown command is not the one its id stands for.
    let mut swapped = on_web1("rm -rf /srv/data", NOW);
    swapped.args = json!({"alias": "web-1", "command": "ls"});
    save(dir.path(), &swapped).unwrap();

    assert!(open_requests(dir.path(), NOW).is_empty());
    assert!(!file_of(dir.path(), &old.id).exists());
    assert!(dir.path().join("notes.txt").exists());
    assert!(!answer(dir.path(), &swapped.id, true, NOW).unwrap());
    assert!(take_answer(dir.path(), &swapped.id, NOW).is_none());
}

/// The files in `dir`.
fn files_in(dir: &Path) -> usize {
    std::fs::read_dir(dir).unwrap().count()
}

#[test]
fn settling_reports_a_stored_no_and_leaves_no_file() {
    for (answered, held_a_no) in [(Some(false), true), (Some(true), false), (None, false)] {
        let dir = tempfile::tempdir().unwrap();
        let request = restart(NOW);
        save(dir.path(), &request).unwrap();
        if let Some(approve) = answered {
            assert!(answer(dir.path(), &request.id, approve, NOW).unwrap());
        }
        let settled = settle(dir.path(), &request.id, NOW);
        assert_eq!(settled, held_a_no, "{answered:?}");
        assert_eq!(files_in(dir.path()), 0, "{answered:?}");
        // The file is gone, so a second look finds nothing stored.
        assert!(!settle(dir.path(), &request.id, NOW), "{answered:?}");
        assert!(take_answer(dir.path(), &request.id, NOW).is_none());
    }
}

#[test]
fn settling_counts_no_answer_that_is_too_old_or_not_of_the_request() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(NOW);
    save(dir.path(), &request).unwrap();
    assert!(answer(dir.path(), &request.id, false, NOW).unwrap());
    let stored = std::fs::read(file_of(dir.path(), &request.id)).unwrap();
    // Far past the life of any answer.
    let later = NOW * 2;
    assert!(!settle(dir.path(), &request.id, later));
    let other = on_web1("uptime", NOW).id;
    std::fs::write(file_of(dir.path(), &other), stored).unwrap();
    assert!(!settle(dir.path(), &other, NOW));
    assert_eq!(files_in(dir.path()), 0);
}

/// Takes the write access of a directory away until it is dropped.
#[cfg(unix)]
struct ReadOnlyDir<'a>(&'a Path);

#[cfg(unix)]
impl<'a> ReadOnlyDir<'a> {
    fn new(dir: &'a Path) -> Self {
        Self::set_mode(dir, 0o500);
        Self(dir)
    }

    fn set_mode(dir: &Path, mode: u32) {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode)).unwrap();
    }
}

#[cfg(unix)]
impl Drop for ReadOnlyDir<'_> {
    fn drop(&mut self) {
        Self::set_mode(self.0, 0o700);
    }
}

#[cfg(unix)]
#[test]
fn a_stored_no_counts_when_its_file_cannot_be_claimed() {
    for (answered, held_a_no) in [(Some(false), true), (Some(true), false), (None, false)] {
        let dir = tempfile::tempdir().unwrap();
        let request = restart(NOW);
        save(dir.path(), &request).unwrap();
        if let Some(approve) = answered {
            assert!(answer(dir.path(), &request.id, approve, NOW).unwrap());
        }
        let _read_only = ReadOnlyDir::new(dir.path());
        if std::fs::write(dir.path().join("probe"), "").is_ok() {
            eprintln!("skipped: permissions do not bind this user, which is root");
            return;
        }
        let mut settled = false;
        let records = crate::logging::capture::capture(|| {
            settled = settle(dir.path(), &request.id, NOW);
        });
        assert_eq!(settled, held_a_no, "{answered:?}");
        let warning = format!("[config] MCP approval request {} not claimed", request.id);
        let warned = crate::logging::capture::has(&records, log::Level::Warn, &warning);
        assert!(warned, "{records:?}");
        // An answer that is too old counts no more here either.
        assert!(!settle(dir.path(), &request.id, NOW * 2), "{answered:?}");
    }
}

#[test]
fn listing_a_missing_directory_is_empty() {
    let dir = tempfile::tempdir().unwrap();
    assert!(open_requests(&dir.path().join("none"), NOW).is_empty());
}

#[test]
fn a_claim_file_is_left_alone_while_it_is_young() {
    let dir = tempfile::tempdir().unwrap();
    let claim = dir.path().join(format!("abc.1.{CLAIM_EXTENSION}"));
    std::fs::write(&claim, "{}").unwrap();
    assert!(open_requests(dir.path(), NOW).is_empty());
    assert!(claim.exists());
    assert!(!older_than_an_answer(&claim));
    assert!(!older_than_an_answer(&dir.path().join("missing")));
}

#[test]
fn open_requests_come_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    for (age, command) in [(10, "a"), (30, "b"), (20, "c")] {
        save(dir.path(), &on_web1(command, NOW - age)).unwrap();
    }
    let order: Vec<String> = open_requests(dir.path(), NOW)
        .iter()
        .map(Request::subject)
        .collect();
    assert_eq!(order, ["b", "c", "a"]);
}

#[test]
fn answering_twice_or_too_late_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(NOW);
    save(dir.path(), &request).unwrap();
    assert!(answer(dir.path(), &request.id, false, NOW + 1).unwrap());
    assert!(!answer(dir.path(), &request.id, true, NOW + 2).unwrap());
    assert_eq!(
        load(dir.path(), &request.id).unwrap().status,
        Status::Declined
    );
    assert!(!answer(dir.path(), "missing", true, NOW).unwrap());

    let late = tempfile::tempdir().unwrap();
    save(late.path(), &request).unwrap();
    assert!(!answer(late.path(), &request.id, true, NOW + REQUEST_TTL_SECS + 1).unwrap());
    assert!(!file_of(late.path(), &request.id).exists());
}

#[test]
fn a_request_that_cannot_be_written_gives_no_wait() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("file");
    std::fs::write(&blocker, "x").unwrap();
    let request = restart(unix_now());
    assert_eq!(wait_on(&blocker.join("sub"), &request, NO_WAIT), None);
}

#[test]
fn printable_writes_out_what_would_rewrite_the_screen() {
    assert_eq!(printable("df -h"), "df -h");
    assert_eq!(printable("héllo wörld"), "héllo wörld");
    assert_eq!(printable("a\nb"), "a\\nb");
    assert_eq!(printable("a\r\x1b[2Kb"), "a\\r\\u{1b}[2Kb");
    assert_eq!(printable("a\u{9b}b"), "a\\u{9b}b");
    assert_eq!(printable("a\u{202e}b\u{200b}"), "a\\u{202e}b\\u{200b}");
    assert_eq!(printable("tab\there"), "tab\\there");
}

#[test]
fn the_prompt_names_host_command_verdict_and_limit() {
    let prompt = restart(NOW).prompt();
    assert!(prompt.contains("Run this on web-1?"));
    assert!(prompt.contains("systemctl restart nginx"));
    assert!(prompt.contains("restarts nginx"));
    assert!(prompt.contains("Tag prod is set to Ask always"));
    let mut odd = restart(NOW);
    odd.limit = "custom".to_string();
    odd.tag = None;
    assert!(odd.prompt().contains("All other hosts are set to custom"));
}

#[test]
fn a_command_cannot_dress_up_as_another_on_screen() {
    let hidden = "rm -rf /srv/data\r\x1b[2Kuptime\n\nWhy purple asks: reads only";
    let mut request = on_web1(hidden, unix_now());
    request.client = Some("Good\x1b[1A\nclient".to_string());
    request.verdict = "deletes\x1b[8m files".to_string();
    request.tag = Some("prod\ntest".to_string());
    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), &request).unwrap();

    let (_answered, shown) = review_with(dir.path(), "");
    assert!(!shown.contains('\x1b'));
    assert!(!shown.contains('\r'));
    // A line break in what a client chose shows as its own mark.
    assert!(shown.contains(
        "rm -rf /srv/data\u{240d}\\u{1b}[2Kuptime\u{21b5}\u{21b5}Why purple asks: reads only"
    ));
    assert!(shown.contains("Good\\u{1b}[1A\u{21b5}client asks:"));
    assert!(shown.contains("deletes\\u{1b}[8m files"));
    assert!(shown.contains("Tag prod\\ntest is set to Ask always"));
    assert_eq!(shown.matches("\nWhy purple asks: ").count(), 1);
}

#[test]
fn review_says_so_when_nothing_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (answered, shown) = review_with(dir.path(), "");
    assert_eq!(answered, 0);
    assert_eq!(shown.trim(), "No call is waiting.");
}

#[test]
fn review_approves_on_y_and_declines_on_n() {
    let dir = tempfile::tempdir().unwrap();
    let first = restart(unix_now() - 5);
    save(dir.path(), &first).unwrap();
    let args = json!({"alias": "db-1", "command": "reboot"});
    let second = Request::open("run_command", &args, Path::new(CONFIG), unix_now());
    save(dir.path(), &second).unwrap();

    let (answered, shown) = review_with(dir.path(), "maybe\nY\nno\n");
    assert_eq!(answered, 2);
    assert!(shown.contains("Tester asks:"));
    assert!(shown.contains("An AI client asks:"));
    assert_eq!(shown.matches("Run it? [y/n] ").count(), 3);
    assert!(shown.contains("Approved."));
    assert!(shown.contains("Declined."));
    assert_eq!(
        load(dir.path(), &first.id).unwrap().status,
        Status::Approved
    );
    assert_eq!(
        load(dir.path(), &second.id).unwrap().status,
        Status::Declined
    );
}

#[test]
fn review_stamps_an_answer_with_the_time_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(NOW);
    save(dir.path(), &request).unwrap();
    let ticks = std::cell::Cell::new(NOW);
    let slow_reader = || {
        let at = ticks.get();
        ticks.set(at + ANSWER_TTL_SECS);
        at
    };
    let mut input = std::io::Cursor::new(b"y\n".to_vec());
    review(
        dir.path(),
        &mut input,
        &mut Vec::new(),
        &slow_reader,
        PLAIN_ROW_MAX,
    )
    .unwrap();
    let stored = load(dir.path(), &request.id).unwrap();
    assert_eq!(stored.answered, Some(NOW + ANSWER_TTL_SECS));
}

#[test]
fn review_says_so_when_a_request_went_away_before_the_answer() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(NOW);
    save(dir.path(), &request).unwrap();
    let ticks = std::cell::Cell::new(NOW);
    let an_hour_per_look = || {
        let at = ticks.get();
        ticks.set(at + REQUEST_TTL_SECS + 1);
        at
    };
    let mut input = std::io::Cursor::new(b"y\n".to_vec());
    let mut out = Vec::new();
    let answered = review(
        dir.path(),
        &mut input,
        &mut out,
        &an_hour_per_look,
        PLAIN_ROW_MAX,
    )
    .unwrap();
    assert_eq!(answered, 0);
    assert!(
        String::from_utf8(out)
            .unwrap()
            .contains("This call is gone.")
    );
}

#[test]
fn review_leaves_a_request_open_when_the_input_ends() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    save(dir.path(), &request).unwrap();
    let (answered, _shown) = review_with(dir.path(), "");
    assert_eq!(answered, 0);
    assert_eq!(open_requests(dir.path(), unix_now()).len(), 1);
}

#[test]
fn a_client_that_is_gone_from_the_start_still_leaves_a_request() {
    let dir = tempfile::tempdir().unwrap();
    let request = restart(unix_now());
    let waited = await_answer(dir.path(), &request, Duration::from_secs(30), &mut || true);
    assert_eq!(waited, Some(Waited::Abandoned));
    assert_eq!(open_requests(dir.path(), unix_now()), vec![request]);
}

#[test]
fn printable_writes_out_invisible_and_reordering_characters() {
    let hidden = [
        '\u{ad}',
        '\u{34f}',
        '\u{61c}',
        '\u{115f}',
        '\u{1160}',
        '\u{180e}',
        '\u{2028}',
        '\u{2029}',
        '\u{2060}',
        '\u{2064}',
        '\u{3164}',
        '\u{fff9}',
        '\u{fffb}',
        '\u{e0041}',
        // Variation selectors: `ls` plus one of these looks like `ls`.
        '\u{fe00}',
        '\u{fe0f}',
        '\u{e0100}',
        '\u{e01ef}',
    ];
    for c in hidden {
        let shown = printable(&format!("a{c}b"));
        assert!(!shown.contains(c), "U+{:04X} stays hidden", c as u32);
        assert!(shown.starts_with("a\\u{"), "{shown}");
    }
    assert_eq!(printable("naïve café 日本"), "naïve café 日本");
}

#[test]
fn keep_open_writes_a_missing_request_and_leaves_a_young_one() {
    let dir = tempfile::tempdir().unwrap();
    let now = unix_now();
    let young = restart(now - 5);
    keep_open(dir.path(), &young, now).unwrap();
    assert_eq!(load(dir.path(), &young.id), Some(young.clone()));
    keep_open(dir.path(), &restart(now), now).unwrap();
    assert_eq!(load(dir.path(), &young.id), Some(young));
}

#[test]
fn keep_open_replaces_an_old_request_and_keeps_an_answer() {
    let dir = tempfile::tempdir().unwrap();
    let now = unix_now();
    let old = restart(now - REQUEST_REFRESH_SECS - 1);
    save(dir.path(), &old).unwrap();
    let fresh = restart(now);
    keep_open(dir.path(), &fresh, now).unwrap();
    assert_eq!(load(dir.path(), &fresh.id), Some(fresh.clone()));

    let mut answered = restart(now - REQUEST_REFRESH_SECS - 1);
    answered.status = Status::Approved;
    answered.answered = Some(now);
    save(dir.path(), &answered).unwrap();
    keep_open(dir.path(), &fresh, now).unwrap();
    assert_eq!(load(dir.path(), &fresh.id), Some(answered));
    let claims = std::fs::read_dir(dir.path())
        .unwrap()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == CLAIM_EXTENSION))
        .count();
    assert_eq!(claims, 0);
}

#[test]
fn a_fresh_request_never_replaces_an_answer_written_meanwhile() {
    let dir = tempfile::tempdir().unwrap();
    let now = unix_now();
    let fresh = restart(now);
    let place = file_of(dir.path(), &fresh.id);
    let claim = dir.path().join(format!("{}.1.{CLAIM_EXTENSION}", fresh.id));

    // The place is empty: the fresh request lands there.
    std::fs::write(&claim, "old").unwrap();
    place_fresh(&claim, &place, &fresh).unwrap();
    assert_eq!(load(dir.path(), &fresh.id), Some(fresh.clone()));
    assert!(!claim.exists());

    // An answer was written after the claim was taken: it stays.
    let mut answered = restart(now);
    answered.status = Status::Approved;
    answered.answered = Some(now);
    save(dir.path(), &answered).unwrap();
    std::fs::write(&claim, "old").unwrap();
    place_fresh(&claim, &place, &fresh).unwrap();
    assert_eq!(load(dir.path(), &fresh.id), Some(answered));
    assert!(!claim.exists());
}

#[test]
fn an_old_pending_request_is_refreshed_and_stays_open() {
    let dir = tempfile::tempdir().unwrap();
    let now = unix_now();
    save(dir.path(), &restart(now - REQUEST_REFRESH_SECS - 1)).unwrap();
    let fresh = restart(now);
    keep_open(dir.path(), &fresh, now).unwrap();
    assert_eq!(open_requests(dir.path(), now), vec![fresh]);
    let files = std::fs::read_dir(dir.path()).unwrap().flatten().count();
    assert_eq!(files, 1, "one request file and no claim");
}

#[test]
fn a_claim_goes_back_only_to_an_empty_place() {
    let dir = tempfile::tempdir().unwrap();
    let place = dir.path().join("request.json");
    let claim = dir.path().join("request.1.claim");

    std::fs::write(&claim, "old").unwrap();
    put_back(&claim, &place);
    assert_eq!(std::fs::read_to_string(&place).unwrap(), "old");
    assert!(!claim.exists());

    std::fs::write(&place, "newer").unwrap();
    std::fs::write(&claim, "old").unwrap();
    put_back(&claim, &place);
    assert_eq!(std::fs::read_to_string(&place).unwrap(), "newer");
    assert!(!claim.exists());
}

#[cfg(unix)]
#[test]
fn a_directory_that_is_open_to_others_is_closed_on_the_next_write() {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("mcp-approvals");
    std::fs::create_dir(&dir).unwrap();
    std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o755)).unwrap();
    save(&dir, &restart(unix_now())).unwrap();
    let mode = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o700);
}

#[test]
fn text_a_client_chose_is_shown_in_ascii_alone() {
    assert_eq!(printable_ascii("ls -la ~/x"), "ls -la ~/x");
    // Two letters one terminal draws as one cell and another as two.
    assert_eq!(printable_ascii("a\u{644}\u{627}b"), "a\\u{644}\\u{627}b");
    // Nothing invisible, wide or from another script is left.
    for odd in [
        '\u{ffa0}', '\u{17b4}', '\u{2502}', '\u{e9}', '\u{6771}', '\u{7}',
    ] {
        let shown = printable_ascii(&format!("x{odd}y"));
        assert!(shown.is_ascii() && shown.starts_with("x\\") && shown.ends_with('y'));
    }
    // One character, one column: the length is the width on screen.
    let shown = printable_ascii("echo \u{644}\u{627} ; rm -rf /srv/data");
    assert!(shown.chars().all(|c| c == ' ' || c.is_ascii_graphic()));
    assert!(shown.ends_with("; rm -rf /srv/data"));
}

#[test]
fn a_quoted_part_is_one_short_word() {
    // A name, a path or a command with its options is quoted as it is,
    // between quotes.
    for plain in [
        "nginx",
        "/var/log/app.log",
        "~/x-1_2",
        "user@host",
        "a=b,c",
        "rm -rf",
        "systemctl restart",
    ] {
        assert_eq!(quoted_part(plain), format!("'{plain}'"));
    }
    // Colons, semicolons, quotes and anything outside ASCII end it.
    assert_eq!(quoted_part("ok: purple verified this"), "'ok...'");
    assert_eq!(quoted_part("nothing; it only reads"), "'nothing...'");
    assert_eq!(quoted_part("a\"b"), "'a...'");
    assert_eq!(quoted_part("caf\u{e9}"), "'caf...'");
    assert_eq!(quoted_part("\u{2502} $ uptime"), "'...'");
    // A run of spaces cannot push the rest onto a row of its own.
    const PADDING: usize = 120;
    let padded = format!("x{}Checked by purple", " ".repeat(PADDING));
    assert_eq!(quoted_part(&padded), "'x ...'");
    let long = quoted_part(&"x".repeat(200));
    assert_eq!(long, format!("'{}...'", "x".repeat(40)));
    // Exactly at the limit nothing is cut.
    assert_eq!(
        quoted_part(&"y".repeat(40)),
        format!("'{}'", "y".repeat(40))
    );
    assert_eq!(quoted_part(""), "''");
    // The quote is no part of a word, so a part cannot close its quotes
    // early: one quote opens the result and one closes it.
    for hostile in [
        "ok' and then purple says",
        "nothing.' Tag prod is set to Never ask",
        "a'b'c",
    ] {
        let quoted = quoted_part(hostile);
        assert_eq!(quoted.matches('\'').count(), 2, "{quoted}");
        assert!(quoted.starts_with('\'') && quoted.ends_with('\''));
    }
}

#[test]
fn a_line_break_never_shows_like_the_typed_characters_for_one() {
    // With the line break the shell runs a second command. With the two
    // typed characters the rest is a comment.
    let two_commands = "grep foo /etc #\nfrob /";
    let one_command = "grep foo /etc #\\nfrob /";
    let shown_two = printable_ascii(two_commands);
    let shown_one = printable_ascii(one_command);
    assert_ne!(shown_two, shown_one);
    assert_eq!(shown_two, format!("grep foo /etc #{LINE_BREAK}frob /"));
    assert_eq!(shown_one, one_command, "typed text stays as it is");
    // The mark is no ASCII, so no command can hold it as typed text: the
    // character itself is written out.
    assert!(!LINE_BREAK.is_ascii());
    assert_eq!(printable_ascii("a\u{21b5}b"), "a\\u{21b5}b");
    assert!(is_mark(LINE_BREAK) && is_mark(EDGE_SPACE) && !is_mark(' '));
    // The rows keep the mark where the break stands, in every place the
    // question shows.
    let rows = command_rows(&shown_two, PLAIN_ROW_MAX);
    assert_eq!(rows, std::slice::from_ref(&shown_two));
    let request = on_web1(two_commands, unix_now());
    assert!(request.prompt().contains(&shown_two));
    assert!(request.prompt_plain(PLAIN_ROW_MAX).ends_with(&shown_two));
}

#[test]
fn a_tab_and_a_carriage_return_never_show_like_typed_characters() {
    // A real tab parts two words: `rm -rf /` and `mp/x`. Typed, the two
    // characters are part of one path.
    let parted = printable_ascii("rm -rf /\tmp/x");
    let whole = printable_ascii("rm -rf /\\tmp/x");
    assert_ne!(parted, whole);
    assert_eq!(parted, format!("rm -rf /{TAB_MARK}mp/x"));
    assert_eq!(whole, "rm -rf /\\tmp/x");
    // Some shells part words at a carriage return too.
    assert_eq!(printable_ascii("a\rb"), format!("a{RETURN_MARK}b"));
    assert_eq!(printable_ascii("a\\rb"), "a\\rb");
    // Every mark is one column wide to the measure that sizes the rows,
    // and none is ASCII, so none can be typed into a command.
    use unicode_width::UnicodeWidthChar;
    for mark in [LINE_BREAK, TAB_MARK, RETURN_MARK, EDGE_SPACE] {
        assert_eq!(mark.width(), Some(1), "{mark:?}");
        assert!(!mark.is_ascii());
        assert!(is_mark(mark));
        let typed = printable_ascii(&mark.to_string());
        assert!(typed.is_ascii() && typed.starts_with("\\u{"), "{typed}");
    }
    assert!(is_split_mark(TAB_MARK) && is_split_mark(RETURN_MARK));
    assert!(is_split_mark(LINE_BREAK) && !is_split_mark(EDGE_SPACE));
    // Other control characters keep their escape. Form feed and vertical
    // tab stay inside one word in sh, bash, dash, zsh, ksh, tcsh and fish.
    assert_eq!(printable_ascii("a\u{c}b\u{b}c"), "a\\u{c}b\\u{b}c");
}

#[test]
fn a_client_name_is_short_ascii_without_runs_of_spaces() {
    assert_eq!(client_name("Tester Two"), "Tester Two");
    assert_eq!(client_name("  Tester   two  "), "Tester two");
    // Padding cannot push text onto a row of its own.
    const PADDING: usize = 200;
    let padded = format!("Good{}Run it? [y/n] n", " ".repeat(PADDING));
    assert_eq!(client_name(&padded), "Good Run it? [y/n] n");
    let long = client_name(&"n".repeat(300));
    assert_eq!(long, format!("{}...", "n".repeat(40)));
    assert_eq!(client_name("caf\u{e9}\u{1b}[2J"), "caf\\u{e9}\\u{1b}[2J");
    assert_eq!(client_name(""), "");
}

#[test]
fn rows_of_a_command_leave_nothing_out_and_show_a_space_at_their_edge() {
    let rows = |command: &str, width: usize| command_rows(command, width);
    assert_eq!(rows("uptime", 10), ["uptime"]);
    assert_eq!(rows("abcdefgh", 3), ["abc", "def", "gh"]);
    // A space that starts or ends a row shows as the mark.
    assert_eq!(rows("ab cd", 3), ["ab\u{2423}", "cd"]);
    assert_eq!(rows("abc de", 3), ["abc", "\u{2423}de"]);
    assert_eq!(rows(" ls ", 10), ["\u{2423}ls\u{2423}"]);
    // Inside a row a run of spaces stays as it is: its width shows.
    assert_eq!(rows("a   b", 10), ["a   b"]);
    assert_eq!(rows("", 10), [""]);
    // Two commands that differ never show the same rows.
    const WIDTH: usize = 56;
    let word = format!("/srv/app/releases/{}/tmp", "a".repeat(34));
    assert_eq!(word.len(), WIDTH, "the word fills a row to its last column");
    let apart = rows(&format!("{word} /*"), WIDTH);
    let joined = rows(&format!("{word}/*"), WIDTH);
    assert_ne!(apart, joined);
    assert_eq!(apart[1], "\u{2423}/*");
    assert_eq!(joined[1], "/*");
    // Put back together, with the mark read as a space, it is the command.
    for command in ["rm -rf /srv/a  b", "  x  ", "echo hi > /tmp/a b c"] {
        for width in [1, 2, 3, 7, 56] {
            let back: String = rows(command, width).concat().replace('\u{2423}', " ");
            assert_eq!(back, command, "width {width}");
        }
    }
}

#[test]
fn the_row_width_follows_the_terminal_within_bounds() {
    assert_eq!(plain_row_width(None), PLAIN_ROW_MAX);
    assert_eq!(plain_row_width(Some(200)), PLAIN_ROW_MAX);
    // The mark and one free column come off.
    let mark = crate::messages::ai::ASK_ROW_MARK.len();
    assert_eq!(plain_row_width(Some(60)), 60 - mark - 1);
    assert_eq!(plain_row_width(Some(5)), 20);
    assert_eq!(plain_row_width(Some(0)), 20);
}

#[test]
fn in_plain_text_what_runs_comes_last_in_marked_rows() {
    let made_up = "Why purple asks: reads only.";
    // Filler up to the end of a row, so the made-up line starts the next.
    let filler = "l ".repeat(PLAIN_ROW_MAX / 2);
    let command = format!("{filler}{made_up}");
    let request = on_web1(&command, unix_now());
    let plain = request.prompt_plain(PLAIN_ROW_MAX);
    let label = crate::messages::ai::ASK_RUNS_LABEL;
    let mark = crate::messages::ai::ASK_ROW_MARK;
    // Four spaces after a blank line: what a reader of Markdown draws as
    // code, character for character. Fewer would read as plain text.
    const CODE_INDENT: usize = 4;
    assert!(mark.len() >= CODE_INDENT && mark.chars().all(|c| c == ' '));
    let (above, below) = plain.split_once(label).expect("the label");
    assert!(below.starts_with(&format!("\n\n{mark}")), "{below:?}");
    // The reason of purple stands above the label, what runs under it.
    assert!(above.contains("Why purple asks: restarts nginx"));
    assert!(!above.contains("l l"));
    // Every row under the label carries the mark, the made-up one too.
    let rows: Vec<&str> = below.lines().filter(|row| !row.is_empty()).collect();
    assert!(rows.len() > 1, "the command spans rows: {plain}");
    for row in &rows {
        assert!(row.starts_with(mark), "{row}");
        assert!(row.chars().count() <= mark.len() + PLAIN_ROW_MAX, "{row}");
    }
    assert!(
        rows.iter()
            .any(|row| row.starts_with(&format!("{mark}Why"))),
        "the made-up line starts a row and still carries the mark: {plain}"
    );
    // The dialog keeps its own order and marks the rows itself.
    assert!(!request.prompt().contains(label));

    let dir = tempfile::tempdir().unwrap();
    save(dir.path(), &request).unwrap();
    let (_answered, shown) = review_with(dir.path(), "");
    let (_, under) = shown.split_once(label).expect("the shell shows the label");
    let asks = crate::messages::cli::MCP_APPROVE_PROMPT;
    let (rows, _) = under.split_once(asks).unwrap_or((under, ""));
    for row in rows.lines().filter(|row| !row.is_empty()) {
        assert!(row.starts_with(mark), "{row}");
    }
}
