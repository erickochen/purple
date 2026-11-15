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
    let answered = review(dir, &mut input, &mut out, &unix_now).unwrap();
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
    assert!(shown.contains("rm -rf /srv/data\\r\\u{1b}[2Kuptime\\n\\nWhy purple asks: reads only"));
    assert!(shown.contains("Good\\u{1b}[1A\\nclient asks:"));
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
    review(dir.path(), &mut input, &mut Vec::new(), &slow_reader).unwrap();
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
    let answered = review(dir.path(), &mut input, &mut out, &an_hour_per_look).unwrap();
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
