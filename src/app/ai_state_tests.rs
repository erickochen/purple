use super::*;
use crate::ssh_config::model::SshConfigFile;

const CONFIG: &str = "\
Host web-1
  HostName 1.1.1.1
  # purple:tags prod,web

Host web-2
  HostName 1.1.1.2
  # purple:tags prod

Host db-1
  HostName 1.1.1.3
  # purple:tags staging

Host laptop
  HostName 1.1.1.4
";

fn make_app() -> App {
    let scratch = tempfile::tempdir().expect("tempdir").keep();
    let config = SshConfigFile {
        elements: SshConfigFile::parse_content(CONFIG),
        path: scratch.join("cfg"),
        crlf: false,
        bom: false,
    };
    App::new(config)
}

fn policy_file(app: &App) -> std::path::PathBuf {
    app.env().paths().expect("sandbox paths").mcp_policy()
}

fn row(tag: Option<&str>, hosts: usize, limit: Limit) -> LimitRow {
    LimitRow {
        tag: tag.map(str::to_string),
        hosts,
        limit,
    }
}

#[test]
fn the_strictest_tag_comes_first_and_the_default_row_last() {
    let mut app = make_app();
    assert_eq!(
        app.ai_limit_rows(),
        vec![row(None, 4, Limit::AskAlways)],
        "no tag set: every host falls under the default"
    );
    let policy = app.ai.policy_mut();
    // Named so that an alphabetical list would read the other way round.
    policy.tags.insert("unused".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::AskAlways);
    policy.tags.insert("prod".into(), Limit::NeverAsk);
    policy.tags.insert("alpha".into(), Limit::AskAlways);
    assert_eq!(
        app.ai_limit_rows(),
        vec![
            row(Some("unused"), 0, Limit::ReadOnly),
            // Two tags on one limit stand in name order.
            row(Some("alpha"), 0, Limit::AskAlways),
            row(Some("staging"), 1, Limit::AskAlways),
            row(Some("prod"), 2, Limit::NeverAsk),
            // The default row counts the hosts no tag decides for.
            row(None, 1, Limit::AskAlways),
        ]
    );
}

#[test]
fn the_newest_call_per_row_is_the_newest_on_a_host_with_its_tag() {
    let mut app = make_app();
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::AskAlways);
    policy.tags.insert("unused".into(), Limit::NeverAsk);
    let call = |host: Option<&str>, tool: &str, at: u64| FeedRow {
        tool: tool.into(),
        host: host.map(str::to_string),
        at,
        decision: "ran".into(),
        ..Default::default()
    };
    // Newest first, as the feed holds them.
    app.ai.set_feed(Feed {
        rows: vec![
            // A lookup touches no host and never counts.
            call(None, "list_hosts", 900),
            call(Some("gone-host"), "run_command", 800),
            call(Some("db-1"), "run_command", 700),
            call(Some("web-2"), "run_command", 600),
            call(Some("web-1"), "run_command", 500),
        ],
        cut: false,
    });
    let rows = app.ai_limit_rows();
    let newest = app.ai_last_calls(&rows);
    // prod, staging, unused, then the row for all other hosts.
    assert_eq!(newest, [600, 700, 0, 800]);
}

#[test]
fn the_cursor_follows_a_row_that_moves_with_its_new_limit() {
    let mut app = make_app();
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::AskAlways);
    app.ai.list_state_mut().select(Some(0));
    assert_eq!(app.ai_selected_row().unwrap().tag.as_deref(), Some("prod"));
    // Looser than staging now, so prod drops a row.
    app.ai_set_limit(Some("prod"), Limit::NeverAsk);
    assert_eq!(app.ai.list_state().selected(), Some(1));
    assert_eq!(app.ai_selected_row().unwrap().tag.as_deref(), Some("prod"));
    // A change to another row moves prod up. The cursor goes with it.
    app.ai_set_limit(Some("staging"), Limit::NeverAsk);
    assert_eq!(app.ai.list_state().selected(), Some(0));
    assert_eq!(app.ai_selected_row().unwrap().tag.as_deref(), Some("prod"));
}

#[test]
fn the_cursor_follows_its_row_when_the_file_changes_outside_purple() {
    let mut app = with_tags(make_app());
    app.ai.list_state_mut().select(Some(DEFAULT_ROW));
    // Written by another process: a stricter tag joins above the cursor.
    let mut outside = app.ai.policy().clone();
    outside.tags.insert("laptops".into(), Limit::ReadOnly);
    mcp_policy::save(&policy_file(&app), &outside).unwrap();
    app.ai_reload_policy_if_changed();
    assert_eq!(app.ai_limit_rows().len(), 4);
    assert_eq!(
        app.ai_selected_row().unwrap().tag,
        None,
        "still on the row for all other hosts"
    );

    // The row under the cursor is gone: the cursor stays where it is.
    app.ai.list_state_mut().select(Some(2));
    assert_eq!(
        app.ai_selected_row().unwrap().tag.as_deref(),
        Some("staging")
    );
    outside.tags.remove("staging");
    let file = policy_file(&app);
    mcp_policy::save(&file, &outside).unwrap();
    // A second write within the clock tick of the first keeps its time.
    const LATER_SECS: u64 = 5;
    let later = std::time::SystemTime::now() + std::time::Duration::from_secs(LATER_SECS);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();
    app.ai_reload_policy_if_changed();
    assert_eq!(app.ai_limit_rows().len(), 3, "the file was read again");
    assert_eq!(app.ai.list_state().selected(), Some(2));
}

#[test]
fn a_tag_matches_exactly_and_never_as_a_part() {
    let mut policy = Policy::default();
    policy.tags.insert("pro".into(), Limit::ReadOnly);
    let certain = |tag: &str| HostTags {
        certain: vec![tag.to_string()],
        possible: Vec::new(),
    };
    let rows = limit_rows(&policy, &[certain("prod"), certain("pro")]);
    assert_eq!(rows[0], row(Some("pro"), 1, Limit::ReadOnly));
    assert_eq!(rows[1].hosts, 1);
}

#[test]
fn a_search_narrows_the_list_to_matching_tags() {
    let mut app = make_app();
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::AskAlways);
    app.ai.set_limits_query(Some("PRO".into()));
    assert_eq!(
        app.ai_limit_rows(),
        vec![row(Some("prod"), 2, Limit::ReadOnly)]
    );
    app.ai.set_limits_query(Some(String::new()));
    assert_eq!(app.ai_limit_rows().len(), 3, "an empty query shows all");
    app.ai.set_limits_query(Some("zzz".into()));
    assert!(app.ai_limit_rows().is_empty());
}

#[test]
fn pause_round_trips_through_the_file() {
    let mut app = make_app();
    assert!(!policy_file(&app).exists());
    app.ai_toggle_pause();
    assert!(app.ai.policy().paused);
    assert!(mcp_policy::load(&policy_file(&app)).policy.paused);
    app.ai_toggle_pause();
    assert!(!app.ai.policy().paused);
    assert!(!mcp_policy::load(&policy_file(&app)).policy.paused);
}

/// Makes every save of the policy fail: the directory it lives in becomes a
/// plain file. The policy file itself stays absent, so nothing is reloaded.
fn block_saves(app: &App) {
    let dir = policy_file(app).parent().unwrap().to_path_buf();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::write(&dir, "in the way").unwrap();
}

#[test]
fn a_failed_save_puts_pause_back() {
    let mut app = make_app();
    block_saves(&app);
    app.ai_toggle_pause();
    assert!(!app.ai.policy().paused);
    let toast = app.status_center.toast().expect("an error toast");
    assert!(toast.text.starts_with("The limits were not saved"));
}

#[test]
fn the_state_loads_what_the_file_holds() {
    // Loading reads the demo flag, which other tests switch on.
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path());
    assert!(!AiState::load(Some(&paths)).unreadable());
    std::fs::create_dir_all(paths.mcp_policy().parent().unwrap()).unwrap();
    std::fs::write(
        paths.mcp_policy(),
        "default = \"never-ask\"\npaused = true\n\n[tags]\nprod = \"read-only\"\n",
    )
    .unwrap();
    let state = AiState::load(Some(&paths));
    assert_eq!(state.policy().default, Limit::NeverAsk);
    assert!(state.policy().paused);
    assert_eq!(state.policy().tags["prod"], Limit::ReadOnly);
    assert_eq!(state.list_state().selected(), Some(0));

    std::fs::write(paths.mcp_policy(), "default = nonsense").unwrap();
    let broken = AiState::load(Some(&paths));
    assert!(broken.unreadable());
    assert_eq!(broken.policy().default, Limit::ReadOnly);
    assert_eq!(AiState::load(None).policy(), &Policy::default());
}

#[test]
fn demo_mode_reads_and_writes_nothing() {
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let dir = tempfile::tempdir().unwrap();
    let paths = Paths::new(dir.path());
    std::fs::create_dir_all(paths.mcp_policy().parent().unwrap()).unwrap();
    std::fs::write(paths.mcp_policy(), "paused = true\n").unwrap();
    let mut app = make_app();
    crate::demo_flag::enable();
    let loaded = AiState::load(Some(&paths));
    crate::demo_flag::disable();
    app.demo_mode = true;
    app.ai_toggle_pause();
    let wrote = policy_file(&app).exists();
    assert!(!loaded.policy().paused, "the real file was not read");
    assert!(app.ai.policy().paused, "the change lives in memory");
    assert!(!wrote, "nothing was written");
}

fn call(host: &str, command: &str) -> String {
    format!(
        r#"{{"ts":"2026-11-09T14:32:00Z","tool":"run_command","args":{{"alias":"{host}","command":"{command}"}},"outcome":"allowed","reason":null,"decision":"ran"}}"#
    )
}

fn audit_log(app: &App) -> std::path::PathBuf {
    let path = app.env().paths().expect("sandbox paths").mcp_audit_log();
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    path
}

/// Makes the next refresh look at the log again.
fn poll_now(app: &mut App) {
    app.ai.feed_checked = None;
}

#[test]
fn the_feed_follows_the_audit_log() {
    let mut app = make_app();
    app.ai_refresh_feed();
    assert!(app.ai.feed().rows.is_empty(), "no log yet");

    let log = audit_log(&app);
    std::fs::write(&log, call("web-1", "df -h") + "\n").unwrap();
    app.ai_refresh_feed();
    assert!(
        app.ai.feed().rows.is_empty(),
        "inside the poll interval nothing is read"
    );
    poll_now(&mut app);
    app.ai_refresh_feed();
    assert_eq!(app.ai.feed().rows.len(), 1);

    // Another modification time, so the change is seen whatever the clock
    // resolution of the file system.
    let body = call("web-1", "df -h") + "\n" + &call("db-1", "uptime") + "\n";
    std::fs::write(&log, body).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&log)
        .unwrap()
        .set_modified(later)
        .unwrap();
    poll_now(&mut app);
    app.ai_refresh_feed();
    assert_eq!(app.ai.feed().rows.len(), 2);
    assert_eq!(app.ai.feed().rows[0].summary(), "uptime");
}

#[test]
fn an_unchanged_log_is_not_read_again() {
    let mut app = make_app();
    let log = audit_log(&app);
    std::fs::write(&log, call("web-1", "df -h") + "\n").unwrap();
    app.ai_refresh_feed();
    // Stands in for what a second read would wipe out.
    app.ai.set_feed(Feed::default());
    poll_now(&mut app);
    app.ai_refresh_feed();
    assert!(app.ai.feed().rows.is_empty());
}

#[test]
fn demo_mode_never_reads_the_audit_log() {
    let mut app = make_app();
    let log = audit_log(&app);
    std::fs::write(&log, call("web-1", "df -h") + "\n").unwrap();
    app.demo_mode = true;
    app.ai_refresh_feed();
    assert!(app.ai.feed().rows.is_empty());
}

#[test]
fn the_page_lists_every_call_of_the_log_newest_first() {
    let mut app = make_app();
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::AskAlways);
    policy.tags.insert("unused".into(), Limit::NeverAsk);
    let log = audit_log(&app);
    let body = [
        call("web-1", "one"),
        call("db-1", "two"),
        call("web-2", "three"),
        call("gone-host", "four"),
        r#"{"ts":"2026-11-09T14:32:00Z","tool":"list_hosts","args":{},"outcome":"allowed","reason":null}"#.to_string(),
    ]
    .join("\n");
    std::fs::write(&log, body + "\n").unwrap();
    app.ai_refresh_feed();
    let shown: Vec<&str> = app
        .ai_page_rows()
        .iter()
        .map(|call| call.summary())
        .collect();
    assert_eq!(shown, ["list_hosts", "four", "three", "two", "one"]);
}

fn with_tags(mut app: App) -> App {
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::AskAlways);
    app
}

/// Where the row for all other hosts stands with the tags of `with_tags`:
/// after prod and staging.
const DEFAULT_ROW: usize = 2;

/// The same app with the cursor of the limits on the row for all other
/// hosts.
fn on_default_row(mut app: App) -> App {
    app.ai.list_state_mut().select(Some(DEFAULT_ROW));
    app
}

fn toast(app: &App) -> String {
    app.status_center
        .toast()
        .map(|toast| toast.text.clone())
        .unwrap_or_default()
}

fn saved(app: &App) -> Policy {
    mcp_policy::load(&policy_file(app)).policy
}

#[test]
fn the_limit_picker_opens_on_the_current_limit_of_the_row() {
    let mut app = with_tags(make_app());
    app.ai.list_state_mut().select(Some(1));
    app.ai_open_limit_picker();
    assert!(matches!(app.screen, crate::app::Screen::AiLimitPicker));
    assert_eq!(app.ai.picker_tag(), Some("staging"));
    assert_eq!(app.ai.picker_state().selected(), Some(1), "Ask always");

    app.ai.list_state_mut().select(Some(0));
    app.ai_open_limit_picker();
    assert_eq!(app.ai.picker_tag(), Some("prod"));
    assert_eq!(app.ai.picker_state().selected(), Some(0), "Read only");

    app.ai.list_state_mut().select(Some(DEFAULT_ROW));
    app.ai_open_limit_picker();
    assert_eq!(app.ai.picker_tag(), None);
    assert_eq!(app.ai.picker_state().selected(), Some(1), "Ask always");
}

#[test]
fn every_limit_can_be_set_for_a_tag_and_for_the_default() {
    let mut app = with_tags(make_app());
    // From the loosest down, so every step differs from the one before it.
    for limit in Limit::ALL.into_iter().rev() {
        app.ai_set_limit(Some("prod"), limit);
        assert_eq!(app.ai.policy().tags["prod"], limit);
        assert_eq!(saved(&app).tags["prod"], limit);
        app.ai_set_limit(None, limit);
        assert_eq!(saved(&app).default, limit);
    }
    assert_eq!(saved(&app).tags["staging"], Limit::AskAlways);
}

#[test]
fn a_changed_limit_says_from_what_to_what() {
    let mut app = with_tags(make_app());
    app.ai_set_limit(Some("prod"), Limit::AskAlways);
    assert_eq!(toast(&app), "prod: Read only \u{2192} Ask always");
    app.ai_set_limit(None, Limit::NeverAsk);
    assert_eq!(
        toast(&app),
        "All other hosts: Ask always \u{2192} Never ask"
    );
}

#[test]
fn the_same_limit_again_writes_and_says_nothing() {
    let mut app = with_tags(make_app());
    app.ai_set_limit(Some("prod"), Limit::ReadOnly);
    assert!(!policy_file(&app).exists());
    assert_eq!(toast(&app), "");
    app.ai_set_limit(Some("no-such-tag"), Limit::NeverAsk);
    assert!(!app.ai.policy().tags.contains_key("no-such-tag"));
}

#[test]
fn a_failed_save_puts_the_limit_back() {
    let mut app = with_tags(make_app());
    block_saves(&app);
    app.ai_set_limit(Some("prod"), Limit::NeverAsk);
    assert_eq!(app.ai.policy().tags["prod"], Limit::ReadOnly);
    assert!(toast(&app).starts_with("The limits were not saved"));
    app.ai_add_tag("web");
    assert!(!app.ai.policy().tags.contains_key("web"));
    app.ai.list_state_mut().select(Some(1));
    app.ai_request_remove();
    app.ai_answer_remove(true);
    assert!(app.ai.policy().tags.contains_key("prod"));
}

#[test]
fn a_policy_that_could_not_be_read_is_never_written_over() {
    let mut app = with_tags(make_app());
    let file = policy_file(&app);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "default = nonsense").unwrap();
    // No flag is set by hand: each change looks at the file first.
    app.ai_set_limit(Some("prod"), Limit::NeverAsk);
    app.ai_toggle_pause();
    app.ai_add_tag("web");
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        "default = nonsense"
    );
    assert!(app.ai.unreadable());
    assert_eq!(
        app.ai.policy().default,
        Limit::ReadOnly,
        "every host is locked"
    );
    assert!(!app.ai.policy().paused);
    assert!(toast(&app).contains("mcp-policy.toml cannot be read"));
}

#[test]
fn an_edit_made_outside_the_tab_is_picked_up_and_never_written_over() {
    let mut app = with_tags(make_app());
    app.ai_set_limit(Some("prod"), Limit::AskAlways);
    let file = policy_file(&app);

    // Someone edits the file by hand: a new tag and another default.
    let edited =
        "default = \"never-ask\"\n\n[tags]\nprod = \"read-only\"\nbackup = \"read-only\"\n";
    std::fs::write(&file, edited).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();

    // The next change from the tab lands on top of that edit.
    app.ai_toggle_pause();
    let on_disk = saved(&app);
    assert!(on_disk.paused);
    assert_eq!(on_disk.default, Limit::NeverAsk);
    assert_eq!(on_disk.tags["backup"], Limit::ReadOnly);
    assert_eq!(on_disk.tags["prod"], Limit::ReadOnly);
    assert!(!on_disk.tags.contains_key("staging"), "the file decides");
    assert_eq!(app.ai.policy(), &on_disk);

    // With nothing changed on disk the tab keeps what it holds.
    app.ai.policy_mut().default = Limit::AskAlways;
    app.ai_reload_policy_if_changed();
    assert_eq!(app.ai.policy().default, Limit::AskAlways);
}

#[test]
fn the_tag_picker_offers_the_tags_without_a_limit() {
    let mut app = with_tags(make_app());
    assert_eq!(app.ai_addable_tags(), ["web"]);
    app.ai_open_tag_picker();
    assert!(matches!(app.screen, crate::app::Screen::AiTagPicker));
    assert_eq!(app.ai.tag_choices(), ["web"]);
    assert_eq!(app.ai.picker_state().selected(), Some(0));
}

#[test]
fn with_no_tag_left_the_picker_stays_closed() {
    let mut app = with_tags(make_app());
    app.ai
        .policy_mut()
        .tags
        .insert("web".into(), Limit::NeverAsk);
    app.ai_open_tag_picker();
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    assert_eq!(toast(&app), crate::messages::ai::NO_TAGS_TO_ADD);
}

#[test]
fn an_added_tag_starts_on_ask_always_with_the_cursor_on_it() {
    let mut app = with_tags(make_app());
    app.ai.set_limits_query(Some("pro".into()));
    app.ai_add_tag("web");
    assert_eq!(saved(&app).tags["web"], Limit::AskAlways);
    assert_eq!(app.ai.limits_query(), None);
    let rows = app.ai_limit_rows();
    let cursor = app.ai.list_state().selected().unwrap();
    assert_eq!(rows[cursor].tag.as_deref(), Some("web"));
    assert_eq!(toast(&app), "web is now set to Ask always.");
}

#[test]
fn adding_a_tag_that_got_a_limit_elsewhere_keeps_that_limit() {
    let mut app = with_tags(make_app());
    // A first save, so there is a file an edit from outside can change.
    app.ai_set_limit(Some("prod"), Limit::AskAlways);
    let file = policy_file(&app);
    let edited = std::fs::read_to_string(&file).unwrap() + "web = \"read-only\"\n";
    std::fs::write(&file, edited).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();

    app.ai_add_tag("web");
    assert_eq!(saved(&app).tags["web"], Limit::ReadOnly);
    assert_eq!(toast(&app), "web is now set to Read only.");
}

#[test]
fn a_limit_is_compared_with_the_file_before_it_is_set() {
    let mut app = with_tags(make_app());
    app.ai_set_limit(Some("prod"), Limit::AskAlways);
    let file = policy_file(&app);
    let edited = std::fs::read_to_string(&file)
        .unwrap()
        .replace("\"prod\" = \"ask-always\"", "\"prod\" = \"never-ask\"");
    assert!(edited.contains("\"prod\" = \"never-ask\""), "{edited}");
    std::fs::write(&file, edited).unwrap();
    let later = std::time::SystemTime::now() + Duration::from_secs(5);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(later)
        .unwrap();

    // Memory still says Ask always. The file says Never ask.
    app.ai_set_limit(Some("prod"), Limit::AskAlways);
    assert_eq!(saved(&app).tags["prod"], Limit::AskAlways);
    assert_eq!(toast(&app), "prod: Never ask \u{2192} Ask always");
}

#[test]
fn removing_a_tag_asks_first() {
    let mut app = with_tags(make_app());
    app.ai.list_state_mut().select(Some(1));
    app.ai_request_remove();
    assert_eq!(app.ai.pending_remove(), Some("staging"));
    assert!(app.ai.policy().tags.contains_key("staging"));

    app.ai_answer_remove(false);
    assert_eq!(app.ai.pending_remove(), None);
    assert!(app.ai.policy().tags.contains_key("staging"));
    assert!(!policy_file(&app).exists());

    app.ai_request_remove();
    app.ai_answer_remove(true);
    assert!(!saved(&app).tags.contains_key("staging"));
    assert_eq!(
        app.ai.list_state().selected(),
        Some(1),
        "the cursor stays in place, on the row that moved up"
    );
    assert_eq!(toast(&app), "Removed the limit for staging.");
}

#[test]
fn the_default_row_cannot_be_removed() {
    let mut app = on_default_row(with_tags(make_app()));
    app.ai_request_remove();
    assert_eq!(app.ai.pending_remove(), None);
    assert_eq!(toast(&app), crate::messages::ai::DEFAULT_ROW_STAYS);
}

fn feed_call(host: &str, command: &str, client: &str, decision: &str) -> FeedRow {
    FeedRow {
        tool: "run_command".into(),
        host: Some(host.into()),
        command: Some(command.into()),
        client: Some(client.into()),
        decision: decision.into(),
        ..Default::default()
    }
}

fn with_feed(mut app: App) -> App {
    app.ai.set_feed(Feed {
        rows: vec![
            feed_call("web-1", "df -h", "Cursor", "ran"),
            feed_call("db-1", "uptime", "Codex CLI", "ran"),
            FeedRow {
                tag: Some("prod".into()),
                limit: Some("read-only".into()),
                ..feed_call("web-2", "systemctl stop nginx", "Cursor", "denied")
            },
        ],
        cut: false,
    });
    app
}

fn summaries(app: &App) -> Vec<String> {
    app.ai_page_rows()
        .iter()
        .map(|call| call.summary().to_string())
        .collect()
}

#[test]
fn the_page_search_looks_at_host_command_client_and_result() {
    let mut app = with_feed(with_tags(make_app()));
    for (query, expected) in [
        ("DB-1", vec!["uptime"]),
        ("nginx", vec!["systemctl stop nginx"]),
        ("codex", vec!["uptime"]),
        ("blocked", vec!["systemctl stop nginx"]),
        ("", vec!["df -h", "uptime", "systemctl stop nginx"]),
        ("zzz", vec![]),
    ] {
        app.search.set_query(Some(query.into()));
        assert_eq!(summaries(&app), expected, "{query}");
    }
}

#[test]
fn the_problems_filter_keeps_what_did_not_run_cleanly() {
    let mut app = with_tags(make_app());
    let ended = |command: &str, decision: &str, exit: Option<i32>| FeedRow {
        exit,
        ms: exit.map(|_| 5),
        ..feed_call("web-1", command, "Cursor", decision)
    };
    app.ai.set_feed(Feed {
        rows: vec![
            ended("clean", "ran", Some(0)),
            ended("failed", "ran", Some(2)),
            ended("unreachable", "approved", Some(255)),
            ended("blocked", "denied", None),
            ended("declined", "declined", None),
            ended("waiting", "waiting", None),
            ended("old", "ran", None),
            FeedRow {
                tool: "list_hosts".into(),
                decision: "ran".into(),
                ..Default::default()
            },
        ],
        cut: false,
    });
    app.ai.activity_state_mut().select(Some(5));
    app.ai.toggle_problems();
    // The call that once waited has no open question: it is no problem.
    assert_eq!(
        summaries(&app),
        ["failed", "unreachable", "blocked", "declined"]
    );
    assert_eq!(app.ai.activity_state().selected(), Some(0));
    // The search narrows what the filter left.
    app.search.set_query(Some("exit code 255".into()));
    assert_eq!(summaries(&app), ["unreachable"]);
    // Every run that failed answers to the word the title counts it under.
    app.search.set_query(Some("failed".into()));
    assert_eq!(summaries(&app), ["failed", "unreachable"]);
    app.search.set_query(None);
    app.ai.toggle_problems();
    assert_eq!(summaries(&app).len(), 8);
}

#[test]
fn the_title_counts_the_calls_of_the_last_day() {
    use super::{RECENT_WINDOW_SECS, RecentCounts, recent_counts};
    const NOW: u64 = 10 * RECENT_WINDOW_SECS;
    let at = |ago: u64, decision: &str, exit: Option<i32>| FeedRow {
        at: NOW - ago,
        exit,
        ms: exit.map(|_| 5),
        ..feed_call("web-1", "x", "Cursor", decision)
    };
    let mut feed = Feed {
        rows: vec![
            at(10, "ran", Some(0)),
            at(20, "denied", None),
            at(30, "ran", Some(1)),
            at(40, "approved", Some(255)),
            at(50, "declined", None),
            at(RECENT_WINDOW_SECS, "denied", None),
            at(RECENT_WINDOW_SECS + 1, "denied", None),
        ],
        cut: false,
    };
    let counts = recent_counts(&feed, NOW);
    assert_eq!(
        counts,
        RecentCounts {
            calls: 6,
            blocked: 2,
            failed: 2,
            at_least: false
        }
    );
    // A cut feed that reaches past the window counted every call in it.
    feed.cut = true;
    assert!(!recent_counts(&feed, NOW).at_least);
    // A cut feed whose oldest call is inside the window may hold more.
    feed.rows.pop();
    assert!(recent_counts(&feed, NOW).at_least);
    assert_eq!(
        recent_counts(&Feed::default(), NOW),
        RecentCounts::default()
    );
    // A clock that stands before the calls leaves none of them out.
    assert_eq!(recent_counts(&feed, 5).calls, feed.rows.len());
}

#[test]
fn the_detail_holds_the_call_under_the_cursor() {
    let mut app = with_feed(with_tags(make_app()));
    app.ai.activity_state_mut().select(Some(1));
    app.ai_open_detail();
    assert!(matches!(app.screen, crate::app::Screen::AiActivityDetail));
    assert_eq!(app.ai.detail().unwrap().summary(), "uptime");
    assert!(!app.ai_detail_is_denied());

    // With nothing under the cursor the detail stays closed.
    app.set_screen(crate::app::Screen::HostList);
    app.search.set_query(Some("zzz".into()));
    app.ai_open_detail();
    assert!(matches!(app.screen, crate::app::Screen::HostList));
}

#[test]
fn a_denied_call_leads_to_the_limit_of_the_row_that_decided() {
    let mut app = with_feed(with_tags(make_app()));
    app.ai.activity_state_mut().select(Some(2));
    app.ai_open_detail();
    assert!(app.ai_detail_is_denied());
    app.ai_edit_deciding_limit();
    assert!(matches!(app.screen, crate::app::Screen::AiLimitPicker));
    assert_eq!(app.ai.picker_tag(), Some("prod"));
    assert_eq!(app.ai.picker_state().selected(), Some(0), "Read only");
    assert!(matches!(
        app.ai.picker_return(),
        crate::app::Screen::AiActivityDetail
    ));
}

#[test]
fn a_denied_call_whose_tag_lost_its_limit_gets_a_notice() {
    let mut app = with_feed(with_tags(make_app()));
    app.ai.activity_state_mut().select(Some(2));
    app.ai_open_detail();
    app.ai.policy_mut().tags.remove("prod");
    app.ai_edit_deciding_limit();
    assert!(matches!(app.screen, crate::app::Screen::AiActivityDetail));
    assert_eq!(toast(&app), crate::messages::ai::DECIDING_TAG_GONE);
}

#[test]
fn a_call_that_ran_offers_no_limit_edit() {
    let mut app = with_feed(with_tags(make_app()));
    app.ai_open_detail();
    app.ai_edit_deciding_limit();
    assert!(matches!(app.screen, crate::app::Screen::AiActivityDetail));
}

#[test]
fn a_call_the_default_row_denied_edits_the_default_row() {
    let mut app = with_tags(make_app());
    app.ai.set_feed(Feed {
        rows: vec![FeedRow {
            limit: Some("read-only".into()),
            ..feed_call("laptop", "reboot", "Cursor", "denied")
        }],
        cut: false,
    });
    app.ai_open_detail();
    app.ai_edit_deciding_limit();
    assert!(matches!(app.screen, crate::app::Screen::AiLimitPicker));
    assert_eq!(app.ai.picker_tag(), None);
}

#[test]
fn the_limits_open_on_the_row_that_decided_the_call_under_the_cursor() {
    let mut app = with_feed(with_tags(make_app()));
    app.ai.set_limits_query(Some("old".into()));
    app.ai.activity_state_mut().select(Some(2));
    app.ai_open_limits();
    assert!(matches!(app.screen, crate::app::Screen::AiLimits));
    assert_eq!(app.ai.limits_query(), None);
    assert_eq!(app.ai_selected_row().unwrap().tag.as_deref(), Some("prod"));
    assert!(matches!(
        app.ai.picker_return(),
        crate::app::Screen::AiLimits
    ));

    // A call no tag decided: the row for all other hosts.
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_limits();
    assert_eq!(app.ai_selected_row().unwrap().tag, None);

    // The limit picker opened from here goes back here, also after one
    // opened from a call detail.
    app.ai.activity_state_mut().select(Some(2));
    app.ai_open_detail();
    app.ai_edit_deciding_limit();
    app.ai_open_limits();
    app.ai_open_limit_picker();
    assert!(matches!(
        app.ai.picker_return(),
        crate::app::Screen::AiLimits
    ));
}

fn approvals_dir(app: &App) -> std::path::PathBuf {
    app.env().paths().expect("sandbox paths").mcp_approvals()
}

/// Writes a request file as the MCP server does and returns its id.
fn write_request(app: &App, alias: &str, command: &str, created: u64) -> String {
    let mut request = Request::open(
        "run_command",
        &serde_json::json!({"alias": alias, "command": command}),
        std::path::Path::new("/cfg"),
        created,
    );
    request.verdict = "changes running state".into();
    request.limit = "ask-always".into();
    request.tag = Some("prod".into());
    request.client = Some("Cursor".into());
    let dir = approvals_dir(app);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(format!("{}.json", request.id)),
        serde_json::to_vec(&request).unwrap(),
    )
    .unwrap();
    request.id
}

fn status_of(app: &App, id: &str) -> String {
    let body = std::fs::read_to_string(approvals_dir(app).join(format!("{id}.json"))).unwrap();
    let value: serde_json::Value = serde_json::from_str(&body).unwrap();
    value["status"].as_str().unwrap().to_string()
}

fn poll(app: &mut App) {
    app.ai.requests_checked = None;
    app.ai_poll_requests();
}

fn now() -> u64 {
    mcp_approvals::unix_now()
}

#[test]
fn a_waiting_call_raises_one_sticky_toast_and_changes_no_screen() {
    let mut app = make_app();
    write_request(&app, "web-1", "systemctl restart nginx", now());
    poll(&mut app);
    assert_eq!(app.ai.requests().len(), 1);
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    let raised = app.status_center.toast().expect("a toast").clone();
    assert_eq!(raised.text, "Press W: Cursor asks to change web-1");
    assert!(raised.sticky);

    // The same call is not announced twice: one toast, nothing behind it.
    poll(&mut app);
    assert_eq!(app.status_center.toasts_queued(), 0);
    // While the call waits the toast is there, also after it was cleared.
    app.status_center.drop_toasts_where(|_| true);
    poll(&mut app);
    assert!(app.status_center.toast().is_some());
    assert_eq!(app.status_center.toasts_queued(), 0);
    assert_eq!(app.ai.requests().len(), 1);
}

#[test]
fn two_calls_that_arrive_together_name_the_one_w_opens() {
    let mut app = make_app();
    const EARLIER: u64 = 5;
    write_request(&app, "web-1", "reboot", now() - EARLIER);
    write_request(&app, "db-1", "reboot", now());
    poll(&mut app);
    assert_eq!(app.ai.requests().len(), 2);
    let first = app.ai.requests()[0].host().to_string();
    let raised = app.status_center.toast().expect("a toast").clone();
    assert!(
        raised.text.ends_with(&first),
        "{} names {first}",
        raised.text
    );
    app.ai_open_approval();
    assert_eq!(
        app.ai.approval().map(|(_, r)| r.host().to_string()),
        Some(first)
    );
}

#[test]
fn the_poll_waits_out_its_interval() {
    let mut app = make_app();
    app.ai_poll_requests();
    write_request(&app, "web-1", "reboot", now());
    app.ai_poll_requests();
    assert!(app.ai.requests().is_empty());
    poll(&mut app);
    assert_eq!(app.ai.requests().len(), 1);
}

#[test]
fn demo_mode_never_looks_for_waiting_calls() {
    let mut app = make_app();
    write_request(&app, "web-1", "reboot", now());
    app.demo_mode = true;
    poll(&mut app);
    assert!(app.ai.requests().is_empty());
}

/// Opens the dialog and marks its request as drawn in full, as a frame does.
fn open_and_draw(app: &mut App) -> String {
    app.ai_open_approval();
    let id = app.ai.approval().expect("a request").1.id.clone();
    app.ai_note_approval_drawn(&id, true);
    id
}

#[test]
fn each_answer_closes_the_dialog_and_the_next_call_needs_its_own_key() {
    let mut app = make_app();
    let first = write_request(&app, "web-1", "one", now() - 20);
    let second = write_request(&app, "web-2", "two", now() - 10);
    poll(&mut app);
    assert_eq!(open_and_draw(&mut app), first, "oldest first");
    assert!(matches!(app.screen, crate::app::Screen::AiApproval));

    app.ai_answer_approval(true);
    assert_eq!(status_of(&app, &first), "approved");
    assert_eq!(status_of(&app, &second), "pending");
    assert!(
        matches!(app.screen, crate::app::Screen::HostList),
        "the dialog never moves on to a call that was not opened"
    );
    assert!(toast(&app).starts_with(crate::messages::cli::MCP_APPROVE_APPROVED));
    assert!(toast(&app).ends_with("1 more waiting: press W."));

    // A second `y` in a row has nothing to land on.
    app.ai_answer_approval(true);
    assert_eq!(status_of(&app, &second), "pending");

    assert_eq!(open_and_draw(&mut app), second);
    app.ai_answer_approval(false);
    assert_eq!(status_of(&app, &second), "declined");
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    assert!(app.ai.requests().is_empty());
    assert_eq!(toast(&app), crate::messages::cli::MCP_APPROVE_DECLINED);
}

#[test]
fn an_answer_before_the_first_frame_writes_nothing() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "reboot", now());
    poll(&mut app);
    app.ai_open_approval();
    app.ai_answer_approval(true);
    app.ai_answer_approval(false);
    assert_eq!(status_of(&app, &id), "pending");
    assert!(matches!(app.screen, crate::app::Screen::AiApproval));

    // A frame that drew another request does not count for this one.
    app.ai_note_approval_drawn("some-other-id", true);
    app.ai_answer_approval(true);
    assert_eq!(status_of(&app, &id), "pending");
}

#[test]
fn a_call_that_does_not_fit_the_screen_can_be_skipped_and_never_approved() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "reboot", now());
    poll(&mut app);
    app.ai_open_approval();
    app.ai_note_approval_drawn(&id, false);
    app.ai_answer_approval(true);
    assert_eq!(status_of(&app, &id), "pending");
    assert!(matches!(app.screen, crate::app::Screen::AiApproval));
    assert_eq!(toast(&app), crate::messages::ai::APPROVAL_TOO_LONG_TOAST);

    app.ai_answer_approval(false);
    assert_eq!(status_of(&app, &id), "declined");
}

#[test]
fn closing_the_dialog_leaves_the_call_waiting() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "reboot", now());
    poll(&mut app);
    app.ai_open_approval();
    app.ai_close_approval();
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    assert_eq!(status_of(&app, &id), "pending");
    assert_eq!(app.ai.requests().len(), 1);
}

#[test]
fn a_call_that_is_gone_before_the_answer_says_so() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "reboot", now());
    poll(&mut app);
    open_and_draw(&mut app);
    std::fs::remove_file(approvals_dir(&app).join(format!("{id}.json"))).unwrap();
    app.ai_answer_approval(true);
    assert_eq!(toast(&app), crate::messages::cli::MCP_APPROVE_GONE);
    assert!(matches!(app.screen, crate::app::Screen::HostList));
}

#[test]
fn an_answer_in_the_dialog_is_logged_once() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "reboot", now());
    poll(&mut app);
    assert_eq!(open_and_draw(&mut app), id);
    let records = crate::logging::capture::capture(|| app.ai_answer_approval(true));
    assert_eq!(status_of(&app, &id), "approved");
    let lines = records
        .iter()
        .filter(|(_, text)| text.contains("MCP approval answered"));
    assert_eq!(lines.count(), 1, "{records:?}");
}

#[test]
fn the_open_dialog_closes_when_its_call_went_away_and_never_swaps() {
    let mut app = make_app();
    let first = write_request(&app, "web-1", "one", now() - 20);
    let second = write_request(&app, "web-2", "two", now() - 10);
    poll(&mut app);
    assert_eq!(open_and_draw(&mut app), first);
    std::fs::remove_file(approvals_dir(&app).join(format!("{first}.json"))).unwrap();
    poll(&mut app);
    assert!(
        matches!(app.screen, crate::app::Screen::HostList),
        "the dialog does not turn into the other call"
    );
    assert_eq!(toast(&app), crate::messages::cli::MCP_APPROVE_GONE);
    // A `y` meant for the call that went away lands nowhere.
    app.ai_answer_approval(true);
    assert_eq!(status_of(&app, &second), "pending");
    assert_eq!(app.ai.requests().len(), 1);
}

#[test]
fn the_toast_goes_when_nothing_waits() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "reboot", now());
    poll(&mut app);
    assert!(app.status_center.toast().is_some());
    std::fs::remove_file(approvals_dir(&app).join(format!("{id}.json"))).unwrap();
    poll(&mut app);
    assert!(app.status_center.toast().is_none());
}

#[test]
fn with_nothing_waiting_the_dialog_stays_closed() {
    let mut app = make_app();
    app.ai_open_approval();
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    assert_eq!(toast(&app), crate::messages::cli::MCP_APPROVE_NONE);
    app.ai_answer_approval(true);
    assert!(matches!(app.screen, crate::app::Screen::HostList));
}

#[test]
fn a_host_name_with_control_characters_is_escaped_in_the_toast() {
    let mut app = make_app();
    write_request(&app, "web\u{1b}[2J\u{202e}-1", "reboot", now());
    poll(&mut app);
    let text = toast(&app);
    assert!(
        text.chars().all(|c| !c.is_control() && c != '\u{202e}'),
        "{text:?}"
    );
}

#[test]
fn a_request_whose_content_was_changed_is_not_shown() {
    let mut app = make_app();
    let id = write_request(&app, "web-1", "uptime", now());
    let file = approvals_dir(&app).join(format!("{id}.json"));
    let body = std::fs::read_to_string(&file)
        .unwrap()
        .replace("uptime", "rm -rf /");
    std::fs::write(&file, body).unwrap();
    poll(&mut app);
    assert!(app.ai.requests().is_empty());
}

fn client(id: ClientId, found: bool, connected: Connected) -> ClientState {
    ClientState {
        id,
        found,
        connected,
    }
}

/// Cursor connected, Codex found, the others not on the machine.
fn with_clients(mut app: App) -> App {
    app.ai.set_clients(vec![
        client(ClientId::ClaudeCli, false, Connected::No),
        client(ClientId::ClaudeDesktop, true, Connected::StalePath),
        client(ClientId::Codex, true, Connected::No),
        client(ClientId::Cursor, true, Connected::Yes),
        client(ClientId::VsCode, false, Connected::No),
    ]);
    app
}

#[test]
fn a_client_check_is_queued_once_and_never_in_demo_mode() {
    let mut app = make_app();
    app.ai_request_client_check();
    assert_eq!(app.ai.take_pending_work(), Some(AiWork::CheckClients));
    app.ai_request_client_check();
    assert_eq!(
        app.ai.take_pending_work(),
        None,
        "one check is under way already"
    );
    app.ai.set_clients(Vec::new());
    app.ai_request_client_check();
    assert_eq!(app.ai.take_pending_work(), Some(AiWork::CheckClients));

    let mut demo = make_app();
    demo.demo_mode = true;
    demo.ai_request_client_check();
    assert_eq!(demo.ai.take_pending_work(), None);
}

#[test]
fn connected_counts_a_client_under_another_path_too() {
    let app = with_clients(make_app());
    assert_eq!(
        app.ai.connected_clients(),
        [ClientId::ClaudeDesktop, ClientId::Cursor]
    );
    assert!(make_app().ai.connected_clients().is_empty());
}

#[test]
fn a_client_that_shows_an_older_version_counts_as_connected() {
    let mut app = make_app();
    app.ai.set_clients(vec![ClientState {
        id: ClientId::ClaudeDesktop,
        found: true,
        connected: Connected::Outdated,
    }]);
    assert_eq!(app.ai.connected_clients(), [ClientId::ClaudeDesktop]);
}

#[test]
fn only_a_client_on_this_machine_can_be_checked() {
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    assert!(matches!(app.screen, crate::app::Screen::AiConnect));
    assert!(app.ai.connect_checked().is_empty());

    // The first row is not on this machine.
    app.ai_toggle_connect_row();
    assert!(app.ai.connect_checked().is_empty());
    assert!(toast(&app).contains("is not on this machine"));

    app.ai
        .picker_state_mut()
        .select(Some(ClientId::Codex as usize));
    app.ai_toggle_connect_row();
    assert_eq!(app.ai.connect_checked(), [ClientId::Codex]);
    app.ai_toggle_connect_row();
    assert!(
        app.ai.connect_checked().is_empty(),
        "a second press unchecks"
    );

    app.ai_check_all_found();
    assert_eq!(
        app.ai.connect_checked(),
        [ClientId::ClaudeDesktop, ClientId::Codex, ClientId::Cursor]
    );
}

#[test]
fn connecting_with_nothing_checked_says_so() {
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    app.ai_apply_connect();
    assert!(matches!(app.screen, crate::app::Screen::AiConnect));
    assert_eq!(toast(&app), crate::messages::ai::CONNECT_NONE_CHECKED);
    // Opening asked the clients where they stand. Nothing else is queued.
    assert_eq!(queued(&mut app), [AiWork::CheckClients]);
}

/// Everything queued for a worker, in order.
fn queued(app: &mut App) -> Vec<AiWork> {
    std::iter::from_fn(|| app.ai.take_pending_work()).collect()
}

#[test]
fn queued_work_keeps_its_order_and_loses_nothing() {
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    app.ai
        .picker_state_mut()
        .select(Some(ClientId::Codex as usize));
    app.ai_toggle_connect_row();
    app.ai_apply_connect();
    assert_eq!(
        queued(&mut app),
        [AiWork::CheckClients, AiWork::Connect(vec![ClientId::Codex])]
    );
}

#[test]
fn work_that_could_not_start_can_be_asked_for_again() {
    let mut app = make_app();
    app.ai_request_client_check();
    let work = app.ai.take_pending_work().unwrap();
    app.ai_work_failed(&work, "no binary");
    assert!(
        app.ai.clients().is_some(),
        "the page stops saying it checks"
    );
    app.ai_request_client_check();
    assert_eq!(queued(&mut app), [AiWork::CheckClients]);

    app.ai_work_failed(&AiWork::Connect(vec![ClientId::Cursor]), "no thread");
    assert!(toast(&app).starts_with("Connecting could not start"));
}

#[test]
fn connecting_queues_the_checked_clients_in_table_order() {
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    // Checked last to first.
    for index in [ClientId::Cursor as usize, ClientId::Codex as usize] {
        app.ai.picker_state_mut().select(Some(index));
        app.ai_toggle_connect_row();
    }
    app.ai_apply_connect();
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    assert_eq!(
        queued(&mut app).last(),
        Some(&AiWork::Connect(vec![ClientId::Codex, ClientId::Cursor]))
    );
    assert!(app.ai.connect_checked().is_empty());
}

#[test]
fn demo_mode_connects_nothing() {
    let mut app = with_clients(make_app());
    app.demo_mode = true;
    app.ai_open_connect();
    app.ai_check_all_found();
    app.ai_apply_connect();
    assert_eq!(app.ai.take_pending_work(), None);
    assert_eq!(toast(&app), crate::messages::ai::DEMO_CONNECT_DISABLED);
}

/// Every toast on screen or waiting behind it.
fn all_toasts(app: &mut App) -> Vec<String> {
    let mut texts = Vec::new();
    while let Some(text) = app.status_center.toast().map(|toast| toast.text.clone()) {
        texts.push(text);
        app.status_center
            .drop_toasts_where(|toast| toast.text == *texts.last().unwrap());
    }
    texts
}

#[test]
fn a_connect_report_tells_each_result_and_asks_the_clients_again() {
    use crate::mcp_install::{Change, InstallError, Installed};
    let mut app = with_clients(make_app());
    let report = || {
        (
            "/opt/purple".to_string(),
            vec![
                (
                    ClientId::Cursor,
                    Ok(Installed {
                        change: Change::Added,
                        note: ClientId::Cursor.note(),
                    }),
                ),
                (ClientId::Codex, Err(InstallError::Conflict)),
                (
                    ClientId::ClaudeDesktop,
                    Err(InstallError::Unreadable("/x/config.json".into())),
                ),
            ],
        )
    };
    app.ai_take_connect_report(Ok(report()));
    // The overlay comes back with one line per result, the note under its
    // client and the failures after it.
    assert!(matches!(app.screen, crate::app::Screen::AiConnect));
    let outcome = app.ai.connect_outcome().to_vec();
    assert_eq!(outcome.len(), 4, "{outcome:?}");
    assert!(matches!(&outcome[0], ConnectLine::Done(t) if t.starts_with("Connected Cursor.")));
    assert!(matches!(&outcome[1], ConnectLine::Note(t) if t.starts_with("Restart Cursor")));
    assert!(
        matches!(&outcome[2], ConnectLine::Failed(t) if t.starts_with("Codex CLI has a purple entry"))
    );
    assert!(
        matches!(&outcome[3], ConnectLine::Failed(t) if t.contains("is not JSON purple can change"))
    );
    assert!(
        outcome
            .iter()
            .all(|line| !format!("{line:?}").contains("mcpServers")),
        "the fragment is for a terminal: {outcome:?}"
    );
    assert_eq!(app.ai.take_pending_work(), Some(AiWork::CheckClients));

    // Opening connect again starts clean.
    app.ai_open_connect();
    assert!(app.ai.connect_outcome().is_empty());

    // Behind a form the overlay stays away and a failure gets a toast.
    app.set_screen(crate::app::Screen::AiLimits);
    app.ai_take_connect_report(Ok(report()));
    assert!(matches!(app.screen, crate::app::Screen::AiLimits));
    assert_eq!(app.ai.connect_outcome().len(), 4);
    let texts = all_toasts(&mut app);
    assert!(
        texts
            .iter()
            .any(|text| text == crate::messages::ai::CONNECT_FAILED_SEE_OVERLAY),
        "{texts:?}"
    );
    // The toast points at connect, so the outcome is there on that opening
    // and gone on the one after.
    app.ai_open_connect();
    assert_eq!(app.ai.connect_outcome().len(), 4);
    app.ai_open_connect();
    assert!(app.ai.connect_outcome().is_empty());
}

#[test]
fn a_note_behind_another_screen_gets_a_toast_and_waits_for_connect() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    app.set_screen(crate::app::Screen::AiLimits);
    let done = Installed {
        change: Change::Added,
        note: ClientId::Cursor.note(),
    };
    let report = (
        "/opt/purple".to_string(),
        vec![(ClientId::Cursor, Ok(done))],
    );
    app.ai_take_connect_report(Ok(report));
    assert!(matches!(app.screen, crate::app::Screen::AiLimits));
    assert_eq!(
        all_toasts(&mut app),
        vec![crate::messages::ai::CONNECT_NOTE_SEE_OVERLAY.to_string()]
    );
    app.ai_open_connect();
    let outcome = app.ai.connect_outcome();
    assert!(matches!(&outcome[1], ConnectLine::Note(t) if t.starts_with("Restart Cursor")));
}

#[test]
fn an_open_connect_overlay_takes_the_outcome_without_a_toast() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    let done = Installed {
        change: Change::Added,
        note: ClientId::Cursor.note(),
    };
    let report = (
        "/opt/purple".to_string(),
        vec![(ClientId::Cursor, Ok(done))],
    );
    app.ai_take_connect_report(Ok(report));
    assert!(matches!(app.screen, crate::app::Screen::AiConnect));
    assert_eq!(app.ai.connect_outcome().len(), 2);
    assert!(all_toasts(&mut app).is_empty());
    // It was seen, so the next opening starts clean.
    app.ai_open_connect();
    assert!(app.ai.connect_outcome().is_empty());
}

#[test]
fn a_connect_report_leaves_another_status_in_the_footer() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    app.notify_progress("Syncing AWS...");
    let done = Installed {
        change: Change::Added,
        note: None,
    };
    let report = (
        "/opt/purple".to_string(),
        vec![(ClientId::Cursor, Ok(done))],
    );
    app.ai_take_connect_report(Ok(report));
    let shown = app.status_center.status().map(|s| s.text.clone());
    assert_eq!(shown.as_deref(), Some("Syncing AWS..."));
}

#[test]
fn a_plain_connect_leaves_an_unseen_outcome_waiting() {
    use crate::mcp_install::{Change, InstallError, Installed};
    let mut app = with_clients(make_app());
    app.set_screen(crate::app::Screen::AiLimits);
    let failed = (
        "/opt/purple".to_string(),
        vec![(ClientId::Codex, Err(InstallError::Conflict))],
    );
    app.ai_take_connect_report(Ok(failed));
    let done = Installed {
        change: Change::Added,
        note: None,
    };
    let plain = (
        "/opt/purple".to_string(),
        vec![(ClientId::Cursor, Ok(done))],
    );
    app.ai_take_connect_report(Ok(plain));
    app.ai_open_connect();
    let outcome = app.ai.connect_outcome();
    assert!(matches!(&outcome[0], ConnectLine::Failed(_)), "{outcome:?}");
}

#[test]
fn a_note_on_a_top_page_opens_the_overlay_without_a_failure() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    let done = Installed {
        change: Change::Added,
        note: ClientId::Cursor.note(),
    };
    let report = (
        "/opt/purple".to_string(),
        vec![(ClientId::Cursor, Ok(done))],
    );
    app.ai_take_connect_report(Ok(report));
    assert!(matches!(app.screen, crate::app::Screen::AiConnect));
    assert_eq!(app.ai.connect_outcome().len(), 2);
    assert!(all_toasts(&mut app).is_empty());
}

#[test]
fn several_plain_connects_share_one_toast() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    let done = || Installed {
        change: Change::Added,
        note: None,
    };
    let report = (
        "/opt/purple".to_string(),
        vec![
            (ClientId::Codex, Ok(done())),
            (ClientId::ClaudeDesktop, Ok(done())),
        ],
    );
    app.ai_take_connect_report(Ok(report));
    let expected =
        crate::messages::ai::connected(&[ClientId::Codex.label(), ClientId::ClaudeDesktop.label()]);
    assert_eq!(all_toasts(&mut app), vec![expected]);
}

#[test]
fn a_limit_counts_over_every_block_and_for_a_block_that_may_apply() {
    let scratch = tempfile::tempdir().expect("tempdir").keep();
    let config = SshConfigFile {
        elements: SshConfigFile::parse_content(include_str!(
            "../../tests/fixtures/mcp_limit_edge_config"
        )),
        path: scratch.join("cfg"),
        crlf: false,
        bom: false,
    };
    let mut app = App::new(config);
    assert_eq!(app.ai_addable_tags(), vec!["guarded", "prod", "q"]);
    let policy = app.ai.policy_mut();
    policy.default = Limit::NeverAsk;
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("guarded".into(), Limit::ReadOnly);
    // Both rows of the alias show what the server applies.
    let lines: Vec<_> = app
        .hosts_state
        .list()
        .iter()
        .filter(|host| host.alias == "twice")
        .map(|host| app.ai_limit_line(host))
        .collect();
    assert_eq!(lines.len(), 2);
    assert!(
        lines
            .iter()
            .all(|line| line.as_deref() == Some("Read only (prod)"))
    );
    assert_eq!(
        limit_line(&app, "maybe").as_deref(),
        Some("Read only (guarded)")
    );
    assert_eq!(limit_line(&app, "plain").as_deref(), Some("Never ask"));
    // A call on the host shows under the tag it may carry.
    app.ai.set_feed(Feed {
        rows: vec![FeedRow {
            at: 5,
            ..feed_call("maybe", "uptime", "c", "ran")
        }],
        ..Feed::default()
    });
    let row = app
        .ai_limit_rows()
        .into_iter()
        .find(|row| row.tag.as_deref() == Some("guarded"))
        .expect("guarded row");
    assert_eq!(row.hosts, 1);
    assert_eq!(app.ai_last_calls(std::slice::from_ref(&row)), [5]);
}

#[test]
fn a_connect_report_ends_the_progress_line() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    app.ai.connect_checked.push(ClientId::Cursor);
    app.ai_apply_connect();
    let shown = app.status_center.status().map(|s| s.text.clone());
    assert_eq!(shown.as_deref(), Some(crate::messages::ai::CONNECTING));

    let done = Installed {
        change: Change::Added,
        note: None,
    };
    let report = (
        "/opt/purple".to_string(),
        vec![(ClientId::Cursor, Ok(done))],
    );
    app.ai_take_connect_report(Ok(report));
    assert!(app.status_center.status().is_none());
    // No note and no failure: a toast says it and the overlay stays away.
    assert!(matches!(app.screen, crate::app::Screen::HostList));
    assert!(app.ai.connect_outcome().is_empty());
    assert_eq!(all_toasts(&mut app), vec!["Connected Cursor.".to_string()]);
    assert_eq!(app.ai.take_pending_work(), Some(AiWork::CheckClients));
}

#[test]
fn a_connect_run_without_a_state_directory_says_so() {
    let mut app = make_app();
    app.ai_take_connect_report(Err(NoStateDir));
    let texts = all_toasts(&mut app);
    assert!(
        texts
            .iter()
            .any(|text| text == crate::messages::cli::MCP_NO_STATE_DIR),
        "{texts:?}"
    );
}

fn limit_line(app: &App, alias: &str) -> Option<String> {
    let host = app
        .hosts_state
        .list()
        .iter()
        .find(|host| host.alias == alias)
        .expect("the host is in the test config");
    app.ai_limit_line(host)
}

#[test]
fn a_host_written_with_quotes_shows_the_limit_of_every_block_of_its_name() {
    let scratch = tempfile::tempdir().expect("tempdir").keep();
    let config = SshConfigFile {
        elements: SshConfigFile::parse_content(
            "Host \"web.example\"\n  HostName 1.1.1.1\n\n\
             Host web.example\n  # purple:tags prod\n\n\
             Host *.example\n  # purple:tags fleet\n",
        ),
        path: scratch.join("cfg"),
        crlf: false,
        bom: false,
    };
    let mut app = App::new(config);
    app.ai
        .policy_mut()
        .tags
        .insert("prod".into(), Limit::ReadOnly);
    for alias in ["\"web.example\"", "web.example"] {
        assert_eq!(
            limit_line(&app, alias).as_deref(),
            Some("Read only (prod)"),
            "{alias}"
        );
    }
}

#[test]
fn a_call_on_a_host_written_with_quotes_shows_under_its_tag() {
    let scratch = tempfile::tempdir().expect("tempdir").keep();
    let config = SshConfigFile {
        elements: SshConfigFile::parse_content(
            "Host \"web\"\n  HostName 1.1.1.1\n  # purple:tags prod\n",
        ),
        path: scratch.join("cfg"),
        crlf: false,
        bom: false,
    };
    let mut app = App::new(config);
    app.ai
        .policy_mut()
        .tags
        .insert("prod".into(), Limit::ReadOnly);
    app.ai.set_feed(Feed {
        rows: vec![FeedRow {
            at: 5,
            ..feed_call("web", "uptime", "c", "ran")
        }],
        ..Feed::default()
    });
    let row = app
        .ai_limit_rows()
        .into_iter()
        .find(|row| row.tag.as_deref() == Some("prod"))
        .expect("prod row");
    assert_eq!(app.ai_last_calls(std::slice::from_ref(&row)), [5]);
}

#[test]
fn a_limit_on_an_inherited_tag_counts_and_shows_on_the_host() {
    let scratch = tempfile::tempdir().expect("tempdir").keep();
    let config = SshConfigFile {
        elements: SshConfigFile::parse_content(
            "Host web.example\n  HostName 1.1.1.1\n  Tag edge\n\n\
             Host solo\n  HostName 1.1.1.2\n\n\
             Host *.example\n  # purple:tags fleet\n\n\
             Match tagged edge\n  # purple:tags gated\n",
        ),
        path: scratch.join("cfg"),
        crlf: false,
        bom: false,
    };
    let mut app = App::new(config);
    assert_eq!(app.ai_addable_tags(), vec!["fleet", "gated"]);
    let policy = app.ai.policy_mut();
    policy.tags.insert("fleet".into(), Limit::AskAlways);
    policy.tags.insert("gated".into(), Limit::ReadOnly);
    assert_eq!(
        limit_line(&app, "web.example").as_deref(),
        Some("Read only (gated)")
    );
    let rows = app.ai_limit_rows();
    let hosts_for = |tag: Option<&str>| {
        rows.iter()
            .find(|row| row.tag.as_deref() == tag)
            .map(|row| row.hosts)
    };
    assert_eq!(hosts_for(Some("fleet")), Some(1));
    assert_eq!(hosts_for(Some("gated")), Some(1));
    assert_eq!(hosts_for(None), Some(1), "solo keeps the default limit");
}

#[test]
fn a_host_shows_no_ai_line_until_a_limit_was_set() {
    let app = make_app();
    assert_eq!(limit_line(&app, "web-1"), None);
}

#[test]
fn a_host_shows_its_limit_and_the_tag_that_set_it() {
    let mut app = with_tags(make_app());
    assert_eq!(
        limit_line(&app, "web-1").as_deref(),
        Some("Read only (prod)")
    );
    assert_eq!(
        limit_line(&app, "db-1").as_deref(),
        Some("Ask always (staging)")
    );
    // No tag of this host has a limit, so the default row decides.
    assert_eq!(limit_line(&app, "laptop").as_deref(), Some("Ask always"));

    // The strictest tag of a host wins.
    app.ai
        .policy_mut()
        .tags
        .insert("web".into(), Limit::NeverAsk);
    assert_eq!(
        limit_line(&app, "web-1").as_deref(),
        Some("Read only (prod)")
    );

    app.ai.policy_mut().paused = true;
    assert_eq!(
        limit_line(&app, "laptop").as_deref(),
        Some("Paused (Ask always)")
    );
}

#[test]
fn a_changed_default_alone_shows_the_line_too() {
    let mut app = make_app();
    app.ai.policy_mut().default = Limit::NeverAsk;
    assert_eq!(limit_line(&app, "laptop").as_deref(), Some("Never ask"));
}

#[test]
fn an_unreadable_policy_shows_read_only_on_every_host() {
    let mut app = make_app();
    app.ai.unreadable = true;
    app.ai.policy_mut().default = Limit::ReadOnly;
    assert_eq!(limit_line(&app, "web-1").as_deref(), Some("Read only"));
}

#[test]
fn hiding_commands_round_trips_through_the_file() {
    let mut app = make_app();
    assert!(app.ai.policy().log_commands);
    app.ai_toggle_log_commands();
    assert!(!saved(&app).log_commands);
    assert_eq!(toast(&app), crate::messages::ai::COMMANDS_HIDDEN);
    app.ai_toggle_log_commands();
    assert!(saved(&app).log_commands);
    assert_eq!(toast(&app), crate::messages::ai::COMMANDS_SHOWN);
}

#[test]
fn a_bundle_that_waits_for_the_user_does_not_read_as_connected() {
    use crate::mcp_install::{Change, Installed};
    let mut app = with_clients(make_app());
    app.ai_open_connect();
    app.ai.connect_checked.push(ClientId::ClaudeDesktop);
    app.ai_apply_connect();
    let shown = app.status_center.status().map(|s| s.text.clone());
    // Only macOS hands the app a bundle.
    let progress = if cfg!(target_os = "macos") {
        crate::messages::ai::CONNECTING_DESKTOP
    } else {
        crate::messages::ai::CONNECTING
    };
    assert_eq!(shown.as_deref(), Some(progress));
    let offered = Installed {
        change: Change::Offered { connected: false },
        note: Some(crate::messages::ai::CLIENT_NOTE_DESKTOP_OFFERED),
    };
    let report = (
        "/opt/purple".to_string(),
        vec![(ClientId::ClaudeDesktop, Ok(offered))],
    );
    app.ai_take_connect_report(Ok(report));
    assert!(app.status_center.status().is_none());
    assert!(matches!(app.screen, crate::app::Screen::AiConnect));
    let outcome = app.ai.connect_outcome();
    assert_eq!(outcome.len(), 2, "{outcome:?}");
    assert!(
        outcome
            .iter()
            .all(|line| matches!(line, ConnectLine::Note(_))),
        "{outcome:?}"
    );
}

#[test]
fn a_new_call_on_top_leaves_the_cursor_on_its_call() {
    let mut app = with_feed(make_app());
    let newer = |command: &str| feed_call("web-1", command, "Cursor", "ran");
    let grown = |app: &App, command: &str| {
        let mut rows = vec![newer(command)];
        rows.extend(app.ai.feed().rows.iter().cloned());
        Feed { rows, cut: false }
    };
    // On the second call: it moves one row down with its cursor.
    app.ai.activity_state_mut().select(Some(1));
    let feed = grown(&app, "new one");
    app.ai_take_feed(feed);
    assert_eq!(app.ai.activity_state().selected(), Some(2));
    assert_eq!(app.ai_selected_call().unwrap().summary(), "uptime");

    // On the newest call the cursor stays on top and shows what comes in.
    app.ai.activity_state_mut().select(Some(0));
    let feed = grown(&app, "new two");
    app.ai_take_feed(feed);
    assert_eq!(app.ai.activity_state().selected(), Some(0));
    assert_eq!(app.ai_selected_call().unwrap().summary(), "new two");

    // A call that left the feed leaves the cursor where it is.
    app.ai.activity_state_mut().select(Some(2));
    app.ai_take_feed(Feed {
        rows: vec![newer("a"), newer("b"), newer("c")],
        cut: false,
    });
    assert_eq!(app.ai.activity_state().selected(), Some(2));

    // With the filter on, the position is the one among the shown calls.
    let mut app = with_feed(make_app());
    app.ai.toggle_problems();
    assert_eq!(app.ai_page_rows().len(), 1);
    let feed = grown(&app, "new three");
    app.ai_take_feed(feed);
    assert_eq!(app.ai.activity_state().selected(), Some(0));
    assert_eq!(
        app.ai_selected_call().unwrap().summary(),
        "systemctl stop nginx"
    );
}

#[test]
fn only_the_newest_call_of_an_open_question_reads_as_waiting() {
    use crate::mcp_feed::CallResult;
    let mut app = make_app();
    let asked = |command: &str| FeedRow {
        tool: "run_command".into(),
        raw_command: Some(command.into()),
        ..feed_call("web-1", command, "Cursor", "waiting")
    };
    app.ai.set_feed(Feed {
        rows: vec![
            asked("touch /tmp/b"),
            asked("reboot"),
            asked("touch /tmp/b"),
        ],
        cut: false,
    });
    let request = crate::mcp_approvals::Request::open(
        "run_command",
        &serde_json::json!({"alias": "web-1", "command": "touch /tmp/b"}),
        std::path::Path::new("/cfg"),
        crate::mcp_approvals::unix_now(),
    );
    let results =
        |app: &App| -> Vec<CallResult> { app.ai.feed().rows.iter().map(FeedRow::result).collect() };
    // No question is open: every call reads as asked.
    app.ai_take_requests(Vec::new());
    assert_eq!(results(&app), [CallResult::Asked; 3]);

    // One question is open: only the newest call that raised it waits.
    app.ai_take_requests(vec![request]);
    assert_eq!(
        results(&app),
        [CallResult::Waiting, CallResult::Asked, CallResult::Asked]
    );
    app.ai.toggle_problems();
    assert_eq!(app.ai_page_rows().len(), 1);

    // The question is answered: nothing waits anymore.
    app.ai_take_requests(Vec::new());
    assert_eq!(app.ai_page_rows().len(), 0);
}

#[test]
fn two_open_questions_on_one_host_each_mark_their_own_call() {
    use crate::mcp_feed::CallResult;
    let mut app = make_app();
    // The log hides commands: both calls look alike.
    let hidden = || FeedRow {
        tool: "run_command".into(),
        raw_command: None,
        ..feed_call("web-1", "<redacted>", "Cursor", "waiting")
    };
    let older = FeedRow {
        ts: "2026-12-27T10:00:00Z".into(),
        ..hidden()
    };
    app.ai.set_feed(Feed {
        rows: vec![hidden(), older],
        cut: false,
    });
    let request = |command: &str| {
        crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "web-1", "command": command}),
            std::path::Path::new("/cfg"),
            crate::mcp_approvals::unix_now(),
        )
    };
    app.ai_take_requests(vec![request("a"), request("b")]);
    let results: Vec<CallResult> = app.ai.feed().rows.iter().map(FeedRow::result).collect();
    assert_eq!(results, [CallResult::Waiting; 2]);
}

#[test]
fn the_cursor_and_the_detail_follow_their_call_when_a_question_closes() {
    let mut app = make_app();
    let asked = |command: &str| FeedRow {
        tool: "run_command".into(),
        raw_command: Some(command.into()),
        ..feed_call("web-1", command, "Cursor", "waiting")
    };
    let failed = FeedRow {
        exit: Some(2),
        ms: Some(5),
        ..feed_call("web-1", "false", "Cursor", "ran")
    };
    app.ai.set_feed(Feed {
        rows: vec![asked("touch /tmp/b"), failed],
        cut: false,
    });
    let request = crate::mcp_approvals::Request::open(
        "run_command",
        &serde_json::json!({"alias": "web-1", "command": "touch /tmp/b"}),
        std::path::Path::new("/cfg"),
        crate::mcp_approvals::unix_now(),
    );
    app.ai_take_requests(vec![request]);
    app.ai.toggle_problems();
    assert_eq!(summaries(&app), ["touch /tmp/b", "false"]);

    // The detail shows the waiting call. Its question closes.
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_detail();
    assert!(app.ai.detail().unwrap().still_waiting);
    app.ai.activity_state_mut().select(Some(1));
    app.ai_take_requests(Vec::new());
    // The detail knows, and the cursor stayed on the call that failed.
    assert!(!app.ai.detail().unwrap().still_waiting);
    assert_eq!(summaries(&app), ["false"]);
    assert_eq!(app.ai_selected_call().unwrap().summary(), "false");
}

#[test]
fn the_detail_steps_from_the_call_it_shows_after_a_new_call_came_in() {
    let mut app = make_app();
    let call = |command: &str| feed_call("web-1", command, "Cursor", "ran");
    app.ai.set_feed(Feed {
        rows: vec![call("b"), call("c")],
        cut: false,
    });
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_detail();
    // A new call lands on top. The cursor on the first row stays there.
    app.ai_take_feed(Feed {
        rows: vec![call("a"), call("b"), call("c")],
        cut: false,
    });
    assert_eq!(app.ai.detail().unwrap().summary(), "b");
    app.ai_step_detail(1);
    assert_eq!(app.ai.detail().unwrap().summary(), "c");
    app.ai_step_detail(-1);
    app.ai_step_detail(-1);
    assert_eq!(app.ai.detail().unwrap().summary(), "a");
}

#[test]
fn two_calls_alike_to_the_letter_do_not_trap_the_cursor_or_the_detail() {
    let mut app = make_app();
    let call = |command: &str| feed_call("web-1", command, "Cursor", "ran");
    app.ai.set_feed(Feed {
        rows: vec![call("a"), call("twin"), call("twin"), call("z")],
        cut: false,
    });
    // A look at the requests leaves a cursor on the lower twin where it is.
    app.ai.activity_state_mut().select(Some(2));
    app.ai_take_requests(Vec::new());
    assert_eq!(app.ai.activity_state().selected(), Some(2));
    app.ai_take_feed(Feed {
        rows: vec![call("a"), call("twin"), call("twin"), call("z")],
        cut: false,
    });
    assert_eq!(app.ai.activity_state().selected(), Some(2));

    // The detail steps through both twins and out the other side.
    app.ai.activity_state_mut().select(Some(1));
    app.ai_open_detail();
    app.ai_step_detail(1);
    assert_eq!(app.ai.activity_state().selected(), Some(2));
    app.ai_step_detail(1);
    assert_eq!(app.ai.detail().unwrap().summary(), "z");
    app.ai_step_detail(-1);
    app.ai_step_detail(-1);
    assert_eq!(app.ai.activity_state().selected(), Some(1));
}

#[test]
fn a_detail_of_a_call_that_left_the_feed_stops_saying_it_waits() {
    let mut app = make_app();
    let asked = FeedRow {
        tool: "run_command".into(),
        raw_command: Some("touch /tmp/b".into()),
        ..feed_call("web-1", "touch /tmp/b", "Cursor", "waiting")
    };
    app.ai.set_feed(Feed {
        rows: vec![asked],
        cut: false,
    });
    let request = crate::mcp_approvals::Request::open(
        "run_command",
        &serde_json::json!({"alias": "web-1", "command": "touch /tmp/b"}),
        std::path::Path::new("/cfg"),
        crate::mcp_approvals::unix_now(),
    );
    app.ai_take_requests(vec![request]);
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_detail();
    assert!(app.ai.detail().unwrap().still_waiting);
    app.ai_take_feed(Feed::default());
    assert!(!app.ai.detail().unwrap().still_waiting);
}

#[test]
fn an_open_question_marks_the_call_nearest_to_its_time() {
    use crate::mcp_feed::CallResult;
    let mut app = make_app();
    let hidden = |at: u64| FeedRow {
        tool: "run_command".into(),
        raw_command: None,
        at,
        ts: at.to_string(),
        ..feed_call("web-1", "<redacted>", "Cursor", "waiting")
    };
    app.ai.set_feed(Feed {
        rows: vec![hidden(2_000), hidden(1_000)],
        cut: false,
    });
    // The older question is the one still open.
    let request = crate::mcp_approvals::Request::open(
        "run_command",
        &serde_json::json!({"alias": "web-1", "command": "b"}),
        std::path::Path::new("/cfg"),
        1_001,
    );
    app.ai.set_requests(vec![request]);
    app.ai_mark_waiting();
    let results: Vec<CallResult> = app.ai.feed().rows.iter().map(FeedRow::result).collect();
    assert_eq!(results, [CallResult::Asked, CallResult::Waiting]);
}

#[test]
fn a_new_waiting_call_reads_as_waiting_on_the_first_look_at_the_log() {
    use crate::mcp_feed::CallResult;
    let mut app = make_app();
    // The requests were looked at a moment ago and held nothing.
    app.ai_poll_requests();
    assert!(app.ai.requests().is_empty());
    write_request(&app, "web-1", "touch /tmp/b", mcp_approvals::unix_now());
    std::fs::write(
        audit_log(&app),
        r#"{"ts":"2026-12-27T11:15:45Z","tool":"run_command","args":{"alias":"web-1","command":"touch /tmp/b"},"outcome":"denied","reason":"needs approval","decision":"waiting"}"#,
    )
    .unwrap();
    poll_now(&mut app);
    app.ai_refresh_feed();
    assert_eq!(app.ai.feed().rows[0].result(), CallResult::Waiting);
}

#[test]
fn the_detail_steps_to_the_next_call_when_its_own_left_the_page() {
    let mut app = make_app();
    let asked = |command: &str| FeedRow {
        tool: "run_command".into(),
        raw_command: Some(command.into()),
        ..feed_call("web-1", command, "Cursor", "waiting")
    };
    let failed = |command: &str| FeedRow {
        exit: Some(2),
        ms: Some(5),
        ..feed_call("web-1", command, "Cursor", "ran")
    };
    app.ai.set_feed(Feed {
        rows: vec![asked("first"), failed("second"), failed("third")],
        cut: false,
    });
    let request = crate::mcp_approvals::Request::open(
        "run_command",
        &serde_json::json!({"alias": "web-1", "command": "first"}),
        std::path::Path::new("/cfg"),
        crate::mcp_approvals::unix_now(),
    );
    app.ai_take_requests(vec![request]);
    app.ai.toggle_problems();
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_detail();
    // The question closes: the call leaves the problems.
    app.ai_take_requests(Vec::new());
    assert_eq!(summaries(&app), ["second", "third"]);
    app.ai_step_detail(1);
    assert_eq!(app.ai.detail().unwrap().summary(), "second");
}

#[test]
fn an_open_detail_of_the_newest_call_keeps_the_cursor_on_it() {
    let mut app = make_app();
    let call = |command: &str| feed_call("web-1", command, "Cursor", "ran");
    app.ai.set_feed(Feed {
        rows: vec![call("b")],
        cut: false,
    });
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_detail();
    app.ai_take_feed(Feed {
        rows: vec![call("a"), call("b")],
        cut: false,
    });
    assert_eq!(app.ai_selected_call().unwrap().summary(), "b");

    // On the page itself the cursor on the newest row stays on top.
    app.set_screen(crate::app::Screen::HostList);
    app.ai.activity_state_mut().select(Some(0));
    app.ai_take_feed(Feed {
        rows: vec![call("z"), call("a"), call("b")],
        cut: false,
    });
    assert_eq!(app.ai_selected_call().unwrap().summary(), "z");
}

#[test]
fn only_a_call_a_limit_refused_offers_to_edit_that_limit() {
    let mut app = make_app();
    let denied = |limit: Option<&str>| FeedRow {
        limit: limit.map(str::to_string),
        ..feed_call("web-1", "reboot", "Cursor", "denied")
    };
    app.ai.set_feed(Feed {
        rows: vec![denied(Some("read-only")), denied(None)],
        cut: false,
    });
    app.ai.activity_state_mut().select(Some(0));
    app.ai_open_detail();
    assert!(app.ai_detail_is_denied());
    app.ai_step_detail(1);
    assert!(!app.ai_detail_is_denied());
}

/// One request that waits, for the toast tests.
fn waits(command: &str) -> Request {
    Request::open(
        "run_command",
        &serde_json::json!({"alias": "web-1", "command": command}),
        std::path::Path::new("/cfg"),
        mcp_approvals::unix_now(),
    )
}

fn waiting_toast_shows(app: &App) -> bool {
    app.status_center.toast().is_some_and(|toast| {
        toast
            .text
            .starts_with(crate::messages::ai::APPROVAL_KEY_HINT)
    })
}

#[test]
fn a_waiting_call_shows_its_toast_on_every_page_but_the_ai_tab() {
    let mut app = make_app();
    app.top_page = crate::app::TopPage::Ai;
    app.ai_take_requests(vec![waits("a")]);
    app.ai_sync_waiting_toast();
    // The line above the list says it there.
    assert!(app.status_center.toast().is_none());
    assert!(app.ai_waiting_line().is_some());

    // A call that came in on the AI tab gets its toast on the next page.
    app.top_page = crate::app::TopPage::Hosts;
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
    // One toast, however often the tick comes by.
    app.ai_sync_waiting_toast();
    assert_eq!(app.status_center.toasts_queued(), 0);

    // Back on the AI tab the toast goes. Another toast stays.
    app.top_page = crate::app::TopPage::Ai;
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    app.notify("Copied");
    app.ai_sync_waiting_toast();
    assert_eq!(app.status_center.toast().expect("a toast").text, "Copied");
}

#[test]
fn a_second_waiting_call_does_not_stack_a_second_toast() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));
    app.ai_take_requests(vec![waits("a"), waits("b")]);
    assert!(waiting_toast_shows(&app));
    assert_eq!(app.status_center.toasts_queued(), 0);
}

#[test]
fn the_waiting_toast_lets_an_error_through_and_comes_back_after_it() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));
    // An error is raised while the toast shows: it waits behind it.
    app.notify_error("Could not save");
    assert_eq!(app.status_center.toasts_queued(), 1);
    app.ai_sync_waiting_toast();
    assert_eq!(
        app.status_center.toast().expect("a toast").text,
        "Could not save"
    );
    // The call still waits: its toast stands behind the error.
    assert_eq!(app.status_center.toasts_queued(), 1);
    app.status_center
        .drop_toasts_where(|toast| toast.text == "Could not save");
    assert!(waiting_toast_shows(&app));
}

#[test]
fn the_note_after_an_update_comes_back_once_no_call_waits() {
    let note = "purple is updated";
    let mut app = make_app();
    app.status_center
        .set_toast_message(Some(crate::app::StatusMessage {
            text: note.to_string(),
            class: crate::app::MessageClass::Success,
            tick_count: 0,
            sticky: true,
            created_at: Instant::now(),
        }));
    app.ai_take_requests(vec![waits("a")]);
    // The note never takes the place of the call, however often a frame
    // is drawn or whatever comes in between.
    for _ in 0..3 {
        app.ai_sync_waiting_toast();
        assert!(waiting_toast_shows(&app));
    }
    app.notify_error("Could not save");
    app.ai_sync_waiting_toast();
    app.status_center
        .drop_toasts_where(|toast| toast.text == "Could not save");
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));

    // The note names a key of the page: it stays off the open dialog.
    let screen = |app: &mut App| {
        let mut anim = crate::animation::AnimationState::default();
        crate::ui::render_to_text(120, 35, |frame| crate::ui::render(frame, app, &mut anim))
    };
    app.ai_open_approval();
    app.ai_sync_waiting_toast();
    assert_eq!(app.status_center.toast().expect("a toast").text, note);
    assert!(!screen(&mut app).contains(note));
    app.ai_close_approval();

    app.ai_take_requests(Vec::new());
    app.ai_sync_waiting_toast();
    assert_eq!(app.status_center.toast().expect("a toast").text, note);
    assert!(screen(&mut app).contains(note));
}

#[test]
fn the_waiting_toast_returns_after_a_passing_message() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    // A success message takes the place of every toast.
    app.notify("Sorted");
    app.ai_sync_waiting_toast();
    assert_eq!(app.status_center.toast().expect("a toast").text, "Sorted");
    // Once it is gone the call that waits is named again.
    app.status_center.drop_toasts_where(|_| true);
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn esc_in_the_dialog_keeps_the_toast_away_until_another_call_comes_in() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    app.ai_open_approval();
    app.ai_sync_waiting_toast();
    assert!(
        app.status_center.toast().is_none(),
        "no toast over the dialog"
    );
    app.ai_put_off_approval();
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none(), "put off");
    // Also after a visit to the AI tab.
    app.top_page = crate::app::TopPage::Ai;
    app.ai_sync_waiting_toast();
    app.top_page = crate::app::TopPage::Hosts;
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());

    // Another call comes in: the toast is back.
    app.ai_take_requests(vec![waits("a"), waits("b")]);
    assert!(waiting_toast_shows(&app));

    // Everything answered: nothing shows, and the next call starts fresh.
    app.ai_put_off_approval();
    app.ai_take_requests(Vec::new());
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    app.ai_take_requests(vec![waits("c")]);
    assert!(waiting_toast_shows(&app));
}

#[test]
fn one_of_two_calls_answered_leaves_the_toast_for_the_other() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a"), waits("b")]);
    app.ai_open_approval();
    assert!(app.status_center.toast().is_none());
    // The first call is answered: the dialog closes and one call is left.
    app.ai_close_approval();
    app.ai_take_requests(vec![waits("b")]);
    app.notify("Declined");
    app.ai_sync_waiting_toast();
    assert_eq!(app.status_center.toast().expect("a toast").text, "Declined");
    // When the answer is gone the other call is named.
    app.status_center.drop_toasts_where(|_| true);
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn a_call_that_comes_in_under_the_open_dialog_raises_no_toast() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    app.ai_open_approval();
    app.ai_take_requests(vec![waits("a"), waits("b")]);
    app.ai_sync_waiting_toast();
    assert!(
        app.status_center.toast().is_none(),
        "nothing over the dialog"
    );
    // Esc puts both off: still no toast.
    app.ai_put_off_approval();
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
}

#[test]
fn the_toast_names_the_call_w_opens_when_the_oldest_one_goes() {
    let mut app = make_app();
    let on = |alias: &str| {
        Request::open(
            "run_command",
            &serde_json::json!({"alias": alias, "command": "touch /tmp/b"}),
            std::path::Path::new("/cfg"),
            mcp_approvals::unix_now(),
        )
    };
    app.ai_take_requests(vec![on("db-1"), on("web-1")]);
    assert!(app.status_center.toast().unwrap().text.contains("db-1"));
    // The oldest call is answered elsewhere.
    app.ai_take_requests(vec![on("web-1")]);
    let toast = app.status_center.toast().expect("a toast").text.clone();
    assert!(
        toast.contains("web-1") && !toast.contains("db-1"),
        "{toast}"
    );
    assert_eq!(app.status_center.toasts_queued(), 0);
}

#[test]
fn the_toast_waits_while_an_overlay_has_the_keys() {
    let mut app = make_app();
    app.set_screen(crate::app::Screen::Help {
        return_screen: Box::new(crate::app::Screen::HostList),
    });
    app.ai_take_requests(vec![waits("a")]);
    assert!(
        app.status_center.toast().is_none(),
        "W would do nothing here"
    );
    app.set_screen(crate::app::Screen::HostList);
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn a_page_switch_to_the_ai_tab_takes_the_toast_away_at_once() {
    let mut app = make_app();
    app.top_page = crate::app::TopPage::Keys;
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));
    app.cycle_top_page_next();
    assert!(matches!(app.top_page, crate::app::TopPage::Ai));
    assert!(app.status_center.toast().is_none());
    app.cycle_top_page_prev();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn an_answer_ends_a_later_for_the_calls_that_still_wait() {
    let mut app = make_app();
    let dir = approvals_dir(&app);
    std::fs::create_dir_all(&dir).unwrap();
    write_request(&app, "web-1", "a", mcp_approvals::unix_now());
    write_request(&app, "web-1", "b", mcp_approvals::unix_now());
    app.ai_poll_requests();
    app.ai_open_approval();
    app.ai_put_off_approval();
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    // The user comes back and answers one of the two.
    app.ai_open_approval();
    app.ai.approval_drawn = app.ai.approval_id.clone().map(|id| (id, true));
    app.ai_answer_approval(false);
    assert_eq!(app.ai.requests().len(), 1);
    app.status_center.drop_toasts_where(|_| true);
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn the_toast_waits_while_the_jump_bar_or_a_search_has_the_keys() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));

    // W would be typed into the jump bar: the toast steps aside.
    app.jump = Some(crate::app::JumpState::default());
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    app.jump = None;
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));

    // The same while a search is typed.
    app.search.set_query(Some("we".into()));
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    app.search.set_query(None);
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn a_jump_to_the_ai_tab_takes_the_toast_away_before_the_next_frame() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));
    // A page set directly, as the jump bar does it.
    app.top_page = crate::app::TopPage::Ai;
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
}

#[test]
fn a_message_that_stays_gives_way_to_the_call_that_waits() {
    let mut app = make_app();
    app.top_page = crate::app::TopPage::Ai;
    app.ai_take_requests(vec![waits("a")]);
    // A success message that does not expire, as after an update.
    app.status_center.push_toast(crate::app::StatusMessage {
        text: "Installed".into(),
        class: crate::app::MessageClass::Success,
        tick_count: 0,
        sticky: true,
        created_at: std::time::Instant::now(),
    });
    app.top_page = crate::app::TopPage::Hosts;
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn the_toast_waits_while_a_field_or_a_question_on_the_page_has_the_keys() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));

    // The tag field of the host list.
    app.tags.open_tag_input(String::new());
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    app.tags.close_tag_input();
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));

    // The question before a tunnel is removed.
    app.tunnels.request_delete(0);
    app.ai_sync_waiting_toast();
    assert!(app.status_center.toast().is_none());
    app.tunnels.cancel_delete();
    app.ai_sync_waiting_toast();
    assert!(waiting_toast_shows(&app));
}

#[test]
fn a_jump_to_the_ai_tab_takes_the_toast_away_and_a_jump_back_shows_it() {
    let mut app = make_app();
    app.ai_take_requests(vec![waits("a")]);
    assert!(waiting_toast_shows(&app));
    assert!(app.jump_to_top_page(5));
    assert!(matches!(app.top_page, crate::app::TopPage::Ai));
    assert!(app.status_center.toast().is_none());
    assert!(app.jump_to_top_page(0));
    assert!(waiting_toast_shows(&app));
}
