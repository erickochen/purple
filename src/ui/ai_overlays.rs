//! Overlays of the AI tab: the limit and tag pickers, the activity list with
//! its detail, the connect list, the approval dialog and the popup that asks
//! before a tag loses its limit.

use ratatui::Frame;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem};

use super::design;
use super::theme;
use crate::app::App;
use crate::mcp_policy::Limit;

/// Width of the limit label column in the limit picker, its gap included.
const LIMIT_LABEL_COLUMN: usize = 12;
/// The longest tag name an overlay title or question shows.
const TITLE_TAG_MAX: usize = 32;
/// The widest the activity detail gets, so a line stays easy to read.
const DETAIL_MAX_WIDTH: u16 = 80;

/// What one limit does, in one line.
pub(crate) fn limit_hint(limit: Limit) -> &'static str {
    use crate::messages::ai;
    match limit {
        Limit::ReadOnly => ai::LIMIT_HINT_READ_ONLY,
        Limit::AskAlways => ai::LIMIT_HINT_ASK_ALWAYS,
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

/// The limits for one row, each with what it does.
pub fn render_limit_picker(frame: &mut Frame, app: &mut App) {
    let tag = app
        .ai
        .picker_tag()
        .map(|tag| super::truncate(tag, TITLE_TAG_MAX));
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
            let hosts = host_tags.iter().filter(|tags| tags.carries(tag)).count();
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {tag}"), theme::bold()),
                Span::styled(format!(" ({hosts})"), theme::muted()),
            ]))
        })
        .collect();
    render_picker(frame, app, crate::messages::ai::TAG_PICKER_TITLE, items);
}

/// Rows the screen keeps free around the call detail: one above it and one
/// for its footer.
const DETAIL_SCREEN_MARGIN: u16 = 2;
/// Rows the frame of the call detail takes.
const DETAIL_FRAME_ROWS: u16 = 2;
/// Blank rows of a call detail with room: one above the fields, one between
/// the fields and the command and one under the command.
const DETAIL_AIR_ROWS: usize = 3;
/// The rows the command of a call always keeps: one of its own and one for
/// the line that says how many more there are.
const COMMAND_ROWS_MIN: usize = 2;
/// Closes a value that was cut to fit its row.
const CUT_MARK: char = '\u{2026}';
/// What the command in the call detail starts with.
const COMMAND_LEAD: &str = "$ ";
/// Columns before the command inside the detail.
const COMMAND_INDENT: &str = "  ";

/// The halfwidth katakana sound marks. The buffer gives each a cell of its
/// own on top of the width of the text it stands in.
const HALFWIDTH_SOUND_MARKS: [char; 2] = ['\u{FF9E}', '\u{FF9F}'];

/// The most columns `text` can take on screen. Two characters that join
/// are measured both as a pair and each on its own, and the wider count
/// holds, so a row is never longer than what the terminal draws.
fn columns_of(text: &str) -> usize {
    use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};
    let each: usize = text.chars().map(|c| c.width().unwrap_or(0)).sum();
    let marks = text
        .chars()
        .filter(|c| HALFWIDTH_SOUND_MARKS.contains(c))
        .count();
    text.width().max(each).max(Span::raw(text).width()) + marks
}

/// `text` in pieces of at most `columns` on screen, in order and with
/// nothing left out. Always at least one piece.
fn chunk_columns(text: &str, columns: usize) -> Vec<String> {
    let columns = columns.max(1);
    let mut pieces: Vec<String> = Vec::new();
    let mut piece = String::new();
    for c in text.chars() {
        piece.push(c);
        if columns_of(&piece) > columns && piece.chars().count() > 1 {
            piece.pop();
            pieces.push(std::mem::take(&mut piece));
            piece.push(c);
        }
    }
    pieces.push(piece);
    pieces
}

/// The command of a call as rows that fit `width` columns on screen: the
/// first behind `$ `, the rest lined up under it. A wide character takes
/// two columns.
fn command_lines(command: &str, width: usize) -> Vec<Line<'static>> {
    let room = width.saturating_sub(COMMAND_INDENT.len() + COMMAND_LEAD.len());
    let rows = chunk_columns(command, room);
    rows.into_iter()
        .enumerate()
        .map(|(index, row)| {
            let lead = if index == 0 {
                Span::styled(COMMAND_LEAD, theme::muted())
            } else {
                Span::raw(" ".repeat(COMMAND_LEAD.len()))
            };
            Line::from(vec![Span::raw(COMMAND_INDENT), lead, Span::raw(row)])
        })
        .collect()
}

/// What a field of the call detail does with a value too long for its row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Fit {
    /// The value goes on under itself.
    Wrap,
    /// The value is cut to one row and ends in the cut mark.
    Cut,
}

/// One field of the call detail as rows that fit `width` columns: its label,
/// an optional mark and its value. Every row is counted as it is drawn.
fn field_rows(
    label: &str,
    mark: Option<Span<'static>>,
    value: &str,
    width: usize,
    fit: Fit,
) -> Vec<Line<'static>> {
    use unicode_width::UnicodeWidthStr;
    let label_width = design::KV_LABEL_WIDE;
    let mark_width = mark.as_ref().map_or(0, |mark| mark.content.width());
    // `kv_line` puts two columns before the label.
    let lead = 2 + label_width + mark_width;
    let column = width.saturating_sub(lead).max(1);
    let parts: Vec<String> = match fit {
        // Wrapped at its spaces first. A piece still too wide is broken.
        Fit::Wrap => design::wrap_indented(value, "", column)
            .iter()
            .flat_map(|part| chunk_columns(part, column))
            .collect(),
        Fit::Cut if columns_of(value) > column => {
            let mut kept = chunk_columns(value, column.saturating_sub(1)).swap_remove(0);
            kept.push(CUT_MARK);
            vec![kept]
        }
        Fit::Cut => vec![value.to_string()],
    };
    let mut parts = parts.into_iter();
    // A value without text still gets its row.
    let mut first = design::kv_line(label, "", label_width);
    first.spans.extend(mark);
    first.spans.push(Span::styled(
        parts.next().unwrap_or_default(),
        theme::bold(),
    ));
    let mut rows = vec![first];
    rows.extend(parts.map(|part| {
        Line::from(vec![
            Span::raw(" ".repeat(lead)),
            Span::styled(part, theme::bold()),
        ])
    }));
    rows
}

/// One call in full: how it ended first, then where and when, then the
/// whole command.
pub fn render_detail(frame: &mut Frame, app: &mut App) {
    let Some(call) = app.ai.detail().cloned() else {
        return;
    };
    use crate::messages::ai as text;
    let screen = frame.area();
    let width = screen.width.min(DETAIL_MAX_WIDTH);
    // The tallest the detail gets, to learn the room its text has.
    let tallest = super::centered_rect_fixed(
        width,
        screen.height.saturating_sub(DETAIL_SCREEN_MARGIN),
        screen,
    );
    let body = design::body_area(tallest);
    let body_width = body.width as usize;
    // Only a shell command gets the block with the prompt. Any other call
    // names its tool among the fields.
    let command = if call.is_shell() {
        command_lines(call.summary(), body_width)
    } else {
        Vec::new()
    };
    let block = design::overlay_block(text::DETAIL_TITLE);

    let outcome = call.result();
    let (glyph, style) = design::ai_result_style(outcome);
    let words = text::detail_result(&call.decision, call.reason.as_deref(), outcome);
    let words = super::capitalized(&words);
    let limit = call
        .limit
        .as_deref()
        .and_then(Limit::parse)
        .map(Limit::label)
        .or(call.limit.as_deref());
    let limit = limit.map(|limit| text::detail_limit(limit, call.tag.as_deref()));
    let age = crate::history::ConnectionHistory::format_time_ago(call.at);
    let time = text::detail_time(&age, &call.ts);
    let took = call.ms.map(text::took_exact);
    let effect = call.severity.as_deref().map(text::severity_words);
    let effect = effect.map(super::capitalized);
    // The glyph carries the color. The words read without it.
    let mark = Span::styled(format!("{glyph} "), style);
    // A field without a value is left out.
    let tool = (!call.is_shell()).then_some(call.tool.as_str());
    let action = call.command.as_deref().filter(|_| !call.is_shell());
    let plain = [
        (text::DETAIL_LABEL_TOOK, took.as_deref()),
        (text::DETAIL_LABEL_TOOL, tool),
        (text::DETAIL_LABEL_ACTION, action),
        (text::DETAIL_LABEL_HOST, call.host.as_deref()),
        (text::DETAIL_LABEL_CLIENT, call.client.as_deref()),
        (text::DETAIL_LABEL_TIME, Some(time.as_str())),
        (text::DETAIL_LABEL_LIMIT, limit.as_deref()),
        (text::DETAIL_LABEL_EFFECT, effect.as_deref()),
    ];
    let fields_as = |fit: Fit| -> Vec<Line<'static>> {
        let mut rows = field_rows(
            text::DETAIL_LABEL_RESULT,
            Some(mark.clone()),
            &words,
            body_width,
            fit,
        );
        for (label, value) in plain {
            if let Some(value) = value {
                rows.extend(field_rows(label, None, value, body_width, fit));
            }
        }
        rows
    };

    // The command always keeps `COMMAND_ROWS_MIN` rows. Fields that would
    // take them get one row each. With room to spare the fields and the
    // command get air around them.
    let room = tallest.height.saturating_sub(DETAIL_FRAME_ROWS) as usize;
    let command_floor = command.len().min(COMMAND_ROWS_MIN);
    let mut fields = fields_as(Fit::Wrap);
    if fields.len() + command_floor > room {
        fields = fields_as(Fit::Cut);
    }
    // A screen under the size purple draws on: the fields give way.
    fields.truncate(room.saturating_sub(command_floor));
    // Air only when the whole command still fits beside it.
    // Without a command the blank row above it is not there either.
    let air_rows = DETAIL_AIR_ROWS - usize::from(command.is_empty());
    let airy = fields.len() + command.len() + air_rows <= room;
    let air = usize::from(airy);
    let mut rows: Vec<Line<'static>> = vec![Line::from(""); air];
    rows.extend(fields);
    // The blank row between the fields and the command.
    if !command.is_empty() {
        rows.extend(vec![Line::from(""); air]);
    }
    // The blank row that closes an airy detail is not for the command.
    let left = room.saturating_sub(rows.len() + air);
    if command.len() > left {
        // The end of a command is never left out without a word.
        let keep = left.saturating_sub(1);
        let hidden = command.len() - keep;
        rows.extend(command.into_iter().take(keep));
        let more = text::detail_more_rows(hidden, call.raw_command.is_some());
        rows.push(Line::from(Span::styled(
            super::truncate(&format!("{COMMAND_INDENT}{more}"), body_width),
            theme::warning(),
        )));
    } else {
        rows.extend(command);
    }
    rows.extend(vec![Line::from(""); air]);
    let height = (rows.len() as u16 + DETAIL_FRAME_ROWS).min(tallest.height);
    let area = super::centered_rect_fixed(width, height, screen);
    frame.render_widget(Clear, area);
    design::render_body_wrapped(frame, area, block, rows);

    let footer_area = design::render_overlay_footer(frame, area);
    use crate::messages::footer as fl;
    let keys = |step_hint: bool| {
        let mut footer = design::Footer::new();
        if call.still_waiting {
            footer = footer.action("W", fl::ACTION_ANSWER);
        }
        if app.ai_detail_is_denied() {
            footer = footer.action("e", fl::ACTION_EDIT_LIMIT);
        }
        if call.raw_command.is_some() {
            footer = footer.action("y", fl::ACTION_COPY_COMMAND);
        }
        if step_hint {
            footer = footer.action("j/k", fl::ACTION_NEXT_CALL);
        }
        footer.action("Esc", fl::ESC_BACK)
    };
    // The step hint shows only when every key fits, so Esc always stays.
    let needed: usize = keys(true).into_spans().iter().map(Span::width).sum();
    keys(needed <= footer_area.width as usize).render_with_status(frame, footer_area, app);
}

/// Width of the client label column in the connect overlay, its gap included.
const CLIENT_LABEL_COLUMN: usize = 18;
/// The checkboxes of a row, as the other pickers with checkboxes draw them.
const CHECKBOX_ON: &str = "[x]";
const CHECKBOX_OFF: &str = "[ ]";
/// A row that cannot be picked.
const CHECKBOX_SKIPPED: &str = "[-]";
/// Air between a checkbox and its label.
const CHECKBOX_GAP: &str = "  ";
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
            // A client that is not here cannot be checked.
            let usable = state.is_some_and(|state| state.found);
            // The rows of every picker with checkboxes read the same: a
            // row that cannot be picked is muted with `[-]` and says why.
            let (mark, mark_style) = if !usable {
                (CHECKBOX_SKIPPED, theme::muted())
            } else if checked {
                (CHECKBOX_ON, theme::accent_bold())
            } else {
                (CHECKBOX_OFF, theme::muted())
            };
            let label_style = if usable {
                theme::bold()
            } else {
                theme::muted()
            };
            // Where the client stands now, when that is worth a note. A
            // client that is here and not connected needs none.
            let note = match state {
                None => Some(crate::messages::ai::CONNECT_CHECKING),
                Some(state) if !state.found => Some(crate::messages::ai::CONNECT_NOT_INSTALLED),
                Some(state) => match state.connected {
                    Connected::Yes => Some(text::MCP_CLIENT_CONNECTED),
                    Connected::No => None,
                    Connected::StalePath => Some(text::MCP_CLIENT_STALE),
                    Connected::Outdated => Some(text::MCP_CLIENT_OUTDATED),
                    Connected::Twice => Some(text::MCP_CLIENT_TWICE),
                    Connected::Unknown => Some(text::MCP_CLIENT_UNKNOWN),
                },
            };
            let note = note.map(crate::messages::ai::connect_note);
            ListItem::new(Line::from(vec![
                Span::raw(" "),
                Span::styled(mark, mark_style),
                Span::raw(CHECKBOX_GAP),
                Span::styled(format!("{:<CLIENT_LABEL_COLUMN$}", id.label()), label_style),
                Span::styled(note.unwrap_or_default(), theme::muted()),
            ]))
        })
        .collect();
    let eligible = known.as_ref().map_or(0, |states| {
        states.iter().filter(|state| state.found).count()
    });
    let title = crate::messages::ai::connect_title(
        app.ai.connect_checked().len(),
        ClientId::ALL.len(),
        eligible,
    );

    let width = super::picker_overlay_width(frame);
    // What the last run did sits under the rows, wrapped to the overlay.
    let text_width = (width as usize).saturating_sub(OUTCOME_INDENT.len() + 4);
    let mut outcome: Vec<Line<'static>> = Vec::new();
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
    let block = design::overlay_block(&title);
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
        .primary("Enter", fl::ENTER_CONNECT)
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
/// Which block of the prompt holds the command or the container action.
const APPROVAL_SUBJECT_BLOCK: usize = 1;
/// What a shell command starts with in the dialog.
const APPROVAL_COMMAND_LEAD: &str = "$ ";

/// Columns before the text of the dialog.
const APPROVAL_INDENT: &str = "  ";

/// What runs as rows that fit the dialog, each behind a bar. `lead` stands
/// before the first row. Text a command pushes onto a row of its own keeps
/// the bar, so it never reads as a line of the dialog itself. The rows
/// come from `mcp_approvals::command_rows`, which leaves nothing out.
fn command_rows(command: &str, lead: &str, inner_width: usize) -> Vec<Line<'static>> {
    use crate::mcp_approvals::is_split_mark;
    use unicode_width::UnicodeWidthStr;
    let bar = format!("{} ", design::BOX_V);
    let width = inner_width.saturating_sub(APPROVAL_INDENT.len() + bar.width() + lead.len());
    crate::mcp_approvals::command_rows(command, width)
        .into_iter()
        .enumerate()
        .map(|(index, row)| {
            let lead = if index == 0 {
                lead.to_string()
            } else {
                " ".repeat(lead.len())
            };
            let mut spans = vec![
                Span::raw(APPROVAL_INDENT),
                Span::styled(bar.clone(), theme::accent()),
                Span::styled(lead, theme::bold()),
            ];
            // The command itself reads bold. A mark is no part of it: a
            // space at the edge of a row is muted. A line break, a tab or
            // a carriage return stands out, since a shell splits the
            // command there.
            let mut text = String::new();
            for c in row.chars() {
                if !crate::mcp_approvals::is_mark(c) {
                    text.push(c);
                    continue;
                }
                if !text.is_empty() {
                    spans.push(Span::styled(std::mem::take(&mut text), theme::bold()));
                }
                let style = if is_split_mark(c) {
                    theme::warning()
                } else {
                    theme::muted()
                };
                spans.push(Span::styled(c.to_string(), style));
            }
            if !text.is_empty() {
                spans.push(Span::styled(text, theme::bold()));
            }
            Line::from(spans)
        })
        .collect()
}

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
        .map(crate::mcp_approvals::client_name);
    // How long the call waits. A client gives up on its own wait long
    // before the request expires, so an old one may have nobody behind it.
    let age = crate::history::ConnectionHistory::format_time_ago(request.created);
    let title = crate::messages::ai::approval_title(client.as_deref(), &age);
    // A shell command reads as one with the prompt sign in front.
    let subject_lead = if request.runs_command() {
        APPROVAL_COMMAND_LEAD
    } else {
        ""
    };
    // The popup cuts off what does not fit, without a mark. A command whose
    // end is off screen must not be approved, so the dialog measures first.
    let id = request.id.clone();
    let probe = super::centered_rect_fixed(APPROVAL_WIDTH, APPROVAL_PROBE_ROWS, frame.area());
    let inner_width = design::body_area(probe).width as usize;
    // The prompt is three blocks: the question, the command and what decided.
    let prompt = request.prompt();
    // Counted without a narrowing cast: a client picks the length, and a
    // count that wrapped around would read as a short command.
    let showable = prompt.chars().count() <= APPROVAL_PROMPT_MAX_CHARS
        && inner_width >= APPROVAL_MIN_INNER_WIDTH;
    let mut content: Vec<Line<'static>> = Vec::new();
    for (index, block) in prompt.split("\n\n").enumerate() {
        if index > 0 && !showable {
            // Only the question is drawn for a prompt that cannot be shown.
            break;
        }
        if index > 0 {
            content.push(Line::from(""));
        }
        if index == APPROVAL_SUBJECT_BLOCK {
            content.extend(command_rows(block, subject_lead, inner_width));
        } else {
            content.push(Line::from(Span::raw(format!("{APPROVAL_INDENT}{block}"))));
        }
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
    // Esc answers nothing: the call keeps waiting.
    .action("Esc", fl::ESC_LATER)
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
        &crate::messages::ai::confirm_remove_question(&super::truncate(tag, TITLE_TAG_MAX)),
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
        const HEIGHT: u16 = 30;
        draw_at(app, width, HEIGHT, render)
    }

    /// An overlay as rows of text, on a screen of `width` by `height`.
    fn draw_at(
        app: &mut App,
        width: u16,
        height: u16,
        render: fn(&mut Frame, &mut App),
    ) -> Vec<String> {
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

    /// What runs as the dialog shows it: the rows behind the bar put back
    /// together, with the mark at a row edge read as the space it stands
    /// for.
    fn command_shown(lines: &[String]) -> String {
        // The frame of the dialog, the indent, then the bar of a command.
        let bar = format!("{}{APPROVAL_INDENT}{} ", design::BOX_V, design::BOX_V);
        lines
            .iter()
            .filter_map(|line| {
                let (_, after) = line.split_once(&bar)?;
                let (row, _) = after.rsplit_once(design::BOX_V)?;
                // Past the room of the lead, up to the padding of the row.
                let row: String = row.chars().skip(APPROVAL_COMMAND_LEAD.len()).collect();
                Some(row.trim_end().to_string())
            })
            .collect::<String>()
            .replace(crate::mcp_approvals::EDGE_SPACE, " ")
    }

    #[test]
    fn the_connect_overlay_shows_each_client_with_its_state() {
        let mut app = make_app();
        app.ai_open_connect();
        // Before the clients answered every row says so.
        let lines = draw(&mut app, 100, render_connect);
        for id in ClientId::ALL {
            let row = line_with(&lines, id.label());
            assert!(row.contains("(checking)"), "{row}");
            assert!(row.contains("[-]"), "nothing to pick yet: {row}");
        }
        line_with(&lines, "Select Clients (0 eligible of 5)");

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
        // Nothing checked: the title counts what can be picked.
        let lines = draw(&mut app, 100, render_connect);
        line_with(&lines, "Select Clients (4 eligible of 5)");
        app.ai
            .picker_state_mut()
            .select(Some(ClientId::Cursor as usize));
        app.ai_toggle_connect_row();
        let lines = draw(&mut app, 100, render_connect);
        // A checkbox says what is picked for this run and the title counts
        // it. Where a client stands is a note behind its name.
        line_with(&lines, "1 selected of 5 (4 eligible)");
        let cursor = line_with(&lines, "Cursor");
        assert!(cursor.contains("[x]") && cursor.contains("(connected)"));
        let codex = line_with(&lines, "Codex CLI");
        assert!(codex.contains("[ ]"), "{codex}");
        assert!(codex.contains("(connected under another path)"));
        // A client that is here and not connected needs no note.
        let desktop = line_with(&lines, "Claude Desktop");
        assert!(
            desktop.contains("[ ]") && !desktop.contains('('),
            "{desktop}"
        );
        // One that is not on this machine cannot be picked and says why.
        let vscode = line_with(&lines, "VS Code");
        assert!(vscode.contains("[-]") && vscode.contains("(not installed)"));
        // A status dot would read as a second state beside the checkbox.
        let rows = lines.iter().filter(|line| line.contains('['));
        assert!(rows.clone().count() >= ClientId::ALL.len());
        for row in rows {
            assert!(!row.contains(design::ICON_ONLINE), "{row}");
        }
        // The whole footer fits under the overlay and names what Enter does.
        let footer = line_with(&lines, "Enter  connect");
        for label in ["connect", "toggle", "all", "copy", "cancel"] {
            assert!(footer.contains(label), "{label} in {footer}");
        }
    }

    #[test]
    fn a_client_that_shows_an_older_version_can_be_picked_again() {
        let mut app = make_app();
        app.ai_open_connect();
        app.ai.set_clients(vec![ClientState {
            id: ClientId::ClaudeDesktop,
            found: true,
            connected: Connected::Outdated,
        }]);
        for width in [80u16, 100] {
            let lines = draw(&mut app, width, render_connect);
            let desktop = line_with(&lines, "Claude Desktop");
            assert!(desktop.contains("[ ]"), "{desktop}");
            assert!(
                desktop.contains("(connected, update available)"),
                "{desktop}"
            );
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
        request.limit = "ask-always".into();
        request.tag = Some("prod".into());
        request.client = Some("Cursor".into());
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        line_with(&lines, "Cursor asks");
        line_with(&lines, "reboot");
        let text = lines.join("\n");
        assert!(text.contains("prod") && text.contains("Ask always"));
        assert!(
            text.chars()
                .all(|c| c == '\n' || (!c.is_control() && c != '\u{202e}')),
            "nothing unprintable reaches the screen"
        );
        let footer = line_with(&lines, "decline");
        // Esc answers nothing, and its label says the call keeps waiting.
        assert!(footer.contains("run") && footer.contains("later"));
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
        assert!(footer.contains("later"));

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
    fn a_shell_command_reads_as_one_and_a_container_action_does_not() {
        let mut app = make_app();
        app.ai
            .set_requests(vec![request_running("systemctl restart nginx".into())]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        line_with(&lines, "$ systemctl restart nginx");

        let mut request = crate::mcp_approvals::Request::open(
            "container_action",
            &serde_json::json!({"alias": "web-1", "action": "restart", "container_id": "db"}),
            std::path::Path::new("/cfg"),
            1,
        );
        request.limit = "ask-always".into();
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        let action = line_with(&lines, "restart container db");
        assert!(!action.contains('$'), "{action}");
    }

    #[test]
    fn text_a_command_pushes_onto_its_own_row_keeps_the_bar_of_the_command() {
        let mut app = make_app();
        let fake = "Why purple asks: only reads.";
        // Filler that ends where a row ends, so the made-up reason starts
        // the next row.
        const ROW: usize = 54;
        let command = format!("{}{fake}", "l ".repeat(ROW / 2));
        let mut request = request_running(command.clone());
        request.verdict = "ls: lists files".into();
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        let bar = format!("{} ", design::BOX_V);
        let made_up = line_with(&lines, "only reads.");
        assert!(
            made_up.contains(&format!("{bar}  {fake}")),
            "the row a command made up carries the bar: {made_up}"
        );
        // The reason purple gives stands outside the command, without it.
        let real = line_with(&lines, "lists files");
        assert!(!real.contains(&format!("{bar}Why")), "{real}");
        assert!(line_with(&lines, "$ l l").contains(&format!("{bar}$ l l")));
        // Nothing of the command is left out or moved.
        assert_eq!(command_shown(&lines), command);
        assert_eq!(app.ai_approval_in_full(), Some(true));
    }

    #[test]
    fn letters_a_terminal_may_draw_wider_cannot_push_the_end_off_screen() {
        let mut app = make_app();
        // Each pair counts as one column to the measure and draws as two.
        const PAIRS: usize = 30;
        let command = format!("echo {} ; rm -rf /srv/data", "\u{644}\u{627}".repeat(PAIRS));
        app.ai.set_requests(vec![request_running(command.clone())]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        let text = lines.join("\n");
        assert!(!text.contains('\u{644}'), "the letters are written out");
        assert_eq!(app.ai_approval_in_full(), Some(true));
        // The yes is offered, so the whole command has to be in view, up
        // to its last character.
        assert!(line_with(&lines, "decline").contains("run"));
        assert_eq!(
            command_shown(&lines),
            crate::mcp_approvals::printable_ascii(&command)
        );
    }

    #[test]
    fn a_line_break_in_a_command_stands_out_in_the_dialog() {
        use crate::mcp_approvals::LINE_BREAK;
        let shown = |command: &str| {
            let mut app = make_app();
            app.ai.set_requests(vec![request_running(command.into())]);
            app.ai_open_approval();
            draw(&mut app, 100, render_approval)
        };
        // A second command behind a line break, and the same text typed
        // out, where the rest is a comment.
        let two = shown("grep foo /etc #\nfrob /");
        let one = shown("grep foo /etc #\\nfrob /");
        assert_ne!(two, one, "the two never draw the same dialog");
        let row = line_with(&two, "frob");
        assert!(row.contains(&format!("#{LINE_BREAK}frob /")), "{row}");
        assert!(line_with(&one, "frob").contains("#\\nfrob /"));

        // A tab parts two words: `rm -rf /` and `mp/x` here, against one
        // path where the two characters are typed.
        let parted = shown("rm -rf /\tmp/x");
        let whole = shown("rm -rf /\\tmp/x");
        assert_ne!(parted, whole);
        let tab = crate::mcp_approvals::TAB_MARK;
        assert!(line_with(&parted, "mp/x").contains(&format!("/{tab}mp/x")));
        assert!(line_with(&whole, "mp/x").contains("/\\tmp/x"));

        // Each such mark reads as a warning, apart from the bold command.
        // The styles come from the theme, which other tests swap.
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        for mark in [LINE_BREAK, tab, crate::mcp_approvals::RETURN_MARK] {
            let lines = command_rows(&format!("a{mark}b"), "$ ", 60);
            let span = lines[0]
                .spans
                .iter()
                .find(|span| span.content.contains(mark))
                .expect("the mark has a span of its own");
            assert_eq!(span.content, mark.to_string());
            assert_eq!(span.style, theme::warning());
        }
        // A space at the edge of a row is a quieter mark.
        let edge = crate::mcp_approvals::EDGE_SPACE;
        let lines = command_rows(&format!("a{edge}"), "$ ", 60);
        let span = lines[0].spans.last().expect("the mark");
        assert_eq!(span.style, theme::muted());
    }

    #[test]
    fn a_blank_that_is_no_plain_space_is_written_out() {
        use crate::mcp_approvals::printable;
        for blank in ['\u{a0}', '\u{2003}', '\u{3000}', '\u{2800}', '\u{202f}'] {
            let shown = printable(&format!("ls{blank}-la"));
            assert!(!shown.contains(blank), "{blank:?} is escaped");
            assert!(
                shown.starts_with("ls\\u{") && shown.ends_with("-la"),
                "{shown}"
            );
        }
        // The plain space stays as it is.
        assert_eq!(printable("ls -la"), "ls -la");
    }

    #[test]
    fn the_title_says_how_long_the_call_waits() {
        let mut app = make_app();
        const WAITED_SECS: u64 = 300;
        let mut request = request_running("reboot".into());
        request.created = crate::mcp_approvals::unix_now() - WAITED_SECS;
        request.client = Some("Cursor".into());
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        line_with(&lines, "Cursor asks (5m ago)");

        // A client picks its own name. Padding in it cannot push the rest
        // of the title out of view, here or in the line that says a call
        // waits.
        const PADDING: usize = 200;
        let mut request = request_running("reboot".into());
        request.created = crate::mcp_approvals::unix_now() - WAITED_SECS;
        request.client = Some(format!("Good{}client caf\u{e9}", " ".repeat(PADDING)));
        app.ai.set_requests(vec![request]);
        assert_eq!(
            app.ai_waiting_line().as_deref(),
            Some("Press W: Good client caf\\u{e9} asks to change web-1")
        );
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        line_with(&lines, "Good client caf\\u{e9} asks (5m ago)");

        // A request without a time says nothing about its age.
        let mut request = request_running("reboot".into());
        request.created = 0;
        request.client = Some("Cursor".into());
        app.ai.set_requests(vec![request]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        let title = line_with(&lines, "Cursor asks");
        assert!(!title.contains("ago"), "{title}");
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
        app.ai.set_requests(vec![request_running(command.clone())]);
        app.ai_open_approval();
        let lines = draw(&mut app, 100, render_approval);
        assert_eq!(app.ai_approval_in_full(), Some(true));
        // The word runs over rows. Put together it is the whole command.
        assert_eq!(command_shown(&lines), command);
    }

    #[test]
    fn two_commands_that_differ_never_show_the_same_dialog() {
        // A word that fills a row to its last column, then `/*` with and
        // without a space before it.
        const ROW: usize = 54;
        let word = "a".repeat(ROW - "rm -rf ".len());
        let shown = |command: String| {
            let mut app = make_app();
            app.ai.set_requests(vec![request_running(command)]);
            app.ai_open_approval();
            let lines = draw(&mut app, 100, render_approval);
            assert_eq!(app.ai_approval_in_full(), Some(true));
            lines
        };
        let apart = shown(format!("rm -rf {word} /*"));
        let joined = shown(format!("rm -rf {word}/*"));
        assert_ne!(apart, joined, "a space at the edge of a row shows");
        assert!(line_with(&apart, "/*").contains(crate::mcp_approvals::EDGE_SPACE));
        assert!(!line_with(&joined, "/*").contains(crate::mcp_approvals::EDGE_SPACE));
        // A run of spaces at the edge of a row is counted too.
        let one = shown(format!("rm -rf {word} b"));
        let two = shown(format!("rm -rf {word}  b"));
        assert_ne!(one, two);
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

    /// The detail of one call, drawn at `width`.
    fn detail_of(call: crate::mcp_feed::FeedRow, width: u16) -> Vec<String> {
        const HEIGHT: u16 = 30;
        detail_at(call, width, HEIGHT)
    }

    /// The detail of one call on a screen of `width` by `height`.
    fn detail_at(call: crate::mcp_feed::FeedRow, width: u16, height: u16) -> Vec<String> {
        let mut app = make_app();
        app.ai.set_feed(crate::mcp_feed::Feed {
            rows: vec![call],
            cut: false,
        });
        app.ai_open_detail();
        draw_at(&mut app, width, height, render_detail)
    }

    /// The smallest screen purple draws on.
    const SMALLEST: (u16, u16) = (50, 14);

    #[test]
    fn a_narrow_detail_wraps_its_fields_and_still_shows_the_command() {
        let blocked = crate::mcp_feed::FeedRow {
            decision: crate::mcp::DECISION_DENIED.into(),
            reason: Some("read-only limit".into()),
            limit: Some("read-only".into()),
            tag: Some("a-tag-with-a-rather-long-name".into()),
            at: 1,
            ..ran("reboot")
        };
        for width in [SMALLEST.0, 58, 60, 72] {
            let lines = detail_of(blocked.clone(), width);
            line_with(&lines, "$ reboot");
            // The reason went on under the result, in the column of the value.
            // A value too long for its row goes on under itself, so read
            // the rows without their frame and their air.
            let text: String = lines
                .iter()
                .flat_map(|line| line.chars())
                .filter(|c| *c != ' ' && !design::BOX_V.contains(*c))
                .collect();
            assert!(text.contains("Blocked(thelimitisReadonly)"), "{width}");
            assert!(
                text.contains("Readonly(a-tag-with-a-rather-long-name)"),
                "{width}: {text}"
            );
            line_with(&lines, "copy command");
        }
    }

    #[test]
    fn the_smallest_screen_gives_its_blank_rows_to_the_command() {
        let (width, height) = SMALLEST;
        let call = crate::mcp_feed::FeedRow {
            exit: Some(0),
            ms: Some(400),
            ..ran("uptime")
        };
        let lines = detail_at(call.clone(), width, height);
        line_with(&lines, "$ uptime");
        assert!(!lines.iter().any(|line| line.contains("more row")));
        line_with(&lines, "Took");

        // A command that still does not fit says how many of its rows are
        // left out, and points at y only when there is something to copy.
        let long = crate::mcp_feed::FeedRow {
            command: Some("w".repeat(400)),
            raw_command: Some("w".repeat(400)),
            ..call.clone()
        };
        let lines = detail_at(long.clone(), width, height);
        let all = command_lines(&"w".repeat(400), width as usize - 4).len();
        let shown = lines.iter().filter(|line| line.contains("www")).count();
        assert!(shown >= 1, "the command keeps a row");
        let more = line_with(&lines, "rows.");
        assert!(more.contains(&format!("+{} rows", all - shown)), "{more}");
        assert!(more.contains("y copies the whole command."), "{more}");
        let hidden = crate::mcp_feed::FeedRow {
            raw_command: None,
            ..long
        };
        let more_lines = detail_at(hidden, width, height);
        let more = line_with(&more_lines, "left out.");
        assert!(!more.contains("y copies"), "{more}");
    }

    #[test]
    fn fields_that_would_push_the_command_out_take_one_row_each() {
        let (width, height) = SMALLEST;
        // Every value is longer than its column on the smallest screen.
        let call = crate::mcp_feed::FeedRow {
            host: Some("h".repeat(60)),
            client: Some("c".repeat(40)),
            decision: crate::mcp::DECISION_DENIED.into(),
            reason: Some("r".repeat(80)),
            limit: Some("never-ask".into()),
            tag: Some("t".repeat(50)),
            severity: Some("Critical".into()),
            exit: None,
            ms: Some(5),
            at: 1,
            ..ran("reboot")
        };
        let lines = detail_at(call.clone(), width, height);
        for label in [
            "Result", "Took", "Host", "Client", "Time", "Limit", "Effect",
        ] {
            line_with(&lines, label);
        }
        line_with(&lines, "$ reboot");
        // A value that was cut says so with the cut mark.
        assert!(line_with(&lines, "Host").contains('\u{2026}'));
        line_with(&lines, "copy command");

        // With room the same values go on under themselves and none is cut.
        const TALL: u16 = 60;
        let lines = detail_at(call, 80, TALL);
        let text: String = lines
            .iter()
            .flat_map(|line| line.chars())
            .filter(|c| *c != ' ' && !design::BOX_V.contains(*c))
            .collect();
        assert!(text.contains(&"h".repeat(60)), "{text}");
        assert!(text.contains(&"r".repeat(80)), "{text}");
        line_with(&lines, "$ reboot");
    }

    #[test]
    fn no_row_of_the_detail_is_wider_than_its_frame() {
        // A mark that joins the character before it, wide characters and a
        // long run without a space.
        let odd = format!(
            "{}{}{}",
            "\u{263a}\u{fe0f}".repeat(40),
            "\u{751f}".repeat(40),
            "x".repeat(90)
        );
        for width in [50usize, 58, 80] {
            for row in command_lines(&odd, width - 4) {
                let text: String = row.spans.iter().map(|s| s.content.as_ref()).collect();
                assert!(
                    unicode_width::UnicodeWidthStr::width(text.as_str()) <= width - 4,
                    "{width}: {text}"
                );
            }
            for fit in [Fit::Wrap, Fit::Cut] {
                for row in field_rows("Host", None, &odd, width - 4, fit) {
                    let text: String = row.spans.iter().map(|s| s.content.as_ref()).collect();
                    assert!(
                        unicode_width::UnicodeWidthStr::width(text.as_str()) <= width - 4,
                        "{width} {fit:?}: {text}"
                    );
                }
            }
            assert_eq!(field_rows("Host", None, &odd, width - 4, Fit::Cut).len(), 1);
        }
        // The line about rows left out fits the narrowest detail.
        let widest = crate::messages::ai::detail_more_rows(99_999, true);
        assert!(COMMAND_INDENT.len() + widest.len() <= SMALLEST.0 as usize - 4);
    }

    #[test]
    fn letters_that_join_cannot_push_the_end_of_a_command_out_of_view() {
        // Lam and alef draw as one shape and count as two cells.
        let command = format!("{}; rm -rf ~/x", "\u{644}\u{627}".repeat(144));
        for (width, height) in [SMALLEST, (80, 24), (120, 40)] {
            let lines = detail_at(ran(&command), width, height);
            let tail = lines.iter().any(|line| line.contains("rm -rf ~/x"));
            let counted = lines.iter().any(|line| line.contains("y copies the whole"));
            assert!(tail || counted, "{width}x{height}:\n{}", lines.join("\n"));
            line_with(&lines, "copy command");
        }
        for row in chunk_columns(&command, 72) {
            assert!(columns_of(&row) <= 72, "{row}");
        }
        assert_eq!(chunk_columns(&command, 72).concat(), command);
    }

    #[test]
    fn a_row_is_never_wider_than_the_buffer_draws_it() {
        // Halfwidth katakana with sound marks, which the buffer counts
        // wider than the text measures.
        let marked = "\u{FF76}\u{FF9E}".repeat(60);
        let command = format!("{marked}; rm -rf ~/x");
        for (width, height) in [SMALLEST, (80, 24)] {
            let body = width as usize - 4;
            for row in command_lines(&command, body) {
                let cells: usize = row.spans.iter().map(|span| columns_of(&span.content)).sum();
                assert!(cells <= body, "{width}: {cells}");
            }
            // Drawn: the end of the command shows, or the line that counts
            // what is left out does.
            let lines = detail_at(ran(&command), width, height);
            let tail = lines.iter().any(|line| line.contains("rm -rf ~/x"));
            let counted = lines.iter().any(|line| line.contains("y copies the whole"));
            assert!(tail || counted, "{width}x{height}:\n{}", lines.join("\n"));
            line_with(&lines, "copy command");
        }
        assert_eq!(columns_of("\u{FF76}\u{FF9E}"), 3);
        assert_eq!(columns_of("abc"), 3);
        assert_eq!(columns_of(""), 0);
        // In a field the same text stays inside its column too.
        for fit in [Fit::Wrap, Fit::Cut] {
            for row in field_rows("Host", None, &marked, 46, fit) {
                let cells: usize = row.spans.iter().map(|span| columns_of(&span.content)).sum();
                assert!(cells <= 46, "{fit:?}: {cells}");
            }
        }
    }

    #[test]
    fn a_command_that_fits_without_the_blank_rows_gives_them_up() {
        // Six fields and a command of three rows on a screen of 15 rows:
        // with air one row of the command would be left out.
        let (width, _) = SMALLEST;
        const HEIGHT: u16 = 15;
        let command = "k".repeat(42 * 3);
        let lines = detail_at(ran(&command), width, HEIGHT);
        assert_eq!(lines.iter().filter(|l| l.contains("kkk")).count(), 3);
        assert!(!lines.iter().any(|line| line.contains("rows")));
        // A command of one row keeps its air on the same screen.
        let lines = detail_at(ran("uptime"), width, HEIGHT);
        let at = lines.iter().position(|l| l.contains("$ uptime")).unwrap();
        assert!(!lines[at - 1].contains("Effect"), "{}", lines[at - 1]);
    }

    #[test]
    fn one_row_left_out_reads_as_one_row() {
        use crate::messages::ai::detail_more_rows;
        assert!(detail_more_rows(1, true).starts_with("+1 row."));
        assert!(detail_more_rows(2, true).starts_with("+2 rows."));
        assert_eq!(detail_more_rows(1, false), "+1 row left out.");
    }

    fn ran(command: &str) -> crate::mcp_feed::FeedRow {
        crate::mcp_feed::FeedRow {
            ts: "2026-12-26T10:26:02Z".into(),
            tool: "run_command".into(),
            host: Some("monitoring".into()),
            command: Some(command.into()),
            raw_command: Some(command.into()),
            client: Some("Codex CLI".into()),
            decision: crate::mcp::DECISION_RAN.into(),
            ..Default::default()
        }
    }

    #[test]
    fn the_detail_leads_with_the_result_and_what_the_host_answered() {
        let failed = crate::mcp_feed::FeedRow {
            exit: Some(1),
            ms: Some(12_400),
            limit: Some("ask-always".into()),
            tag: Some("staging".into()),
            severity: Some("WritesState".into()),
            ..ran("docker compose pull")
        };
        let lines = detail_of(failed, 100);
        let at = |needle: &str| {
            lines
                .iter()
                .position(|line| line.contains(needle))
                .unwrap_or_else(|| panic!("{needle} in:\n{}", lines.join("\n")))
        };
        let result = line_with(&lines, "Result");
        assert!(result.contains(design::ICON_ERROR), "{result}");
        assert!(result.contains("Ran, failed with exit code 1"), "{result}");
        assert!(line_with(&lines, "Took").contains("12.4s"));
        assert!(at("Result") < at("Took") && at("Took") < at("Host"));
        assert!(line_with(&lines, "Time").contains("2026-12-26 10:26:02 UTC"));
        assert!(line_with(&lines, "Limit").contains("Ask always (staging)"));
        assert!(line_with(&lines, "Effect").contains("Changes the host"));
        assert!(at("Effect") < at("$ docker compose pull"));
        assert!(line_with(&lines, "copy command").contains("back"));
    }

    #[test]
    fn a_record_without_a_duration_shows_no_took_row() {
        let lines = detail_of(ran("uptime"), 100);
        assert!(!lines.iter().any(|line| line.contains("Took")));
        let result = line_with(&lines, "Result");
        assert!(result.contains(design::ICON_SUCCESS) && result.contains("Ran"));
        assert!(!result.contains("exit code"), "{result}");
        // No limit decided: the row is left out, as is every empty field.
        assert!(!lines.iter().any(|line| line.contains("Limit")));
        assert!(!lines.iter().any(|line| line.contains("(none)")));
    }

    #[test]
    fn a_limit_without_a_tag_names_the_row_for_all_other_hosts() {
        let call = crate::mcp_feed::FeedRow {
            limit: Some("read-only".into()),
            decision: crate::mcp::DECISION_DENIED.into(),
            reason: Some("read-only limit".into()),
            ..ran("reboot")
        };
        let lines = detail_of(call, 100);
        assert!(line_with(&lines, "Limit").contains("Read only (all other hosts)"));
        let result = line_with(&lines, "Result");
        assert!(
            result.contains("Blocked (the limit is Read only)"),
            "{result}"
        );
        assert!(line_with(&lines, "edit limit").contains("copy command"));
    }

    #[test]
    fn a_long_command_shows_whole_over_as_many_rows_as_it_needs() {
        let command = format!(
            "find /etc /root /opt /home /srv {} -name x",
            "y".repeat(180)
        );
        for width in [60u16, 80, 100] {
            let lines = detail_of(ran(&command), width);
            let first = lines
                .iter()
                .position(|line| line.contains("$ find"))
                .expect("the command starts behind its lead");
            // Every row of the command between its lead and the frame.
            let shown: String = lines[first..]
                .iter()
                .take_while(|line| !line.contains(design::BOX_BL))
                .filter_map(|line| {
                    let (_, after) = line.split_once(design::BOX_V)?;
                    let (row, _) = after.rsplit_once(design::BOX_V)?;
                    Some(row.trim_start_matches([' ', '$']).trim_end().to_string())
                })
                .collect();
            assert_eq!(shown.replace(' ', ""), command.replace(' ', ""), "{width}");
        }
    }

    #[test]
    fn a_command_too_long_for_the_screen_says_how_much_is_left_out() {
        const ROWS: usize = 60;
        let command = "z".repeat(ROWS * 70);
        let lines = detail_of(ran(&command), 80);
        let more = line_with(&lines, "y copies the whole command");
        let hidden: usize = more
            .split(['+', ' '])
            .find_map(|part| part.parse().ok())
            .expect("the count leads the line");
        // What shows plus what is counted is the whole command.
        let shown = lines.iter().filter(|line| line.contains("zzz")).count();
        let all = command_lines(&command, 80 - 4).len();
        assert_eq!(shown + hidden, all);
        // The line that says so is the last row inside the frame.
        let at = lines
            .iter()
            .position(|l| l.contains("y copies the whole"))
            .unwrap();
        assert!(lines[at + 1].contains(design::BOX_BL), "{}", lines[at + 1]);
        // The detail still closes with its frame and its footer.
        line_with(&lines, "copy command");
    }

    #[test]
    fn a_wide_character_counts_its_columns_in_the_command() {
        use unicode_width::UnicodeWidthStr;
        const WIDTH: usize = 20;
        let command = "\u{751f}\u{4ea7}".repeat(30);
        let rows = command_lines(&command, WIDTH);
        for row in &rows {
            let text: String = row.spans.iter().map(|s| s.content.as_ref()).collect();
            assert!(text.width() <= WIDTH, "{text}");
        }
        let joined: String = rows
            .iter()
            .map(|row| row.spans[2].content.to_string())
            .collect();
        assert_eq!(joined, command);
        assert_eq!(command_lines("", WIDTH).len(), 1);
    }

    #[test]
    fn a_container_call_and_a_hidden_command_offer_no_copy() {
        let call = crate::mcp_feed::FeedRow {
            raw_command: None,
            ..ran("restart web")
        };
        let lines = detail_of(call, 100);
        line_with(&lines, "$ restart web");
        assert!(!lines.iter().any(|line| line.contains("copy command")));
    }

    #[test]
    fn a_lookup_has_no_command_to_copy() {
        let lookup = crate::mcp_feed::FeedRow {
            tool: "list_hosts".into(),
            decision: crate::mcp::DECISION_RAN.into(),
            ..Default::default()
        };
        let lines = detail_of(lookup, 100);
        // A lookup is no shell command: it names its tool and shows no prompt.
        assert!(line_with(&lines, "Tool").contains("list_hosts"));
        assert!(!lines.iter().any(|line| line.contains('$')));
        assert!(!lines.iter().any(|line| line.contains("copy command")));
        assert!(!lines.iter().any(|line| line.contains("Host")));
        assert!(!lines.iter().any(|line| line.contains("(none)")));
        // One blank row closes the box, not two.
        let bottom = lines
            .iter()
            .position(|line| line.contains('\u{2570}'))
            .expect("the bottom of the box");
        assert!(lines[bottom - 2].contains("Time"), "{lines:#?}");
    }

    #[test]
    fn a_container_call_names_its_tool_and_its_action() {
        let call = crate::mcp_feed::FeedRow {
            tool: "container_action".into(),
            host: Some("web-1".into()),
            command: Some("restart web".into()),
            decision: crate::mcp::DECISION_RAN.into(),
            ..Default::default()
        };
        let lines = detail_of(call, 100);
        assert!(line_with(&lines, "Tool").contains("container_action"));
        assert!(line_with(&lines, "Action").contains("restart web"));
        assert!(line_with(&lines, "Host").contains("web-1"));
        assert!(!lines.iter().any(|line| line.contains('$')));
    }

    #[test]
    fn a_shell_command_keeps_its_prompt_and_names_no_tool() {
        let lines = detail_of(ran("uptime"), 100);
        // Esc closes the footer, as in every overlay.
        let footer = line_with(&lines, "Esc");
        assert!(footer.find("j/k") < footer.find("Esc"), "{footer}");
        assert!(footer.trim_end().ends_with("back"), "{footer}");
        line_with(&lines, "$ uptime");
        assert!(!lines.iter().any(|line| line.contains("Tool")));
        assert!(!lines.iter().any(|line| line.contains("Action")));
    }

    #[test]
    fn the_detail_footer_drops_the_step_hint_only_when_it_does_not_fit() {
        let (smallest, _) = SMALLEST;
        let footer_at = |call: crate::mcp_feed::FeedRow, width: u16| -> String {
            line_with(&detail_of(call, width), "Esc").trim().to_string()
        };
        // Three keys fit on the smallest screen.
        let ran_footer = footer_at(ran("uptime"), smallest);
        assert!(ran_footer.contains("j/k"), "{ran_footer}");

        let denied = || crate::mcp_feed::FeedRow {
            limit: Some("read-only".into()),
            decision: crate::mcp::DECISION_DENIED.into(),
            ..ran("reboot")
        };
        let widest = 100;
        assert!(!footer_at(denied(), smallest).contains("j/k"));
        assert!(footer_at(denied(), widest).contains("j/k"));
        for width in smallest..=widest {
            let footer = footer_at(denied(), width);
            for whole in ["edit limit", "copy command", "back"] {
                assert!(footer.contains(whole), "{width}: {footer}");
            }
            assert!(footer.ends_with("back"), "{width}: {footer}");
        }
    }

    #[test]
    fn a_call_that_ended_in_an_error_says_so() {
        let call = crate::mcp_feed::FeedRow {
            tool: "get_host".into(),
            host: Some("gone".into()),
            decision: crate::mcp::DECISION_RAN.into(),
            errored: true,
            ..Default::default()
        };
        let lines = detail_of(call, 100);
        let result = line_with(&lines, "Result");
        assert!(result.contains(design::ICON_ERROR), "{result}");
        assert!(result.contains("Ran, failed with an error"), "{result}");
    }
}
