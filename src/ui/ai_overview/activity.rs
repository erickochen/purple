//! The activity panel: the newest calls for the selected row of the limits
//! list. It shows and takes no focus.

use ratatui::Frame;
use ratatui::layout::Rect;
use ratatui::text::{Line, Span};
use ratatui::widgets::Paragraph;

use crate::history::ConnectionHistory;
use crate::mcp_feed::FeedRow;
use crate::ui::{design, theme};

/// Width of the age column, such as `12m`, plus its gap.
const WHEN_COLUMN: usize = 5;
/// Width of the host column plus its gap.
const HOST_COLUMN: usize = 13;
/// Width of the decision column: a glyph, a space and the longest word.
const DECISION_COLUMN: usize = 10;

/// One call as a line of `width` columns: age, host, what it did, decision.
pub(in crate::ui) fn call_line(call: &FeedRow, width: usize) -> Line<'static> {
    let (glyph, style) = design::ai_decision_style(&call.decision);
    let host = call.host.as_deref().unwrap_or(design::ICON_PENDING);
    let host = crate::ui::truncate(host, HOST_COLUMN - 1);
    let summary_width = width.saturating_sub(WHEN_COLUMN + HOST_COLUMN + DECISION_COLUMN + 1);
    let summary = crate::ui::truncate(call.summary(), summary_width);
    let decision = format!(
        "{glyph} {}",
        crate::messages::ai::decision_words(&call.decision)
    );
    Line::from(vec![
        Span::styled(
            format!(
                "{:<WHEN_COLUMN$}",
                ConnectionHistory::format_time_ago(call.at)
            ),
            theme::muted(),
        ),
        Span::styled(format!("{host:<HOST_COLUMN$}"), theme::bold()),
        Span::raw(format!("{summary:<summary_width$} ")),
        Span::styled(decision, style),
    ])
}

/// The column header over `call_line` rows of the same `width`.
pub(in crate::ui) fn header_line(width: usize) -> Line<'static> {
    use crate::messages::ai;
    let summary_width = width.saturating_sub(WHEN_COLUMN + HOST_COLUMN + DECISION_COLUMN + 1);
    Line::from(Span::styled(
        format!(
            "{:<WHEN_COLUMN$}{:<HOST_COLUMN$}{:<summary_width$} {}",
            ai::ACTIVITY_HEADER_AGE,
            ai::ACTIVITY_HEADER_HOST,
            ai::ACTIVITY_HEADER_COMMAND,
            ai::ACTIVITY_HEADER_RESULT
        ),
        theme::bold(),
    ))
}

pub(super) fn render(frame: &mut Frame, area: Rect, title: &str, calls: &[&FeedRow]) {
    let block = design::main_block_line(Line::from(Span::styled(
        format!(" {title} "),
        theme::bold(),
    )));
    let block_inner = block.inner(area);
    frame.render_widget(block, area);
    // One column in on each side, as in the list beside it.
    let inner = Rect {
        x: block_inner.x.saturating_add(1),
        y: block_inner.y,
        width: block_inner.width.saturating_sub(2),
        height: block_inner.height,
    };
    let lines: Vec<Line> = if calls.is_empty() {
        let mut lines = vec![
            Line::from(Span::styled(
                crate::messages::ai::ACTIVITY_EMPTY,
                theme::muted(),
            )),
            Line::default(),
        ];
        for example in crate::messages::ai::ACTIVITY_EXAMPLES {
            lines.push(Line::from(Span::raw(example)));
        }
        lines
    } else {
        let width = inner.width as usize;
        let mut lines = vec![
            header_line(width),
            Line::from(Span::styled(design::BOX_H.repeat(width), theme::muted())),
        ];
        let room = (inner.height as usize).saturating_sub(lines.len());
        lines.extend(calls.iter().take(room).map(|call| call_line(call, width)));
        lines
    };
    // Only the invitation is prose. A call is cut to fit its line already.
    let body = Paragraph::new(lines).wrap(ratatui::widgets::Wrap { trim: true });
    frame.render_widget(body, inner);
}
