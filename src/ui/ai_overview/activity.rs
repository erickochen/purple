//! The rows of the activity list: one call per line, with the command as
//! the column that grows.

use ratatui::text::{Line, Span};
use unicode_width::UnicodeWidthStr;

use crate::history::ConnectionHistory;
use crate::mcp_feed::FeedRow;
use crate::ui::{design, theme};

/// Width of the result column: its glyph plus a gap.
const RESULT_COLUMN: usize = 2;
/// Width of the age column, such as `12m`, plus its gap.
const AGE_COLUMN: usize = 5;
/// The widest the host column gets, its gap included.
const HOST_COLUMN_MAX: usize = 24;
/// The narrowest the host column gets: its header plus a gap.
const HOST_COLUMN_MIN: usize = 6;
/// Air after the longest alias in the host column.
const HOST_GAP: usize = 2;
/// The narrowest the command gets before the duration is left out. A
/// terminal of 80 columns with a long alias gives all its room to the
/// command.
const COMMAND_COLUMN_MIN: usize = 48;
/// Width of the duration column, such as `0.4s`, right aligned.
const TOOK_COLUMN: usize = 6;

/// The widths a list of calls is drawn with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::ui) struct Columns {
    pub host: usize,
    pub command: usize,
    /// Whether how long a call took shows on the right.
    pub took: bool,
}

/// The columns for a list of `width` whose longest alias takes
/// `longest_alias` columns. The host column follows that alias. The duration
/// is left out before the command gets shorter than its minimum.
pub(in crate::ui) fn columns(width: usize, longest_alias: usize) -> Columns {
    let host = (longest_alias + HOST_GAP).clamp(HOST_COLUMN_MIN, HOST_COLUMN_MAX);
    let free = width.saturating_sub(RESULT_COLUMN + AGE_COLUMN + host);
    let took = free >= COMMAND_COLUMN_MIN + TOOK_COLUMN;
    let command = if took { free - TOOK_COLUMN } else { free };
    Columns {
        host,
        command,
        took,
    }
}

/// The columns the longest alias among `calls` takes.
pub(in crate::ui) fn longest_alias(calls: &[&FeedRow]) -> usize {
    calls
        .iter()
        .filter_map(|call| call.host.as_deref())
        .map(UnicodeWidthStr::width)
        .max()
        .unwrap_or(0)
}

/// `text` cut to fit `columns` on screen and padded with spaces to fill
/// them. A wide character takes two columns.
fn fit(text: &str, columns: usize) -> String {
    let text = crate::ui::truncate(text, columns);
    let pad = columns.saturating_sub(text.width());
    format!("{text}{}", " ".repeat(pad))
}

/// One call as a line: result, age, host, what it did and how long it took.
/// A call that only read the SSH config reads muted as a whole.
pub(in crate::ui) fn call_line(call: &FeedRow, columns: Columns) -> Line<'static> {
    let (glyph, style) = design::ai_result_style(call.result());
    let lookup = !call.reaches_host();
    let plain = |style| if lookup { theme::muted() } else { style };
    let host = call.host.as_deref().unwrap_or(design::ICON_PENDING);
    let mut spans = vec![
        Span::styled(format!("{glyph:<RESULT_COLUMN$}"), style),
        Span::styled(
            format!(
                "{:<AGE_COLUMN$}",
                ConnectionHistory::format_time_ago(call.at)
            ),
            theme::muted(),
        ),
        Span::styled(
            fit(host, columns.host.saturating_sub(1)) + " ",
            plain(theme::bold()),
        ),
        Span::styled(
            fit(call.summary(), columns.command),
            plain(ratatui::style::Style::default()),
        ),
    ];
    if columns.took {
        let took = match call.ms {
            Some(ms) => crate::messages::ai::took(ms),
            None => design::ICON_PENDING.to_string(),
        };
        spans.push(Span::styled(
            format!("{took:>TOOK_COLUMN$}"),
            theme::muted(),
        ));
    }
    Line::from(spans)
}

/// The column header over `call_line` rows with the same columns.
pub(in crate::ui) fn header_line(columns: Columns) -> Line<'static> {
    use crate::messages::ai;
    let host = columns.host;
    let command = columns.command;
    let mut header = format!(
        "{:<RESULT_COLUMN$}{:<AGE_COLUMN$}{:<host$}{:<command$}",
        "",
        ai::ACTIVITY_HEADER_AGE,
        ai::ACTIVITY_HEADER_HOST,
        ai::ACTIVITY_HEADER_COMMAND,
    );
    if columns.took {
        header.push_str(&format!("{:>TOOK_COLUMN$}", ai::ACTIVITY_HEADER_TOOK));
    }
    Line::from(Span::styled(header, theme::bold()))
}
