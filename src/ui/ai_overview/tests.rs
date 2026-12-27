use ratatui::Terminal;
use ratatui::backend::TestBackend;

use crate::app::{App, TopPage};
use crate::mcp_policy::Limit;
use crate::ssh_config::model::SshConfigFile;
use crate::ui::design;

const CONFIG: &str = "\
Host web-1
  HostName 1.1.1.1
  # purple:tags prod

Host db-1
  HostName 1.1.1.2
  # purple:tags staging
";

fn make_app() -> App {
    let scratch = tempfile::tempdir().expect("tempdir").keep();
    let config = SshConfigFile {
        elements: SshConfigFile::parse_content(CONFIG),
        path: scratch.join("cfg"),
        crlf: false,
        bom: false,
    };
    let mut app = App::new(config);
    app.top_page = TopPage::Ai;
    app
}

fn with_tags(mut app: App) -> App {
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::NeverAsk);
    app
}

/// The page as rows of text.
fn render(app: &mut App, width: u16, height: u16) -> Vec<String> {
    // The render reads the theme, which other tests swap.
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
    terminal
        .draw(|frame| super::render(frame, app))
        .expect("draw");
    let buffer = terminal.backend().buffer().clone();
    (0..height)
        .map(|y| {
            (0..width)
                .map(|x| buffer[(x, y)].symbol().to_string())
                .collect::<String>()
        })
        .collect()
}

fn line_with<'a>(lines: &'a [String], needle: &str) -> &'a str {
    lines
        .iter()
        .find(|line| line.contains(needle))
        .unwrap_or_else(|| panic!("no line with {needle:?} in:\n{}", lines.join("\n")))
}

#[test]
fn nothing_set_up_shows_the_card() {
    let mut app = make_app();
    app.ai.set_clients(clients(&[]));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "No AI client connected yet");
    line_with(&lines, "connect a client");
    assert!(!lines.iter().any(|line| line.contains("COMMAND")));
}

/// Every client, with the named ones found and connected.
fn clients(connected: &[crate::mcp_install::ClientId]) -> Vec<crate::mcp_install::ClientState> {
    use crate::mcp_install::{ClientId, ClientState, Connected};
    ClientId::ALL
        .into_iter()
        .map(|id| ClientState {
            id,
            found: connected.contains(&id),
            connected: if connected.contains(&id) {
                Connected::Yes
            } else {
                Connected::No
            },
        })
        .collect()
}

#[test]
fn the_card_waits_for_the_clients_and_yields_to_a_connected_one() {
    use crate::mcp_install::ClientId;
    // Not asked yet: the list shows, so the page does not flip later.
    let mut app = make_app();
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "Activity (0 in 24h)");
    line_with(&lines, "Checking clients");

    // A connected client is something to show, also with no tag set.
    app.ai.set_clients(clients(&[ClientId::Cursor]));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "Activity (0 in 24h)");
    assert!(!lines.iter().any(|line| line.contains("No AI client")));

    // Calls made before a client was disconnected stay in view.
    app.ai.set_clients(clients(&[]));
    app.ai.set_feed(feed_of(&[("web-1", "uptime", "ran")]));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "uptime");
    assert!(!lines.iter().any(|line| line.contains("No AI client")));
}

#[test]
fn the_title_of_the_list_names_clients_and_state() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai
        .set_clients(clients(&[ClientId::Codex, ClientId::Cursor]));
    let lines = render(&mut app, 100, 30);
    // The list starts right under the tab bar. Its title names the clients.
    let title = &lines[3];
    assert!(title.contains("Activity (0 in 24h)"), "{title}");
    assert!(
        title.contains("Codex CLI") && title.contains("Cursor"),
        "{title}"
    );
    assert_eq!(title.matches(design::ICON_ONLINE).count(), 2, "{title}");
    assert!(!title.contains("paused"), "{title}");
    // No row tells how the hosts fall under the limits: that is in the
    // limits overlay.
    assert!(!lines.iter().any(|line| line.contains("2 hosts")));

    // Only the exception shows: paused, never active.
    app.ai.policy_mut().paused = true;
    let lines = render(&mut app, 100, 30);
    let title = &lines[3];
    assert!(title.contains("paused"), "{title}");
    assert!(title.find("paused") < title.find("Cursor"), "{title}");

    app.ai.set_clients(clients(&[]));
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("No client connected"), "{}", lines[3]);
}

#[test]
fn a_narrow_title_counts_the_clients_that_do_not_fit_and_keeps_paused() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&ClientId::ALL));
    app.ai.policy_mut().paused = true;
    let all = ClientId::ALL.len();
    // Wide enough: every client, no count.
    let lines = render(&mut app, 140, 30);
    assert_eq!(lines[3].matches(design::ICON_ONLINE).count(), all);
    assert!(!lines[3].contains('+'), "{}", lines[3]);

    let lines = render(&mut app, 70, 30);
    let title = &lines[3];
    assert!(title.contains("Activity (0 in 24h)"), "{title}");
    assert!(title.contains("paused"), "{title}");
    let shown = title.matches(design::ICON_ONLINE).count();
    assert!(shown >= 1 && shown < all, "{title}");
    assert!(title.contains(&format!("+{}", all - shown)), "{title}");
    // No name is cut: the title ends in the count.
    assert!(
        title
            .trim_end_matches(['╮', '─', ' '])
            .ends_with(char::is_numeric),
        "{title}"
    );
}

#[test]
fn the_problems_title_keeps_the_clients_behind_it() {
    use crate::mcp_install::ClientId;
    let mut app = make_app();
    app.ai.set_clients(clients(&[ClientId::Cursor]));
    app.ai.toggle_problems();
    let lines = render(&mut app, 100, 30);
    let title = &lines[3];
    assert!(title.contains("problems only (0 of 0)"), "{title}");
    assert!(title.contains("Cursor"), "{title}");
}

#[test]
fn a_pause_shows_before_anything_is_set_up() {
    let mut app = make_app();
    app.ai.set_clients(clients(&[]));
    let lines = render(&mut app, 100, 30);
    assert!(!lines.iter().any(|line| line.contains("2 hosts")));

    app.ai.policy_mut().paused = true;
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("paused"), "{}", lines[3]);
}

#[test]
fn the_footer_names_what_p_will_do() {
    let mut app = with_tags(make_app());
    let footer = render(&mut app, 100, 30).pop().unwrap();
    assert!(footer.contains("pause") && !footer.contains("resume"));
    app.ai.policy_mut().paused = true;
    let footer = render(&mut app, 100, 30).pop().unwrap();
    assert!(footer.contains("resume") && !footer.contains("pause"));
}

fn feed_of(calls: &[(&str, &str, &str)]) -> crate::mcp_feed::Feed {
    let rows = calls
        .iter()
        .map(|(host, command, decision)| crate::mcp_feed::FeedRow {
            host: Some((*host).to_string()),
            command: Some((*command).to_string()),
            decision: (*decision).to_string(),
            tool: "run_command".to_string(),
            ..Default::default()
        })
        .collect();
    crate::mcp_feed::Feed { rows, cut: false }
}

#[test]
fn a_waiting_call_shows_on_the_page_that_invites_to_connect() {
    let mut app = make_app();
    app.ai.set_clients(clients(&[]));
    app.ai.set_requests(vec![waiting("web-1", "Cursor")]);
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "No AI client connected yet");
    line_with(&lines, "Press W: Cursor asks to change web-1");
}

fn waiting(alias: &str, client: &str) -> crate::mcp_approvals::Request {
    let mut request = crate::mcp_approvals::Request::open(
        "run_command",
        &serde_json::json!({"alias": alias, "command": "reboot"}),
        std::path::Path::new("/cfg"),
        1,
    );
    request.client = Some(client.to_string());
    request
}

#[test]
fn a_waiting_call_shows_above_the_list_until_it_is_answered() {
    let mut app = with_tags(make_app());
    let lines = render(&mut app, 100, 30);
    assert!(!lines.iter().any(|line| line.contains("Press W:")));

    app.ai.set_requests(vec![waiting("web-1", "Cursor")]);
    let lines = render(&mut app, 100, 30);
    let line = line_with(&lines, "Press W:");
    assert!(line.contains("Cursor asks to change web-1"), "{line}");
    assert!(!line.contains("more"), "{line}");
    let list = lines.iter().position(|l| l.contains("Activity (")).unwrap();
    // The key that answers comes right behind the primary action.
    let footer = lines.last().unwrap().trim_start();
    assert!(footer.starts_with("Enter"), "{footer}");
    assert!(footer.find("answer") < footer.find("search"), "{footer}");
    let at = lines.iter().position(|l| l.contains("Press W:")).unwrap();
    assert!(at < list, "the line stands above the list");

    // The oldest is named and the rest counted.
    app.ai.set_requests(vec![
        waiting("web-1", "Cursor"),
        waiting("db-1", "Codex CLI"),
    ]);
    let lines = render(&mut app, 100, 30);
    let line = line_with(&lines, "Press W:");
    assert!(line.contains("web-1") && line.contains("+1 more"), "{line}");
}

/// A run on `host` that took `ms` and ended with `exit`.
fn run(host: &str, command: &str, exit: i32, ms: u64) -> crate::mcp_feed::FeedRow {
    crate::mcp_feed::FeedRow {
        host: Some(host.to_string()),
        command: Some(command.to_string()),
        decision: crate::mcp::DECISION_RAN.to_string(),
        tool: "run_command".to_string(),
        exit: Some(exit),
        ms: Some(ms),
        at: crate::mcp_approvals::unix_now(),
        ..Default::default()
    }
}

fn lookup() -> crate::mcp_feed::FeedRow {
    crate::mcp_feed::FeedRow {
        tool: "list_hosts".to_string(),
        decision: crate::mcp::DECISION_RAN.to_string(),
        at: crate::mcp_approvals::unix_now(),
        ..Default::default()
    }
}

fn blocked(host: &str, command: &str) -> crate::mcp_feed::FeedRow {
    crate::mcp_feed::FeedRow {
        decision: crate::mcp::DECISION_DENIED.to_string(),
        exit: None,
        ms: None,
        ..run(host, command, 0, 0)
    }
}

fn set_calls(app: &mut App, rows: Vec<crate::mcp_feed::FeedRow>) {
    app.ai.set_feed(crate::mcp_feed::Feed { rows, cut: false });
}

/// A page with calls that failed and calls that were blocked, so the title
/// carries both counts.
fn with_problems(app: &mut App) {
    set_calls(
        app,
        vec![
            run("web-1", "uptime", 0, 12),
            run("web-1", "false", 1, 12),
            blocked("db-1", "reboot"),
        ],
    );
}

#[test]
fn a_narrow_paused_title_drops_the_details_before_the_pause() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&ClientId::ALL));
    app.ai.policy_mut().paused = true;
    with_problems(&mut app);

    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("1 blocked"), "{}", lines[3]);
    assert!(lines[3].contains("1 failed"), "{}", lines[3]);
    assert!(lines[3].contains("paused"), "{}", lines[3]);

    // Too narrow for the details and the pause: the pause stays.
    let lines = render(&mut app, 50, 30);
    let title = &lines[3];
    assert!(title.contains("Activity (3 in 24h)"), "{title}");
    assert!(title.contains("paused"), "{title}");
    assert!(!title.contains("blocked"), "{title}");

    // Narrower still: the bare word and the pause.
    let lines = render(&mut app, 28, 30);
    let title = &lines[3];
    assert!(
        title.contains(&format!(
            "Activity \u{2500} {} paused ",
            design::ICON_PAUSED
        )),
        "{title}"
    );
    assert!(!title.contains("in 24h"), "{title}");
}

#[test]
fn a_title_without_room_for_a_name_counts_the_clients() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&ClientId::ALL));
    app.ai.policy_mut().paused = true;
    // Behind the pause there is room for a count, not for the first name
    // with the count of the rest.
    let lines = render(&mut app, 52, 30);
    let title = &lines[3];
    assert!(title.contains("paused"), "{title}");
    assert_eq!(title.matches(design::ICON_ONLINE).count(), 0, "{title}");
    assert!(
        title.contains(&format!("{} clients", ClientId::ALL.len())),
        "{title}"
    );
    assert!(title.ends_with('\u{256e}'), "{title}");
}

#[test]
fn an_update_badge_leaves_the_title_whole() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai
        .set_clients(clients(&[ClientId::Codex, ClientId::Cursor]));
    app.ai.policy_mut().paused = true;
    with_problems(&mut app);
    app.update.announce(
        "9.9.9".to_string(),
        Some("A headline long enough to fill the whole border of the list".to_string()),
    );

    // Wide: the title, both clients and the badge with its version.
    let lines = render(&mut app, 140, 30);
    let title = &lines[3];
    assert!(title.contains("1 blocked"), "{title}");
    assert!(title.contains("paused"), "{title}");
    assert!(
        title.contains("Codex CLI") && title.contains("Cursor"),
        "{title}"
    );
    assert!(title.contains("v9.9.9"), "{title}");
    assert!(title.find("Cursor") < title.find("v9.9.9"), "{title}");

    // The badge fits beside the name and the pause: the clients make room
    // and a piece of border stays between the two.
    let lines = render(&mut app, 100, 30);
    let title = &lines[3];
    assert!(title.contains("1 blocked \u{b7} 1 failed)"), "{title}");
    assert!(title.contains("paused"), "{title}");
    assert!(!title.contains("Codex CLI"), "{title}");
    let between =
        &title[title.find("paused").expect("pause")..title.find("v9.9.9").expect("badge")];
    assert!(between.contains(design::BOX_H), "{title}");

    // No room for the badge at 80 columns: it stays away and the title
    // keeps its counts, the pause and the clients.
    let lines = render(&mut app, 80, 30);
    let title = &lines[3];
    assert!(title.contains("1 blocked \u{b7} 1 failed)"), "{title}");
    assert!(title.contains("paused"), "{title}");
    assert!(title.contains("Codex CLI"), "{title}");
    assert!(title.contains("+1"), "{title}");
    assert!(!title.contains("v9.9.9"), "{title}");
    assert!(title.ends_with('\u{256e}'), "{title}");
}

#[test]
fn a_narrow_title_keeps_saying_the_problems_filter_is_on() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&ClientId::ALL));
    with_problems(&mut app);
    app.ai.toggle_problems();
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("problems only (2 of 3)"), "{}", lines[3]);
    let lines = render(&mut app, 32, 30);
    let title = &lines[3];
    assert!(title.contains("problems only"), "{title}");
    assert!(!title.contains("of 3"), "{title}");
}

/// The narrowest page that holds the bare title with the pause mark.
const PAUSED_TITLE_MIN_WIDTH: u16 = 23;

#[test]
fn the_title_and_the_badge_never_cost_each_other_room_for_nothing() {
    use crate::mcp_install::ClientId;
    let all = ClientId::ALL;
    for connected in [&all[..0], &all[..1], &all[..]] {
        for paused in [false, true] {
            for headline in [None, Some("A headline that is long enough to be cut")] {
                let mut app = with_tags(make_app());
                app.ai.set_clients(clients(connected));
                app.ai.policy_mut().paused = paused;
                with_problems(&mut app);
                for width in PAUSED_TITLE_MIN_WIDTH..=140 {
                    app.update = Default::default();
                    let plain = render(&mut app, width, 12)[3].clone();
                    app.update
                        .announce("9.9.9".to_string(), headline.map(str::to_string));
                    let title = render(&mut app, width, 12)[3].clone();
                    let state = format!("width {width}, paused {paused}:\n{plain}\n{title}");
                    assert!(title.ends_with('\u{256e}'), "{state}");
                    assert_eq!(title.contains("paused"), paused, "{state}");
                    match title.find("v9.9.9") {
                        // Without the badge the title is the one of a page
                        // that has no update.
                        None => assert_eq!(title, plain, "{state}"),
                        // With it the name is as long as without, and a
                        // piece of border parts the two.
                        Some(badge) => {
                            let name =
                                |row: &str| row.find(" \u{2500}").map(|end| row[..end].to_string());
                            assert_eq!(name(&title), name(&plain), "{state}");
                            assert!(
                                title[..badge].trim_end().ends_with(design::BOX_H),
                                "{state}"
                            );
                        }
                    }
                }
            }
        }
    }
}

/// The column a needle starts at, counted in columns on screen.
fn column(line: &str, needle: &str) -> usize {
    use unicode_width::UnicodeWidthStr;
    line.find(needle)
        .map(|at| line[..at].width())
        .unwrap_or_else(|| panic!("{needle} in {line}"))
}

#[test]
fn the_page_lists_each_call_under_its_headers() {
    let mut app = with_tags(make_app());
    set_calls(
        &mut app,
        vec![
            run("web-1", "df -h", 0, 400),
            blocked("web-1", "systemctl restart nginx"),
            run("db-1", "docker compose pull", 1, 12_400),
            lookup(),
        ],
    );
    let lines = render(&mut app, 100, 30);
    line_with(
        &lines,
        "Activity (4 in 24h \u{b7} 1 blocked \u{b7} 1 failed)",
    );
    line_with(&lines, crate::messages::ai::ACTIVITY_NEWEST_FIRST);
    let header = line_with(&lines, "COMMAND");
    assert!(header.trim_end_matches(['\u{2502}', ' ']).ends_with("TOOK"));
    let clean = line_with(&lines, "df -h");
    assert_eq!(column(header, "AGE"), column(clean, "<1m"));
    assert_eq!(column(header, "HOST"), column(clean, "web-1"));
    assert_eq!(column(header, "COMMAND"), column(clean, "df -h"));
    assert!(clean.contains(design::ICON_SUCCESS), "{clean}");
    assert!(clean.trim_end_matches(['\u{2502}', ' ']).ends_with("0.4s"));
    // A result is a symbol in the row, never a word.
    let refused = line_with(&lines, "systemctl restart nginx");
    assert!(refused.contains(design::ICON_WARNING), "{refused}");
    assert!(!refused.contains("blocked"), "{refused}");
    let failed = line_with(&lines, "docker compose pull");
    assert!(failed.contains(design::ICON_ERROR), "{failed}");
    assert!(failed.trim_end_matches(['\u{2502}', ' ']).ends_with("12s"));
    // The duration ends where its header ends.
    let end = |line: &str| line.trim_end_matches(['\u{2502}', ' ']).chars().count();
    assert_eq!(end(header), end(failed));
    line_with(&lines, "list_hosts");
}

#[test]
fn the_host_column_follows_the_longest_alias_up_to_its_maximum() {
    use super::activity::{columns, longest_alias};
    let calls = [
        run("signalproxy-fi-1", "uptime", 0, 1),
        run("signalproxy-fi-2", "uptime", 0, 1),
    ];
    let refs: Vec<&crate::mcp_feed::FeedRow> = calls.iter().collect();
    assert_eq!(longest_alias(&refs), 16);
    let fitted = columns(100, 16);
    assert!(fitted.host > 16, "{fitted:?}");
    // An alias longer than the maximum is cut, the command keeps its room.
    let capped = columns(100, 60);
    assert!(
        capped.host < 60 && capped.command > capped.host,
        "{capped:?}"
    );
    assert_eq!(columns(100, 0).host, columns(100, 1).host);

    // Two aliases that share their first 13 characters both show whole.
    let mut app = make_app();
    set_calls(&mut app, calls.to_vec());
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "signalproxy-fi-1 ");
    line_with(&lines, "signalproxy-fi-2 ");
}

#[test]
fn a_narrow_page_drops_the_duration_before_the_command() {
    use super::activity::columns;
    let wide = columns(96, 10);
    assert!(wide.took);
    let narrow = columns(60, 10);
    assert!(!narrow.took, "{narrow:?}");
    // The command got the columns of the duration.
    assert_eq!(narrow.command, 60 - 2 - 5 - narrow.host);
    // Every column adds up to the width, with and without the duration.
    for width in [40usize, 60, 96, 200] {
        let c = columns(width, 10);
        let took = if c.took { 6 } else { 0 };
        assert_eq!(2 + 5 + c.host + c.command + took, width, "{width}");
    }
}

#[test]
fn a_long_command_is_cut_at_its_end_and_keeps_the_frame() {
    let mut app = make_app();
    let long = "find /etc/letsencrypt /root /opt /home /srv /var/lib/docker/volumes -name x";
    set_calls(&mut app, vec![run("signalproxy-fi-1", long, 0, 300)]);
    let lines = render(&mut app, 80, 24);
    let row = line_with(&lines, "find /etc");
    assert!(row.contains('\u{2026}'), "{row}");
    assert!(row.trim_end().ends_with('\u{2502}'), "{row}");
    assert!(!line_with(&lines, "COMMAND").contains("TOOK"));
    // With room the whole command shows.
    let lines = render(&mut app, 140, 24);
    assert!(line_with(&lines, "find /etc").contains(long));
}

#[test]
fn a_wide_character_in_a_command_keeps_the_duration_in_place() {
    let mut app = make_app();
    set_calls(
        &mut app,
        vec![
            run("web-1", "echo \u{751f}\u{4ea7}", 0, 400),
            run("web-1", "echo plain", 0, 400),
        ],
    );
    let lines = render(&mut app, 100, 30);
    // A cell after a wide character holds a space, so characters count
    // columns here.
    let end = |needle: &str| {
        line_with(&lines, needle)
            .trim_end_matches(['\u{2502}', ' '])
            .chars()
            .count()
    };
    assert_eq!(end("\u{751f}"), end("plain"));
}

#[test]
fn a_lookup_reads_muted_as_a_whole() {
    use super::activity::{call_line, columns};
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let muted = crate::ui::theme::muted();
    let line = call_line(&lookup(), columns(80, 5));
    assert!(line.spans.iter().all(|span| span.style == muted));
    assert_eq!(line.spans[0].content.trim(), design::ICON_PENDING);
    let line = call_line(&run("web-1", "uptime", 0, 5), columns(80, 5));
    assert!(line.spans.iter().any(|span| span.style != muted));
}

#[test]
fn a_search_shows_its_bar_and_only_the_matches() {
    let mut app = make_app();
    set_calls(
        &mut app,
        vec![
            run("web-1", "df -h", 0, 1),
            blocked("db-1", "systemctl restart nginx"),
        ],
    );
    app.search.set_query(Some("nginx".into()));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "(1 of 2)");
    line_with(&lines, "systemctl restart nginx");
    assert!(!lines.iter().any(|line| line.contains("df -h")));

    app.search.set_query(Some("zzz".into()));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, crate::messages::ai::ACTIVITY_NO_MATCH);
    assert!(!lines.iter().any(|line| line.contains("No calls yet")));
}

#[test]
fn the_problems_filter_says_so_in_the_title_and_the_footer() {
    let mut app = make_app();
    set_calls(
        &mut app,
        vec![
            run("web-1", "df -h", 0, 1),
            blocked("db-1", "systemctl restart nginx"),
            run("db-1", "false", 1, 1),
        ],
    );
    let footer = render(&mut app, 100, 30).pop().unwrap();
    assert!(footer.contains("problems"), "{footer}");
    app.ai.toggle_problems();
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "problems only (2 of 3)");
    assert!(!lines.iter().any(|line| line.contains("df -h")));
    let footer = lines.last().unwrap();
    assert!(
        footer.contains(" all") && !footer.contains("problems"),
        "{footer}"
    );

    set_calls(&mut app, vec![run("web-1", "df -h", 0, 1)]);
    let lines = render(&mut app, 100, 30);
    line_with(&lines, crate::messages::ai::ACTIVITY_NO_PROBLEMS);
}

#[test]
fn a_page_without_calls_shows_what_to_ask() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&[ClientId::Cursor]));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "No calls yet");
    for example in crate::messages::ai::ACTIVITY_EXAMPLES {
        line_with(&lines, example);
    }
    assert!(!lines.iter().any(|line| line.contains("COMMAND")));
}

#[test]
fn a_cursor_past_the_end_is_pulled_back() {
    let mut app = make_app();
    set_calls(&mut app, vec![run("web-1", "df -h", 0, 1)]);
    app.ai.activity_state_mut().select(Some(40));
    render(&mut app, 100, 30);
    assert_eq!(app.ai.activity_state().selected(), Some(0));
    app.search.set_query(Some("zzz".into()));
    render(&mut app, 100, 30);
    assert_eq!(app.ai.activity_state().selected(), None);
}

#[test]
fn an_unreadable_policy_shows_its_warning_above_the_list() {
    let mut app = make_app();
    let file = app.env().paths().unwrap().mcp_policy();
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, "default = nonsense").unwrap();
    {
        // Loading reads the demo flag, which other tests switch on.
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        app.ai = crate::app::AiState::load(app.env().paths());
    }
    let lines = render(&mut app, 100, 30);
    let warning = lines
        .iter()
        .position(|line| line.contains("mcp-policy.toml cannot be read"))
        .expect("the warning line");
    let list = lines
        .iter()
        .position(|line| line.contains("Activity ("))
        .expect("the list is shown, not the card");
    assert!(warning < list);
}

#[test]
fn the_page_renders_at_80_by_24_with_its_first_four_keys() {
    let mut app = with_tags(make_app());
    set_calls(&mut app, vec![run("web-1", "df -h", 0, 1)]);
    let lines = render(&mut app, 80, 24);
    assert!(lines[1].contains(" ai "));
    line_with(&lines, "df -h");
    let footer = lines.last().unwrap();
    for label in ["detail", "limits", "search", "problems"] {
        assert!(footer.contains(label), "{label} in {footer}");
    }
    // With a call waiting the key that answers joins them.
    app.ai.set_requests(vec![waiting("web-1", "Cursor")]);
    let footer = render(&mut app, 80, 24).pop().unwrap();
    for label in ["answer", "detail", "limits", "search", "problems"] {
        assert!(footer.contains(label), "{label} in {footer}");
    }
}

#[test]
fn the_page_renders_wide() {
    let mut app = make_app();
    let long = "x".repeat(150);
    set_calls(&mut app, vec![run("web-1", &long, 0, 1)]);
    let lines = render(&mut app, 200, 30);
    assert!(line_with(&lines, "xxx").contains(&long));
}
