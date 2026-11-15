use ratatui::Terminal;
use ratatui::backend::TestBackend;

use crate::app::{App, TopPage};
use crate::mcp_policy::Limit;
use crate::ssh_config::model::SshConfigFile;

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
    policy.tags.insert("staging".into(), Limit::AskIfRisky);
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
fn the_line_under_the_tab_bar_names_clients_and_state() {
    use crate::mcp_install::ClientId;
    let mut app = with_tags(make_app());
    app.ai
        .set_clients(clients(&[ClientId::Codex, ClientId::Cursor]));
    let lines = render(&mut app, 100, 30);
    let line = &lines[3];
    assert!(
        line.contains("Codex CLI") && line.contains("Cursor"),
        "{line}"
    );
    assert!(line.trim_end().ends_with("AI active"), "{line}");

    app.ai.policy_mut().paused = true;
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].trim_end().ends_with("AI paused"), "{}", lines[3]);

    app.ai.set_clients(clients(&[]));
    let lines = render(&mut app, 100, 30);
    assert!(lines[3].contains("No client connected"), "{}", lines[3]);
}

#[test]
fn the_list_shows_a_row_per_tag_under_its_headers() {
    let mut app = with_tags(make_app());
    let lines = render(&mut app, 100, 30);
    let header = line_with(&lines, "TAG");
    assert!(header.find("TAG").unwrap() < header.find("HOSTS").unwrap());
    assert!(header.find("HOSTS").unwrap() < header.find("LIMIT").unwrap());
    // The title counts the rows of the list, the one for all other hosts too.
    line_with(&lines, "Limits (3)");
    let default_row = line_with(&lines, "All other hosts");
    assert!(default_row.contains("Ask always"));
    let prod = line_with(&lines, "prod");
    assert!(prod.contains("Read only"));
    assert!(line_with(&lines, "staging").contains("Ask if risky"));
    // Each column starts under its header.
    assert_eq!(header.find("LIMIT"), prod.find("Read only"));
    assert_eq!(header.find("HOSTS"), prod.find('1'));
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
    let lines = render(&mut app, 100, 30);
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
    let lines = render(&mut app, 100, 30);
    let header = line_with(&lines, "TAG");
    let row = line_with(&lines, "a-very-long");
    // Counted in columns: the cut mark is more than one byte.
    let column = |line: &str, needle: &str| {
        line.find(needle)
            .map(|at| line[..at].chars().count())
            .unwrap_or_else(|| panic!("{needle} in {line}"))
    };
    assert_eq!(column(header, "LIMIT"), column(row, "Never ask"));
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
    let lines = render(&mut app, 120, 30);
    line_with(&lines, "Activity ");
    let denied = line_with(&lines, "systemctl restart nginx");
    assert!(denied.contains("web-1") && denied.contains("blocked"));
    // The calls sit under their column header.
    let header = line_with(&lines, "COMMAND");
    assert!(header.contains("AGE") && header.contains("HOST") && header.contains("RESULT"));
    assert!(line_with(&lines, "uptime").contains("ran"));

    // The prod row: web-1 alone carries that tag.
    app.ai.list_state_mut().select(Some(1));
    let lines = render(&mut app, 120, 30);
    line_with(&lines, "Activity: prod");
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
            .any(|l| l.contains("Activity"))
    );
    assert!(
        !render(&mut app, 95, 30)
            .iter()
            .any(|l| l.contains("Activity"))
    );
    app.ai.toggle_view_mode();
    let lines = render(&mut app, 120, 30);
    assert!(!lines.iter().any(|line| line.contains("Activity")));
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
}
