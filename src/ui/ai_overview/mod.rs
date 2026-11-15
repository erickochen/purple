//! AI tab: the limits per tag on the left, activity on the right.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{List, ListItem, Paragraph};

pub(super) mod activity;

use crate::app::{App, LimitRow, ViewMode};
use crate::ui::host_list::top_bar_spans_for;
use crate::ui::{design, theme};

const TOP_BAR_HEIGHT: u16 = 3;
/// Width of the limits list when the activity panel sits beside it: the three
/// columns with the longest limit label, plus the frame.
const LIST_WIDTH: u16 = 50;
/// The narrowest terminal that still shows the activity panel.
const DETAIL_MIN_TOTAL_WIDTH: u16 = 96;
/// Width of the TAG column, one column of air included.
const TAG_COLUMN: usize = 20;
/// Width of the HOSTS column.
const HOSTS_COLUMN: usize = 7;

pub fn render(frame: &mut Frame, app: &mut App) {
    let search_active = app.search.query().is_some();
    let warning_h = u16::from(app.ai.unreadable());
    let [
        top_bar_area,
        clients_area,
        warning_area,
        body_area,
        search_bar_area,
        footer_area,
    ] = Layout::vertical([
        Constraint::Length(TOP_BAR_HEIGHT),
        Constraint::Length(1),
        Constraint::Length(warning_h),
        Constraint::Min(0),
        Constraint::Length(u16::from(search_active)),
        Constraint::Length(1),
    ])
    .areas(frame.area());
    render_top_bar(frame, app, top_bar_area);
    render_clients(frame, app, clients_area);
    if app.ai.unreadable() {
        render_warning(frame, warning_area);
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
    // Nothing set up yet: no client connected and no tag given a limit. One
    // card says how to start. While the clients are still being asked the
    // list shows, so the page does not flip once the answer is in.
    let nothing_connected = app.ai.clients().is_some() && app.ai.connected_clients().is_empty();
    if nothing_connected
        && app.ai.policy().tags.is_empty()
        && !search_active
        && !app.ai.unreadable()
    {
        render_empty(frame, app, body_area);
        render_footer(frame, footer_area, app);
        return;
    }

    // The activity panel sits beside the list when `v` has it on and the
    // terminal is wide enough. Under the threshold it is left out.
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
        let title = match selected.and_then(|row| row.tag.as_deref()) {
            Some(tag) => crate::messages::ai::activity_title(tag),
            None => crate::messages::ai::ACTIVITY_TITLE_ALL.to_string(),
        };
        let calls = selected.map(|row| app.ai_feed_for(row)).unwrap_or_default();
        activity::render(frame, panel_area, &title, &calls);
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

/// The line under the tab bar: the connected clients on the left, whether
/// the AI is active or paused on the right.
fn render_clients(frame: &mut Frame, app: &App, area: Rect) {
    use crate::messages::ai;
    let mut left: Vec<Span<'static>> = vec![Span::raw(" ")];
    match app.ai.clients() {
        None => left.push(Span::styled(ai::CLIENTS_CHECKING, theme::muted())),
        Some(_) => {
            let connected = app.ai.connected_clients();
            if connected.is_empty() {
                left.push(Span::styled(ai::CLIENTS_NONE, theme::muted()));
            } else {
                let names: Vec<&str> = connected.iter().map(|id| id.label()).collect();
                left.push(Span::styled(ai::CLIENTS_CONNECTED, theme::muted()));
                left.push(Span::raw(format!(" {}", names.join(", "))));
            }
        }
    }
    let (state, state_style) = if app.ai.policy().paused {
        (
            format!("{} {} ", design::ICON_PAUSED, ai::AI_PAUSED),
            theme::warning(),
        )
    } else {
        (format!("{} ", ai::AI_ACTIVE), theme::muted())
    };
    let [left_area, right_area] = Layout::horizontal([
        Constraint::Min(0),
        Constraint::Length(state.chars().count() as u16),
    ])
    .areas(area);
    frame.render_widget(Paragraph::new(Line::from(left)), left_area);
    frame.render_widget(
        Paragraph::new(Line::from(Span::styled(state, state_style))),
        right_area,
    );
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

fn row_item(row: &LimitRow) -> ListItem<'static> {
    let (name, name_style) = match &row.tag {
        Some(tag) => (tag.clone(), theme::bold()),
        None => (
            crate::messages::ai::ROW_ALL_OTHER_HOSTS.to_string(),
            theme::muted().add_modifier(ratatui::style::Modifier::BOLD),
        ),
    };
    let name = super::truncate(&name, TAG_COLUMN - 1);
    ListItem::new(Line::from(vec![
        Span::styled(format!("{name:<TAG_COLUMN$}"), name_style),
        Span::styled(format!("{:<HOSTS_COLUMN$}", row.hosts), theme::muted()),
        Span::raw(row.limit.label()),
    ]))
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

    // The leading space lines the header up with the highlight column.
    let header = format!(
        " {:<TAG_COLUMN$}{:<HOSTS_COLUMN$}{}",
        "TAG", "HOSTS", "LIMIT"
    );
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

    let items: Vec<ListItem> = rows.iter().map(row_item).collect();
    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::HOST_HIGHLIGHT);
    frame.render_stateful_widget(list, list_area, app.ai.list_state_mut());
}

fn render_footer(frame: &mut Frame, area: Rect, app: &mut App) {
    use crate::messages::footer as fl;
    let pause_label = if app.ai.policy().paused {
        fl::ACTION_RESUME
    } else {
        fl::ACTION_PAUSE
    };
    let view_label = if app.ai.view_mode() == ViewMode::Detailed {
        fl::ACTION_COMPACT
    } else {
        fl::ACTION_DETAIL
    };
    let spans = design::Footer::new()
        .primary("Enter", fl::ENTER_EDIT)
        .action("/", fl::ACTION_SEARCH)
        .action("a", fl::ACTION_ADD)
        .action("d", fl::ACTION_DEL)
        .action("l", fl::ACTION_ACTIVITY)
        .action("c", fl::ACTION_CONNECT)
        .action("p", pause_label)
        .action("v", view_label)
        .action(":", fl::ACTION_JUMP)
        .into_spans();
    super::render_footer_with_help(frame, area, spans, app);
}

#[cfg(test)]
mod tests;
