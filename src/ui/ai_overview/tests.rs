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

/// A width under which the panel is left out, so a line holds the list
/// alone.
const LIST_ONLY_WIDTH: u16 = 90;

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
    assert!(!lines.iter().any(|line| line.contains("LIMIT")));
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
    line_with(&lines, "All other hosts");
    line_with(&lines, "Checking clients");

    // A connected client is something to show, also with no tag set.
    app.ai.set_clients(clients(&[ClientId::Cursor]));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "All other hosts");
    assert!(!lines.iter().any(|line| line.contains("No AI client")));
}

#[test]
fn the_strip_under_the_tab_bar_names_clients_and_state() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai
        .set_clients(clients(&[ClientId::Codex, ClientId::Cursor]));
    let lines = render(&mut app, 100, 30);
    // A frame of its own, as the strip on the Keys tab. Its title names the
    // clients.
    let title = &lines[3];
    assert!(title.contains(" AI "), "{title}");
    assert!(
        title.contains("Codex CLI") && title.contains("Cursor"),
        "{title}"
    );
    assert_eq!(title.matches(design::ICON_ONLINE).count(), 2, "{title}");
    assert!(!title.contains("paused"), "{title}");
    // Inside: each host once, under the limit that applies to it.
    let row = &lines[4];
    assert!(row.contains("2 hosts"), "{row}");
    assert!(
        row.contains("1 read only") && row.contains("1 never ask"),
        "{row}"
    );
    assert!(!row.contains("ask always"), "an empty share is left out");
    assert!(row.contains(design::GAUGE_CELL), "{row}");
    assert!(lines[5].starts_with('╰'), "{}", lines[5]);

    // Only the exception shows: paused, never active.
    app.ai.policy_mut().paused = true;
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("paused"), "{}", lines[3]);

    app.ai.set_clients(clients(&[]));
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("No client connected"), "{}", lines[3]);
}

#[test]
fn a_narrow_strip_counts_the_clients_that_do_not_fit_and_keeps_paused() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&ClientId::ALL));
    app.ai.policy_mut().paused = true;
    let all = ClientId::ALL.len();
    // Wide enough: every client, no count.
    let lines = render(&mut app, 120, 30);
    assert_eq!(lines[3].matches(design::ICON_ONLINE).count(), all);
    assert!(!lines[3].contains('+'), "{}", lines[3]);

    let lines = render(&mut app, 40, 30);
    let title = &lines[3];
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
fn a_short_screen_gives_the_rows_of_the_strip_to_the_list() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&[ClientId::Cursor]));
    let lines = render(&mut app, 100, super::STRIP_MIN_SCREEN_HEIGHT - 1);
    assert!(!lines.iter().any(|line| line.contains("2 hosts")));
    line_with(&lines, "All other hosts");
    line_with(&lines, "prod");

    // With the strip there is room for one row: the strictest.
    let lines = render(&mut app, 100, super::STRIP_MIN_SCREEN_HEIGHT);
    line_with(&lines, "2 hosts");
    line_with(&lines, "prod");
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
fn a_panel_with_only_lookups_points_at_the_overlay() {
    let mut app = with_tags(make_app());
    app.ai.set_feed(crate::mcp_feed::Feed {
        rows: vec![crate::mcp_feed::FeedRow {
            tool: "list_hosts".to_string(),
            decision: crate::mcp::DECISION_RAN.to_string(),
            ..Default::default()
        }],
        cut: false,
    });
    // The row for all other hosts stands last and shows every call.
    app.ai.list_state_mut().select(Some(2));
    let text = render(&mut app, 140, 30).join("\n");
    assert!(text.contains("No call reached a host yet."), "{text}");
    assert!(!text.contains("Try asking your AI client"), "{text}");
}

#[test]
fn the_panel_leaves_out_lookups_in_the_ssh_config() {
    let mut app = with_tags(make_app());
    let call = |tool: &str, host: Option<&str>| crate::mcp_feed::FeedRow {
        tool: tool.to_string(),
        host: host.map(str::to_string),
        decision: crate::mcp::DECISION_RAN.to_string(),
        ..Default::default()
    };
    app.ai.set_feed(crate::mcp_feed::Feed {
        rows: vec![
            call("list_hosts", None),
            call("get_host", Some("h1")),
            call("list_containers", Some("h1")),
        ],
        cut: false,
    });
    app.ai.list_state_mut().select(Some(2));
    let lines = render(&mut app, 120, 30);
    let text = lines.join("\n");
    assert!(text.contains("list_containers"), "{text}");
    assert!(!text.contains("list_hosts") && !text.contains("get_host"));
    // The overlay under `l` still lists every call.
    let all = app
        .ai_limit_rows()
        .pop()
        .expect("the row for all other hosts");
    assert_eq!(app.ai_feed_for(&all).len(), 3);
}

#[test]
fn the_list_shows_a_row_per_tag_under_its_headers() {
    let mut app = with_tags(make_app());
    // Without the panel, so a line holds the list alone.
    let lines = render(&mut app, LIST_ONLY_WIDTH, 30);
    let header = line_with(&lines, "TAG");
    assert!(header.find("LIMIT").unwrap() < header.find("TAG").unwrap());
    assert!(header.find("TAG").unwrap() < header.find("HOSTS").unwrap());
    // The title counts the rows of the list, the one for all other hosts too.
    line_with(&lines, "Limits (3)");
    let default_row = line_with(&lines, "All other hosts");
    assert!(default_row.contains("Ask always"));
    let prod = line_with(&lines, "prod");
    assert!(prod.contains("Read only"));
    assert!(line_with(&lines, "staging").contains("Never ask"));
    // Each column starts under its header. Counted in columns: the mark of
    // the selected row is more than one byte.
    let column = |line: &str, needle: &str| {
        line.find(needle)
            .map(|at| line[..at].chars().count())
            .unwrap_or_else(|| panic!("{needle} in {line}"))
    };
    assert_eq!(column(header, "LIMIT"), column(prod, "Read only"));
    assert_eq!(column(header, "TAG"), column(prod, "prod"));
    assert_eq!(column(header, "HOSTS"), column(prod, "1"));
}

#[test]
fn the_strictest_limit_stands_first_and_all_other_hosts_last() {
    let mut app = with_tags(make_app());
    app.ai
        .policy_mut()
        .tags
        .insert("alpha".into(), Limit::AskAlways);
    let lines = render(&mut app, LIST_ONLY_WIDTH, 30);
    let at = |needle: &str| {
        lines
            .iter()
            .position(|line| line.contains(needle))
            .unwrap_or_else(|| panic!("{needle} in:\n{}", lines.join("\n")))
    };
    // By limit, not by name: alpha would lead an alphabetical list.
    assert!(at("prod") < at("alpha"));
    assert!(at("alpha") < at("staging"));
    assert!(at("staging") < at("All other hosts"));
    // The frame names the rule the order stands for.
    line_with(&lines, crate::messages::ai::LIMITS_RULE);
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

#[test]
fn a_search_shows_its_bar_and_only_the_matches() {
    let mut app = with_tags(make_app());
    app.search.set_query(Some("sta".into()));
    let lines = render(&mut app, 100, 30);
    line_with(&lines, "(1 of 2)");
    line_with(&lines, "staging");
    assert!(!lines.iter().any(|line| line.contains("Read only")));
    assert!(!lines.iter().any(|line| line.contains("All other hosts")));
}

#[test]
fn a_cursor_past_the_end_is_pulled_back() {
    let mut app = with_tags(make_app());
    app.ai.list_state_mut().select(Some(40));
    render(&mut app, 100, 30);
    assert_eq!(app.ai.list_state().selected(), Some(0));
    app.search.set_query(Some("zzz".into()));
    render(&mut app, 100, 30);
    assert_eq!(app.ai.list_state().selected(), None);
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
    let lines = render(&mut app, LIST_ONLY_WIDTH, 30);
    let warning = lines
        .iter()
        .position(|line| line.contains("mcp-policy.toml cannot be read"))
        .expect("the warning line");
    let list = lines
        .iter()
        .position(|line| line.contains("All other hosts"))
        .expect("the list is shown, not the card");
    assert!(warning < list);
    assert!(line_with(&lines, "All other hosts").contains("Read only"));
}

#[test]
fn a_long_tag_is_cut_and_keeps_the_columns_in_place() {
    let mut app = make_app();
    app.ai.policy_mut().tags.insert(
        "a-very-long-tag-name-that-does-not-fit-the-column".into(),
        Limit::NeverAsk,
    );
    let lines = render(&mut app, LIST_ONLY_WIDTH, 30);
    let header = line_with(&lines, "TAG");
    let row = line_with(&lines, "a-very-long");
    // Counted in columns: the cut mark is more than one byte.
    let column = |line: &str, needle: &str| {
        line.find(needle)
            .map(|at| line[..at].chars().count())
            .unwrap_or_else(|| panic!("{needle} in {line}"))
    };
    assert_eq!(column(header, "LIMIT"), column(row, "Never ask"));
    assert_eq!(column(header, "HOSTS"), column(row, "0"));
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
fn the_panel_shows_the_calls_of_the_selected_row() {
    let mut app = with_tags(make_app());
    app.ai.set_feed(feed_of(&[
        ("web-1", "systemctl restart nginx", "denied"),
        ("db-1", "uptime", "ran"),
    ]));
    // The row for all other hosts shows every call.
    app.ai.list_state_mut().select(Some(2));
    let lines = render(&mut app, 120, 30);
    assert!(line_with(&lines, "ACTIVITY").contains("all hosts"));
    let denied = line_with(&lines, "systemctl restart nginx");
    assert!(denied.contains("web-1") && denied.contains("blocked"));
    // The calls sit under their column header.
    let header = line_with(&lines, "COMMAND");
    assert!(header.contains("AGE") && header.contains("HOST") && header.contains("RESULT"));
    assert!(line_with(&lines, "uptime").contains("ran"));

    // The prod row: web-1 alone carries that tag.
    app.ai.list_state_mut().select(Some(0));
    let lines = render(&mut app, 120, 30);
    assert!(line_with(&lines, "ACTIVITY").contains("prod"));
    line_with(&lines, "systemctl restart nginx");
    assert!(!lines.iter().any(|line| line.contains("uptime")));
}

#[test]
fn a_row_without_calls_shows_what_to_ask() {
    let mut app = with_tags(make_app());
    let lines = render(&mut app, 120, 30);
    line_with(&lines, "No calls yet");
    for example in crate::messages::ai::ACTIVITY_EXAMPLES {
        line_with(&lines, example);
    }
}

#[test]
fn the_panel_is_left_out_when_narrow_or_switched_off() {
    let mut app = with_tags(make_app());
    assert!(
        render(&mut app, 96, 30)
            .iter()
            .any(|l| l.contains("ACTIVITY"))
    );
    assert!(
        !render(&mut app, 95, 30)
            .iter()
            .any(|l| l.contains("ACTIVITY"))
    );
    app.ai.toggle_view_mode();
    let lines = render(&mut app, 120, 30);
    assert!(!lines.iter().any(|line| line.contains("ACTIVITY")));
    assert!(lines.last().unwrap().contains("detail"));
    app.ai.toggle_view_mode();
    assert!(
        render(&mut app, 120, 30)
            .last()
            .unwrap()
            .contains("compact")
    );
}

#[test]
fn a_call_line_keeps_its_decision_in_view_however_long_the_command() {
    use super::activity::call_line;
    let feed = feed_of(&[(
        "a-host-with-a-very-long-name",
        "find / -name '*.log' -mtime +30 -exec gzip {} +",
        "approved",
    )]);
    for width in [40usize, 46, 80] {
        let text: String = call_line(&feed.rows[0], width)
            .spans
            .iter()
            .map(|span| span.content.as_ref())
            .collect();
        assert!(text.trim_end().ends_with("approved"), "{width}: {text}");
        assert!(text.chars().count() <= width, "{width}: {text}");
    }
    let none = crate::mcp_feed::FeedRow {
        tool: "list_hosts".into(),
        decision: "ran".into(),
        ..Default::default()
    };
    let text: String = call_line(&none, 46)
        .spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect();
    assert!(text.contains("list_hosts"));
}

#[test]
fn the_page_renders_at_80_by_24() {
    let mut app = with_tags(make_app());
    let lines = render(&mut app, 80, 24);
    assert!(lines[1].trim_end().ends_with("ai   │") || lines[1].contains(" ai "));
    line_with(&lines, "Read only");
    // The four keys a user needs first stay in view.
    let footer = lines.last().unwrap();
    for label in ["set limit", "add", "activity", "pause all"] {
        assert!(footer.contains(label), "{label} in {footer}");
    }
}

fn text_of(line: &ratatui::text::Line) -> String {
    line.spans
        .iter()
        .map(|span| span.content.as_ref())
        .collect()
}

#[test]
fn the_bar_gives_every_share_a_cell_and_fills_its_width() {
    use super::bar_cells;
    for (counts, width) in [
        ([11, 22, 2], 40),
        ([100, 1, 1], 8),
        ([1, 1, 100], 8),
        ([1, 1, 1], 8),
        ([0, 5, 0], 12),
        ([3, 0, 9], 9),
    ] {
        let cells = bar_cells(counts, width);
        assert_eq!(cells.iter().sum::<usize>(), width, "{counts:?}");
        for (count, cell) in counts.iter().zip(cells) {
            assert_eq!(*count == 0, cell == 0, "{counts:?} gives {cells:?}");
        }
    }
    // The larger share never gets the smaller part.
    let cells = bar_cells([11, 22, 2], 40);
    assert!(cells[1] > cells[0] && cells[0] > cells[2], "{cells:?}");
    assert_eq!(bar_cells([0, 0, 0], 40), [0, 0, 0]);
}

#[test]
fn a_narrow_strip_drops_the_bar_and_keeps_the_counts_in_words() {
    use super::fleet_line;
    let wide = text_of(&fleet_line([11, 22, 2], 96, false));
    assert!(wide.contains(design::GAUGE_CELL), "{wide}");
    let narrow = text_of(&fleet_line([11, 22, 2], 56, false));
    assert!(!narrow.contains(design::GAUGE_CELL), "{narrow}");
    for words in ["35 hosts", "11 read only", "22 ask always", "2 never ask"] {
        assert!(wide.contains(words) && narrow.contains(words), "{words}");
    }
    // Nothing to split: the count alone.
    assert_eq!(text_of(&fleet_line([0, 0, 0], 96, false)).trim(), "0 hosts");
    assert_eq!(
        text_of(&fleet_line([0, 1, 0], 96, false))
            .matches("host")
            .count(),
        1
    );
}

#[test]
fn a_paused_strip_reads_muted_and_an_active_one_in_the_limit_colors() {
    use super::fleet_line;
    // The styles come from the theme, which other tests swap.
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let bar_styles = |paused: bool| -> Vec<ratatui::style::Style> {
        fleet_line([1, 1, 1], 96, paused)
            .spans
            .iter()
            .filter(|span| span.content.contains(design::GAUGE_CELL))
            .map(|span| span.style)
            .collect()
    };
    let active = bar_styles(false);
    let expected: Vec<_> = Limit::ALL.into_iter().map(design::ai_limit_style).collect();
    assert_eq!(active, expected);
    let muted = crate::ui::theme::muted();
    assert!(bar_styles(true).iter().all(|style| *style == muted));
}

#[test]
fn the_panel_explains_the_limit_and_names_the_hosts_of_the_row() {
    let mut app = with_tags(make_app());
    // prod stands first: Read only, with web-1 under it.
    let lines = render(&mut app, 120, 30);
    assert!(line_with(&lines, "LIMIT ").contains("prod"));
    line_with(&lines, crate::messages::ai::LIMIT_HINT_READ_ONLY);
    let hosts = lines
        .iter()
        .position(|line| line.contains("HOSTS \u{2500} 1"))
        .expect("the hosts card counts its hosts");
    assert!(lines[hosts + 1].contains("web-1"), "{}", lines[hosts + 1]);
    assert!(!lines[hosts + 1].contains("db-1"));

    // The row for all other hosts: nothing falls under it here.
    app.ai.list_state_mut().select(Some(2));
    let lines = render(&mut app, 120, 30);
    assert!(line_with(&lines, "LIMIT ").contains("All other hosts"));
    line_with(&lines, crate::messages::ai::LIMIT_HINT_ASK_ALWAYS);
    line_with(&lines, crate::messages::ai::CARD_HOSTS_NONE);
}

#[test]
fn a_short_panel_keeps_the_activity_and_drops_the_cards_above_it() {
    let mut app = with_tags(make_app());
    let shows = |lines: &[String], needle: &str| lines.iter().any(|l| l.contains(needle));
    let tall = render(&mut app, 120, 30);
    assert!(shows(&tall, "LIMIT \u{2500}") && shows(&tall, "HOSTS \u{2500}"));
    // The hosts card goes first.
    let lower = render(&mut app, 120, 19);
    assert!(shows(&lower, "LIMIT \u{2500}") && !shows(&lower, "HOSTS \u{2500}"));
    assert!(shows(&lower, "ACTIVITY"));
    let lowest = render(&mut app, 120, 14);
    assert!(!shows(&lowest, "LIMIT \u{2500}") && shows(&lowest, "ACTIVITY"));
}

#[test]
fn host_names_wrap_and_the_ones_that_do_not_fit_are_counted() {
    use super::panel::host_lines;
    let names =
        |count: usize| -> Vec<String> { (1..=count).map(|n| format!("host-{n:02}")).collect() };
    let rows = |count: usize, width: usize| -> Vec<String> {
        host_lines(&names(count), width, 2)
            .iter()
            .map(text_of)
            .collect()
    };
    // All fit: no count.
    assert_eq!(rows(2, 40), ["host-01  host-02"]);
    assert_eq!(rows(4, 16), ["host-01  host-02", "host-03  host-04"]);
    // Too many: the last line ends in how many are left out.
    let cut = rows(9, 16);
    assert_eq!(cut.len(), 2);
    assert_eq!(cut[0], "host-01  host-02");
    assert_eq!(cut[1], "host-03  +6");
    for line in &cut {
        assert!(line.chars().count() <= 16, "{line}");
    }
    // Shown plus counted is every host.
    for (count, width) in [(9, 16), (30, 40), (12, 7), (3, 4)] {
        let text = rows(count, width).join(" ");
        let shown = text.matches("host-").count() + text.matches('\u{2026}').count();
        let hidden: usize = text
            .rsplit_once('+')
            .map_or(0, |(_, rest)| rest.trim().parse().unwrap());
        assert_eq!(shown + hidden, count, "{count} at {width}: {text}");
    }
}

#[test]
fn a_list_on_its_own_says_what_each_limit_does_and_when_it_was_last_used() {
    let mut app = with_tags(make_app());
    const AGO_SECS: u64 = 120;
    let mut feed = feed_of(&[("web-1", "uptime", "ran")]);
    feed.rows[0].at = crate::mcp_approvals::unix_now() - AGO_SECS;
    app.ai.set_feed(feed);
    app.ai.toggle_view_mode();
    let lines = render(&mut app, 100, 30);
    let column = |line: &str, needle: &str| {
        line.find(needle)
            .map(|at| line[..at].chars().count())
            .unwrap_or_else(|| panic!("{needle} in {line}"))
    };
    let header = line_with(&lines, "WHAT IT DOES");
    assert!(header.trim_end_matches(['│', ' ']).ends_with("LAST"));
    // Every row carries the sentence of its limit, under the header.
    use crate::messages::ai;
    let prod = line_with(&lines, "prod");
    assert_eq!(
        column(header, "WHAT IT DOES"),
        column(prod, ai::LIMIT_HINT_READ_ONLY)
    );
    assert_eq!(column(header, "HOSTS"), column(prod, "1"));
    assert!(line_with(&lines, "staging").contains(ai::LIMIT_HINT_NEVER_ASK));
    assert!(line_with(&lines, "All other hosts").contains(ai::LIMIT_HINT_ASK_ALWAYS));
    // web-1 carries prod: its call shows there and on the row for all hosts.
    assert!(prod.trim_end_matches(['│', ' ']).ends_with("2m"), "{prod}");
    let staging = line_with(&lines, "staging");
    assert!(
        staging.trim_end_matches(['│', ' ']).ends_with('.'),
        "a row without a call has no age: {staging}"
    );
    // The age ends where its header ends.
    let end = |line: &str| line.trim_end_matches(['│', ' ']).chars().count();
    assert_eq!(end(header), end(prod));

    // With the panel beside it the list keeps its three columns.
    app.ai.toggle_view_mode();
    let lines = render(&mut app, 120, 30);
    assert!(!lines.iter().any(|line| line.contains("WHAT IT DOES")));
}

#[test]
fn a_wide_tag_keeps_the_columns_after_it_in_place() {
    use unicode_width::UnicodeWidthStr;
    let mut app = make_app();
    // Four characters that take two columns each.
    app.ai
        .policy_mut()
        .tags
        .insert("生产环境".into(), Limit::ReadOnly);
    // Padded by what shows, not by how many characters there are.
    assert_eq!(super::pad_columns("生产环境", 12).width(), 12);
    assert_eq!(super::pad_columns("prod", 12), "prod        ");
    assert_eq!(super::pad_columns("too-long-to-pad", 4), "too-long-to-pad");

    // On screen the columns after the tag keep their room: the sentence
    // shows in full and the age still ends the row.
    const AGO_SECS: u64 = 120;
    let mut feed = feed_of(&[("web-1", "uptime", "ran")]);
    feed.rows[0].at = crate::mcp_approvals::unix_now() - AGO_SECS;
    app.ai.set_feed(feed);
    app.ai.toggle_view_mode();
    let lines = render(&mut app, 100, 30);
    let all = line_with(&lines, "All other hosts");
    assert!(all.trim_end_matches(['│', ' ']).ends_with("2m"), "{all}");
    let wide = lines
        .iter()
        .find(|line| line.contains('生'))
        .expect("the row of the wide tag");
    assert!(
        wide.contains(crate::messages::ai::LIMIT_HINT_READ_ONLY),
        "{wide}"
    );
    assert!(wide.trim_end().ends_with('│'), "the frame closes the row");
}

#[test]
fn the_extra_columns_show_only_where_a_sentence_fits_uncut() {
    use super::{WideColumns, wide_columns};
    let longest = Limit::ALL
        .into_iter()
        .map(|limit| crate::ui::ai_overlays::limit_hint(limit).chars().count())
        .max()
        .unwrap();
    let fixed = 1 + super::LIMIT_COLUMN + super::TAG_COLUMN + super::HOSTS_COLUMN;
    assert_eq!(wide_columns(fixed + longest - 1), None);
    assert_eq!(
        wide_columns(fixed + longest),
        Some(WideColumns {
            does: longest,
            last: false
        })
    );
    let with_last = fixed + longest + super::LAST_COLUMN;
    assert_eq!(
        wide_columns(with_last - 1).map(|wide| wide.last),
        Some(false)
    );
    assert_eq!(
        wide_columns(with_last),
        Some(WideColumns {
            does: longest,
            last: true
        })
    );
    // More room goes to the column that fills.
    const SPARE: usize = 30;
    assert_eq!(
        wide_columns(with_last + SPARE).map(|wide| wide.does),
        Some(longest + SPARE)
    );
    assert_eq!(wide_columns(0), None);
    // 80 columns: the sentence shows, the age does not fit beside it.
    let mut app = with_tags(make_app());
    let lines = render(&mut app, 80, 24);
    let header = line_with(&lines, "WHAT IT DOES");
    assert!(!header.contains("LAST"), "{header}");
    line_with(&lines, crate::messages::ai::LIMIT_HINT_READ_ONLY);
}

#[test]
fn a_wide_host_name_counts_its_columns() {
    use super::panel::host_lines;
    use unicode_width::UnicodeWidthStr;
    // Each of these takes two columns per character.
    let names: Vec<String> = ["東京一", "大阪二", "京都三", "福岡四"]
        .into_iter()
        .map(str::to_string)
        .collect();
    const WIDTH: usize = 16;
    let lines: Vec<String> = host_lines(&names, WIDTH, 1).iter().map(text_of).collect();
    assert_eq!(lines.len(), 1);
    assert!(lines[0].width() <= WIDTH, "{}", lines[0]);
    assert!(lines[0].ends_with("+3"), "{}", lines[0]);
    // Too narrow for any name: all are counted and none is shown as nothing.
    // With a row to spare, as the card has.
    let none: Vec<String> = host_lines(&names, 1, 2).iter().map(text_of).collect();
    assert_eq!(none, ["+4"]);
    let one: Vec<String> = host_lines(&names[..1], 1, 1).iter().map(text_of).collect();
    assert_eq!(one, ["+1"]);
}

#[test]
fn a_search_without_a_match_still_shows_the_calls() {
    let mut app = with_tags(make_app());
    app.ai
        .set_feed(feed_of(&[("web-1", "systemctl restart nginx", "denied")]));
    app.search.set_query(Some("zzz".into()));
    let lines = render(&mut app, 120, 30);
    assert!(line_with(&lines, "ACTIVITY").contains("all hosts"));
    line_with(&lines, "systemctl restart nginx");
    assert!(!lines.iter().any(|line| line.contains("No calls yet")));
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

#[test]
fn a_line_above_the_list_counts_against_the_strip_on_a_short_screen() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai.set_clients(clients(&[ClientId::Cursor]));
    app.ai.set_requests(vec![waiting("web-1", "Cursor")]);
    // At the height that just fits the strip, the waiting line takes its
    // place. The list keeps a row.
    let lines = render(&mut app, 100, super::STRIP_MIN_SCREEN_HEIGHT);
    assert!(!lines.iter().any(|line| line.contains("2 hosts")));
    line_with(&lines, "Press W:");
    line_with(&lines, "prod");
    // One row more and both fit.
    let lines = render(&mut app, 100, super::STRIP_MIN_SCREEN_HEIGHT + 1);
    line_with(&lines, "2 hosts");
    line_with(&lines, "Press W:");
    line_with(&lines, "prod");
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
    let list = lines.iter().position(|l| l.contains("Limits (")).unwrap();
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
