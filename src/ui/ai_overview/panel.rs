//! The panel beside the limits list: what the selected row means, the hosts
//! under it and their newest calls. It shows and takes no focus.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::style::Modifier;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use unicode_width::UnicodeWidthStr;

use crate::app::{App, LimitRow};
use crate::mcp_feed::FeedRow;
use crate::ui::keys_overview::card_title;
use crate::ui::{design, theme};

/// Rows of the limit card: its frame, the limit and what it does.
const LIMIT_CARD_HEIGHT: u16 = 4;
/// Rows of host names in the hosts card.
const HOST_ROWS: usize = 2;
/// Rows of the hosts card: its frame plus the names.
const HOSTS_CARD_HEIGHT: u16 = HOST_ROWS as u16 + 2;
/// The fewest rows the activity card needs: its frame, the header, its line
/// and two calls.
const ACTIVITY_MIN_HEIGHT: u16 = 6;
/// Air between two host names.
const HOST_GAP: &str = "  ";
/// The longest row name a card title shows.
const TITLE_NAME_MAX: usize = 24;

/// Columns a card keeps free on each side: its frame plus one of air.
const CARD_SIDE: u16 = 2;
/// Rows a card keeps free above and under its content: its frame.
const CARD_FRAME: u16 = 1;

/// The area inside a card: one column in on each side, as in the list.
pub(super) fn card_inner(area: Rect) -> Rect {
    Rect {
        x: area.x.saturating_add(CARD_SIDE),
        y: area.y.saturating_add(CARD_FRAME),
        width: area.width.saturating_sub(CARD_SIDE * 2),
        height: area.height.saturating_sub(CARD_FRAME * 2),
    }
}

/// The calls of a row that reached a host, plus how many only looked in
/// the SSH config. The overlay under `l` lists those too.
fn calls_of<'a>(app: &'a App, row: &LimitRow) -> (Vec<&'a FeedRow>, usize) {
    let (calls, lookups): (Vec<_>, Vec<_>) = app
        .ai_feed_for(row)
        .into_iter()
        .partition(|call| call.reaches_host());
    (calls, lookups.len())
}

pub(super) fn render(frame: &mut Frame, app: &App, area: Rect, row: Option<&LimitRow>) {
    use crate::messages::ai;
    let Some(row) = row else {
        // A search without a match leaves no row to explain. The card shows
        // every call, as the row for all other hosts does.
        let all = LimitRow {
            tag: None,
            hosts: 0,
            limit: app.ai.policy().default,
        };
        let (calls, lookups) = calls_of(app, &all);
        super::activity::render(frame, area, ai::ACTIVITY_ALL_HOSTS, &calls, lookups);
        return;
    };
    // A short panel keeps the activity and drops the cards above it, the
    // hosts first.
    let limit_h = if area.height >= LIMIT_CARD_HEIGHT + ACTIVITY_MIN_HEIGHT {
        LIMIT_CARD_HEIGHT
    } else {
        0
    };
    let hosts_h = if area.height >= LIMIT_CARD_HEIGHT + HOSTS_CARD_HEIGHT + ACTIVITY_MIN_HEIGHT {
        HOSTS_CARD_HEIGHT
    } else {
        0
    };
    let [limit_area, hosts_area, activity_area] = Layout::vertical([
        Constraint::Length(limit_h),
        Constraint::Length(hosts_h),
        Constraint::Min(0),
    ])
    .areas(area);
    if limit_h > 0 {
        render_limit(frame, limit_area, row);
    }
    if hosts_h > 0 {
        render_hosts(frame, hosts_area, &app.ai_hosts_for(row));
    }
    let (calls, lookups) = calls_of(app, row);
    let scope = match &row.tag {
        Some(tag) => crate::ui::truncate(tag, TITLE_NAME_MAX),
        None => ai::ACTIVITY_ALL_HOSTS.to_string(),
    };
    super::activity::render(frame, activity_area, &scope, &calls, lookups);
}

/// The limit of the row in words: its name and what it does.
fn render_limit(frame: &mut Frame, area: Rect, row: &LimitRow) {
    let name = crate::ui::truncate(super::row_name(row), TITLE_NAME_MAX);
    let block = design::main_block_line(card_title(crate::messages::ai::CARD_LIMIT, Some(&name)));
    frame.render_widget(block, area);
    let lines = vec![
        Line::from(Span::styled(
            row.limit.label(),
            design::ai_limit_style(row.limit).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled(
            crate::ui::ai_overlays::limit_hint(row.limit),
            theme::muted(),
        )),
    ];
    frame.render_widget(Paragraph::new(lines), card_inner(area));
}

/// The hosts the row counts, by name.
fn render_hosts(frame: &mut Frame, area: Rect, names: &[String]) {
    let count = names.len().to_string();
    let block = design::main_block_line(card_title(crate::messages::ai::CARD_HOSTS, Some(&count)));
    frame.render_widget(block, area);
    let inner = card_inner(area);
    let lines = if names.is_empty() {
        vec![Line::from(Span::styled(
            crate::messages::ai::CARD_HOSTS_NONE,
            theme::muted(),
        ))]
    } else {
        host_lines(names, inner.width as usize, HOST_ROWS)
    };
    frame.render_widget(Paragraph::new(lines), inner);
}

/// The names over at most `rows` lines of `width` columns. Names that do
/// not fit are counted in a closing `+N`.
pub(super) fn host_lines(names: &[String], width: usize, rows: usize) -> Vec<Line<'static>> {
    use crate::messages::ai::hosts_more;
    let mut done: Vec<String> = Vec::new();
    let mut current = String::new();
    let mut shown = 0;
    for (index, name) in names.iter().enumerate() {
        let name = crate::ui::truncate(name, width);
        let left = names.len() - index - 1;
        let fits = |current: &str, last: bool| {
            let gap = if current.is_empty() {
                0
            } else {
                HOST_GAP.len()
            };
            // On the last line the closing count needs room too.
            let more = if last && left > 0 {
                HOST_GAP.len() + hosts_more(left).chars().count()
            } else {
                0
            };
            // In columns: a wide character takes two.
            current.width() + gap + name.width() + more <= width
        };
        // Too narrow to show even a cut name: it is counted, not shown.
        if name.is_empty() {
            break;
        }
        if !fits(&current, done.len() + 1 >= rows) {
            if done.len() + 1 >= rows {
                break;
            }
            done.push(std::mem::take(&mut current));
            if !fits(&current, done.len() + 1 >= rows) {
                break;
            }
        }
        if !current.is_empty() {
            current.push_str(HOST_GAP);
        }
        current.push_str(&name);
        shown += 1;
    }
    let hidden = names.len() - shown;
    let mut lines: Vec<Line<'static>> = done.into_iter().map(Line::from).collect();
    let mut last = vec![Span::raw(current.clone())];
    if hidden > 0 {
        let gap = if current.is_empty() { "" } else { HOST_GAP };
        last.push(Span::styled(
            format!("{gap}{}", hosts_more(hidden)),
            theme::muted(),
        ));
    }
    lines.push(Line::from(last));
    lines
}
