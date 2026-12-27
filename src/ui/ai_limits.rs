//! The limits overlay of the AI tab: one row per tag with a limit, the
//! strictest first, then the row every other host falls under.

use ratatui::Frame;
use ratatui::layout::{Constraint, Layout, Rect};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, Paragraph};

use super::{design, theme};
use crate::app::{App, LimitRow};
use crate::mcp_policy::Limit;

/// The widest the overlay gets: every column with room for the longest
/// sentence about a limit.
const LIMITS_MAX_WIDTH: u16 = 104;
/// Columns left free on either side of the overlay.
const LIMITS_SIDE_MARGIN: u16 = 2;
/// Rows the overlay takes at most, its frame included.
const LIMITS_MAX_HEIGHT: u16 = 24;
/// Rows around the limit rows: the frame, the header and its line.
const LIMITS_CHROME_ROWS: u16 = 4;
/// Rows under the overlay that stay free for its footer.
const FOOTER_ROWS: u16 = 1;
/// Width of the LIMIT column: the longest label plus its gap.
const LIMIT_COLUMN: usize = 12;
/// Width of the TAG column, one column of air included.
const TAG_COLUMN: usize = 20;
/// Width of the HOSTS column when another column follows it.
const HOSTS_COLUMN: usize = 7;
/// Width of the LAST column: an age such as `12m`, right aligned, with the
/// air before it.
const LAST_COLUMN: usize = 6;

/// The name of a row: its tag, or the words for the row of all other hosts.
fn row_name(row: &LimitRow) -> &str {
    row.tag
        .as_deref()
        .unwrap_or(crate::messages::ai::ROW_ALL_OTHER_HOSTS)
}

/// The columns a list of `width` shows past LIMIT, TAG and HOSTS: one
/// column that fills, the age of the newest call on the right.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct WideColumns {
    /// Width of the column that says what the limit does.
    pub does: usize,
    /// Whether the age of the newest call shows on the right.
    pub last: bool,
}

pub(super) fn wide_columns(width: usize) -> Option<WideColumns> {
    // The mark of the selected row takes the first column.
    let fixed = 1 + LIMIT_COLUMN + TAG_COLUMN + HOSTS_COLUMN;
    let free = width.saturating_sub(fixed);
    // A sentence that says what a limit does is never cut.
    let longest = Limit::ALL
        .into_iter()
        .map(|limit| super::ai_overlays::limit_hint(limit).chars().count())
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
        super::ai_overlays::limit_hint(row.limit)
    )));
    if wide.last {
        spans.push(Span::styled(
            format!("{last:>LAST_COLUMN$}"),
            theme::muted(),
        ));
    }
    ListItem::new(Line::from(spans))
}

/// The header over the rows, lined up with the highlight column.
fn header_line(wide: Option<WideColumns>) -> Line<'static> {
    use crate::messages::ai;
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
    Line::from(Span::styled(header, theme::bold()))
}

/// The limits per tag, as an overlay over the activity.
pub fn render(frame: &mut Frame, app: &mut App) {
    let rows = app.ai_limit_rows();
    let screen = frame.area();
    let width = screen
        .width
        .saturating_sub(2 * LIMITS_SIDE_MARGIN)
        .min(LIMITS_MAX_WIDTH);
    let height = (rows.len() as u16 + LIMITS_CHROME_ROWS)
        .clamp(super::PICKER_MIN_HEIGHT + 2, LIMITS_MAX_HEIGHT)
        .min(screen.height.saturating_sub(FOOTER_ROWS + 2));
    let area = super::centered_rect_fixed(width, height, screen);
    frame.render_widget(Clear, area);

    let name = crate::messages::ai::limits_title(rows.len());
    let block = match app.ai.limits_query() {
        Some(query) => design::search_overlay_block_line(Line::from(vec![
            Span::styled(format!(" {name} "), theme::bold()),
            Span::styled(format!("/{query}_ "), theme::accent()),
        ])),
        None => design::overlay_block(&name),
    };
    // The order of the rows is the rule, so the frame says it.
    let block = block.title_bottom(
        Line::from(Span::styled(
            format!(" {} ", crate::messages::ai::LIMITS_RULE),
            theme::muted(),
        ))
        .right_aligned(),
    );
    let block_inner = block.inner(area);
    frame.render_widget(block, area);

    let selected = app.ai.list_state().selected();
    let clamped = match selected {
        _ if rows.is_empty() => None,
        Some(index) if index < rows.len() => Some(index),
        _ => Some(0),
    };
    if clamped != selected {
        app.ai.list_state_mut().select(clamped);
    }

    // One column in on each side, as in the lists of the pages.
    let inner = Rect {
        x: block_inner.x.saturating_add(1),
        y: block_inner.y,
        width: block_inner.width.saturating_sub(2),
        height: block_inner.height,
    };
    let [header_area, underline_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(0),
    ])
    .areas(inner);
    let wide = wide_columns(inner.width as usize);
    frame.render_widget(Paragraph::new(header_line(wide)), header_area);
    frame.render_widget(
        Paragraph::new(Span::styled(
            design::BOX_H.repeat(underline_area.width as usize),
            theme::muted(),
        )),
        underline_area,
    );

    let last = match wide {
        Some(wide) if wide.last => last_calls(app, &rows),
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

    let footer_area = design::render_overlay_footer(frame, area);
    use crate::messages::footer as fl;
    design::Footer::new()
        .primary("Enter", fl::ENTER_SET_LIMIT)
        .action("a", fl::ACTION_ADD)
        .action("d", fl::ACTION_DEL)
        .action("/", fl::ACTION_SEARCH)
        .action("Esc", fl::ESC_BACK)
        .render_with_status(frame, footer_area, app);

    if app.ai.pending_remove().is_some() {
        super::ai_overlays::render_remove_popup(frame, app);
    }
}

#[cfg(test)]
#[path = "ai_limits_tests.rs"]
mod tests;
