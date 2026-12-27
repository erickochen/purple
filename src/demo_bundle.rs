//! Build the data file behind the interactive demo on the landing page.
//!
//! The demo app is driven with real key events through the real key handler.
//! Each top page is walked on its own, and every frame is stored as indexes
//! into a table of distinct rows.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::path::Path;
use std::sync::{Arc, mpsc};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use serde::Serialize;
use sha2::{Digest, Sha256};

use crate::animation::AnimationState;
use crate::app::App;
use crate::demo;
use crate::messages;
use crate::runtime::env::Env;
use crate::ui;
use crate::ui::svg_export::{SvgOpts, buffer_row_fragments};

/// Terminal size of every demo frame.
pub const DEMO_COLS: u16 = 120;
pub const DEMO_ROWS: u16 = 36;

/// The six top pages, in the order `Tab` visits them.
pub const PAGE_NAMES: [&str; 6] = ["hosts", "tunnels", "containers", "snippets", "keys", "ai"];

/// Keys the walk follows inside a page. The JSON names them `j`, `k` and `v`.
const WALK_KEYS: [KeyCode; 3] = [KeyCode::Char('j'), KeyCode::Char('k'), KeyCode::Char('v')];

/// Margin around the cell grid, the same as the still screenshots use.
const PANEL_PAD: u32 = 14;

/// Shape version of the JSON. Raise it when a field changes meaning.
const BUNDLE_VERSION: u32 = 1;

/// Most states one page may have. A page beyond it carries state the walk
/// keeps finding, which would make the bundle too large to ship.
const MAX_STATES_PER_PAGE: usize = 1500;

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
    rows_table: Vec<String>,
    pages: Vec<Page>,
}

/// What a build produced, for the confirmation line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BundleStats {
    pub states: usize,
    pub rows: usize,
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

/// Render the app at the demo size. A fresh animation state per frame keeps
/// transitions out of the picture.
fn render(app: &mut App) -> io::Result<Buffer> {
    let backend = TestBackend::new(DEMO_COLS, DEMO_ROWS);
    let mut terminal = Terminal::new(backend).map_err(|e| io::Error::other(e.to_string()))?;
    let mut anim = AnimationState::default();
    terminal
        .draw(|f| ui::render(f, app, &mut anim))
        .map_err(|e| io::Error::other(e.to_string()))?;
    let buf = terminal.backend().buffer().clone();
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

/// Stores each distinct row once and hands out its index.
#[derive(Default)]
struct RowTable {
    rows: Vec<String>,
    index: HashMap<String, usize>,
}

impl RowTable {
    fn frame(&mut self, buf: &Buffer, opts: &SvgOpts) -> Vec<usize> {
        buffer_row_fragments(buf, opts)
            .into_iter()
            .map(|row| {
                if let Some(&known) = self.index.get(&row) {
                    return known;
                }
                let index = self.rows.len();
                self.index.insert(row.clone(), index);
                self.rows.push(row);
                index
            })
            .collect()
    }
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
        let states = walked
            .iter()
            .map(|w| State {
                rows: table.frame(&w.buf, &opts),
                j: w.next[0],
                k: w.next[1],
                v: w.next[2],
                regions: find_boxes(&w.buf),
            })
            .collect();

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
        rows_table: table.rows,
        pages: out_pages,
    };
    let json = serde_json::to_string(&bundle).map_err(|e| io::Error::other(e.to_string()))?;
    let stats = BundleStats {
        states: state_count,
        rows: bundle.rows_table.len(),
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
        "[purple] gen-assets wrote {} ({} states, {} rows, {} bytes)",
        out_path.display(),
        stats.states,
        stats.rows,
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

        let table_len = value["rows_table"].as_array().expect("table").len();
        assert_eq!(table_len, stats.rows);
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
