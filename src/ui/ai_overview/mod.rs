//! AI tab: the limits per tag on the left, what the selected row means on
//! the right.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, Paragraph};

pub(super) mod activity;
mod panel;

use crate::app::{App, LimitRow, ViewMode};
use crate::mcp_policy::Limit;
use crate::ui::host_list::top_bar_spans_for;
use crate::ui::{design, theme};

const TOP_BAR_HEIGHT: u16 = 3;
/// Width of the limits list when the panel sits beside it: the three
/// columns with the longest tag, plus the frame.
const LIST_WIDTH: u16 = 50;
/// The narrowest terminal that still shows the panel.
const DETAIL_MIN_TOTAL_WIDTH: u16 = 96;
/// Width of the LIMIT column: the longest label plus its gap.
const LIMIT_COLUMN: usize = 12;
/// Width of the TAG column, one column of air included.
const TAG_COLUMN: usize = 20;
/// Width of the HOSTS column when another column follows it.
const HOSTS_COLUMN: usize = 7;
/// Width of the LAST column: an age such as `12m`, right aligned, with the
/// air before it.
const LAST_COLUMN: usize = 6;

pub fn render(frame: &mut Frame, app: &mut App) {
    let search_active = app.search.query().is_some();
    let warning_h = u16::from(app.ai.unreadable());
    // Nothing set up yet: no client connected and no tag given a limit. One
    // card says how to start. While the clients are still being asked the
    // list shows, so the page does not flip once the answer is in.
    let nothing_connected = app.ai.clients().is_some() && app.ai.connected_clients().is_empty();
    let empty = nothing_connected
        && app.ai.policy().tags.is_empty()
        && !search_active
        && !app.ai.unreadable()
        // A pause shows on the strip, so a paused page keeps it.
        && !app.ai.policy().paused;
    let waiting = app.ai_waiting_line();
    // The empty page is the invitation itself, so it has no strip. A short
    // terminal gives its rows to the list. Every line that shows above or
    // under the list counts as a row the strip would take from it.
    let extra_rows = warning_h + u16::from(waiting.is_some()) + u16::from(search_active);
    let short = frame.area().height < STRIP_MIN_SCREEN_HEIGHT + extra_rows;
    let strip_h = if empty || short { 0 } else { STRIP_HEIGHT };
    let [
        top_bar_area,
        strip_area,
        warning_area,
        waiting_area,
        body_area,
        search_bar_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(TOP_BAR_HEIGHT),
        Constraint::Length(strip_h),
        Constraint::Length(warning_h),
        Constraint::Length(u16::from(waiting.is_some())),
        Constraint::Min(0),
        Constraint::Length(u16::from(search_active)),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    render_top_bar(frame, app, top_bar_area);
    if strip_h > 0 {
        render_strip(frame, app, strip_area);
    }
    if app.ai.unreadable() {
        render_warning(frame, warning_area);
    }
    if let Some(text) = &waiting {
        render_waiting(frame, app, waiting_area, text);
    }

    let rows = app.ai_limit_rows();
    let selected = app.ai.list_state().selected();
    let clamped = match selected {
        Some(index) if index < rows.len() => Some(index),
        _ if rows.is_empty() => None,
        _ => Some(0),
    };
    if clamped != selected {
        app.ai.list_state_mut().select(clamped);
    }

    if search_active {
        render_search_bar(frame, app, search_bar_area, rows.len());
    }
    if empty {
        render_empty(frame, app, body_area);
        render_footer(frame, footer_area, app);
        return;
    }

    // The panel sits beside the list when `v` has it on and the terminal is
    // wide enough. Under the threshold it is left out.
    let show_panel =
        app.ai.view_mode() == ViewMode::Detailed && body_area.width >= DETAIL_MIN_TOTAL_WIDTH;
    let (list_area, panel_area) = if show_panel {
        let [left, right] =
            Layout::horizontal([Constraint::Length(LIST_WIDTH), Constraint::Min(0)])
                .areas(body_area);
        (left, Some(right))
    } else {
        (body_area, None)
    };
    render_list(frame, app, list_area, &rows);
    if let Some(panel_area) = panel_area {
        let selected = app.ai.list_state().selected().and_then(|i| rows.get(i));
        panel::render(frame, app, panel_area, selected);
    }
    render_footer(frame, footer_area, app);
    if app.ai.pending_remove().is_some() {
        crate::ui::ai_overlays::render_remove_popup(frame, app);
    }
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

/// Rows of the strip: one line inside its frame.
const STRIP_HEIGHT: u16 = 3;
/// Below this screen height the strip is left out. The tab bar, the strip,
/// the footer plus a list frame with a header and two rows need this much.
const STRIP_MIN_SCREEN_HEIGHT: u16 = 12;

/// The clients of the strip as spans that fit `width` columns. Clients that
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
        if used + cost + more > width && index > 0 {
            spans.push(Span::raw(CLIENT_GAP));
            spans.push(Span::styled(
                crate::messages::ai::clients_more(left + 1),
                theme::muted(),
            ));
            return spans;
        }
        spans.push(Span::raw(gap));
        spans.push(Span::styled(design::ICON_ONLINE, theme::online_dot()));
        spans.push(Span::raw(entry));
        used += cost;
    }
    spans
}

/// Air between two clients in the title of the strip.
const CLIENT_GAP: &str = "   ";
/// Columns before the first word inside the strip.
const STRIP_INDENT: &str = "  ";
/// Columns of the title row the clients cannot use: the two corners and the
/// pad that closes the title.
const TITLE_FRAME_COLUMNS: usize = 3;
/// The widest the bar of the strip gets.
const FLEET_BAR_MAX: usize = 40;
/// Under this width the bar is left out and the counts stand alone.
const FLEET_BAR_MIN: usize = 8;
/// Air between the parts of the line in the strip.
const FLEET_GAP: &str = "  ";

/// Splits `width` cells over the counts by share. A count above zero keeps
/// at least one cell, so a single host still shows.
fn bar_cells(counts: [usize; Limit::ALL.len()], width: usize) -> [usize; Limit::ALL.len()] {
    let total: usize = counts.iter().sum();
    if total == 0 {
        return [0; Limit::ALL.len()];
    }
    let mut cells = counts.map(|count| match count {
        0 => 0,
        n => (n * width / total).max(1),
    });
    // Rounding leaves cells over or short. The largest share takes them.
    let largest = (0..counts.len()).max_by_key(|i| counts[*i]).unwrap_or(0);
    let sum: usize = cells.iter().sum();
    if sum < width {
        cells[largest] += width - sum;
    } else {
        cells[largest] = cells[largest].saturating_sub(sum - width);
    }
    cells
}

/// The line inside the strip: how many hosts fall under each limit, as a
/// bar plus the counts in words. While paused it reads muted.
fn fleet_line(counts: [usize; Limit::ALL.len()], width: usize, paused: bool) -> Line<'static> {
    use crate::messages::ai;
    let total: usize = counts.iter().sum();
    let style_of = |limit: Limit| {
        if paused {
            theme::muted()
        } else {
            design::ai_limit_style(limit)
        }
    };
    let hosts = ai::fleet_hosts(total);
    let used = STRIP_INDENT.len() + hosts.chars().count();
    let mut spans = vec![Span::raw(STRIP_INDENT), Span::styled(hosts, theme::bold())];
    let shares: Vec<(Limit, String)> = Limit::ALL
        .into_iter()
        .zip(counts)
        .filter(|(_, count)| *count > 0)
        .map(|(limit, count)| (limit, ai::fleet_share(count, limit.label())))
        .collect();
    let legend: usize = shares
        .iter()
        .map(|(_, text)| FLEET_GAP.len() + text.chars().count())
        .sum();
    // The counts in words go first: they read without color.
    let bar = width
        .saturating_sub(used + FLEET_GAP.len() + legend)
        .min(FLEET_BAR_MAX);
    if total > 0 && bar >= FLEET_BAR_MIN {
        spans.push(Span::raw(FLEET_GAP));
        for (limit, cells) in Limit::ALL.into_iter().zip(bar_cells(counts, bar)) {
            spans.push(Span::styled(
                design::GAUGE_CELL.repeat(cells),
                style_of(limit),
            ));
        }
    }
    for (limit, text) in shares {
        spans.push(Span::raw(FLEET_GAP));
        spans.push(Span::styled(text, style_of(limit)));
    }
    Line::from(spans)
}

/// The strip under the tab bar. Its title names the connected clients and
/// says when the AI is paused. Inside, a bar shows how many hosts fall
/// under each limit.
fn render_strip(frame: &mut Frame, app: &App, area: Rect) {
    use crate::messages::ai;
    let connected = app.ai.connected_clients();
    let paused = app.ai.policy().paused;
    let separator = || Span::styled(format!(" {} ", design::BOX_H), theme::muted());
    let mut title = vec![Span::raw(" "), Span::styled(ai::STRIP_TITLE, theme::bold())];
    if paused {
        // Right after the label, so a narrow screen cuts the clients first.
        title.push(separator());
        title.push(Span::styled(
            format!("{} {}", design::ICON_PAUSED, ai::CLIENTS_PAUSED),
            theme::warning(),
        ));
    }
    title.push(separator());
    let used: usize = title.iter().map(|span| span.content.chars().count()).sum();
    match app.ai.clients() {
        None => title.push(Span::styled(ai::CLIENTS_CHECKING, theme::muted())),
        Some(_) if connected.is_empty() => {
            title.push(Span::styled(ai::CLIENTS_NONE, theme::muted()));
        }
        Some(_) => {
            let room = (area.width as usize).saturating_sub(used + TITLE_FRAME_COLUMNS);
            title.extend(client_spans(&connected, room));
        }
    }
    title.push(Span::raw(" "));
    let block = design::main_block_line(Line::from(title));
    let inner = design::body_area(area);
    frame.render_widget(block, area);

    let line = fleet_line(app.ai_fleet_counts(), inner.width as usize, paused);
    frame.render_widget(Paragraph::new(line), inner);
}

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
        format!(" ({} of {})", visible, app.ai.policy().tags.len())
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
    let title = format!(" {} ", crate::messages::ai::limits_title(0));
    let block = design::main_block_line(Line::from(Span::styled(title, theme::bold())));
    let block = crate::ui::host_list::with_update_badge(block, app, area.width);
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

/// The name of a row: its tag, or the words for the row of all other hosts.
fn row_name(row: &LimitRow) -> &str {
    row.tag
        .as_deref()
        .unwrap_or(crate::messages::ai::ROW_ALL_OTHER_HOSTS)
}

/// The columns a list of `width` shows past LIMIT, TAG and HOSTS. A list
/// with the panel beside it has none. A list on its own uses its width as
/// the other overviews do: one column that fills, times on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct WideColumns {
    /// Width of the column that says what the limit does.
    does: usize,
    /// Whether the age of the newest call shows on the right.
    last: bool,
}

fn wide_columns(width: usize) -> Option<WideColumns> {
    // The mark of the selected row takes the first column.
    let fixed = 1 + LIMIT_COLUMN + TAG_COLUMN + HOSTS_COLUMN;
    let free = width.saturating_sub(fixed);
    // A sentence that says what a limit does is never cut.
    let longest = Limit::ALL
        .into_iter()
        .map(|limit| crate::ui::ai_overlays::limit_hint(limit).chars().count())
        .max()
        .unwrap_or(0);
    if free < longest {
        return None;
    }
    let last = free >= longest + LAST_COLUMN;
    let does = if last { free - LAST_COLUMN } else { free };
    Some(WideColumns { does, last })
}

/// How long ago the newest call reached a host of each row. Empty for a
/// row without one.
fn last_calls(app: &App, rows: &[LimitRow]) -> Vec<String> {
    app.ai_last_calls(rows)
        .into_iter()
        .map(crate::history::ConnectionHistory::format_time_ago)
        .collect()
}

/// `text` padded with spaces to `columns` on screen. A wide character
/// takes two, so padding by characters would push the next column out.
fn pad_columns(text: &str, columns: usize) -> String {
    use unicode_width::UnicodeWidthStr;
    let pad = columns.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(pad))
}

fn row_item(row: &LimitRow, wide: Option<WideColumns>, last: &str) -> ListItem<'static> {
    let name_style = match &row.tag {
        Some(_) => theme::bold(),
        None => theme::muted().add_modifier(ratatui::style::Modifier::BOLD),
    };
    let name = super::truncate(row_name(row), TAG_COLUMN - 1);
    let mut spans = vec![
        Span::styled(
            format!("{:<LIMIT_COLUMN$}", row.limit.label()),
            design::ai_limit_style(row.limit),
        ),
        Span::styled(pad_columns(&name, TAG_COLUMN), name_style),
    ];
    let Some(wide) = wide else {
        spans.push(Span::styled(row.hosts.to_string(), theme::muted()));
        return ListItem::new(Line::from(spans));
    };
    let does = wide.does;
    spans.push(Span::styled(
        format!("{:<HOSTS_COLUMN$}", row.hosts),
        theme::muted(),
    ));
    spans.push(Span::raw(format!(
        "{:<does$}",
        crate::ui::ai_overlays::limit_hint(row.limit)
    )));
    if wide.last {
        spans.push(Span::styled(
            format!("{last:>LAST_COLUMN$}"),
            theme::muted(),
        ));
    }
    ListItem::new(Line::from(spans))
}

fn render_list(frame: &mut Frame, app: &mut App, area: Rect, rows: &[LimitRow]) {
    let title = Line::from(Span::styled(
        format!(" {} ", crate::messages::ai::limits_title(rows.len())),
        theme::bold(),
    ));
    let mut block = if app.search.query().is_some() {
        design::search_block_line(title)
    } else {
        design::main_block_line(title)
    };
    // The order of the rows is the rule, so the frame says it.
    block = block.title_bottom(
        Line::from(Span::styled(
            format!(" {} ", crate::messages::ai::LIMITS_RULE),
            theme::muted(),
        ))
        .right_aligned(),
    );
    block = crate::ui::host_list::with_update_badge(block, app, area.width);
    let block_inner = block.inner(area);
    frame.render_widget(block, area);

    // One column in on each side, as on the other overviews.
    let inner = Rect {
        x: block_inner.x.saturating_add(1),
        y: block_inner.y,
        width: block_inner.width.saturating_sub(2),
        height: block_inner.height,
    };
    let [header_area, underline_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);

    use crate::messages::ai;
    let wide = wide_columns(inner.width as usize);
    // The leading space lines the header up with the highlight column.
    let mut header = format!(
        " {:<LIMIT_COLUMN$}{:<TAG_COLUMN$}",
        ai::LIMITS_HEADER_LIMIT,
        ai::LIMITS_HEADER_TAG
    );
    match wide {
        None => header.push_str(ai::LIMITS_HEADER_HOSTS),
        Some(wide) => {
            let does = wide.does;
            header.push_str(&format!(
                "{:<HOSTS_COLUMN$}{:<does$}",
                ai::LIMITS_HEADER_HOSTS,
                ai::LIMITS_HEADER_DOES
            ));
            if wide.last {
                header.push_str(&format!("{:>LAST_COLUMN$}", ai::LIMITS_HEADER_LAST));
            }
        }
    }
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(header, theme::bold()))),
        header_area,
    );
    frame.render_widget(
        Paragraph::new(Span::styled(
            design::BOX_H.repeat(underline_area.width as usize),
            theme::muted(),
        )),
        underline_area,
    );

    let last = match wide {
        Some(wide) if wide.last => last_calls(app, rows),
        _ => vec![String::new(); rows.len()],
    };
    let items: Vec<ListItem> = rows
        .iter()
        .zip(&last)
        .map(|(row, last)| row_item(row, wide, last))
        .collect();
    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::HOST_HIGHLIGHT);
    frame.render_stateful_widget(list, list_area, app.ai.list_state_mut());
}

fn render_footer(frame: &mut Frame, area: Rect, app: &mut App) {
    use crate::messages::footer as fl;
    let pause_label = if app.ai.policy().paused {
        fl::ACTION_RESUME_ALL
    } else {
        fl::ACTION_PAUSE_ALL
    };
    let view_label = if app.ai.view_mode() == ViewMode::Detailed {
        fl::ACTION_COMPACT
    } else {
        fl::ACTION_DETAIL
    };
    // In order of need. An entry that does not fit is left out with the ones
    // after it. The first four have to stay on 80 columns.
    let spans = design::Footer::new()
        .primary("Enter", fl::ENTER_SET_LIMIT)
        .action("a", fl::ACTION_ADD)
        .action("l", fl::ACTION_ACTIVITY)
        .action("p", pause_label)
        .action("c", fl::ACTION_CONNECT)
        .action("/", fl::ACTION_SEARCH)
        .action("d", fl::ACTION_DEL)
        .action("v", view_label)
        .action(":", fl::ACTION_JUMP)
        .into_spans();
    super::render_footer_with_help(frame, area, spans, app);
}

#[cfg(test)]
mod tests;
