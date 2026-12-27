//! AI tab: what the AI clients did, one call per row, newest first.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, Paragraph};

pub(super) mod activity;

use crate::app::App;
use crate::ui::host_list::top_bar_spans_for;
use crate::ui::{design, theme};

const TOP_BAR_HEIGHT: u16 = 3;
pub fn render(frame: &mut Frame, app: &mut App) {
    let search_active = app.search.query().is_some();
    let warning_h = u16::from(app.ai.unreadable());
    // Nothing set up yet: no client connected, no tag given a limit and no
    // call made. One card says how to start. While the clients are still
    // being asked the list shows, so the page does not flip once the answer
    // is in.
    let nothing_connected = app.ai.clients().is_some() && app.ai.connected_clients().is_empty();
    let empty = nothing_connected
        && app.ai.policy().tags.is_empty()
        && app.ai.feed().rows.is_empty()
        && !search_active
        && !app.ai.unreadable()
        // A pause shows in the title of the list, so a paused page keeps it.
        && !app.ai.policy().paused;
    let waiting = app.ai_waiting_line();
    let [
        top_bar_area,
        warning_area,
        waiting_area,
        body_area,
        search_bar_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(TOP_BAR_HEIGHT),
        Constraint::Length(warning_h),
        Constraint::Length(u16::from(waiting.is_some())),
        Constraint::Min(0),
        Constraint::Length(u16::from(search_active)),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    render_top_bar(frame, app, top_bar_area);
    if app.ai.unreadable() {
        render_warning(frame, warning_area);
    }
    if let Some(text) = &waiting {
        render_waiting(frame, app, waiting_area, text);
    }

    let shown = app.ai_page_rows().len();
    let selected = app.ai.activity_state().selected();
    let clamped = match selected {
        _ if shown == 0 => None,
        Some(index) if index < shown => Some(index),
        _ => Some(0),
    };
    if clamped != selected {
        app.ai.activity_state_mut().select(clamped);
    }

    if search_active {
        render_search_bar(frame, app, search_bar_area, shown);
    }
    if empty {
        render_empty(frame, app, body_area);
    } else {
        render_list(frame, app, body_area);
    }
    render_footer(frame, footer_area, app);
}

fn render_top_bar(frame: &mut Frame, app: &App, area: Rect) {
    let block = design::main_block_line(Line::default());
    let inner = block.inner(area);
    frame.render_widget(block, area);
    // One column in from the rounded border, as on the other tabs.
    let content_area = Rect::new(
        inner.x.saturating_add(1),
        inner.y,
        inner.width.saturating_sub(1),
        1,
    );
    let line = Line::from(top_bar_spans_for(app, content_area.width));
    frame.render_widget(Paragraph::new(line), content_area);
}

/// The connected clients as spans that fit `width` columns. Clients that
/// do not fit are counted in a closing `+N`.
fn client_spans(connected: &[crate::mcp_install::ClientId], width: usize) -> Vec<Span<'static>> {
    let mut spans: Vec<Span<'static>> = Vec::new();
    let mut used = 0;
    for (index, id) in connected.iter().enumerate() {
        let gap = if index > 0 { CLIENT_GAP } else { "" };
        let entry = format!(" {}", id.label());
        let left = connected.len() - index - 1;
        // Room the `+N` needs when more clients follow.
        let more = if left > 0 {
            crate::messages::ai::clients_more(left).chars().count() + CLIENT_GAP.len()
        } else {
            0
        };
        // The dot takes one column.
        let cost = gap.len() + 1 + entry.chars().count();
        if used + cost + more > width {
            if index > 0 {
                spans.push(Span::raw(CLIENT_GAP));
                spans.push(Span::styled(
                    crate::messages::ai::clients_more(left + 1),
                    theme::muted(),
                ));
                return spans;
            }
            // Not even the first name fits: say how many there are.
            let count = crate::messages::ai::clients_count(connected.len());
            if count.chars().count() <= width {
                spans.push(Span::styled(count, theme::muted()));
            }
            return spans;
        }
        spans.push(Span::raw(gap));
        spans.push(Span::styled(design::ICON_ONLINE, theme::online_dot()));
        spans.push(Span::raw(entry));
        used += cost;
    }
    spans
}

/// Air between two clients in the title of the list.
const CLIENT_GAP: &str = "   ";
/// Columns of the title row the clients cannot use: the two corners and the
/// pad that closes the title.
const TITLE_FRAME_COLUMNS: usize = 3;

/// The title of the list: what it counts, whether the AI is paused and the
/// clients that are connected, cut to fit `width` columns.
fn title_line(app: &App, shown: usize, width: u16) -> Line<'static> {
    use crate::messages::ai;
    let connected = app.ai.connected_clients();
    let separator = || Span::styled(format!(" {} ", design::BOX_H), theme::muted());
    let budget = (width as usize).saturating_sub(TITLE_FRAME_COLUMNS);
    // Before the clients, so a narrow screen cuts the clients first.
    let pause = if app.ai.policy().paused {
        vec![
            separator(),
            Span::styled(
                format!("{} {}", design::ICON_PAUSED, ai::CLIENTS_PAUSED),
                theme::warning(),
            ),
        ]
    } else {
        Vec::new()
    };
    let pause_columns: usize = pause.iter().map(Span::width).sum();
    // The longest name that leaves room for the pause mark. The last one is
    // used when nothing fits.
    let mut names = list_titles(app, shown);
    let shortest = names.pop().unwrap_or_default();
    let name = names
        .into_iter()
        .find(|name| 1 + Span::raw(name.as_str()).width() + pause_columns <= budget)
        .unwrap_or(shortest);
    let mut title = vec![Span::raw(" "), Span::styled(name, theme::bold())];
    title.extend(pause);
    let used: usize = title.iter().map(Span::width).sum();
    // The clients make room for the update badge when it fits beside the
    // name and the pause mark. When it does not, it is not drawn.
    let badge = badge_reserve(app);
    let reserve = if badge > 0 && used + badge < budget {
        badge + 1
    } else {
        0
    };
    let room = budget.saturating_sub(used + separator().width() + reserve);
    let clients = match app.ai.clients() {
        None => fitting(ai::CLIENTS_CHECKING, room),
        Some(_) if connected.is_empty() => fitting(ai::CLIENTS_NONE, room),
        Some(_) => client_spans(&connected, room),
    };
    if !clients.is_empty() {
        title.push(separator());
        title.extend(clients);
    }
    title.push(Span::raw(" "));
    Line::from(title)
}

/// A muted word about the clients, or nothing when it does not fit.
fn fitting(text: &'static str, room: usize) -> Vec<Span<'static>> {
    if text.chars().count() > room {
        return Vec::new();
    }
    vec![Span::styled(text, theme::muted())]
}

/// Columns of the update badge in its short form, or 0 without an update.
fn badge_reserve(app: &App) -> usize {
    use unicode_width::UnicodeWidthStr;
    app.update.available().map_or(0, |version| {
        crate::ui::host_list::build_update_label(version, None, app.update.hint(), 0).width()
    })
}

/// The update badge in the room the title leaves. The title carries the
/// state of the page, so the badge stays away when it would cover it.
fn with_badge_beside(
    block: ratatui::widgets::Block<'static>,
    app: &App,
    width: u16,
    title: &Line<'_>,
) -> ratatui::widgets::Block<'static> {
    use unicode_width::UnicodeWidthStr;
    let Some(version) = app.update.available() else {
        return block;
    };
    let free = (width as usize).saturating_sub(title.width());
    let label = crate::ui::host_list::build_update_label(
        version,
        app.update.headline(),
        app.update.hint(),
        u16::try_from(free).unwrap_or(u16::MAX),
    );
    if label.width() + BADGE_FRAME_COLUMNS > free {
        return block;
    }
    block.title_top(Line::from(Span::styled(label, theme::update_badge())).right_aligned())
}

/// Columns beside the title the badge cannot use: the two corners and one
/// piece of border between the title and the badge.
const BADGE_FRAME_COLUMNS: usize = 3;

fn render_warning(frame: &mut Frame, area: Rect) {
    let line = Line::from(vec![
        Span::raw(" "),
        Span::styled(design::ICON_WARNING, theme::error()),
        Span::raw(" "),
        Span::styled(crate::messages::ai::POLICY_UNREADABLE, theme::error()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

/// The line above the list while a call waits for a yes or no. It stays
/// when the toast is gone, so a call put off with Esc is not forgotten.
fn render_waiting(frame: &mut Frame, app: &App, area: Rect, text: &str) {
    let (glyph, style) = design::ai_decision_style(crate::mcp::DECISION_WAITING);
    let mut spans = vec![
        Span::raw(" "),
        Span::styled(glyph, style),
        Span::raw(" "),
        Span::styled(text.to_string(), style),
    ];
    let behind = app.ai.requests().len().saturating_sub(1);
    if behind > 0 {
        spans.push(Span::styled(
            format!(" {}", crate::messages::ai::approval_more(behind)),
            theme::muted(),
        ));
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn render_search_bar(frame: &mut Frame, app: &App, area: Rect, visible: usize) {
    let query = app.search.query().unwrap_or("");
    let match_info = if query.is_empty() {
        String::new()
    } else {
        format!(" ({} of {})", visible, app.ai.feed().rows.len())
    };
    let line = Line::from(vec![
        Span::styled(" / ", theme::brand_badge()),
        Span::raw(" "),
        Span::raw(query.to_string()),
        Span::styled("_", theme::accent()),
        Span::styled(match_info, theme::muted()),
    ]);
    frame.render_widget(Paragraph::new(line), area);
}

fn render_empty(frame: &mut Frame, app: &App, area: Rect) {
    let title = title_line(app, 0, area.width);
    let block = with_badge_beside(
        design::main_block_line(title.clone()),
        app,
        area.width,
        &title,
    );
    frame.render_widget(block, area);
    let hints = [("c", crate::messages::ai::TAB_EMPTY_AI_HINT_CONNECT)];
    let empty = design::TabEmpty {
        card_title: "AI",
        headline: crate::messages::ai::TAB_EMPTY_AI_HEADLINE,
        explainer: crate::messages::ai::TAB_EMPTY_AI_EXPLAINER,
        hints: &hints,
    };
    design::render_tab_empty(frame, area, &empty);
}

/// The title of the list from long to short: the counts of the last day or
/// what the problems filter shows, then the same without the details. The last one is the shortest.
fn list_titles(app: &App, shown: usize) -> Vec<String> {
    use crate::messages::ai;
    if app.ai.problems_only() {
        return vec![
            ai::activity_problems_title(shown, app.ai.feed().rows.len()),
            ai::ACTIVITY_PROBLEMS_SHORT.to_string(),
        ];
    }
    let counts = app.ai_recent_counts();
    vec![
        ai::activity_page_title(counts.calls, counts.blocked, counts.failed, counts.at_least),
        ai::activity_page_title(counts.calls, 0, 0, counts.at_least),
        ai::ACTIVITY_TITLE_SHORT.to_string(),
    ]
}

/// What the list says when it has no call to show.
fn empty_lines(app: &App) -> Vec<Line<'static>> {
    use crate::messages::ai;
    let muted = |text: &'static str| Line::from(Span::styled(text, theme::muted()));
    if app.search.query().is_some_and(|query| !query.is_empty()) {
        return vec![muted(ai::ACTIVITY_NO_MATCH)];
    }
    if app.ai.problems_only() {
        return vec![muted(ai::ACTIVITY_NO_PROBLEMS)];
    }
    let mut lines = vec![muted(ai::ACTIVITY_EMPTY), Line::default()];
    lines.extend(ai::ACTIVITY_EXAMPLES.map(|example| Line::from(Span::raw(example))));
    lines
}

fn render_list(frame: &mut Frame, app: &mut App, area: Rect) {
    let calls = app.ai_page_rows();
    let title = title_line(app, calls.len(), area.width);
    let mut block = if app.search.query().is_some() {
        design::search_block_line(title.clone())
    } else {
        design::main_block_line(title.clone())
    };
    block = block.title_bottom(
        Line::from(Span::styled(
            format!(" {} ", crate::messages::ai::ACTIVITY_NEWEST_FIRST),
            theme::muted(),
        ))
        .right_aligned(),
    );
    block = with_badge_beside(block, app, area.width, &title);
    let block_inner = block.inner(area);
    frame.render_widget(block, area);

    // One column in on each side, as on the other overviews.
    let inner = Rect {
        x: block_inner.x.saturating_add(1),
        y: block_inner.y,
        width: block_inner.width.saturating_sub(2),
        height: block_inner.height,
    };
    if calls.is_empty() {
        // The invitation is prose, so it wraps.
        let body = Paragraph::new(empty_lines(app)).wrap(ratatui::widgets::Wrap { trim: true });
        return frame.render_widget(body, inner);
    }
    let [header_area, underline_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);

    // The mark of the selected row takes the first column.
    let mark = unicode_width::UnicodeWidthStr::width(design::HOST_HIGHLIGHT);
    let width = (inner.width as usize).saturating_sub(mark);
    let columns = activity::columns(width, activity::longest_alias(&calls));
    let mut header = activity::header_line(columns);
    header.spans.insert(0, Span::raw(" "));
    frame.render_widget(Paragraph::new(header), header_area);
    frame.render_widget(
        Paragraph::new(Span::styled(
            design::BOX_H.repeat(underline_area.width as usize),
            theme::muted(),
        )),
        underline_area,
    );
    let items: Vec<ListItem> = calls
        .iter()
        .map(|call| ListItem::new(activity::call_line(call, columns)))
        .collect();
    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::HOST_HIGHLIGHT);
    frame.render_stateful_widget(list, list_area, app.ai.activity_state_mut());
}

fn render_footer(frame: &mut Frame, area: Rect, app: &mut App) {
    use crate::messages::footer as fl;
    let pause_label = if app.ai.policy().paused {
        fl::ACTION_RESUME_ALL
    } else {
        fl::ACTION_PAUSE_ALL
    };
    let problems_label = if app.ai.problems_only() {
        fl::ACTION_ALL_CALLS
    } else {
        fl::ACTION_PROBLEMS
    };
    // In order of need. An entry that does not fit is left out with the ones
    // after it. The first four have to stay on 80 columns.
    let mut footer = design::Footer::new();
    if !app.ai.requests().is_empty() {
        footer = footer.action("W", fl::ACTION_ANSWER);
    }
    let spans = footer
        .primary("Enter", fl::ACTION_DETAIL)
        .action("/", fl::ACTION_SEARCH)
        .action("e", fl::ACTION_LIMITS)
        .action("b", problems_label)
        .action("p", pause_label)
        .action("c", fl::ACTION_CONNECT)
        .action(":", fl::ACTION_JUMP)
        .into_spans();
    super::render_footer_with_help(frame, area, spans, app);
}

#[cfg(test)]
mod tests;
