//! Overlays of the AI tab: the limit picker, the tag picker and the popup that
//! asks before a tag loses its limit.

use ratatui::Frame;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem};

use super::design;
use super::theme;
use crate::app::App;
use crate::mcp_policy::Limit;

/// Width of the limit label column in the limit picker, its gap included.
const LIMIT_LABEL_COLUMN: usize = 20;

/// What one limit does, in one line.
pub(crate) fn limit_hint(limit: Limit) -> &'static str {
    use crate::messages::ai;
    match limit {
        Limit::ReadOnly => ai::LIMIT_HINT_READ_ONLY,
        Limit::AskAlways => ai::LIMIT_HINT_ASK_ALWAYS,
        Limit::AskIfRisky => ai::LIMIT_HINT_ASK_IF_RISKY,
        Limit::AskIfDestructive => ai::LIMIT_HINT_ASK_IF_DESTRUCTIVE,
        Limit::NeverAsk => ai::LIMIT_HINT_NEVER_ASK,
    }
}

/// Draws a picker with the shared geometry, its list and its footer.
fn render_picker(frame: &mut Frame, app: &mut App, title: &str, items: Vec<ListItem<'static>>) {
    let width = super::picker_overlay_width(frame);
    // One row under the block stays free for the footer.
    let height = (items.len() as u16 + 2)
        .min(design::PICKER_MAX_H)
        .min(frame.area().height.saturating_sub(3));
    if height < super::PICKER_MIN_HEIGHT {
        return;
    }
    let area = super::centered_rect_fixed(width, height, frame.area());
    frame.render_widget(Clear, area);
    let block = design::overlay_block(title);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::LIST_HIGHLIGHT);
    frame.render_stateful_widget(list, inner, app.ai.picker_state_mut());

    let footer_area = design::render_overlay_footer(frame, area);
    use crate::messages::footer as fl;
    design::Footer::new()
        .primary("Enter", fl::ENTER_SELECT)
        .action("Esc", fl::ESC_CANCEL)
        .render_with_status(frame, footer_area, app);
}

/// The five limits for one row, each with what it does.
pub fn render_limit_picker(frame: &mut Frame, app: &mut App) {
    let tag = app.ai.picker_tag().map(|tag| super::truncate(tag, 32));
    let title = crate::messages::ai::limit_picker_title(tag.as_deref());
    let policy = app.ai.policy();
    let current = match app.ai.picker_tag() {
        Some(tag) => policy.tags.get(tag).copied(),
        None => Some(policy.default),
    };
    let items = Limit::ALL
        .iter()
        .map(|limit| {
            // The limit the row has now carries the check mark.
            let mark = if current == Some(*limit) {
                design::ICON_SUCCESS
            } else {
                " "
            };
            ListItem::new(Line::from(vec![
                Span::styled(
                    format!("{mark} {:<LIMIT_LABEL_COLUMN$}", limit.label()),
                    theme::bold(),
                ),
                Span::styled(limit_hint(*limit), theme::muted()),
            ]))
        })
        .collect();
    render_picker(frame, app, &title, items);
}

/// The tags that have no limit yet, each with its host count.
pub fn render_tag_picker(frame: &mut Frame, app: &mut App) {
    let host_tags = app.ai_host_tags();
    let items = app
        .ai
        .tag_choices()
        .iter()
        .map(|tag| {
            let hosts = host_tags.iter().filter(|tags| tags.contains(tag)).count();
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {tag}"), theme::bold()),
                Span::styled(format!(" ({hosts})"), theme::muted()),
            ]))
        })
        .collect();
    render_picker(frame, app, crate::messages::ai::TAG_PICKER_TITLE, items);
}

/// Rows the activity overlay takes at most, its frame included.
const ACTIVITY_MAX_HEIGHT: u16 = 24;
/// Rows over the calls in the activity overlay: the header and its line.
const ACTIVITY_HEADER_ROWS: u16 = 2;
/// Rows of the activity detail: frame, one blank row either side, seven
/// fields and three rows for a wrapped command.
const DETAIL_HEIGHT: u16 = 14;

/// Every call of one row, newest first.
pub fn render_activity(frame: &mut Frame, app: &mut App) {
    let calls = app.ai_activity_rows();
    let area = design::overlay_area(
        frame,
        design::OVERLAY_W,
        design::OVERLAY_H,
        (calls.len() as u16 + 2 + ACTIVITY_HEADER_ROWS)
            .clamp(super::PICKER_MIN_HEIGHT + 2, ACTIVITY_MAX_HEIGHT),
    );
    frame.render_widget(Clear, area);
    let name = match app.ai.activity_tag() {
        Some(tag) => crate::messages::ai::activity_title(&super::truncate(tag, 32)),
        None => crate::messages::ai::ACTIVITY_TITLE_ALL.to_string(),
    };
    let block = match app.ai.activity_query() {
        Some(query) => design::search_overlay_block_line(Line::from(vec![
            Span::styled(format!(" {name} "), theme::bold()),
            Span::styled(format!("/{query}_ "), theme::accent()),
        ])),
        None => design::overlay_block(&name),
    };
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let selected = app.ai.activity_state().selected();
    let clamped = match selected {
        _ if calls.is_empty() => None,
        Some(index) if index < calls.len() => Some(index),
        _ => Some(0),
    };
    if clamped != selected {
        app.ai.activity_state_mut().select(clamped);
    }
    // The highlight column takes its width off the line.
    let width = (inner.width as usize).saturating_sub(design::LIST_HIGHLIGHT.len() + 1);
    let items: Vec<ListItem> = calls
        .iter()
        .map(|call| ListItem::new(super::ai_overview::activity::call_line(call, width)))
        .collect();
    let [header_area, underline_area, list_area] = ratatui::layout::Layout::vertical([
        ratatui::layout::Constraint::Length(1),
        ratatui::layout::Constraint::Length(1),
        ratatui::layout::Constraint::Min(0),
    ])
    .areas(inner);
    // The header starts where a row starts: past the highlight column.
    let mut header = super::ai_overview::activity::header_line(width);
    header.spans.insert(0, Span::raw(design::LIST_HIGHLIGHT));
    frame.render_widget(ratatui::widgets::Paragraph::new(header), header_area);
    frame.render_widget(
        ratatui::widgets::Paragraph::new(Span::styled(
            design::BOX_H.repeat(underline_area.width as usize),
            theme::muted(),
        )),
        underline_area,
    );
    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::LIST_HIGHLIGHT);
    frame.render_stateful_widget(list, list_area, app.ai.activity_state_mut());

    let footer_area = design::render_overlay_footer(frame, area);
    use crate::messages::footer as fl;
    design::Footer::new()
        .primary("Enter", fl::ACTION_DETAIL)
        .action("/", fl::ACTION_SEARCH)
        .action("Esc", fl::ESC_BACK)
        .render_with_status(frame, footer_area, app);
}

/// One call in full.
pub fn render_detail(frame: &mut Frame, app: &mut App) {
    let Some(call) = app.ai.detail().cloned() else {
        return;
    };
    let width = frame.area().width.clamp(58, 80);
    let area = super::centered_rect_fixed(width, DETAIL_HEIGHT, frame.area());
    frame.render_widget(Clear, area);
    let block = design::overlay_block(crate::messages::ai::DETAIL_TITLE);

    let none = crate::messages::ai::DETAIL_NONE;
    let (glyph, _) = design::ai_decision_style(&call.decision);
    use crate::messages::ai as text;
    let result = text::decision_words(&call.decision);
    let result = match call.reason.as_deref().and_then(text::reason_words) {
        Some(reason) => format!("{glyph} {result} ({reason})"),
        None => format!("{glyph} {result}"),
    };
    let limit = call
        .limit
        .as_deref()
        .and_then(Limit::parse)
        .map(Limit::label)
        .or(call.limit.as_deref())
        .unwrap_or(none);
    let tag = match (&call.tag, &call.limit) {
        (Some(tag), _) => tag.as_str(),
        (None, Some(_)) => text::DETAIL_ALL_OTHER_HOSTS,
        (None, None) => none,
    };
    let label = design::KV_LABEL_WIDE;
    let lines = vec![
        Line::from(""),
        design::kv_line(
            text::DETAIL_LABEL_HOST,
            call.host.as_deref().unwrap_or(none),
            label,
        ),
        design::kv_line(
            text::DETAIL_LABEL_CLIENT,
            call.client.as_deref().unwrap_or(none),
            label,
        ),
        design::kv_line(text::DETAIL_LABEL_TIME, &call.ts, label),
        design::kv_line(text::DETAIL_LABEL_RESULT, &result, label),
        design::kv_line(
            text::DETAIL_LABEL_EFFECT,
            call.severity
                .as_deref()
                .map(text::severity_words)
                .unwrap_or(none),
            label,
        ),
        design::kv_line(text::DETAIL_LABEL_LIMIT, limit, label),
        design::kv_line(text::DETAIL_LABEL_TAG, tag, label),
        Line::from(""),
        Line::from(Span::raw(format!("  {}", call.summary()))),
    ];
    design::render_body_wrapped(frame, area, block, lines);

    let footer_area = design::render_overlay_footer(frame, area);
    use crate::messages::footer as fl;
    let mut footer = design::Footer::new();
    if app.ai_detail_is_denied() {
        footer = footer.action("e", fl::ACTION_EDIT_LIMIT);
    }
    footer
        .action("Esc", fl::ESC_BACK)
        .render_with_status(frame, footer_area, app);
}

/// Width of the client label column in the connect overlay, its gap included.
const CLIENT_LABEL_COLUMN: usize = 18;
/// What an outcome line starts with: a space, its glyph and a space.
const OUTCOME_INDENT: &str = "   ";

/// The AI clients purple can connect itself: check with Space, connect with
/// Enter.
pub fn render_connect(frame: &mut Frame, app: &mut App) {
    use crate::mcp_install::{ClientId, Connected};
    use crate::messages::cli as text;
    let known = app.ai.clients().map(<[_]>::to_vec);
    let items: Vec<ListItem<'static>> = ClientId::ALL
        .iter()
        .map(|id| {
            let state = known
                .as_ref()
                .and_then(|states| states.iter().find(|state| state.id == *id));
            let checked = app.ai.connect_checked().contains(id);
            let mark = if checked { "[x]" } else { "[ ]" };
            // One word per client: where it stands now.
            let status = match state {
                None => crate::messages::ai::CONNECT_CHECKING,
                Some(state) if !state.found => crate::messages::ai::CONNECT_NOT_INSTALLED,
                Some(state) => match state.connected {
                    Connected::Yes => text::MCP_CLIENT_CONNECTED,
                    Connected::No => text::MCP_CLIENT_NOT_CONNECTED,
                    Connected::StalePath => text::MCP_CLIENT_STALE,
                    Connected::Unknown => text::MCP_CLIENT_UNKNOWN,
                },
            };
            // A client that is not here cannot be checked. It reads muted.
            let usable = state.is_some_and(|state| state.found);
            let label_style = if usable {
                theme::bold()
            } else {
                theme::muted()
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {mark} "), label_style),
                Span::styled(format!("{:<CLIENT_LABEL_COLUMN$}", id.label()), label_style),
                Span::styled(status, theme::muted()),
            ]))
        })
        .collect();

    let width = super::picker_overlay_width(frame);
    // What the last run did sits under the rows, wrapped to the overlay.
    let text_width = (width as usize).saturating_sub(OUTCOME_INDENT.len() + 4);
    // Before a run the same room says what Enter does, so a checked row is
    // not read as a switch.
    let mut outcome: Vec<Line<'static>> = if app.ai.connect_outcome().is_empty() {
        design::wrap_indented(crate::messages::ai::CONNECT_EXPLAINER, "", text_width)
            .into_iter()
            .map(|part| {
                Line::from(Span::styled(
                    format!("{OUTCOME_INDENT}{part}"),
                    theme::muted(),
                ))
            })
            .collect()
    } else {
        Vec::new()
    };
    for line in app.ai.connect_outcome() {
        use crate::app::ConnectLine;
        // A connected client reads like a call that ran.
        let (done_glyph, done_style) = design::ai_decision_style(crate::mcp::DECISION_RAN);
        let (glyph, style, text) = match line {
            ConnectLine::Done(text) => (done_glyph, done_style, text),
            ConnectLine::Note(text) => (" ", theme::muted(), text),
            ConnectLine::Failed(text) => (design::ICON_ERROR, theme::error(), text),
        };
        for (index, part) in design::wrap_indented(text, "", text_width)
            .into_iter()
            .enumerate()
        {
            let lead = if index == 0 { glyph } else { " " };
            outcome.push(Line::from(vec![
                Span::styled(format!(" {lead} "), style),
                Span::styled(part, style),
            ]));
        }
    }
    let rows = items.len() as u16;
    let outcome_rows = if outcome.is_empty() {
        0
    } else {
        outcome.len() as u16 + 1
    };
    let height = (rows + outcome_rows + 2).min(frame.area().height.saturating_sub(3));
    if height < super::PICKER_MIN_HEIGHT {
        return;
    }
    let area = super::centered_rect_fixed(width, height, frame.area());
    frame.render_widget(Clear, area);
    let block = design::overlay_block(crate::messages::ai::CONNECT_TITLE);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let [list_area, _gap, outcome_area] = ratatui::layout::Layout::vertical([
        ratatui::layout::Constraint::Length(rows),
        ratatui::layout::Constraint::Length(u16::from(outcome_rows > 0)),
        ratatui::layout::Constraint::Min(0),
    ])
    .areas(inner);
    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::LIST_HIGHLIGHT);
    frame.render_stateful_widget(list, list_area, app.ai.picker_state_mut());
    if !outcome.is_empty() {
        // The lines are wrapped to fit above, with room on the right.
        frame.render_widget(ratatui::widgets::Paragraph::new(outcome), outcome_area);
    }

    let footer_area = design::render_overlay_footer(frame, area);
    use crate::messages::footer as fl;
    design::Footer::new()
        .primary("Enter", fl::ENTER_APPLY)
        .action("Space", fl::SPACE_TOGGLE)
        .action("a", fl::ACTION_ALL)
        .action("y", fl::ACTION_COPY)
        .action("Esc", fl::ESC_CANCEL)
        .render_with_status(frame, footer_area, app);
}

/// Width of the approval dialog.
const APPROVAL_WIDTH: u16 = 64;
/// Any height does for measuring the inner width of the popup.
const APPROVAL_PROBE_ROWS: u16 = 7;
/// Rows of the popup that hold no content: two borders plus a blank row
/// above and one under the content.
const APPROVAL_CHROME_ROWS: u16 = 4;
/// Rows the popup leaves free on the screen, for its footer and the status
/// line.
const APPROVAL_OUTSIDE_ROWS: u16 = 2;
/// The longest question the dialog tries to show. More than any screen holds
/// at this width, so a longer one goes to the terminal without measuring.
const APPROVAL_PROMPT_MAX_CHARS: usize = 4000;
/// Under this width a command is not readable. The dialog offers no yes.
const APPROVAL_MIN_INNER_WIDTH: usize = 20;

/// The yes or no for one call that waits. Everything it shows comes from
/// `Request::prompt`, which makes it safe to print.
pub fn render_approval(frame: &mut Frame, app: &mut App) {
    let total = app.ai.requests().len();
    let Some((place, request)) = app.ai.approval() else {
        return;
    };
    let client = request
        .client
        .as_deref()
        .map(crate::mcp_approvals::printable);
    let title = crate::messages::ai::approval_title(client.as_deref());
    // The prompt is three blocks: the question, the command and what decided.
    let prompt = request.prompt();
    let mut blocks = prompt.split("\n\n");
    let mut content: Vec<Line<'static>> = Vec::new();
    if let Some(question) = blocks.next() {
        content.push(Line::from(Span::styled(
            format!("  {question}"),
            theme::bold(),
        )));
    }
    for block in blocks {
        content.push(Line::from(""));
        content.push(Line::from(Span::raw(format!("  {block}"))));
    }
    let count = (total > 1).then(|| {
        Line::from(Span::styled(
            format!("  {}", crate::messages::ai::approval_count(place, total)),
            theme::muted(),
        ))
    });
    if let Some(count) = &count {
        content.push(Line::from(""));
        content.push(count.clone());
    }

    // The popup cuts off what does not fit, without a mark. A command whose
    // end is off screen must not be approved, so the dialog measures first.
    let id = request.id.clone();
    let probe = super::centered_rect_fixed(APPROVAL_WIDTH, APPROVAL_PROBE_ROWS, frame.area());
    let inner_width = design::body_area(probe).width as usize;
    // Counted without a narrowing cast: a client picks the length, and a
    // count that wrapped around would read as a short command.
    let showable = prompt.chars().count() <= APPROVAL_PROMPT_MAX_CHARS
        && inner_width >= APPROVAL_MIN_INNER_WIDTH;
    let rows = if showable {
        design::wrap_block_lines(content.clone(), inner_width).len()
    } else {
        usize::MAX
    };
    let room = frame.area().height.saturating_sub(APPROVAL_OUTSIDE_ROWS) as usize;
    let in_full = rows.saturating_add(APPROVAL_CHROME_ROWS as usize) <= room;
    if !in_full {
        content.truncate(1);
        content.push(Line::from(""));
        content.push(Line::from(Span::styled(
            format!("  {}", crate::messages::ai::APPROVAL_TOO_LONG),
            theme::warning(),
        )));
        if let Some(count) = count {
            content.push(Line::from(""));
            content.push(count);
        }
    }
    app.ai_note_approval_drawn(&id, in_full);

    use crate::messages::footer as fl;
    // Without the whole command on screen there is no yes to give.
    let footer = if in_full {
        design::Footer::new()
            .primary("y", fl::ACTION_RUN)
            .action("n", fl::ACTION_DECLINE)
    } else {
        design::Footer::new().primary("n", fl::ACTION_DECLINE)
    }
    .action("Esc", fl::ESC_CLOSE)
    .into_spans();
    design::render_confirm_popup(
        frame,
        APPROVAL_WIDTH,
        design::PopupKind::Destructive,
        &title,
        content,
        footer,
        app,
    );
}

/// The question before a tag loses its limit.
pub(crate) fn render_remove_popup(frame: &mut Frame, app: &App) {
    let tag = app.ai.pending_remove().unwrap_or("");
    design::render_destructive_popup(
        frame,
        crate::messages::ai::CONFIRM_REMOVE_TITLE,
        &crate::messages::ai::confirm_remove_question(&super::truncate(tag, 32)),
        crate::messages::ai::CONFIRM_REMOVE_DETAIL,
        "remove",
        "keep",
        app,
    );
}

#[cfg(test)]
mod tests {
    use ratatui::Terminal;
    use ratatui::backend::TestBackend;

    use super::*;
    use crate::app::ConnectLine;
    use crate::mcp_install::{ClientId, ClientState, Connected};
    use crate::ssh_config::model::SshConfigFile;

    fn make_app() -> App {
        let scratch = tempfile::tempdir().expect("tempdir").keep();
        let config = SshConfigFile {
            elements: SshConfigFile::parse_content("Host h1\n  HostName 1.1.1.1\n"),
            path: scratch.join("cfg"),
            crlf: false,
            bom: false,
        };
        App::new(config)
    }

    /// An overlay as rows of text.
    fn draw(app: &mut App, width: u16, render: fn(&mut Frame, &mut App)) -> Vec<String> {
        // The render reads the theme, which other tests swap.
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        const HEIGHT: u16 = 30;
        let mut terminal = Terminal::new(TestBackend::new(width, HEIGHT)).expect("terminal");
        terminal.draw(|frame| render(frame, app)).expect("draw");
        let buffer = terminal.backend().buffer().clone();
        (0..HEIGHT)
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
    fn the_connect_overlay_shows_each_client_with_its_state() {
        let mut app = make_app();
        app.ai_open_connect();
        // Before the clients answered every row says so.
        let lines = draw(&mut app, 100, render_connect);
        for id in ClientId::ALL {
            assert!(line_with(&lines, id.label()).contains("checking"));
        }

        app.ai.set_clients(
            ClientId::ALL
                .into_iter()
                .map(|id| ClientState {
                    id,
                    found: id != ClientId::VsCode,
                    connected: match id {
                        ClientId::Cursor => Connected::Yes,
                        ClientId::Codex => Connected::StalePath,
                        _ => Connected::No,
                    },
                })
                .collect(),
        );
        app.ai.picker_state_mut().select(Some(4));
        app.ai_toggle_connect_row();
        let lines = draw(&mut app, 100, render_connect);
        let cursor = line_with(&lines, "Cursor");
        assert!(cursor.contains("[x]") && cursor.contains("connected"));
        assert!(!cursor.contains("found"), "one status per row: {cursor}");
        assert!(line_with(&lines, "Codex CLI").contains("connected under another path"));
        let vscode = line_with(&lines, "VS Code");
        assert!(vscode.contains("[ ]") && vscode.contains("not installed"));
        // The overlay says what Enter does and that nothing disconnects.
        line_with(&lines, "Nothing here disconnects.");
        // The whole footer fits under the overlay.
        let footer = line_with(&lines, "Enter  apply");
        for label in ["apply", "toggle", "all", "copy", "cancel"] {
            assert!(footer.contains(label), "{label} in {footer}");
        }
    }

    #[test]
    fn the_outcome_of_a_run_shows_in_full_under_the_clients() {
        let mut app = make_app();
        app.ai_open_connect();
        let long = "Codex CLI has a purple entry of its own shape, so it was left alone. \
                    Run `purple mcp uninstall codex` first to replace it.";
        app.ai.set_connect_outcome(vec![
            ConnectLine::Done("Connected Cursor. It starts `/opt/purple mcp`.".into()),
            ConnectLine::Note("Restart Cursor if purple does not show up.".into()),
            ConnectLine::Failed(long.into()),
        ]);
        for width in [80u16, 100] {
            let lines = draw(&mut app, width, render_connect);
            let text = lines.join("\n");
            line_with(&lines, "Connected Cursor.");
            line_with(&lines, "Restart Cursor if purple does not show up.");
            // The long line wraps and loses no word.
            for word in long.split_whitespace() {
                assert!(text.contains(word), "{width}: {word} is shown");
            }
            let done = lines
                .iter()
                .position(|l| l.contains("Connected Cursor."))
                .unwrap();
            let rows = lines.iter().position(|l| l.contains("VS Code")).unwrap();
            assert!(rows < done, "the outcome sits under the client rows");
        }
    }

    #[test]
    fn the_limit_picker_names_its_row_and_explains_every_limit() {
        let mut app = make_app();
        app.ai
            .policy_mut()
            .tags
            .insert("prod".into(), Limit::ReadOnly);
        app.ai_open_limit_picker_for(Some("prod".into()));
        let lines = draw(&mut app, 100, render_limit_picker);
        line_with(&lines, "Limit for prod");
        for limit in Limit::ALL {
            assert!(line_with(&lines, limit.label()).contains(limit_hint(limit)));
        }
        app.ai_open_limit_picker_for(None);
        let lines = draw(&mut app, 100, render_limit_picker);
        line_with(&lines, "Limit for all other hosts");
        // The limit the row has now is marked.
        let policy_default = app.ai.policy().default;
        assert!(line_with(&lines, policy_default.label()).contains(design::ICON_SUCCESS));
        let marked = lines
            .iter()
            .filter(|line| line.contains(design::ICON_SUCCESS))
            .count();
        assert_eq!(marked, 1, "only the current limit is marked");
    }

    #[test]
    fn the_approval_dialog_shows_what_decided_and_escapes_what_it_shows() {
        let mut app = make_app();
        let mut request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "web\u{1b}[2J-1", "command": "reboot \u{202e}now"}),
            std::path::Path::new("/cfg"),
            1,
        );
        request.verdict = "reboot: takes the host down".into();
        request.limit = "ask-if-risky".into();
        request.tag = Some("prod".into());
        request.client = Some("Cursor".into());
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        line_with(&lines, "Cursor asks");
        line_with(&lines, "reboot");
        let text = lines.join("\n");
        assert!(text.contains("prod") && text.contains("Ask if risky"));
        assert!(
            text.chars()
                .all(|c| c == '\n' || (!c.is_control() && c != '\u{202e}')),
            "nothing unprintable reaches the screen"
        );
        let footer = line_with(&lines, "decline");
        assert!(footer.contains("run") && footer.contains("close"));
        assert!(!text.contains("waiting"), "one request has no count");
        assert_eq!(
            app.ai_approval_in_full(),
            Some(true),
            "the frame marks the request as shown in full"
        );
    }

    #[test]
    fn a_command_that_does_not_fit_is_never_shown_cut_off_with_a_yes() {
        let mut app = make_app();
        // Harmless words first, the part that matters at the very end.
        let command = format!("{} ; rm -rf /srv/data", "echo padding ".repeat(120));
        let mut request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "web-1", "command": command}),
            std::path::Path::new("/cfg"),
            1,
        );
        request.verdict = "rm: deletes files".into();
        request.limit = "ask-always".into();
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        let text = lines.join("\n");
        assert_eq!(app.ai_approval_in_full(), Some(false));
        line_with(&lines, "too long to show in full");
        assert!(text.contains("purple mcp approve"));
        assert!(
            !text.contains("echo padding"),
            "the start of the command is not shown as if it were all of it"
        );
        let footer = line_with(&lines, "decline");
        assert!(!footer.contains("run"), "there is no yes to give: {footer}");
        assert!(footer.contains("close"));

        // A command that just fits is shown with its end in view.
        let fits = format!("{}; rm -rf /srv/data", "echo ok ".repeat(40));
        let mut request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "web-1", "command": fits}),
            std::path::Path::new("/cfg"),
            1,
        );
        request.limit = "ask-always".into();
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let text = draw(&mut app, 100, render_approval).join("\n");
        assert_eq!(app.ai_approval_in_full(), Some(true));
        assert!(
            text.contains("/srv/data"),
            "the end of the command is on screen"
        );
    }

    fn request_running(command: String) -> crate::mcp_approvals::Request {
        let mut request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "web-1", "command": command}),
            std::path::Path::new("/cfg"),
            1,
        );
        request.limit = "ask-always".into();
        request
    }

    #[test]
    fn a_command_sized_to_wrap_the_row_count_around_gets_no_yes() {
        let mut app = make_app();
        // No spaces, and long enough to wrap to more rows than a u16 holds.
        const ROWS_PAST_U16: usize = 70_000;
        const INNER_WIDTH: usize = 58;
        let command = "A".repeat(ROWS_PAST_U16 * INNER_WIDTH);
        app.ai.set_requests(vec![request_running(command)]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        assert_eq!(app.ai_approval_in_full(), Some(false));
        assert!(!line_with(&lines, "decline").contains("run"));
        line_with(&lines, "too long to show in full");
    }

    #[test]
    fn a_long_word_without_spaces_is_broken_and_shown_to_its_end() {
        let mut app = make_app();
        let command = format!("{}END-OF-COMMAND", "x".repeat(150));
        app.ai.set_requests(vec![request_running(command)]);
        app.ai_open_approval();
        let text = draw(&mut app, 100, render_approval).join("");
        assert_eq!(app.ai_approval_in_full(), Some(true));
        // The word wraps over rows, so its end is looked up piece by piece.
        assert!(text.contains("COMMAND"), "the end of the word is on screen");
    }

    #[test]
    fn a_terminal_too_narrow_to_read_a_command_gets_no_yes() {
        let mut app = make_app();
        app.ai.set_requests(vec![request_running("reboot".into())]);
        app.ai_open_approval();
        for width in [4u16, 12, 20] {
            draw(&mut app, width, render_approval);
            assert_eq!(app.ai_approval_in_full(), Some(false), "width {width}");
        }
        draw(&mut app, 100, render_approval);
        assert_eq!(app.ai_approval_in_full(), Some(true));
    }
}
