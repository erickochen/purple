use ratatui::Terminal;
use ratatui::backend::TestBackend;

use super::*;
use crate::app::{Screen, TopPage};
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
    app.screen = Screen::AiLimits;
    app
}

fn with_tags(mut app: App) -> App {
    let policy = app.ai.policy_mut();
    policy.tags.insert("prod".into(), Limit::ReadOnly);
    policy.tags.insert("staging".into(), Limit::NeverAsk);
    app
}

/// The overlay as rows of text.
fn draw(app: &mut App, width: u16, height: u16) -> Vec<String> {
    // The render reads the theme, which other tests swap.
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let mut terminal = Terminal::new(TestBackend::new(width, height)).expect("terminal");
    terminal.draw(|frame| render(frame, app)).expect("draw");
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

/// The column a needle starts at, counted in characters.
fn column(line: &str, needle: &str) -> usize {
    line.find(needle)
        .map(|at| line[..at].chars().count())
        .unwrap_or_else(|| panic!("{needle} in {line}"))
}

/// The row without the frame and the air that close it.
fn body(line: &str) -> &str {
    line.trim_end_matches(['\u{2502}', ' '])
}

#[test]
fn the_overlay_shows_a_row_per_tag_under_its_headers() {
    let mut app = with_tags(make_app());
    let lines = draw(&mut app, 120, 30);
    // The title counts the rows, the one for all other hosts too.
    line_with(&lines, "Limits (3)");
    let header = line_with(&lines, "TAG");
    let prod = line_with(&lines, "prod");
    assert_eq!(column(header, "LIMIT"), column(prod, "Read only"));
    assert_eq!(column(header, "TAG"), column(prod, "prod"));
    assert_eq!(column(header, "HOSTS"), column(prod, "1"));
    assert!(line_with(&lines, "staging").contains("Never ask"));
    assert!(line_with(&lines, "All other hosts").contains("Ask always"));
    let footer = line_with(&lines, "set limit");
    for label in ["add", "del", "search", "back"] {
        assert!(footer.contains(label), "{label} in {footer}");
    }
}

#[test]
fn the_strictest_limit_stands_first_and_all_other_hosts_last() {
    let mut app = with_tags(make_app());
    app.ai
        .policy_mut()
        .tags
        .insert("alpha".into(), Limit::AskAlways);
    let lines = draw(&mut app, 120, 30);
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
fn a_wide_overlay_says_what_each_limit_does_and_when_it_was_last_used() {
    let mut app = with_tags(make_app());
    const AGO_SECS: u64 = 120;
    app.ai.set_feed(crate::mcp_feed::Feed {
        rows: vec![crate::mcp_feed::FeedRow {
            host: Some("web-1".into()),
            command: Some("uptime".into()),
            tool: "run_command".into(),
            decision: crate::mcp::DECISION_RAN.into(),
            at: crate::mcp_approvals::unix_now() - AGO_SECS,
            ..Default::default()
        }],
        cut: false,
    });
    let lines = draw(&mut app, 120, 30);
    use crate::messages::ai;
    let header = line_with(&lines, "WHAT IT DOES");
    assert!(body(header).ends_with("LAST"));
    let prod = line_with(&lines, "prod");
    assert_eq!(
        column(header, "WHAT IT DOES"),
        column(prod, ai::LIMIT_HINT_READ_ONLY)
    );
    assert!(line_with(&lines, "staging").contains(ai::LIMIT_HINT_NEVER_ASK));
    assert!(line_with(&lines, "All other hosts").contains(ai::LIMIT_HINT_ASK_ALWAYS));
    // web-1 carries prod: its call shows there and on the row for all hosts.
    assert!(body(prod).ends_with("2m"), "{prod}");
    assert!(
        body(line_with(&lines, "staging")).ends_with('.'),
        "a row without a call has no age"
    );
    assert_eq!(body(header).chars().count(), body(prod).chars().count());
}

#[test]
fn a_narrow_overlay_keeps_its_three_columns() {
    let mut app = with_tags(make_app());
    let lines = draw(&mut app, 60, 24);
    let header = line_with(&lines, "TAG");
    assert!(header.contains("HOSTS") && !header.contains("WHAT IT DOES"));
    assert!(line_with(&lines, "prod").contains("Read only"));
}

#[test]
fn the_extra_columns_show_only_where_a_sentence_fits_uncut() {
    let longest = Limit::ALL
        .into_iter()
        .map(|limit| crate::ui::ai_overlays::limit_hint(limit).chars().count())
        .max()
        .unwrap();
    let fixed = 1 + LIMIT_COLUMN + TAG_COLUMN + HOSTS_COLUMN;
    assert_eq!(wide_columns(fixed + longest - 1), None);
    assert_eq!(
        wide_columns(fixed + longest),
        Some(WideColumns {
            does: longest,
            last: false
        })
    );
    let with_last = fixed + longest + LAST_COLUMN;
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
    // The widest overlay holds every column.
    let inner = LIMITS_MAX_WIDTH as usize - 4;
    assert_eq!(wide_columns(inner).map(|wide| wide.last), Some(true));
}

#[test]
fn a_long_or_wide_tag_keeps_the_columns_after_it_in_place() {
    use unicode_width::UnicodeWidthStr;
    assert_eq!(pad_columns("生产环境", 12).width(), 12);
    assert_eq!(pad_columns("prod", 12), "prod        ");
    assert_eq!(pad_columns("too-long-to-pad", 4), "too-long-to-pad");

    let mut app = make_app();
    let tags = &mut app.ai.policy_mut().tags;
    tags.insert("生产环境".into(), Limit::ReadOnly);
    tags.insert(
        "a-very-long-tag-name-that-does-not-fit-the-column".into(),
        Limit::NeverAsk,
    );
    let lines = draw(&mut app, 120, 30);
    let header = line_with(&lines, "TAG");
    let long = line_with(&lines, "a-very-long");
    assert_eq!(column(header, "LIMIT"), column(long, "Never ask"));
    assert_eq!(column(header, "HOSTS"), column(long, "0"));
    let wide = line_with(&lines, "生");
    assert!(
        wide.contains(crate::messages::ai::LIMIT_HINT_READ_ONLY),
        "{wide}"
    );
    assert!(wide.trim_end().ends_with('\u{2502}'), "the frame closes it");
}

#[test]
fn a_search_shows_in_the_title_and_narrows_the_rows() {
    let mut app = with_tags(make_app());
    app.ai.set_limits_query(Some("sta".into()));
    let lines = draw(&mut app, 120, 30);
    line_with(&lines, "/sta_");
    line_with(&lines, "Limits (1)");
    line_with(&lines, "staging");
    assert!(!lines.iter().any(|line| line.contains("Read only")));
    assert!(!lines.iter().any(|line| line.contains("All other hosts")));
}

#[test]
fn a_cursor_past_the_end_is_pulled_back() {
    let mut app = with_tags(make_app());
    app.ai.list_state_mut().select(Some(40));
    draw(&mut app, 120, 30);
    assert_eq!(app.ai.list_state().selected(), Some(0));
    app.ai.set_limits_query(Some("zzz".into()));
    draw(&mut app, 120, 30);
    assert_eq!(app.ai.list_state().selected(), None);
}

#[test]
fn a_removal_asks_over_the_overlay() {
    let mut app = with_tags(make_app());
    app.ai_request_remove();
    let lines = draw(&mut app, 120, 30);
    line_with(&lines, "Limits (3)");
    line_with(&lines, "remove");
    line_with(&lines, "keep");
}

#[test]
fn the_overlay_draws_on_a_small_screen() {
    let mut app = with_tags(make_app());
    let lines = draw(&mut app, 80, 24);
    line_with(&lines, "Limits (3)");
    line_with(&lines, "All other hosts");
    line_with(&lines, "set limit");
}
