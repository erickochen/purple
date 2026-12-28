//! Build the data file behind the interactive demo on the landing page.
//!
//! The demo app is driven with real key events through the real key handler.
//! Each top page is walked on its own, and every frame is stored as indexes
//! into a table of distinct rows. A row is a list of indexes into a table of
//! distinct SVG elements.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::Path;
use std::sync::{Arc, mpsc};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::Buffer;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::app::{App, MessageClass};
use crate::demo;
use crate::messages;
use crate::runtime::env::Env;
use crate::ui;
use crate::ui::svg_export::{SvgOpts, buffer_row_fragments, fragment_elements};

/// Terminal size of every demo frame.
pub const DEMO_COLS: u16 = 120;
pub const DEMO_ROWS: u16 = 36;

/// The six top pages, in the order `Tab` visits them.
pub const PAGE_NAMES: [&str; 6] = ["hosts", "tunnels", "containers", "snippets", "keys", "ai"];

/// Keys the walk follows inside a page. The JSON names them `j`, `k` and `v`.
const WALK_KEYS: [KeyCode; 3] = [KeyCode::Char('j'), KeyCode::Char('k'), KeyCode::Char('v')];

/// The page whose states get overlay frames.
const HOSTS_PAGE: usize = 0;

/// Keys that open an overlay on a host, with the name an error shows. The
/// JSON names them `i`, `t` and `c`.
const OVERLAY_KEYS: [(KeyCode, &str); 3] = [
    (KeyCode::Char('i'), "i"),
    (KeyCode::Char('T'), "T"),
    (KeyCode::Char('C'), "C"),
];

/// Margin around the cell grid, the same as the still screenshots use.
const PANEL_PAD: u32 = 14;

/// Shape version of the JSON. Raise it when a field changes meaning.
const BUNDLE_VERSION: u32 = 2;

/// Most states one page may have. A page beyond it carries state the walk
/// keeps finding, which would make the bundle too large to ship.
pub(crate) const MAX_STATES_PER_PAGE: usize = 1500;

/// Smallest box worth a spotlight: two borders around one cell of content.
const MIN_BOX_WIDTH: u16 = 4;
const MIN_BOX_HEIGHT: u16 = 3;

/// A titled box in a frame, in cells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Region {
    pub title: String,
    pub x: u16,
    pub y: u16,
    pub w: u16,
    pub h: u16,
}

#[derive(Serialize)]
struct State {
    rows: Vec<usize>,
    j: usize,
    k: usize,
    v: usize,
    i: Option<Vec<usize>>,
    t: Option<Vec<usize>>,
    c: Option<Vec<usize>>,
    regions: Vec<Region>,
}

#[derive(Serialize)]
struct Page {
    name: &'static str,
    states: Vec<State>,
    jump: Vec<usize>,
    help: Vec<usize>,
}

#[derive(Serialize)]
struct Bundle {
    version: u32,
    cols: u16,
    rows: u16,
    cell_w: u32,
    cell_h: u32,
    pad: u32,
    elements: Vec<String>,
    rows_table: Vec<Vec<usize>>,
    pages: Vec<Page>,
}

/// What a build produced, for the confirmation line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleStats {
    pub states: usize,
    pub rows: usize,
    pub elements: usize,
    pub bytes: usize,
}

/// Find every closed box with rounded corners in `buf`. The title is the text
/// on the top border up to the first border glyph that follows it.
pub fn find_boxes(buf: &Buffer) -> Vec<Region> {
    let (width, height) = (buf.area.width, buf.area.height);
    let sym = |x: u16, y: u16| buf[(x, y)].symbol();
    let mut out = Vec::new();
    for y in 0..height {
        for x in 0..width {
            if sym(x, y) != "╭" {
                continue;
            }
            let Some(x2) = (x + 1..width).find(|&i| sym(i, y) == "╮" || sym(i, y) == "╭")
            else {
                continue;
            };
            let Some(y2) = (y + 1..height).find(|&i| sym(x, i) == "╰" || sym(x, i) == "╭")
            else {
                continue;
            };
            if sym(x2, y) != "╮" || sym(x, y2) != "╰" || sym(x2, y2) != "╯" {
                continue;
            }
            let (w, h) = (x2 - x + 1, y2 - y + 1);
            if w < MIN_BOX_WIDTH || h < MIN_BOX_HEIGHT {
                continue;
            }
            let border: String = (x + 1..x2).map(|i| sym(i, y)).collect();
            let title = border
                .trim_start_matches(['─', ' '])
                .split('─')
                .next()
                .unwrap_or_default()
                .trim_end_matches(' ')
                .to_string();
            out.push(Region { title, x, y, w, h });
        }
    }
    out
}

/// Map page names to their indexes. An empty list means all six pages, and a
/// repeated name counts once.
pub fn pages_by_name(names: &[String]) -> Result<Vec<usize>, String> {
    if names.is_empty() {
        return Ok((0..PAGE_NAMES.len()).collect());
    }
    let mut pages = Vec::with_capacity(names.len());
    for name in names {
        let page = PAGE_NAMES
            .iter()
            .position(|p| p == name)
            .ok_or_else(|| messages::cli::demo_bundle_unknown_page(name))?;
        if !pages.contains(&page) {
            pages.push(page);
        }
    }
    Ok(pages)
}

/// Fail when `buf` is not the fixed demo size.
fn check_frame_size(buf: &Buffer) -> io::Result<()> {
    if buf.area.width == DEMO_COLS && buf.area.height == DEMO_ROWS {
        return Ok(());
    }
    Err(io::Error::other(messages::cli::demo_bundle_wrong_size(
        buf.area.width,
        buf.area.height,
    )))
}

/// Render the app at the demo size.
fn render(app: &mut App) -> io::Result<Buffer> {
    let buf = ui::render_to_buffer(app, DEMO_COLS, DEMO_ROWS);
    check_frame_size(&buf)?;
    Ok(buf)
}

/// Send one key through the real handler and render the result. Rendering
/// after every key matters: list scroll positions settle during a render.
fn press(app: &mut App, code: KeyCode) -> io::Result<Buffer> {
    let (tx, _rx) = mpsc::channel();
    crate::handler::handle_key_event(app, KeyEvent::new(code, KeyModifiers::NONE), &tx)
        .map_err(|e| io::Error::other(e.to_string()))?;
    render(app)
}

/// A fresh demo app with `page` in view. It runs on an empty environment, so
/// it reads and writes nothing in the real home directory.
fn app_on_page(page: usize) -> io::Result<(App, Buffer)> {
    let mut app = demo::build_demo_app_with_env(Arc::new(Env::empty()));
    demo::seed_tunnel_live_snapshots(&mut app);
    let mut buf = render(&mut app)?;
    for _ in 0..page {
        buf = press(&mut app, KeyCode::Tab)?;
    }
    Ok((app, buf))
}

/// The frame reached on `page` by pressing the walk keys in `path`.
fn frame_at(page: usize, path: &[usize]) -> io::Result<Buffer> {
    let (mut app, mut buf) = app_on_page(page)?;
    for &key in path {
        buf = press(&mut app, WALK_KEYS[key])?;
    }
    Ok(buf)
}

/// A fingerprint of every cell, to tell frames apart.
fn digest(buf: &Buffer) -> [u8; 32] {
    let mut hasher = Sha256::new();
    for cell in &buf.content {
        hasher.update(format!("{cell:?}").as_bytes());
    }
    hasher.finalize().into()
}

/// One state of a page: its frame, the keys that reach it and where each walk
/// key leads.
struct Walked {
    buf: Buffer,
    path: Vec<usize>,
    next: [usize; WALK_KEYS.len()],
}

/// Walk the states of `page` breadth first. Two states are the same when
/// their frames are the same, which holds inside one page because selection,
/// scroll position and view are all visible.
fn walk_page(page: usize, max_states: usize) -> io::Result<Vec<Walked>> {
    let start = frame_at(page, &[])?;
    let mut seen: HashMap<[u8; 32], usize> = HashMap::new();
    seen.insert(digest(&start), 0);
    let mut out = vec![Walked {
        buf: start,
        path: Vec::new(),
        next: [0; WALK_KEYS.len()],
    }];
    let mut queue = VecDeque::from([0usize]);

    while let Some(from) = queue.pop_front() {
        for key in 0..WALK_KEYS.len() {
            let mut path = out[from].path.clone();
            path.push(key);
            let buf = frame_at(page, &path)?;
            let fingerprint = digest(&buf);
            let to = if let Some(&known) = seen.get(&fingerprint) {
                known
            } else {
                if out.len() >= max_states {
                    return Err(io::Error::other(
                        messages::cli::demo_bundle_too_many_states(PAGE_NAMES[page], max_states),
                    ));
                }
                let index = out.len();
                seen.insert(fingerprint, index);
                out.push(Walked {
                    buf,
                    path,
                    next: [0; WALK_KEYS.len()],
                });
                queue.push_back(index);
                index
            };
            out[from].next[key] = to;
        }
    }
    Ok(out)
}

/// Make a showing warning toast sticky and tell whether there was one. A
/// sticky toast has no drain bar, so its frame does not depend on the clock.
fn hold_warning(app: &mut App) -> bool {
    match app.status_center.toast_mut() {
        Some(toast) if toast.class == MessageClass::Warning => {
            toast.sticky = true;
            true
        }
        _ => false,
    }
}

/// The frame each of `keys` opens over the state `walked`. A key that leaves
/// the frame as it is gives `None`. After each key, `Esc` has to give the
/// frame of the state back.
fn overlays_at(
    page: usize,
    state: usize,
    walked: &Walked,
    keys: &[(KeyCode, &str)],
) -> io::Result<Vec<Option<Buffer>>> {
    let (mut app, _) = app_on_page(page)?;
    for &key in &walked.path {
        press(&mut app, WALK_KEYS[key])?;
    }
    let base = digest(&walked.buf);
    let mut out = Vec::with_capacity(keys.len());
    for &(code, name) in keys {
        let mut over = press(&mut app, code)?;
        if digest(&over) == base {
            out.push(None);
            continue;
        }
        if hold_warning(&mut app) {
            over = render(&mut app)?;
        }
        press(&mut app, KeyCode::Esc)?;
        // A warning toast raised by the key outlives Esc and is not part of
        // the state behind the overlay.
        app.status_center
            .drop_toasts_where(|toast| toast.class == MessageClass::Warning);
        if digest(&render(&mut app)?) != base {
            return Err(io::Error::other(messages::cli::demo_bundle_overlay_stays(
                PAGE_NAMES[page],
                name,
                state,
            )));
        }
        out.push(Some(over));
    }
    Ok(out)
}

/// Stores each distinct row and each distinct element once and hands out
/// their indexes.
#[derive(Default)]
struct RowTable {
    elements: Vec<String>,
    element_index: HashMap<String, usize>,
    rows: Vec<Vec<usize>>,
    row_index: HashMap<String, usize>,
}

impl RowTable {
    fn element(&mut self, element: &str) -> usize {
        if let Some(&known) = self.element_index.get(element) {
            return known;
        }
        let index = self.elements.len();
        self.element_index.insert(element.to_string(), index);
        self.elements.push(element.to_string());
        index
    }

    fn frame(&mut self, buf: &Buffer, opts: &SvgOpts) -> Vec<usize> {
        buffer_row_fragments(buf, opts)
            .into_iter()
            .map(|row| {
                if let Some(&known) = self.row_index.get(&row) {
                    return known;
                }
                let ids = fragment_elements(&row)
                    .into_iter()
                    .map(|element| self.element(element))
                    .collect();
                let index = self.rows.len();
                self.rows.push(ids);
                self.row_index.insert(row, index);
                index
            })
            .collect()
    }
}

/// The bundle entry of state `index` on `page`, with its frames stored in
/// `table`.
fn build_state(
    page: usize,
    index: usize,
    walked: &Walked,
    table: &mut RowTable,
    opts: &SvgOpts,
) -> io::Result<State> {
    let frames = if page == HOSTS_PAGE {
        overlays_at(page, index, walked, &OVERLAY_KEYS)?
    } else {
        vec![None; OVERLAY_KEYS.len()]
    };
    let mut overlays: Vec<Option<Vec<usize>>> = Vec::new();
    for frame in &frames {
        overlays.push(frame.as_ref().map(|buf| table.frame(buf, opts)));
    }
    let mut overlays = overlays.into_iter();
    Ok(State {
        rows: table.frame(&walked.buf, opts),
        j: walked.next[0],
        k: walked.next[1],
        v: walked.next[2],
        i: overlays.next().flatten(),
        t: overlays.next().flatten(),
        c: overlays.next().flatten(),
        regions: find_boxes(&walked.buf),
    })
}

/// Build the bundle for `pages` (indexes into [`PAGE_NAMES`]) and return its
/// JSON text.
pub fn build(pages: &[usize]) -> io::Result<(String, BundleStats)> {
    build_with_limit(pages, MAX_STATES_PER_PAGE)
}

fn build_with_limit(pages: &[usize], max_states: usize) -> io::Result<(String, BundleStats)> {
    // The brand look, whatever terminal this runs in: truecolor and Purple.
    ui::theme::set_color_mode(2);
    ui::theme::set_theme(ui::theme::ThemeDef::purple());

    let opts = SvgOpts::default();
    let mut table = RowTable::default();
    let mut out_pages = Vec::with_capacity(pages.len());
    let mut state_count = 0;

    for &page in pages {
        let walked = walk_page(page, max_states)?;
        state_count += walked.len();
        let mut states = Vec::with_capacity(walked.len());
        for (index, w) in walked.iter().enumerate() {
            states.push(build_state(page, index, w, &mut table, &opts)?);
        }

        let (mut app, _) = app_on_page(page)?;
        let jump = table.frame(&press(&mut app, KeyCode::Char(':'))?, &opts);
        let (mut app, _) = app_on_page(page)?;
        let help = table.frame(&press(&mut app, KeyCode::Char('?'))?, &opts);

        out_pages.push(Page {
            name: PAGE_NAMES[page],
            states,
            jump,
            help,
        });
    }

    let bundle = Bundle {
        version: BUNDLE_VERSION,
        cols: DEMO_COLS,
        rows: DEMO_ROWS,
        cell_w: opts.cell_w,
        cell_h: opts.cell_h,
        pad: PANEL_PAD,
        elements: table.elements,
        rows_table: table.rows,
        pages: out_pages,
    };
    let json = serde_json::to_string(&bundle).map_err(|e| io::Error::other(e.to_string()))?;
    let stats = BundleStats {
        states: state_count,
        rows: bundle.rows_table.len(),
        elements: bundle.elements.len(),
        bytes: json.len(),
    };
    Ok((json, stats))
}

/// Build the bundle and write it to `out_path`.
pub fn generate(out_path: &Path, pages: &[usize]) -> io::Result<BundleStats> {
    let (json, stats) = build(pages)?;
    crate::fs_util::atomic_write(out_path, json.as_bytes()).inspect_err(|e| {
        log::warn!(
            "[config] gen-assets failed to write {}: {e}",
            out_path.display()
        );
    })?;
    log::debug!(
        "[purple] gen-assets wrote {} ({} states, {} rows, {} elements, {} bytes)",
        out_path.display(),
        stats.states,
        stats.rows,
        stats.elements,
        stats.bytes
    );
    Ok(stats)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The Keys page: five rows and no view toggle, so its walk is small.
    const KEYS_PAGE: usize = 4;
    /// The SSH keys the demo defines, one row each on the Keys page.
    const DEMO_KEY_COUNT: usize = 5;
    /// The Snippets page: a short list with a view toggle.
    const SNIPPETS_PAGE: usize = 3;

    fn lock() -> std::sync::MutexGuard<'static, ()> {
        crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner())
    }

    fn boxed(buf: &mut Buffer, x: u16, y: u16, w: u16, h: u16, title: &str) {
        for i in x..x + w {
            buf[(i, y)].set_symbol("─");
            buf[(i, y + h - 1)].set_symbol("─");
        }
        for i in y..y + h {
            buf[(x, i)].set_symbol("│");
            buf[(x + w - 1, i)].set_symbol("│");
        }
        buf[(x, y)].set_symbol("╭");
        buf[(x + w - 1, y)].set_symbol("╮");
        buf[(x, y + h - 1)].set_symbol("╰");
        buf[(x + w - 1, y + h - 1)].set_symbol("╯");
        for (i, ch) in title.chars().enumerate() {
            buf[(x + 2 + i as u16, y)].set_symbol(&ch.to_string());
        }
    }

    #[test]
    fn find_boxes_reads_position_size_and_title() {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 30, 10));
        boxed(&mut buf, 2, 1, 14, 4, " TAGS ");
        let boxes = find_boxes(&buf);
        assert_eq!(
            boxes,
            vec![Region {
                title: "TAGS".to_string(),
                x: 2,
                y: 1,
                w: 14,
                h: 4
            }]
        );
    }

    #[test]
    fn find_boxes_cuts_the_title_at_the_first_border_glyph() {
        for (top, title) in [
            (" TRACK RECORD ──── ok ", "TRACK RECORD"),
            (" KEYS ─ 1/5 ", "KEYS"),
        ] {
            let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 40, 6));
            boxed(&mut buf, 0, 0, 36, 4, top);
            assert_eq!(find_boxes(&buf)[0].title, title);
        }
    }

    #[test]
    fn find_boxes_skips_a_box_without_a_bottom() {
        let mut buf = Buffer::empty(ratatui::layout::Rect::new(0, 0, 20, 4));
        buf[(1, 2)].set_symbol("╭");
        buf[(10, 2)].set_symbol("╮");
        assert!(find_boxes(&buf).is_empty(), "a clipped box is no region");
    }

    #[test]
    fn pages_by_name_defaults_to_all_and_rejects_unknown_names() {
        assert_eq!(pages_by_name(&[]).expect("all"), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(
            pages_by_name(&["keys".to_string(), "hosts".to_string()]).expect("two"),
            vec![4, 0]
        );
        assert_eq!(
            pages_by_name(&["keys".to_string(), "hosts".to_string(), "keys".to_string()])
                .expect("repeated"),
            vec![4, 0]
        );
        let err = pages_by_name(&["nope".to_string()]).expect_err("unknown");
        assert_eq!(err, messages::cli::demo_bundle_unknown_page("nope"));
    }

    #[test]
    fn check_frame_size_rejects_another_size() {
        let small = Buffer::empty(ratatui::layout::Rect::new(0, 0, 80, 24));
        let err = check_frame_size(&small).expect_err("wrong size");
        assert_eq!(
            err.to_string(),
            messages::cli::demo_bundle_wrong_size(80, 24)
        );
        let right = Buffer::empty(ratatui::layout::Rect::new(0, 0, DEMO_COLS, DEMO_ROWS));
        assert!(check_frame_size(&right).is_ok());
    }

    #[test]
    fn page_names_follow_the_tab_order() {
        let _lock = lock();
        for (index, name) in PAGE_NAMES.iter().enumerate() {
            let (app, _) = app_on_page(index).expect("page");
            assert_eq!(
                format!("{:?}", app.top_page).to_lowercase(),
                *name,
                "Tab pressed {index} times"
            );
        }
        crate::demo_flag::disable();
    }

    #[test]
    fn walking_the_keys_page_finds_each_row_once() {
        let _lock = lock();
        let walked = walk_page(KEYS_PAGE, MAX_STATES_PER_PAGE).expect("walk");
        assert_eq!(walked.len(), DEMO_KEY_COUNT, "one state per key row");
        for (index, w) in walked.iter().enumerate() {
            for &to in &w.next {
                assert!(to < walked.len(), "every key leads to a known state");
            }
            assert_eq!(w.next[2], index, "the Keys page has no view toggle");
        }
        let down = walked[0].next[0];
        assert_ne!(down, 0, "j leaves the start state");
        assert_eq!(walked[down].next[1], 0, "k undoes j");
        crate::demo_flag::disable();
    }

    #[test]
    fn walking_stops_with_an_error_at_the_state_limit() {
        let _lock = lock();
        let err = walk_page(KEYS_PAGE, 2).err().expect("limit hit");
        assert_eq!(
            err.to_string(),
            messages::cli::demo_bundle_too_many_states("keys", 2)
        );
        crate::demo_flag::disable();
    }

    #[test]
    fn the_view_key_leads_somewhere_on_a_page_that_has_it() {
        let _lock = lock();
        let walked = walk_page(SNIPPETS_PAGE, MAX_STATES_PER_PAGE).expect("walk");
        assert_ne!(walked[0].next[2], 0, "v changes the Snippets page");
        crate::demo_flag::disable();
    }

    #[test]
    fn bundle_has_the_agreed_shape() {
        let _lock = lock();
        let (json, stats) = build(&[KEYS_PAGE]).expect("build");
        let value: serde_json::Value = serde_json::from_str(&json).expect("valid json");

        assert_eq!(value["version"], BUNDLE_VERSION);
        assert_eq!(value["cols"], DEMO_COLS);
        assert_eq!(value["rows"], DEMO_ROWS);
        assert_eq!(value["pad"], PANEL_PAD);

        let elements = value["elements"].as_array().expect("elements");
        assert_eq!(elements.len(), stats.elements);
        let table = value["rows_table"].as_array().expect("table");
        let table_len = table.len();
        assert_eq!(table_len, stats.rows);
        for row in table {
            for id in row.as_array().expect("row") {
                assert!((id.as_u64().expect("id") as usize) < elements.len());
            }
        }
        assert_eq!(json.len(), stats.bytes);

        let page = &value["pages"][0];
        assert_eq!(page["name"], "keys");
        let states = page["states"].as_array().expect("states");
        assert_eq!(states.len(), stats.states);
        for state in states {
            let rows = state["rows"].as_array().expect("rows");
            assert_eq!(rows.len(), usize::from(DEMO_ROWS), "one index per row");
            for row in rows {
                assert!((row.as_u64().expect("index") as usize) < table_len);
            }
            for key in ["j", "k", "v"] {
                assert!((state[key].as_u64().expect("target") as usize) < states.len());
            }
            for region in state["regions"].as_array().expect("regions") {
                let right = region["x"].as_u64().unwrap() + region["w"].as_u64().unwrap();
                let bottom = region["y"].as_u64().unwrap() + region["h"].as_u64().unwrap();
                assert!(right <= u64::from(DEMO_COLS), "region inside the frame");
                assert!(bottom <= u64::from(DEMO_ROWS), "region inside the frame");
            }
        }
        assert!(
            !states[0]["regions"].as_array().expect("regions").is_empty(),
            "the Keys page has boxes"
        );
        assert_ne!(page["jump"], states[0]["rows"], "Jump changes the frame");
        assert_ne!(page["help"], states[0]["rows"], "help changes the frame");
        assert_eq!(
            page["jump"].as_array().expect("jump").len(),
            usize::from(DEMO_ROWS)
        );
        crate::demo_flag::disable();
    }

    /// The hosts page, the only one with overlays.
    const HOSTS: usize = 0;
    /// A key no screen binds, so it changes nothing.
    const UNBOUND_KEY: KeyCode = KeyCode::F(24);

    fn start_state(page: usize) -> Walked {
        Walked {
            buf: frame_at(page, &[]).expect("frame"),
            path: Vec::new(),
            next: [0; WALK_KEYS.len()],
        }
    }

    #[test]
    fn the_first_host_opens_three_different_overlays() {
        let _lock = lock();
        let start = start_state(HOSTS);
        let frames = overlays_at(HOSTS, 0, &start, &OVERLAY_KEYS).expect("overlays");
        let digests: Vec<_> = frames
            .iter()
            .map(|f| digest(f.as_ref().expect("an overlay opens")))
            .collect();
        assert_ne!(digests[0], digests[1]);
        assert_ne!(digests[1], digests[2]);
        assert_ne!(digests[0], digests[2]);
        assert!(digests.iter().all(|d| *d != digest(&start.buf)));
        crate::demo_flag::disable();
    }

    /// The row of the bottom border of a toast, where its drain bar is drawn.
    const TOAST_BORDER_ROW: u16 = DEMO_ROWS - crate::ui::design::TOAST_INSET_Y - 1;
    /// The glyph the drain bar is made of.
    const DRAIN_BAR: &str = "\u{2501}";

    fn row_text(buf: &Buffer, y: u16) -> String {
        (0..buf.area.width).map(|x| buf[(x, y)].symbol()).collect()
    }

    #[test]
    fn a_stale_host_keeps_its_warning_without_a_drain_bar() {
        let _lock = lock();
        let (mut app, mut buf) = app_on_page(HOSTS).expect("page");
        let mut path = Vec::new();
        while app.selected_host().is_none_or(|h| h.stale.is_none()) {
            assert!(
                path.len() < MAX_STATES_PER_PAGE,
                "the demo has a stale host"
            );
            buf = press(&mut app, WALK_KEYS[0]).expect("j");
            path.push(0);
        }
        let stale = Walked {
            buf,
            path,
            next: [0; WALK_KEYS.len()],
        };
        let frames = overlays_at(HOSTS, 0, &stale, &OVERLAY_KEYS).expect("overlays");
        assert!(frames.iter().all(Option::is_some));
        let warning = messages::stale_host("");
        // The T and C frames, the two keys that raise the warning.
        for frame in frames.iter().skip(1).flatten() {
            // The text sits on the row above the border.
            let text = row_text(frame, TOAST_BORDER_ROW - 1);
            assert!(text.contains(&warning), "{text}");
            let border = row_text(frame, TOAST_BORDER_ROW);
            assert!(border.contains('╰'), "{border}");
            assert!(!border.contains(DRAIN_BAR), "{border}");
        }
        crate::demo_flag::disable();
    }

    #[test]
    fn each_overlay_frame_is_stored_under_its_own_field() {
        let _lock = lock();
        let start = start_state(HOSTS);
        let opts = SvgOpts::default();
        let mut table = RowTable::default();
        let state = build_state(HOSTS, 0, &start, &mut table, &opts).expect("state");
        let frames = overlays_at(HOSTS, 0, &start, &OVERLAY_KEYS).expect("overlays");
        let expected: Vec<_> = frames
            .iter()
            .map(|f| f.as_ref().map(|buf| table.frame(buf, &opts)))
            .collect();
        assert!(expected.iter().all(Option::is_some));
        assert_eq!(vec![state.i, state.t, state.c], expected);
        assert_eq!(state.rows, table.frame(&start.buf, &opts));
        crate::demo_flag::disable();
    }

    #[test]
    fn a_key_that_changes_nothing_gives_no_overlay() {
        let _lock = lock();
        let start = start_state(KEYS_PAGE);
        let frames = overlays_at(KEYS_PAGE, 0, &start, &[(UNBOUND_KEY, "F24")]).expect("overlays");
        assert!(frames[0].is_none());
        crate::demo_flag::disable();
    }

    #[test]
    fn a_key_that_esc_does_not_undo_fails_the_build() {
        let _lock = lock();
        let start = start_state(KEYS_PAGE);
        let moved = [(KeyCode::Char('j'), "j")];
        let err = overlays_at(KEYS_PAGE, 0, &start, &moved).expect_err("error");
        assert_eq!(
            err.to_string(),
            messages::cli::demo_bundle_overlay_stays("keys", "j", 0)
        );
        crate::demo_flag::disable();
    }

    #[test]
    fn the_json_names_each_overlay_field_and_writes_null_without_a_frame() {
        let _lock = lock();
        let (json, _) = build(&[KEYS_PAGE]).expect("build");
        let value: serde_json::Value = serde_json::from_str(&json).expect("json");
        for state in value["pages"][0]["states"].as_array().expect("states") {
            for key in ["i", "t", "c"] {
                assert_eq!(state.get(key), Some(&serde_json::Value::Null), "{key}");
            }
        }
        crate::demo_flag::disable();
    }

    #[test]
    fn rows_join_back_to_the_drawn_fragments() {
        let _lock = lock();
        let (json, _) = build(&[KEYS_PAGE]).expect("build");
        let value: serde_json::Value = serde_json::from_str(&json).expect("json");
        let elements = value["elements"].as_array().expect("elements");
        let table = value["rows_table"].as_array().expect("table");
        let joined = |row: &serde_json::Value| -> String {
            let ids = table[row.as_u64().expect("row") as usize]
                .as_array()
                .expect("ids");
            ids.iter()
                .map(|id| {
                    elements[id.as_u64().expect("id") as usize]
                        .as_str()
                        .expect("element")
                })
                .collect()
        };
        let (_, buf) = app_on_page(KEYS_PAGE).expect("page");
        let drawn = buffer_row_fragments(&buf, &SvgOpts::default());
        let rows = value["pages"][0]["states"][0]["rows"]
            .as_array()
            .expect("rows");
        assert_eq!(rows.len(), drawn.len());
        for (row, fragment) in rows.iter().zip(&drawn) {
            assert_eq!(&joined(row), fragment);
        }
        crate::demo_flag::disable();
    }

    #[test]
    fn building_twice_gives_the_same_bytes() {
        let _lock = lock();
        let (first, _) = build(&[KEYS_PAGE]).expect("first");
        let (second, _) = build(&[KEYS_PAGE]).expect("second");
        assert_eq!(first, second);
        crate::demo_flag::disable();
    }

    #[test]
    fn generate_writes_the_file_it_reports() {
        let _lock = lock();
        let tmp = tempfile::tempdir().expect("tempdir");
        let out = tmp.path().join("demo").join("demo.json");
        let stats = generate(&out, &[KEYS_PAGE]).expect("generate");
        let body = std::fs::read_to_string(&out).expect("read");
        assert_eq!(body.len(), stats.bytes);
        assert!(body.starts_with("{\"version\":"), "json object");
        crate::demo_flag::disable();
    }

    #[test]
    fn generate_reports_a_path_it_cannot_write() {
        let _lock = lock();
        let tmp = tempfile::tempdir().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, "").expect("blocker");
        let result = generate(&blocker.join("demo.json"), &[KEYS_PAGE]);
        assert!(result.is_err(), "a file cannot be a parent directory");
        crate::demo_flag::disable();
    }
}
