use ratatui::Frame;
use ratatui::layout::{Constraint, Layout};
use ratatui::style::Style;
use ratatui::text::{Line, Span};
use ratatui::widgets::{Clear, List, ListItem, Paragraph};
use unicode_width::UnicodeWidthStr;

use super::design;
use super::theme;
use crate::app::{self, App, GroupBy, HostListItem, PingStatus, TopPage, ViewMode};

/// Minimum terminal width to show the detail panel in detailed view mode.
const DETAIL_MIN_WIDTH: u16 = 95;

/// Format an RTT value in milliseconds for the PING column.
pub(crate) fn format_rtt(ms: u32) -> String {
    if ms >= 9_950 {
        "10s+".to_string()
    } else if ms >= 1_000 {
        format!("{:.1}s", ms as f64 / 1000.0)
    } else {
        format!("{}ms", ms)
    }
}

/// Build the update badge label, truncating the headline with ellipsis if needed.
/// `hint` is a full phrase and is shown as given.
/// `max_width` is the border area width (including border chars).
pub(super) fn build_update_label(
    ver: &str,
    headline: Option<&str>,
    hint: &str,
    max_width: u16,
) -> String {
    // Budget: area width minus 2 border chars and 1 char padding on each side
    let budget = (max_width as usize).saturating_sub(4);
    match headline {
        Some(hl) => {
            let full = format!(" v{}: {} ({}) ", ver, hl, hint);
            if full.width() <= budget {
                return full;
            }
            // Truncate headline to fit
            let prefix = format!(" v{}: ", ver);
            let suffix = format!(" ({}) ", hint);
            let hl_budget = budget
                .saturating_sub(prefix.width())
                .saturating_sub(suffix.width());
            if hl_budget >= 4 {
                let hl_trunc = super::truncate(hl, hl_budget);
                format!("{}{}{}", prefix, hl_trunc, suffix)
            } else {
                // Not enough room for headline: fall back to version-only
                format!(" v{} available, {} ", ver, hint)
            }
        }
        None => format!(" v{} available, {} ", ver, hint),
    }
}

/// Decorate a list-block with the update badge in the top border
/// (right-aligned) when an update is available; a no-op otherwise. Shared by the
/// overview tabs so the "update available" badge appears consistently on every
/// tab, not just the ones that hand-rolled it.
pub(super) fn with_update_badge(
    block: ratatui::widgets::Block<'static>,
    app: &App,
    width: u16,
) -> ratatui::widgets::Block<'static> {
    match app.update.available() {
        Some(ver) => {
            let label = build_update_label(ver, app.update.headline(), app.update.hint(), width);
            block.title_top(Line::from(Span::styled(label, theme::update_badge())).right_aligned())
        }
        None => block,
    }
}

const HOST_MIN: usize = 12;
/// Width of the row marker (indent + selection checkmark space).
const MARKER_WIDTH: usize = 2;

/// Column layout computed from the visible host list.
pub(crate) struct Columns {
    alias: usize,
    host: usize,
    tags: usize,
    history: usize,
    gap: usize,
    /// Flexible gap between left cluster (NAME+ADDRESS) and right cluster (TAGS+LAST).
    flex_gap: usize,
    /// True when detail panel is showing (ADDRESS column hidden).
    detail_mode: bool,
}

impl Columns {
    /// Add ~10% breathing room to a content-measured column width.
    /// Returns 0 for 0-width columns (no content = no column).
    fn padded(w: usize) -> usize {
        design::padded_usize(w)
    }

    fn compute(
        alias_w: usize,
        host_w: usize,
        host_min_w: usize,
        tags_w: usize,
        history_w: usize,
        content: usize,
        detail_mode: bool,
    ) -> Self {
        // All columns get ~110% of their content width for breathing room.
        // Alias has only a lower floor (8) so long aliases scale with the
        // terminal. The fit-pass below shrinks alias as a last resort when
        // the row would otherwise overflow.
        let mut alias = Self::padded(alias_w).max(8);
        // `host_min_w` is the irreducible width of the widest IP address in
        // the visible list. Truncating an IP yields garbage you cannot copy
        // or verify, so we treat IPs as must-fit data and shrink DNS-only
        // budget around them. When no IPs are present `host_min_w` is 0 and
        // behaviour collapses to the legacy `HOST_MIN` floor.
        let host_floor = host_min_w.max(HOST_MIN);
        let mut host = if detail_mode {
            0
        } else {
            Self::padded(host_w).max(host_floor)
        };
        let mut tags = if tags_w > 0 {
            Self::padded(tags_w).max(4)
        } else {
            0
        };
        let mut history = if history_w > 0 {
            Self::padded(history_w).max(4)
        } else {
            0
        };

        // Fixed gap between columns within a cluster
        let gap: usize = if content >= 120 { 3 } else { 2 };

        // Total width of the right cluster (TAGS, LAST + gaps)
        let right_cluster = |tags: usize, history: usize| -> usize {
            let mut w = 0usize;
            let mut n = 0usize;
            if tags > 0 {
                w += tags;
                n += 1;
            }
            if history > 0 {
                w += history;
                n += 1;
            }
            let gaps = if n > 1 { (n - 1) * gap } else { 0 };
            w + gaps
        };

        // Left cluster: highlight_symbol(1) + marker + status(2) + NAME [+ gap + ADDRESS]
        let left = if detail_mode {
            MARKER_WIDTH + 1 + 2 + alias
        } else {
            MARKER_WIDTH + 1 + 2 + alias + gap + host
        };

        // Total with minimum flex_gap = gap
        let mut rw = right_cluster(tags, history);

        // Hide right-cluster columns by priority: LAST → TAGS → ADDRESS
        if left + gap + rw > content && history > 0 {
            history = 0;
            rw = right_cluster(tags, history);
        }
        if left + gap + rw > content && tags > 0 {
            tags = 0;
            rw = right_cluster(tags, history);
        }
        // Shrink or hide ADDRESS (only when not in detail_mode, where it's already 0).
        // The shrink floor is `host_floor = max(host_min_w, HOST_MIN)` so any
        // visible IP renders without truncation; if even that does not fit we
        // hide the address column entirely (the IP/hostname is still in the
        // detail panel).
        if !detail_mode && host > 0 {
            let needed = MARKER_WIDTH + 1 + 2 + alias + gap + host + gap + rw;
            if needed > content {
                let excess = needed - content;
                if host.saturating_sub(excess) >= host_floor {
                    host = host.saturating_sub(excess);
                } else {
                    host = 0;
                }
            }
        }

        // Shrink NAME as a last resort. With the upper alias cap removed
        // long aliases use whatever room the row has; if even that is not
        // enough after the right cluster and ADDRESS have collapsed, the
        // alias itself shrinks here. `truncate(...)` in `push_name_column`
        // appends the ellipsis. We let the column drop below the 8-col
        // floor in this branch because the terminal is already too narrow
        // for normal use and any width is better than overflowing the row.
        let host_segment = if !detail_mode && host > 0 {
            gap + host
        } else {
            0
        };
        let rw_segment = if rw > 0 { gap + rw } else { 0 };
        let alias_needed = MARKER_WIDTH + 1 + 2 + alias + host_segment + rw_segment;
        if alias_needed > content {
            let excess = alias_needed - content;
            alias = alias.saturating_sub(excess);
        }

        // Flex gap: remaining space between left and right clusters
        let left_final = if detail_mode {
            MARKER_WIDTH + 1 + 2 + alias
        } else if host > 0 {
            MARKER_WIDTH + 1 + 2 + alias + gap + host
        } else {
            MARKER_WIDTH + 1 + 2 + alias
        };
        let flex_gap = if rw > 0 {
            content.saturating_sub(left_final + rw)
        } else {
            0
        };

        Columns {
            alias,
            host,
            tags,
            history,
            gap,
            flex_gap,
            detail_mode,
        }
    }
}

/// Compute the display width of the composite host label (hostname:port)
/// without allocating a String. Uses the hostname's Unicode width plus the
/// port suffix length when the port is non-default.
fn composite_host_width(host: &crate::ssh_config::model::HostEntry) -> usize {
    let w = host.hostname.width();
    if host.port == 22 {
        w
    } else {
        // ":NNNNN" — colon (1) + digit count
        w + 1 + digit_count(host.port)
    }
}

/// Composite width but only for hosts whose hostname is a literal IP
/// address. Returns 0 for DNS hostnames so they remain shrinkable in the
/// column-fit pass. IPs returned at full width — including the trailing
/// `↗` (ProxyJump) and `⇄` (tunnel) indicator glyphs the row renderer
/// appends after `hostname:port` — because the render budget in
/// `push_address_column` subtracts those indicator widths from the
/// hostname budget, and truncating an IP yields unusable data
/// (`192.168.…` cannot be copied or verified).
///
/// Recognises both bare (`2001:db8::1`) and bracketed (`[2001:db8::1]`)
/// IPv6 forms because OpenSSH requires brackets on IPv6 addresses that
/// share a line with a non-default port. `std::net::IpAddr::parse`
/// rejects brackets on its own, so we strip one matching pair before
/// attempting the parse.
fn composite_host_width_if_ip(host: &crate::ssh_config::model::HostEntry) -> usize {
    let raw = host.hostname.as_str();
    let unbracketed = raw
        .strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(raw);
    if unbracketed.parse::<std::net::IpAddr>().is_ok() {
        let has_jump = !host.proxy_jump.is_empty();
        let has_tunnels = host.tunnel_count > 0;
        let indicators = (if has_jump { 2 } else { 0 }) + (if has_tunnels { 2 } else { 0 });
        composite_host_width(host) + indicators
    } else {
        0
    }
}

fn digit_count(mut n: u16) -> usize {
    if n == 0 {
        return 1;
    }
    let mut count = 0;
    while n > 0 {
        count += 1;
        n /= 10;
    }
    count
}

/// Build composite host label: hostname:port (only showing non-default parts).
#[cfg(test)]
fn composite_host_label(host: &crate::ssh_config::model::HostEntry) -> String {
    let mut s = String::new();
    s.push_str(&host.hostname);
    if host.port != 22 {
        s.push(':');
        s.push_str(&host.port.to_string());
    }
    s
}

pub fn render(frame: &mut Frame, app: &mut App, spinner_tick: u64, detail_progress: Option<f32>) {
    let area = frame.area();

    let is_searching = app.search.query().is_some();
    let is_tagging = app.tags.input().is_some();
    // Top navigation bar: always visible. Bordered block with three slots:
    // [purple brand] [hosts (N)] [tunnels (M)]. Top + content + bottom = 3 rows.
    let top_bar_height: u16 = 3;

    // Layout: top nav bar + host list + optional input bar + footer/status
    let chunks = if is_searching || is_tagging {
        Layout::vertical([
            Constraint::Length(top_bar_height),
            Constraint::Min(5),    // Host list (maximized)
            Constraint::Length(1), // Search/tag bar
            Constraint::Length(1), // Footer or status message
        ])
        .split(area)
    } else {
        Layout::vertical([
            Constraint::Length(top_bar_height),
            Constraint::Min(5),    // Host list (maximized)
            Constraint::Length(1), // Footer or status message
        ])
        .split(area)
    };

    render_top_bar(frame, app, chunks[0]);

    let content_area = chunks[1];
    let target_detail =
        app.hosts_state.view_mode() == ViewMode::Detailed && content_area.width >= DETAIL_MIN_WIDTH;
    let full_detail_width = if content_area.width >= 140 {
        46u16
    } else {
        40u16
    };

    // Calculate detail width: interpolated during animation, instant otherwise.
    let detail_width = if content_area.width >= DETAIL_MIN_WIDTH {
        if let Some(progress) = detail_progress {
            (progress * full_detail_width as f32).round() as u16
        } else if target_detail {
            full_detail_width
        } else {
            0
        }
    } else {
        0
    };
    let use_detail = detail_width > 0;

    // Minimum width before we render detail content (border + 1 char padding)
    const DETAIL_RENDER_MIN: u16 = 8;

    let (list_area, detail_area) = if use_detail {
        let [left, right] =
            Layout::horizontal([Constraint::Fill(1), Constraint::Length(detail_width)])
                .areas(content_area);
        (left, Some(right))
    } else {
        (content_area, None)
    };

    if is_searching {
        render_search_list(frame, app, list_area, spinner_tick);
        render_search_bar(frame, app, chunks[2]);
        let spans = search_footer_spans(chunks[3].width);
        super::render_footer_with_status(frame, chunks[3], spans, app);
    } else if is_tagging {
        render_display_list(frame, app, list_area, spinner_tick);
        render_tag_bar(frame, app, chunks[2]);
        super::render_footer_with_status(frame, chunks[3], tag_footer_spans(), app);
    } else {
        render_display_list(frame, app, list_area, spinner_tick);
        let spans = if app.is_match_block_selected() {
            match_block_footer_spans(target_detail)
        } else if app.is_pattern_selected() {
            pattern_footer_spans(target_detail)
        } else {
            footer_spans(
                target_detail,
                app.ping.filter_down_only(),
                !app.hosts_state.multi_select().is_empty(),
            )
        };
        super::render_footer_with_help(frame, chunks[2], spans, app);
    }

    if let Some(detail) = detail_area {
        if detail.width >= DETAIL_RENDER_MIN {
            super::detail_panel::render(frame, app, detail, spinner_tick);
        } else {
            // During animation: render empty bordered area (no title) alongside
            // the main list. Uses `main_block_line(Line::default())` so the
            // border style/type stay consistent with the main host-list block.
            let block = design::main_block_line(Line::default());
            frame.render_widget(block, detail);
        }
    }
}

/// Gap between the brand badge and the first page tab, and between page
/// tabs. Wide enough that the underline on the active tab cannot visually
/// touch the brand badge or a neighbouring tab and the eye reads each item
/// as a discrete entry rather than a run-on label.
const TOP_BAR_GAP: usize = 6;

/// The narrowest gap that still reads as a space between two tabs.
const TOP_BAR_GAP_MIN: usize = 2;

const TOP_BAR_BRAND: &str = " purple ";

/// The page tabs in the order Tab cycles through them.
const TOP_BAR_PAGES: [(TopPage, &str); 6] = [
    (TopPage::Hosts, "hosts"),
    (TopPage::Tunnels, "tunnels"),
    (TopPage::Containers, "containers"),
    (TopPage::Snippets, "snippets"),
    (TopPage::Keys, "keys"),
    (TopPage::Ai, "ai"),
];

/// The gap that lets the whole bar fit in `width` columns: the full gap when
/// there is room, down to `TOP_BAR_GAP_MIN` on a narrow terminal.
/// `extra` is the width of what follows the last label.
pub(crate) fn top_bar_gap(width: u16, extra: usize) -> usize {
    let labels: usize = TOP_BAR_BRAND.len()
        + extra
        + TOP_BAR_PAGES
            .iter()
            .map(|(_, label)| label.len())
            .sum::<usize>();
    let room = (width as usize).saturating_sub(labels) / TOP_BAR_PAGES.len();
    room.clamp(TOP_BAR_GAP_MIN, TOP_BAR_GAP)
}

/// The gap on a terminal too narrow for `TOP_BAR_GAP_MIN`, where the tabs
/// still have to read as separate words.
const TOP_BAR_GAP_TIGHT: usize = 1;

/// Columns the page tabs take with `gap` between them and `extra` behind the
/// last label.
fn top_bar_tabs_width(gap: usize, extra: usize) -> usize {
    let labels: usize = TOP_BAR_PAGES.iter().map(|(_, label)| label.len()).sum();
    labels + extra + gap * (TOP_BAR_PAGES.len() - 1)
}

/// Whether the brand badge shows and the gap between the tabs. The marks
/// behind `ai` carry state, so on a narrow terminal the badge gives way
/// first and the gap after it.
fn top_bar_layout(width: u16, extra: usize) -> (bool, usize) {
    let gap = top_bar_gap(width, extra);
    let width = width as usize;
    if TOP_BAR_BRAND.len() + gap + top_bar_tabs_width(gap, extra) <= width {
        (true, gap)
    } else if top_bar_tabs_width(TOP_BAR_GAP_MIN, extra) <= width {
        (false, TOP_BAR_GAP_MIN)
    } else {
        (false, TOP_BAR_GAP_TIGHT)
    }
}

/// What follows the `ai` label on every page: how many calls wait for an
/// answer, then the paused glyph. Both read without color.
fn ai_tab_marks(app: &App) -> Vec<Span<'static>> {
    let mut marks = Vec::new();
    let waiting = app.ai.requests().len();
    if waiting > 0 {
        marks.push(Span::styled(
            format!(" ({waiting})"),
            theme::warning().add_modifier(ratatui::style::Modifier::BOLD),
        ));
    }
    if app.ai.policy().paused {
        marks.push(Span::styled(
            format!(" {}", design::ICON_PAUSED),
            theme::warning(),
        ));
    }
    marks
}

/// Top navigation bar: always-visible block holding the brand badge plus
/// page tabs. Layout: " purple "(brand_badge)      hosts      tunnels.
/// Page labels render without surrounding spaces so the active-tab underline
/// hugs the letters; the brand badge keeps its inner padding because it is
/// a solid colour fill.
/// The gap between the tabs follows `width`, see [`top_bar_gap`].
pub(crate) fn top_bar_spans_for(app: &App, width: u16) -> Vec<Span<'static>> {
    let marks = ai_tab_marks(app);
    let marks_width: usize = marks.iter().map(|mark| mark.content.chars().count()).sum();
    let (brand, gap) = top_bar_layout(width, marks_width);
    let gap = " ".repeat(gap);
    let mut spans = Vec::new();
    if brand {
        spans.push(Span::styled(TOP_BAR_BRAND, theme::brand_badge()));
    }
    for (page, label) in TOP_BAR_PAGES {
        if brand || page != TOP_BAR_PAGES[0].0 {
            spans.push(Span::raw(gap.clone()));
        }
        let style = if app.top_page == page {
            theme::nav_active()
        } else {
            theme::muted()
        };
        spans.push(Span::styled(label, style));
    }
    spans.extend(marks);
    spans
}

fn render_top_bar(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let block = design::main_block_line(Line::default());
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Single-line content offset by one column so the first slot does not
    // butt against the rounded border. Matches the inset of the legacy Tabs
    // widget that previously rendered here.
    let content_area = ratatui::layout::Rect::new(
        inner.x.saturating_add(1),
        inner.y,
        inner.width.saturating_sub(1),
        1,
    );
    // Wipe the row to default style (no modifiers) before drawing the tab
    // labels. macOS Terminal does not flush underline pixels on a pure SGR
    // diff: a cell that goes from UNDERLINED to non-UNDERLINED with the
    // same glyph keeps its underline until a full cell repaint is forced.
    // The Clear pass writes a space + default style first, which makes the
    // glyph change between frames and forces Terminal.app to repaint the
    // underline-pixel buffer. Modern terminals are unaffected.
    frame.render_widget(Clear, content_area);
    let line = Line::from(top_bar_spans_for(app, content_area.width));
    frame.render_widget(Paragraph::new(line), content_area);
}

fn render_display_list(
    frame: &mut Frame,
    app: &mut App,
    area: ratatui::layout::Rect,
    spinner_tick: u64,
) {
    // Brand badge moved to the top navigation bar. The block title now leads
    // with just the visible host count, optionally followed by state badges.
    let visible_count = app
        .hosts_state
        .display_list()
        .iter()
        .filter(|i| i.is_selectable())
        .count();
    let mut title_spans = vec![Span::styled(format!(" {} ", visible_count), theme::bold())];
    if app.tags.input().is_some() {
        title_spans.push(Span::styled("── ", theme::muted()));
        title_spans.push(Span::styled(" TAGGING ", theme::brand_badge()));
    } else if !app.hosts_state.multi_select().is_empty() {
        title_spans.push(Span::styled("── ", theme::muted()));
        title_spans.push(Span::styled(
            format!(" {} SELECTED ", app.hosts_state.multi_select().len()),
            theme::brand_badge(),
        ));
    } else {
        // Health summary after count (scoped to visible hosts when group filter active)
        let health = if app.hosts_state.group_filter().is_some() {
            let visible_aliases =
                app.hosts_state
                    .display_list()
                    .iter()
                    .filter_map(|item| match item {
                        HostListItem::Host { index } => {
                            app.hosts_state.list().get(*index).map(|h| h.alias.as_str())
                        }
                        _ => None,
                    });
            app::health_summary_spans_for(app.ping.status_map(), visible_aliases)
        } else {
            app::health_summary_spans(app.ping.status_map(), app.hosts_state.list())
        };
        if !health.is_empty() {
            title_spans.push(Span::styled("── ", theme::muted()));
            title_spans.extend(health);
            title_spans.push(Span::raw(" "));
        }
        // Group filter label
        if let Some(ref filter) = app.hosts_state.group_filter() {
            title_spans.push(Span::styled("── ", theme::muted()));
            title_spans.push(Span::styled(format!("{} ", filter), theme::muted()));
        }
    }
    let title = Line::from(title_spans);

    let update_title = app.update.available().map(|ver| {
        let label = build_update_label(ver, app.update.headline(), app.update.hint(), area.width);
        Line::from(Span::styled(label, theme::update_badge()))
    });

    let url_label = Line::from(Span::styled(" getpurple.sh ", theme::muted()));

    if app.hosts_state.list().is_empty() {
        // Compound multi-span title: use `main_block_line` so the helper owns
        // the border style/type and we only supply the pre-built `Line`.
        let mut block =
            design::main_block_line(title).title_bottom(url_label.clone().right_aligned());
        if let Some(update) = update_title {
            block = block.title_top(update.right_aligned());
        }
        // Welcome overlay paints its own first-run experience on top of
        // this block, so leave the block frame bare in that case.
        if matches!(app.screen, app::Screen::Welcome { .. }) {
            frame.render_widget(block, area);
            return;
        }
        frame.render_widget(block, area);
        let hints = [
            ("a", crate::messages::TAB_EMPTY_HOSTS_HINT_ADD),
            ("S", crate::messages::TAB_EMPTY_HOSTS_HINT_SYNC),
        ];
        let explainer = crate::messages::tab_empty_hosts_explainer(&app.config_path_display());
        let empty = design::TabEmpty {
            card_title: "Hosts",
            headline: crate::messages::TAB_EMPTY_HOSTS_HEADLINE,
            explainer: &explainer,
            hints: &hints,
        };
        design::render_tab_empty(frame, area, &empty);
        return;
    }

    // Build block and render border separately for column header.
    // Compound multi-span title: use `main_block_line`.
    let mut block = design::main_block_line(title).title_bottom(url_label.right_aligned());
    if let Some(update) = update_title {
        block = block.title_top(update.right_aligned());
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

    // Compute column layout
    let content_width = (inner.width as usize).saturating_sub(2); // -1 right margin, -1 left margin
    // Detail mode: detail panel is visible when ViewMode::Detailed and terminal is wide enough.
    let detail_mode =
        app.hosts_state.view_mode() == ViewMode::Detailed && frame.area().width >= DETAIL_MIN_WIDTH;
    let alias_w = app
        .hosts_state
        .list()
        .iter()
        .map(|h| h.alias.width())
        .max()
        .unwrap_or(8);
    let host_w = app
        .hosts_state
        .list()
        .iter()
        .map(composite_host_width)
        .max()
        .unwrap_or(12);
    let host_min_w = app
        .hosts_state
        .list()
        .iter()
        .map(composite_host_width_if_ip)
        .max()
        .unwrap_or(0);
    let tags_w = app
        .hosts_state
        .list()
        .iter()
        .map(|h| host_tags_width(h, app.hosts_state.group_by(), detail_mode))
        .max()
        .unwrap_or(0);
    // history_w requires formatting a timestamp per host, which allocates a
    // String each call. The result only changes when `history` does, so cache
    // it and reuse across frames until invalidated.
    let history_w = if let Some(w) = app.hosts_state.render_cache().history_width {
        w
    } else {
        let w = app
            .hosts_state
            .list()
            .iter()
            .filter_map(|h| app.history.entry(&h.alias))
            .map(|e| crate::history::ConnectionHistory::format_time_ago(e.last_connected))
            .filter(|s| !s.is_empty())
            .map(|s| s.width())
            .max()
            .unwrap_or(0);
        app.hosts_state.render_cache_mut().history_width = Some(w);
        w
    };
    let cols = Columns::compute(
        alias_w,
        host_w,
        host_min_w,
        tags_w,
        history_w,
        content_width,
        detail_mode,
    );

    // Column header + underline + list body
    let [header_area, underline_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);

    render_header(frame, header_area, &cols, app.hosts_state.sort_mode());
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(underline_area.width as usize),
            theme::muted(),
        )),
        underline_area,
    );

    // Pre-build group alias map for health summaries (avoids O(N²) scan).
    // Cached on App and reused across frames until the display list or hosts
    // change — rebuild cost is only paid once per mutation instead of every
    // render tick during animations.
    if app.hosts_state.render_cache().group_alias_map.is_none() {
        let mut map: std::collections::HashMap<String, Vec<String>> =
            std::collections::HashMap::new();
        let mut current_group: Option<String> = None;
        for item in app.hosts_state.display_list() {
            match item {
                HostListItem::GroupHeader(text) => {
                    current_group = Some(text.clone());
                }
                HostListItem::Host { index } => {
                    if let (Some(group), Some(host)) =
                        (current_group.as_ref(), app.hosts_state.list().get(*index))
                    {
                        map.entry(group.clone())
                            .or_default()
                            .push(host.alias.clone());
                    }
                }
                _ => {}
            }
        }
        app.hosts_state.render_cache_mut().group_alias_map = Some(map);
    }
    let group_alias_map = app
        .hosts_state
        .render_cache()
        .group_alias_map
        .as_ref()
        .expect("group_alias_map populated above");

    let mut items: Vec<ListItem> = Vec::with_capacity(app.hosts_state.display_list().len());
    for item in app.hosts_state.display_list() {
        match item {
            HostListItem::GroupHeader(text) => {
                let upper = text.to_uppercase();
                let count = app
                    .hosts_state
                    .group_host_counts()
                    .get(text.as_str())
                    .copied()
                    .unwrap_or(0);
                let prefix = format!("── {} ({}) ", upper, count);
                // Subtract 1 for the highlight symbol gutter that ratatui
                // prepends to every ListItem.
                let available = content_width.saturating_sub(1);

                // Build health summary for this group's hosts (uses pre-built map)
                let aliases: &[String] = group_alias_map
                    .get(text.as_str())
                    .map(|v| v.as_slice())
                    .unwrap_or(&[]);
                let health_spans = app::health_summary_spans_for(
                    app.ping.status_map(),
                    aliases.iter().map(String::as_str),
                );

                if health_spans.is_empty() {
                    // No pings: just name + count + fill dashes
                    let fill_width = available.saturating_sub(prefix.width());
                    let line = Line::from(vec![
                        Span::styled(prefix, theme::bold()),
                        Span::styled("─".repeat(fill_width), theme::muted()),
                    ]);
                    items.push(ListItem::new(line));
                } else {
                    // With health: name (count) ── health_summary ─────
                    let separator = "── ";
                    let health_text_width: usize =
                        health_spans.iter().map(|s| s.content.width()).sum();
                    let fill_width = available
                        .saturating_sub(prefix.width())
                        .saturating_sub(separator.width())
                        .saturating_sub(health_text_width);
                    let mut spans = vec![
                        Span::styled(prefix, theme::bold()),
                        Span::styled("── ", theme::muted()),
                    ];
                    spans.extend(health_spans);
                    if fill_width > 0 {
                        spans.push(Span::styled("─".repeat(fill_width), theme::muted()));
                    }
                    items.push(ListItem::new(Line::from(spans)));
                }
            }
            HostListItem::Host { index } => {
                if let Some(host) = app.hosts_state.list().get(*index) {
                    let tunnel_active = app.tunnels.active_contains(&host.alias);
                    let item_ctx = HostItemContext {
                        ping_status: app.ping.status_map(),
                        history: &app.history,
                        tunnel_active,
                        query: None,
                        cols: &cols,
                        multi_selected: app.hosts_state.multi_select().contains(index),
                        group_by: app.hosts_state.group_by(),
                        detail_mode,
                        spinner_tick,
                    };
                    let list_item = build_host_item(host, &item_ctx);
                    items.push(list_item);
                } else {
                    items.push(ListItem::new(Line::from(Span::raw(""))));
                }
            }
            HostListItem::Pattern { index } => {
                if let Some(pattern) = app.hosts_state.patterns().get(*index) {
                    items.push(build_pattern_item(pattern, &cols));
                } else {
                    items.push(ListItem::new(Line::from(Span::raw(""))));
                }
            }
            HostListItem::MatchBlock { index } => {
                if let Some(block) = app.hosts_state.match_blocks().get(*index) {
                    items.push(build_match_block_item(block, &cols));
                } else {
                    items.push(ListItem::new(Line::from(Span::raw(""))));
                }
            }
        }
    }

    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::HOST_HIGHLIGHT);

    frame.render_stateful_widget(list, list_area, app.ui.list_state_mut());
}

fn render_search_list(
    frame: &mut Frame,
    app: &mut App,
    area: ratatui::layout::Rect,
    spinner_tick: u64,
) {
    let total_results = app.search_result_count();
    let total = app.hosts_state.list().len()
        + app.hosts_state.patterns().len()
        + app.hosts_state.match_blocks().len();
    let title = Line::from(vec![Span::styled(
        format!(" search: {}/{} ", total_results, total),
        theme::bold(),
    )]);

    let update_title = app.update.available().map(|ver| {
        let label = build_update_label(ver, app.update.headline(), app.update.hint(), area.width);
        Line::from(Span::styled(label, theme::update_badge()))
    });

    let url_label = Line::from(Span::styled(" getpurple.sh ", theme::muted()));

    if total_results == 0 {
        // Compound multi-span title: use `search_block_line`.
        let mut block =
            design::search_block_line(title).title_bottom(url_label.clone().right_aligned());
        if let Some(update) = update_title {
            block = block.title_top(update.right_aligned());
        }
        let empty_msg =
            Paragraph::new(design::empty_line("No matches. Try a different search.")).block(block);
        frame.render_widget(empty_msg, area);
        return;
    }

    // Compound multi-span title: use `search_block_line`.
    let mut block = design::search_block_line(title).title_bottom(url_label.right_aligned());
    if let Some(update) = update_title {
        block = block.title_top(update.right_aligned());
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);

    let content_width = (inner.width as usize).saturating_sub(2); // -1 right margin, -1 left margin
    let filtered_hosts = || {
        app.search
            .filtered_indices()
            .iter()
            .filter_map(|&i| app.hosts_state.list().get(i))
    };
    // Pattern and Match rows share the NAME column, so their names count too.
    let pattern_names = app
        .search
        .filtered_pattern_indices()
        .iter()
        .filter_map(|&i| app.hosts_state.patterns().get(i))
        .map(|p| p.pattern.width());
    let match_names = app
        .search
        .filtered_match_indices()
        .iter()
        .filter_map(|&i| app.hosts_state.match_blocks().get(i))
        .map(|m| m.criteria_text.width());
    let alias_w = filtered_hosts()
        .map(|h| h.alias.width())
        .chain(pattern_names)
        .chain(match_names)
        .max()
        .unwrap_or(8);
    let host_w = filtered_hosts()
        .map(composite_host_width)
        .max()
        .unwrap_or(12);
    let host_min_w = filtered_hosts()
        .map(composite_host_width_if_ip)
        .max()
        .unwrap_or(0);
    let tags_w = filtered_hosts()
        .map(|h| host_tags_width(h, app.hosts_state.group_by(), false))
        .max()
        .unwrap_or(0);
    let history_w = filtered_hosts()
        .filter_map(|h| app.history.entry(&h.alias))
        .map(|e| crate::history::ConnectionHistory::format_time_ago(e.last_connected))
        .filter(|s| !s.is_empty())
        .map(|s| s.width())
        .max()
        .unwrap_or(0);
    let cols = Columns::compute(
        alias_w,
        host_w,
        host_min_w,
        tags_w,
        history_w,
        content_width,
        false,
    );

    let [header_area, underline_area, list_area] = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Min(1),
    ])
    .areas(inner);

    render_header(frame, header_area, &cols, app.hosts_state.sort_mode());
    frame.render_widget(
        Paragraph::new(Span::styled(
            "─".repeat(underline_area.width as usize),
            theme::muted(),
        )),
        underline_area,
    );

    let query = app.search.query();
    let mut items: Vec<ListItem> = Vec::with_capacity(total_results);
    for &idx in app.search.filtered_indices().iter() {
        if let Some(host) = app.hosts_state.list().get(idx) {
            let tunnel_active = app.tunnels.active_contains(&host.alias);
            let item_ctx = HostItemContext {
                ping_status: app.ping.status_map(),
                history: &app.history,
                tunnel_active,
                query,
                cols: &cols,
                multi_selected: app.hosts_state.multi_select().contains(&idx),
                group_by: app.hosts_state.group_by(),
                detail_mode: false,
                spinner_tick,
            };
            let list_item = build_host_item(host, &item_ctx);
            items.push(list_item);
        }
    }
    for &idx in app.search.filtered_pattern_indices().iter() {
        if let Some(pattern) = app.hosts_state.patterns().get(idx) {
            items.push(build_pattern_item(pattern, &cols));
        }
    }
    for &idx in app.search.filtered_match_indices().iter() {
        if let Some(block) = app.hosts_state.match_blocks().get(idx) {
            items.push(build_match_block_item(block, &cols));
        }
    }

    let list = List::new(items)
        .highlight_style(theme::selected_row())
        .highlight_symbol(design::HOST_HIGHLIGHT);

    frame.render_stateful_widget(list, list_area, app.ui.list_state_mut());
}

fn render_header(
    frame: &mut Frame,
    area: ratatui::layout::Rect,
    cols: &Columns,
    sort_mode: crate::app::SortMode,
) {
    use crate::app::SortMode;
    let style = theme::bold();
    let gap = " ".repeat(cols.gap);
    let flex = " ".repeat(cols.flex_gap);

    // Sort indicator: ▾ next to the active sort column
    let name_sort = matches!(sort_mode, SortMode::AlphaAlias);
    let host_sort = matches!(sort_mode, SortMode::AlphaHostname);
    let last_sort = matches!(sort_mode, SortMode::MostRecent | SortMode::Frecency);

    let mut spans = vec![Span::styled(
        format!(
            "{}{:<width$}",
            " ".repeat(MARKER_WIDTH + 1 + 2),
            if name_sort { "NAME \u{25BE}" } else { "NAME" },
            width = cols.alias
        ),
        style,
    )];
    // ADDRESS column (hidden in detail_mode)
    if !cols.detail_mode && cols.host > 0 {
        spans.push(Span::raw(gap.as_str()));
        spans.push(Span::styled(
            format!(
                "{:<width$}",
                if host_sort {
                    "ADDRESS \u{25BE}"
                } else {
                    "ADDRESS"
                },
                width = cols.host
            ),
            style,
        ));
    }
    // Flex gap between left and right cluster
    if cols.flex_gap > 0 {
        spans.push(Span::raw(flex.as_str()));
    }
    if cols.tags > 0 {
        spans.push(Span::styled(
            format!("{:<width$}", "TAGS", width = cols.tags),
            style,
        ));
        spans.push(Span::raw(gap.as_str()));
    }
    if cols.history > 0 {
        spans.push(Span::styled(
            format!("{:>width$}", "LAST", width = cols.history),
            style,
        ));
        if last_sort {
            spans.push(Span::styled(design::SORT_DESC, style));
        }
    }
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

/// Compute the display width of a host's tags (up to 3 tags, no # prefix).
fn host_tags_width(
    host: &crate::ssh_config::model::HostEntry,
    group_by: &crate::app::GroupBy,
    detail_mode: bool,
) -> usize {
    let tags = crate::app::select_display_tags(host, group_by, detail_mode);
    let mut w = 0usize;
    for tag in &tags {
        if w > 0 {
            w += 1; // space separator
        }
        w += tag.name.width();
    }
    w
}

pub(crate) struct HostItemContext<'a> {
    pub ping_status: &'a std::collections::HashMap<String, PingStatus>,
    pub history: &'a crate::history::ConnectionHistory,
    pub tunnel_active: bool,
    pub query: Option<&'a str>,
    pub cols: &'a Columns,
    pub multi_selected: bool,
    pub group_by: &'a GroupBy,
    pub detail_mode: bool,
    pub spinner_tick: u64,
}

fn build_host_item<'a>(
    host: &'a crate::ssh_config::model::HostEntry,
    ctx: &HostItemContext<'_>,
) -> ListItem<'a> {
    let q = ctx.query.unwrap_or("");
    let gap = " ".repeat(ctx.cols.gap);

    let alias_matches = !q.is_empty() && app::contains_ci(&host.alias, q);
    let host_matches = !alias_matches
        && !q.is_empty()
        && (app::contains_ci(&host.hostname, q) || app::contains_ci(&host.user, q));

    let has_jump = !host.proxy_jump.is_empty();
    let has_tunnels = ctx.tunnel_active || host.tunnel_count > 0;
    let alias_style = if alias_matches {
        theme::highlight_bold()
    } else if host.stale.is_some() {
        theme::muted()
    } else {
        theme::bold()
    };

    let mut spans: Vec<Span> = Vec::with_capacity(16);
    push_name_column(&mut spans, host, ctx, alias_style, has_jump, has_tunnels);

    if ctx.cols.host > 0 {
        spans.push(Span::raw(gap.clone()));
        push_address_column(&mut spans, host, ctx, has_jump, has_tunnels, host_matches);
    }

    if ctx.cols.flex_gap > 0 {
        spans.push(Span::raw(" ".repeat(ctx.cols.flex_gap)));
    }

    if ctx.cols.tags > 0 {
        let tag_matches = !q.is_empty() && !alias_matches && !host_matches;
        build_tag_column(
            &mut spans,
            host,
            ctx.group_by,
            ctx.detail_mode,
            tag_matches,
            q,
            ctx.cols.tags,
        );
        if ctx.cols.history > 0 {
            // Final use of `gap` — consume rather than clone.
            spans.push(Span::raw(gap));
        }
    }

    if ctx.cols.history > 0 {
        push_history_column(&mut spans, host, ctx);
    }

    ListItem::new(Line::from(spans))
}

/// Render the NAME column: selection marker, ping status glyph and alias.
/// In detail mode (where the ADDRESS column is hidden) the proxy-jump and
/// tunnel indicators are appended here so they stay visible.
fn push_name_column<'a>(
    spans: &mut Vec<Span<'a>>,
    host: &'a crate::ssh_config::model::HostEntry,
    ctx: &HostItemContext<'_>,
    alias_style: Style,
    has_jump: bool,
    has_tunnels: bool,
) {
    let marker: String = if ctx.multi_selected {
        format!(" {}", design::ICON_SUCCESS)
    } else {
        "  ".to_string()
    };
    spans.push(Span::styled(marker, alias_style));

    // Status indicator (2 chars wide): dual-encoded glyph (color + shape).
    let ping = ctx.ping_status.get(&host.alias);
    let glyph = app::status_glyph(ping, ctx.spinner_tick);
    let style = match ping {
        Some(PingStatus::Reachable { .. }) => theme::online_dot_pulsing(ctx.spinner_tick),
        Some(PingStatus::Slow { .. }) => theme::warning(),
        Some(PingStatus::Unreachable) => theme::error(),
        // Skipped: style unused (glyph is empty → Span::raw), kept for exhaustive match
        Some(PingStatus::Checking) | Some(PingStatus::Skipped) | None => theme::muted(),
    };
    spans.push(if glyph.is_empty() {
        Span::raw("  ")
    } else {
        Span::styled(format!("{} ", glyph), style)
    });

    if ctx.cols.detail_mode {
        let indicator_w = (if has_jump { 2 } else { 0 }) + (if has_tunnels { 2 } else { 0 });
        let alias_budget = ctx.cols.alias.saturating_sub(indicator_w);
        let alias_truncated = super::truncate(&host.alias, alias_budget);
        let alias_w = alias_truncated.width();
        spans.push(Span::styled(alias_truncated, alias_style));
        push_proxy_tunnel_indicators(spans, host, ctx.tunnel_active, has_jump, has_tunnels);
        let pad = ctx.cols.alias.saturating_sub(alias_w + indicator_w);
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
    } else {
        let alias_truncated = super::truncate(&host.alias, ctx.cols.alias);
        spans.push(Span::styled(
            format!("{:<width$}", alias_truncated, width = ctx.cols.alias),
            alias_style,
        ));
    }
}

/// Render the ADDRESS column: hostname, optional port suffix and proxy-jump
/// and tunnel indicators. Budgets hostname width so suffix + indicators fit.
fn push_address_column<'a>(
    spans: &mut Vec<Span<'a>>,
    host: &'a crate::ssh_config::model::HostEntry,
    ctx: &HostItemContext<'_>,
    has_jump: bool,
    has_tunnels: bool,
    host_matches: bool,
) {
    let has_port = host.port != 22;
    let port_suffix = if has_port {
        format!(":{}", host.port)
    } else {
        String::new()
    };
    let port_suffix_w = port_suffix.width();
    let jump_w = if has_jump { 2 } else { 0 };
    let tunnel_w = if has_tunnels { 2 } else { 0 };
    let suffix_w = port_suffix_w + jump_w + tunnel_w;
    let hostname_budget = ctx.cols.host.saturating_sub(suffix_w);

    let trunc = super::truncate(&host.hostname, hostname_budget);
    let mut host_used = trunc.width();
    let hostname_style = if host_matches {
        theme::highlight_bold()
    } else {
        theme::muted()
    };
    spans.push(Span::styled(trunc, hostname_style));

    if has_port {
        spans.push(Span::styled(port_suffix, theme::muted()));
        host_used += port_suffix_w;
    }
    push_proxy_tunnel_indicators(spans, host, ctx.tunnel_active, has_jump, has_tunnels);
    if has_jump {
        host_used += 2;
    }
    if has_tunnels {
        host_used += 2;
    }

    let host_pad = ctx.cols.host.saturating_sub(host_used);
    if host_pad > 0 {
        spans.push(Span::raw(" ".repeat(host_pad)));
    }
}

/// Append the proxy-jump (↗) and tunnel (⇄) indicator spans. Error colour
/// on self-referencing ProxyJump; accent colour when a tunnel is active.
fn push_proxy_tunnel_indicators<'a>(
    spans: &mut Vec<Span<'a>>,
    host: &crate::ssh_config::model::HostEntry,
    tunnel_active: bool,
    has_jump: bool,
    has_tunnels: bool,
) {
    if has_jump {
        let jump_style =
            if crate::ssh_config::model::proxy_jump_contains_self(&host.proxy_jump, &host.alias) {
                theme::error() // self-referencing loop
            } else {
                theme::muted()
            };
        spans.push(Span::styled(" \u{2197}", jump_style)); // ↗
    }
    if has_tunnels {
        let tunnel_style = if tunnel_active {
            theme::tunnel_active()
        } else {
            theme::muted() // dim when configured but not running
        };
        spans.push(Span::styled(" \u{21C4}", tunnel_style)); // ⇄
    }
}

/// Render the right-aligned LAST (history) column. Shows `-` when the host
/// has never been connected to.
fn push_history_column<'a>(
    spans: &mut Vec<Span<'a>>,
    host: &crate::ssh_config::model::HostEntry,
    ctx: &HostItemContext<'_>,
) {
    let ago = ctx
        .history
        .entry(&host.alias)
        .map(|e| crate::history::ConnectionHistory::format_time_ago(e.last_connected))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "-".to_string());
    spans.push(Span::styled(
        format!("{:>width$}", ago, width = ctx.cols.history),
        theme::muted(),
    ));
}

/// Prefix for a pattern row, in the brand accent.
const PATTERN_ROW_PREFIX: &str = "* ";
/// Prefix for a Match row. The tilde reads as conditional.
const MATCH_ROW_PREFIX: &str = "~ ";

fn build_pattern_item<'a>(
    pattern: &'a crate::ssh_config::model::PatternEntry,
    cols: &Columns,
) -> ListItem<'a> {
    let row = ConfigBlockRow {
        prefix: Span::styled(PATTERN_ROW_PREFIX, theme::accent_bold()),
        name: &pattern.pattern,
        hostname: &pattern.hostname,
        tags: &pattern.tags,
    };
    build_config_block_item(&row, cols)
}

fn build_match_block_item<'a>(
    block: &'a crate::ssh_config::model::MatchBlockEntry,
    cols: &Columns,
) -> ListItem<'a> {
    let row = ConfigBlockRow {
        prefix: Span::styled(MATCH_ROW_PREFIX, theme::muted()),
        name: &block.criteria_text,
        hostname: &block.hostname,
        tags: &block.tags,
    };
    build_config_block_item(&row, cols)
}

/// A list row for a config block that is not a host: a pattern or a Match block.
struct ConfigBlockRow<'r> {
    prefix: Span<'static>,
    name: &'r str,
    hostname: &'r str,
    tags: &'r [String],
}

fn build_config_block_item<'a>(row: &ConfigBlockRow<'_>, cols: &Columns) -> ListItem<'a> {
    ListItem::new(Line::from(config_block_spans(row, cols)))
}

fn config_block_spans(row: &ConfigBlockRow<'_>, cols: &Columns) -> Vec<Span<'static>> {
    let gap = " ".repeat(cols.gap);
    let mut spans: Vec<Span<'static>> = Vec::with_capacity(12);

    // NAME column: marker(2) + status area used as the prefix(2) + name at full
    // width. This matches host item layout: marker(2) + status(2) + alias.
    spans.push(Span::styled("  ", theme::muted())); // marker area (2 chars)
    spans.push(row.prefix.clone());

    // Without a hostname the ADDRESS column stays empty, so a long name runs on
    // into it and the flexible gap. One gap stays free before TAGS.
    let address_room = if cols.host > 0 {
        cols.gap + cols.host
    } else {
        0
    };
    let free_width = cols.alias + address_room + cols.flex_gap;
    if row.hostname.is_empty() && row.name.width() > cols.alias {
        let budget = free_width.saturating_sub(cols.gap).max(cols.alias);
        let name = super::truncate(row.name, budget);
        let pad = free_width.saturating_sub(name.width());
        spans.push(Span::styled(name, theme::muted()));
        if pad > 0 {
            spans.push(Span::raw(" ".repeat(pad)));
        }
        push_config_block_tail(&mut spans, row, cols);
        return spans;
    }

    let name_trunc = super::truncate(row.name, cols.alias);
    spans.push(Span::styled(
        format!("{:<width$}", name_trunc, width = cols.alias),
        theme::muted(),
    ));

    // ADDRESS column: hostname if present, else empty (hidden in detail_mode)
    if cols.host > 0 {
        spans.push(Span::raw(gap.clone()));
        let host_display = if !row.hostname.is_empty() {
            super::truncate(row.hostname, cols.host)
        } else {
            String::new()
        };
        let host_used = UnicodeWidthStr::width(host_display.as_str());
        if !host_display.is_empty() {
            spans.push(Span::styled(host_display, theme::muted()));
        }
        let host_pad = cols.host.saturating_sub(host_used);
        if host_pad > 0 {
            spans.push(Span::raw(" ".repeat(host_pad)));
        }
    }

    if cols.flex_gap > 0 {
        spans.push(Span::raw(" ".repeat(cols.flex_gap)));
    }
    push_config_block_tail(&mut spans, row, cols);
    spans
}

/// TAGS and LAST columns of a pattern or Match row.
fn push_config_block_tail(
    spans: &mut Vec<Span<'static>>,
    row: &ConfigBlockRow<'_>,
    cols: &Columns,
) {
    if cols.tags > 0 {
        build_user_tag_column(spans, row.tags, cols.tags);
        if cols.history > 0 {
            spans.push(Span::raw(" ".repeat(cols.gap)));
        }
    }
    if cols.history > 0 {
        spans.push(Span::raw(" ".repeat(cols.history)));
    }
}

/// Render styled tags into spans within a fixed column width, with +N overflow.
fn render_tag_spans(spans: &mut Vec<Span<'_>>, all_tags: &[(String, Style)], width: usize) {
    let mut used = 0usize;
    let mut shown = 0usize;
    for (i, (tag, style)) in all_tags.iter().enumerate() {
        let sep = if shown > 0 { 1 } else { 0 };
        let tag_w = tag.width();
        let remaining = all_tags.len() - i - 1;
        let overflow_count = all_tags.len() - i;
        let overflow_reserve = if remaining > 0 {
            format!(" +{}", overflow_count).width()
        } else {
            0
        };

        if used + sep + tag_w <= width
            && (remaining == 0 || used + sep + tag_w + overflow_reserve <= width)
        {
            if shown > 0 {
                spans.push(Span::raw(" "));
                used += 1;
            }
            spans.push(Span::styled(tag.clone(), *style));
            used += tag_w;
            shown += 1;
        } else {
            let count = all_tags.len() - i;
            let overflow = if shown > 0 {
                format!(" +{}", count)
            } else {
                format!("+{}", count)
            };
            used += overflow.width();
            spans.push(Span::styled(overflow, theme::muted()));
            break;
        }
    }

    let pad = width.saturating_sub(used);
    if pad > 0 {
        spans.push(Span::raw(" ".repeat(pad)));
    }
}

/// Muted tag spans for a pattern or Match row.
fn build_user_tag_column(spans: &mut Vec<Span<'_>>, tags: &[String], width: usize) {
    let all_tags: Vec<(String, Style)> = tags.iter().map(|t| (t.clone(), theme::muted())).collect();
    render_tag_spans(spans, &all_tags, width);
}

/// Build tag spans for up to 3 tags: user tags in accent, provider tags muted.
fn build_tag_column(
    spans: &mut Vec<Span<'_>>,
    host: &crate::ssh_config::model::HostEntry,
    group_by: &crate::app::GroupBy,
    detail_mode: bool,
    tag_matches: bool,
    query: &str,
    width: usize,
) {
    let tags = app::select_display_tags(host, group_by, detail_mode);
    let mut used = 0usize;

    for tag in &tags {
        let remaining = width.saturating_sub(used + if used > 0 { 1 } else { 0 });
        if remaining < 2 {
            break;
        }
        if used > 0 {
            spans.push(Span::raw(" "));
            used += 1;
        }
        let style = if tag_matches && app::contains_ci(&tag.name, query) {
            theme::highlight_bold()
        } else if tag.is_user {
            theme::tag_user()
        } else {
            theme::muted()
        };
        let trunc = super::truncate(&tag.name, remaining);
        used += trunc.width();
        spans.push(Span::styled(trunc, style));
    }

    let pad = width.saturating_sub(used);
    if pad > 0 {
        spans.push(Span::raw(" ".repeat(pad)));
    }
}

fn render_search_bar(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let query = app.search.query().unwrap_or("");
    let total = if let Some(scope) = app.search.scope_indices() {
        scope.len()
    } else {
        app.hosts_state.list().len()
            + app.hosts_state.patterns().len()
            + app.hosts_state.match_blocks().len()
    };
    let match_info = if query.is_empty() {
        String::new()
    } else {
        let count = app.search_result_count();
        format!(" ({} of {})", count, total)
    };
    let scope_span = match &app.hosts_state.group_filter() {
        Some(group) => Span::styled(format!(" {} ", group.to_uppercase()), theme::muted()),
        None => Span::raw(" "),
    };
    let search_line = Line::from(vec![
        Span::styled(" / ", theme::brand_badge()),
        scope_span,
        Span::raw(query),
        Span::styled("_", theme::accent()),
        Span::styled(match_info, theme::muted()),
    ]);
    frame.render_widget(Paragraph::new(search_line), area);
}

fn footer_spans(
    detail_active: bool,
    filter_down_only: bool,
    selection_active: bool,
) -> Vec<Span<'static>> {
    // With a multi-host selection active, surface the bulk-edit affordance
    // directly in the footer — otherwise new users would never know `t`
    // applies to the whole selection. The hint replaces the less-urgent
    // `v` and `:` items to keep the footer one line wide on narrow terms.
    use crate::messages::footer as fl;
    if selection_active {
        return design::Footer::new()
            .action("t", fl::ACTION_BULK_TAG)
            .action("r", fl::ACTION_RUN)
            .action("?", fl::ACTION_HELP)
            .action("Esc", fl::ESC_CLEAR)
            .into_spans();
    }

    let view_label = if detail_active {
        fl::ACTION_COMPACT
    } else {
        fl::ACTION_DETAIL
    };
    let mut spans = design::Footer::new()
        .primary("Enter", fl::ENTER_CONNECT)
        .action("/", fl::ACTION_SEARCH)
        .action("#", fl::ACTION_TAG)
        .action("v", view_label)
        .action(":", fl::ACTION_JUMP)
        .into_spans();
    if filter_down_only {
        spans.push(Span::raw(design::FOOTER_GAP));
        spans.push(Span::styled("DOWN ONLY", theme::warning()));
    }
    spans
}

fn pattern_footer_spans(detail_active: bool) -> Vec<Span<'static>> {
    use crate::messages::footer as fl;
    let view_label = if detail_active {
        fl::ACTION_COMPACT
    } else {
        fl::ACTION_DETAIL
    };
    design::Footer::new()
        .action("/", fl::ACTION_SEARCH)
        .action("#", fl::ACTION_TAG)
        .action("v", view_label)
        .into_spans()
}

/// A Match row is read-only, so it offers no tag action.
fn match_block_footer_spans(detail_active: bool) -> Vec<Span<'static>> {
    use crate::messages::footer as fl;
    let view_label = if detail_active {
        fl::ACTION_COMPACT
    } else {
        fl::ACTION_DETAIL
    };
    design::Footer::new()
        .action("/", fl::ACTION_SEARCH)
        .action("v", view_label)
        .into_spans()
}

fn search_footer_spans(width: u16) -> Vec<Span<'static>> {
    use crate::messages::footer as fl;
    let mut spans = design::Footer::new()
        .primary("Enter", fl::ENTER_CONNECT)
        .action("Ctrl+E", fl::ACTION_EDIT)
        .action("Ctrl+F", fl::ACTION_FILES)
        .action("Esc", fl::ESC_CANCEL)
        .into_spans();
    // Trailing mode hints share the footer row; rendered with the same gap.
    let hints = vec![
        Span::raw(design::FOOTER_GAP),
        Span::styled(" tag: ", theme::footer_key()),
        Span::styled("fuzzy ", theme::muted()),
        Span::styled(" tag= ", theme::footer_key()),
        Span::styled("exact", theme::muted()),
    ];
    // The hints go as a whole when the row is too narrow, so no hint is cut
    // off halfway.
    let needed: usize = spans.iter().chain(&hints).map(Span::width).sum();
    if needed <= width as usize {
        spans.extend(hints);
    }
    spans
}

/// Build the spans for the tag input bar. `fixed_tags` are the tags the
/// input cannot change: provider tags and inherited tags.
fn tag_bar_spans<'a>(input: &'a str, fixed_tags: &[String]) -> Vec<Span<'a>> {
    let mut spans = vec![Span::styled(" tags: ", theme::accent_bold())];
    if !fixed_tags.is_empty() {
        let ptags = fixed_tags.join(", ");
        spans.push(Span::styled(format!("[{}] ", ptags), theme::muted()));
    }
    if input.is_empty() {
        spans.push(Span::styled("_", theme::accent()));
        spans.push(Span::styled(
            "  e.g. prod, staging, us-east",
            theme::muted(),
        ));
    } else {
        spans.push(Span::raw(input));
        spans.push(Span::styled("_", theme::accent()));
    }
    spans
}

fn render_tag_bar(frame: &mut Frame, app: &App, area: ratatui::layout::Rect) {
    let input = app.tags.input().unwrap_or("");
    let fixed_tags: Vec<String> = app
        .selected_host()
        .map(|h| {
            h.provider_tags
                .iter()
                .chain(h.inherited_tags.iter())
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    let spans = tag_bar_spans(input, &fixed_tags);
    frame.render_widget(Paragraph::new(Line::from(spans)), area);
}

fn tag_footer_spans() -> Vec<Span<'static>> {
    use crate::messages::footer as fl;
    let mut spans = design::Footer::new()
        .primary("Enter", fl::ENTER_SAVE)
        .action("Esc", fl::ESC_CANCEL)
        .into_spans();
    spans.push(Span::raw(design::FOOTER_GAP));
    spans.push(Span::styled("comma-separated", theme::muted()));
    spans
}

#[cfg(test)]
#[path = "host_list_tests.rs"]
mod tests;
