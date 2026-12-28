//! Build the data file behind the interactive demo on the landing page.
//!
//! The demo app is driven with real key events through the real key handler.
//! Each top page is walked on its own: one live app moves from state to state
//! along keys, and every move over a known key is checked against the frame
//! it has to give. States are numbered breadth first from the start of the
//! page, so their order does not depend on the route of the walk. Fresh apps
//! then press every key again and go through each list, where they open Jump,
//! the help and the overlays too. A frame that is not the recorded one stops
//! the build.
//!
//! Every frame is stored as indexes into a table of distinct rows. A row is a
//! list of indexes into a table of distinct SVG elements.

use std::collections::{HashMap, VecDeque};
use std::hash::{BuildHasherDefault, DefaultHasher, Hash, Hasher};
use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, mpsc};

use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use ratatui::buffer::{Buffer, Cell};
use ratatui::layout::Rect;
use serde::Serialize;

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

/// Indexes into [`WALK_KEYS`]: the key that goes down the list and the key
/// that switches the view.
const DOWN_KEY: usize = 0;
const VIEW_KEY: usize = 2;

/// The order in which the walk presses the keys of a state, as indexes into
/// [`WALK_KEYS`]: `v`, `k`, `j`. A view toggle leads straight back, so with
/// `v` first the walk seldom has to retrace known keys.
const SHORT_TOUR: [usize; WALK_KEYS.len()] = [2, 1, 0];

/// The order in which the check of a walk presses the keys: `k`, `v`, `j`. It
/// is not the order of the walk, so a key whose effect depends on what was
/// pressed before gives another frame.
const CHECK_TOUR: [usize; WALK_KEYS.len()] = [1, 2, 0];

/// The state a page opens in.
const START: usize = 0;

/// Stands for "not known yet" where a state index is expected.
const UNKNOWN: usize = usize::MAX;

/// The page whose states get overlay frames.
const HOSTS_PAGE: usize = 0;

/// Keys that open an overlay on a host, with the name an error shows. The
/// JSON names them `i`, `t` and `c`.
const OVERLAY_KEYS: [(KeyCode, &str); 3] = [
    (KeyCode::Char('i'), "i"),
    (KeyCode::Char('T'), "T"),
    (KeyCode::Char('C'), "C"),
];

/// The keys that open Jump and the help on every page, with the name an error
/// shows.
const JUMP_KEY: (KeyCode, &str) = (KeyCode::Char(':'), ":");
const HELP_KEY: (KeyCode, &str) = (KeyCode::Char('?'), "?");

/// Margin around the cell grid, the same as the still screenshots use.
const PANEL_PAD: u32 = 14;

/// Shape version of the JSON. Raise it when a field changes meaning.
const BUNDLE_VERSION: u32 = 2;

/// Most states one page may have. A page beyond it carries state the walk
/// keeps finding, which would make the bundle too large to ship.
pub(crate) const MAX_STATES_PER_PAGE: usize = 1500;

/// Most bytes the bundle may take. The site build refuses a larger file.
const MAX_BUNDLE_BYTES: usize = 4 * 1024 * 1024;

/// Most threads at work at any moment. It limits the load on the machine and
/// the memory, because each thread keeps a live app.
const MAX_WORKERS: usize = 4;

/// States one job checks or draws overlays for. A page of hundreds of states
/// gives enough jobs to share out, and the way to a part stays short next to
/// the work in it.
const STATES_PER_PART: usize = 200;

/// Laps through each page, each by a fresh app. A lap opens Jump and the help
/// and then covers the whole list in one view, with the overlays of each state
/// on its way. Half of the laps go to each view. Two entries of a hash map come
/// out in the same order in at most 66 percent of the apps, so a tie that
/// shows in one view slips through once in 30,000 builds at worst.
const LAPS_PER_PAGE: usize = 48;

/// Smallest box worth a spotlight: two borders around one cell of content.
const MIN_BOX_WIDTH: u16 = 4;
const MIN_BOX_HEIGHT: u16 = 3;

/// What surrounds the text of a line inside a box. An error leaves it out.
const BORDER: [char; 3] = ['│', '─', ' '];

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

/// A fresh demo app. It runs on an empty environment, so it reads and writes
/// nothing in the real home directory.
fn demo_app() -> App {
    let mut app = demo::build_demo_app_with_env(Arc::new(Env::empty()));
    demo::seed_tunnel_live_snapshots(&mut app);
    app
}

/// Builds the app of each tour.
type BuildApp<'a> = &'a (dyn Fn() -> App + Sync);

/// One of the top pages and the way to get an app that shows it.
#[derive(Clone, Copy)]
struct Source<'a> {
    page: usize,
    build_app: BuildApp<'a>,
}

impl Source<'_> {
    /// A fresh app with the page in view.
    fn open(&self) -> io::Result<(App, Buffer)> {
        let mut app = (self.build_app)();
        let mut buf = render(&mut app)?;
        for _ in 0..self.page {
            buf = press(&mut app, KeyCode::Tab)?;
        }
        Ok((app, buf))
    }

    fn name(&self) -> &'static str {
        PAGE_NAMES[self.page]
    }
}

/// Hashes the cells of a row for a [`RowPainter`]. The map compares the cells
/// of a hit as well, so the hash decides only how quickly a row is found. A
/// cell without a symbol counts as equal to a cell with a space in the same
/// style, because both look the same.
#[derive(Default)]
struct CellHasher(u64);

impl CellHasher {
    /// Odd multiplier with well spread bits: 2^64 divided by the golden ratio.
    const SPREAD: u64 = 0x9e37_79b9_7f4a_7c15;
    /// Bits to turn the state by, so each value lands on other bits.
    const TURN: u32 = 5;
    /// Half the state. It folds the well mixed high bits into the low ones.
    const FOLD: u32 = u64::BITS / 2;
}

impl Hasher for CellHasher {
    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte));
        }
    }

    fn write_u8(&mut self, value: u8) {
        self.write_u64(u64::from(value));
    }

    fn write_u16(&mut self, value: u16) {
        self.write_u64(u64::from(value));
    }

    fn write_u64(&mut self, value: u64) {
        self.0 = (self.0.rotate_left(Self::TURN) ^ value).wrapping_mul(Self::SPREAD);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }

    fn finish(&self) -> u64 {
        self.0 ^ (self.0 >> Self::FOLD)
    }
}

/// A frame as the numbers a [`RowPainter`] gave its rows. Two frames of one
/// painter are the same when these numbers are.
type Frame = Vec<usize>;

/// The SVG fragment of each row of a frame.
type Fragments = Vec<Arc<str>>;

/// One hash for each row of a frame. Two apps drew the same frame when these
/// are the same, so the cells of a recorded frame are not kept.
type Marks = Vec<u64>;

fn marks_of(buf: &Buffer) -> Marks {
    buf.content
        .chunks(usize::from(buf.area.width))
        .map(|cells| {
            let mut hasher = DefaultHasher::new();
            cells.hash(&mut hasher);
            hasher.finish()
        })
        .collect()
}

/// The first line of `buf` whose mark is not the one in `marks`.
fn first_unmarked(buf: &Buffer, marks: &Marks) -> Option<usize> {
    let drawn = marks_of(buf);
    drawn.iter().zip(marks).position(|(now, then)| now != then)
}

/// Numbers each distinct row of cells and draws it once. A copy keeps the
/// numbers given so far.
#[derive(Clone)]
struct RowPainter<'a> {
    opts: &'a SvgOpts,
    numbers: HashMap<Vec<Cell>, usize, BuildHasherDefault<CellHasher>>,
    drawn: Fragments,
}

impl<'a> RowPainter<'a> {
    fn new(opts: &'a SvgOpts) -> Self {
        Self {
            opts,
            numbers: HashMap::default(),
            drawn: Vec::new(),
        }
    }

    fn frame(&mut self, buf: &Buffer) -> Frame {
        let width = buf.area.width;
        let mut frame = Vec::with_capacity(usize::from(buf.area.height));
        for cells in buf.content.chunks(usize::from(width)) {
            if let Some(&known) = self.numbers.get(cells) {
                frame.push(known);
                continue;
            }
            let row = Buffer {
                area: Rect::new(0, 0, width, 1),
                content: cells.to_vec(),
            };
            let number = self.drawn.len();
            self.drawn
                .push(buffer_row_fragments(&row, self.opts).concat().into());
            self.numbers.insert(row.content, number);
            frame.push(number);
        }
        frame
    }

    /// The first line of `buf` that is not the same as in `frame`.
    fn first_difference(&self, buf: &Buffer, frame: &Frame) -> Option<usize> {
        buf.content
            .chunks(usize::from(buf.area.width))
            .zip(frame)
            .position(|(cells, number)| self.numbers.get(cells) != Some(number))
    }

    fn fragments(&self, frame: &Frame) -> Fragments {
        frame
            .iter()
            .map(|&number| Arc::clone(&self.drawn[number]))
            .collect()
    }
}

/// A frame that a key opens over a state.
#[derive(Clone, Debug, PartialEq)]
struct Opened {
    /// The drawn rows, for the bundle.
    rows: Fragments,
    /// What a fresh app has to draw after the same key.
    marks: Marks,
}

impl Opened {
    fn of(buf: &Buffer, painter: &mut RowPainter) -> Self {
        let frame = painter.frame(buf);
        Self {
            rows: painter.fragments(&frame),
            marks: marks_of(buf),
        }
    }
}

/// One state of a page: its frame and where each walk key leads. `met` is its
/// place in the order in which the walk came across the states.
struct Walked {
    met: usize,
    frame: Frame,
    regions: Vec<Region>,
    next: [usize; WALK_KEYS.len()],
}

/// The shortest list of walk keys that leads from `from` to a state `wanted`
/// accepts. It follows only keys whose effect is known.
fn route(states: &[Walked], from: usize, wanted: &impl Fn(usize) -> bool) -> Option<Vec<usize>> {
    // The state and key each state is first reached by.
    let mut reached_by: Vec<Option<(usize, usize)>> = vec![None; states.len()];
    let mut queue = VecDeque::from([from]);
    while let Some(state) = queue.pop_front() {
        if wanted(state) {
            let mut keys = Vec::new();
            let mut at = state;
            while at != from {
                let (previous, key) = reached_by[at]?;
                keys.push(key);
                at = previous;
            }
            keys.reverse();
            return Some(keys);
        }
        for (key, &to) in states[state].next.iter().enumerate() {
            if to != UNKNOWN && to != from && reached_by[to].is_none() {
                reached_by[to] = Some((state, key));
                queue.push_back(to);
            }
        }
    }
    None
}

/// The error for a frame that is not the recorded one. `key` names the last
/// key pressed and `row` is the first line of `buf` that differs.
fn unsteady(source: Source, key: Option<&str>, buf: &Buffer, row: usize) -> io::Error {
    let width = usize::from(buf.area.width);
    let cells = &buf.content[row * width..(row + 1) * width];
    let text: String = cells.iter().map(Cell::symbol).collect();
    io::Error::other(messages::cli::demo_bundle_unsteady_page(
        source.name(),
        key,
        row + 1,
        text.trim_matches(BORDER),
    ))
}

/// A live app that moves between the known states of one page.
struct Tour<'a> {
    source: Source<'a>,
    app: App,
    at: usize,
}

impl<'a> Tour<'a> {
    /// A tour at the start of a known page.
    fn start(source: Source<'a>, states: &[Walked], painter: &RowPainter) -> io::Result<Self> {
        let (app, buf) = source.open()?;
        let at = START;
        let tour = Self { source, app, at };
        tour.check(states, painter, &buf, None)?;
        Ok(tour)
    }

    /// Fail when `buf` is not the known frame of the state the tour is in.
    /// `key` names the key that led here.
    fn check(
        &self,
        states: &[Walked],
        painter: &RowPainter,
        buf: &Buffer,
        key: Option<&str>,
    ) -> io::Result<()> {
        match painter.first_difference(buf, &states[self.at].frame) {
            Some(row) => Err(unsteady(self.source, key, buf, row)),
            None => Ok(()),
        }
    }

    /// Press the walk key with index `key`, whose effect is known.
    fn step(&mut self, states: &[Walked], painter: &RowPainter, key: usize) -> io::Result<()> {
        let buf = press(&mut self.app, WALK_KEYS[key])?;
        self.at = states[self.at].next[key];
        let name = WALK_KEYS[key].to_string();
        self.check(states, painter, &buf, Some(&name))
    }

    /// Fail when a key did not open the recorded frame over the state the
    /// tour is in. `shown` is what the key opened in this app and `None` when
    /// it changed nothing. The app shows the state again by now.
    fn check_opened(
        &mut self,
        states: &[Walked],
        painter: &RowPainter,
        name: &str,
        shown: Option<&Buffer>,
        recorded: Option<&Opened>,
    ) -> io::Result<()> {
        let base = &states[self.at].frame;
        let back;
        let (buf, row) = match (shown, recorded) {
            (None, None) => return Ok(()),
            (Some(buf), Some(opened)) => (buf, first_unmarked(buf, &opened.marks)),
            (Some(buf), None) => (buf, painter.first_difference(buf, base)),
            (None, Some(opened)) => {
                back = render(&mut self.app)?;
                (&back, first_unmarked(&back, &opened.marks))
            }
        };
        match row {
            Some(row) => Err(unsteady(self.source, Some(name), buf, row)),
            None => Ok(()),
        }
    }

    /// Move to the nearest state that `wanted` accepts and tell whether there
    /// is one. A state out of reach from here is reached from a fresh app.
    fn go_to(
        &mut self,
        states: &[Walked],
        painter: &RowPainter,
        wanted: impl Fn(usize) -> bool,
    ) -> io::Result<bool> {
        let keys = if let Some(keys) = route(states, self.at, &wanted) {
            keys
        } else {
            let Some(keys) = route(states, START, &wanted) else {
                return Ok(false);
            };
            *self = Self::start(self.source, states, painter)?;
            keys
        };
        for key in keys {
            self.step(states, painter, key)?;
        }
        Ok(true)
    }
}

/// Put `found` in breadth-first order from the start state. The keys count in
/// the order of [`WALK_KEYS`].
fn number_breadth_first(found: Vec<Walked>) -> Vec<Walked> {
    let mut number = vec![UNKNOWN; found.len()];
    number[START] = START;
    let mut count = 1;
    let mut queue = VecDeque::from([START]);
    while let Some(state) = queue.pop_front() {
        for &to in &found[state].next {
            if number[to] == UNKNOWN {
                number[to] = count;
                count += 1;
                queue.push_back(to);
            }
        }
    }
    let mut numbered: Vec<(usize, Walked)> = number.iter().copied().zip(found).collect();
    numbered.sort_unstable_by_key(|(index, _)| *index);
    numbered
        .into_iter()
        .map(|(_, mut walked)| {
            walked.next = walked.next.map(|to| number[to]);
            walked
        })
        .collect()
}

/// The states of a page found so far, in the order the tour met them. Two
/// states are the same when their frames are the same, which holds inside one
/// page because selection, scroll position and view are all visible.
struct Walk<'a> {
    tour: Tour<'a>,
    found: Vec<Walked>,
    seen: HashMap<Frame, usize>,
    max_states: usize,
}

impl<'a> Walk<'a> {
    fn start(source: Source<'a>, max_states: usize, painter: &mut RowPainter) -> io::Result<Self> {
        let (app, buf) = source.open()?;
        let at = START;
        let mut walk = Self {
            tour: Tour { source, app, at },
            found: Vec::new(),
            seen: HashMap::new(),
            max_states,
        };
        walk.state_of(&buf, painter)?;
        Ok(walk)
    }

    /// The index of the state that shows `buf`, which is a new one when no
    /// state has this frame yet.
    fn state_of(&mut self, buf: &Buffer, painter: &mut RowPainter) -> io::Result<usize> {
        let frame = painter.frame(buf);
        if let Some(&known) = self.seen.get(&frame) {
            return Ok(known);
        }
        let index = self.found.len();
        if index >= self.max_states {
            return Err(io::Error::other(
                messages::cli::demo_bundle_too_many_states(
                    self.tour.source.name(),
                    self.max_states,
                ),
            ));
        }
        self.seen.insert(frame.clone(), index);
        self.found.push(Walked {
            met: index,
            frame,
            regions: find_boxes(buf),
            next: [UNKNOWN; WALK_KEYS.len()],
        });
        Ok(index)
    }

    /// Press the walk key with index `key` and record where it leads.
    fn follow(&mut self, key: usize, painter: &mut RowPainter) -> io::Result<()> {
        let from = self.tour.at;
        let buf = press(&mut self.tour.app, WALK_KEYS[key])?;
        let to = self.state_of(&buf, painter)?;
        self.found[from].next[key] = to;
        self.tour.at = to;
        Ok(())
    }
}

/// Press every walk key in every state of a page.
fn walk_page(
    source: Source,
    max_states: usize,
    painter: &mut RowPainter,
) -> io::Result<Vec<Walked>> {
    let mut walk = Walk::start(source, max_states, painter)?;
    loop {
        let found = &walk.found;
        let is_open = |state: usize| found[state].next.contains(&UNKNOWN);
        if !walk.tour.go_to(found, painter, is_open)? {
            return Ok(number_breadth_first(walk.found));
        }
        for key in SHORT_TOUR {
            if walk.found[walk.tour.at].next[key] == UNKNOWN {
                walk.follow(key, painter)?;
                break;
            }
        }
    }
}

/// One way to compare a walked page with what a fresh app shows. Every app
/// orders its hash maps in its own way, so an order that leaks into a frame
/// shows up as a difference between apps.
#[derive(Clone)]
enum Check {
    /// Press every walk key in each of these states.
    Keys(Vec<usize>),
    /// Open Jump and the help, then go down the whole list once, after `v`
    /// when `toggled` is set. Each state on the way opens its overlays. Two
    /// apps often have the same order by chance, so a page gets many of these.
    Lap { toggled: bool },
}

/// The checks of a page: every key in every state and `laps` laps.
fn checks_of(walked: &[Walked], laps: usize) -> Vec<Check> {
    let mut checks: Vec<Check> = parts_of(walked).into_iter().map(Check::Keys).collect();
    checks.extend((0..laps).map(|lap| Check::Lap {
        toggled: lap % 2 == 1,
    }));
    checks
}

/// Fail when a fresh app draws another frame than the one recorded for `page`.
fn check_page(page: &WalkedPage, check: &Check) -> io::Result<()> {
    let (walked, painter) = (&page.states[..], &page.painter);
    let mut tour = Tour::start(page.source, walked, painter)?;
    match check {
        Check::Keys(part) => {
            // How many keys of CHECK_TOUR each state still needs.
            let mut open = vec![0; walked.len()];
            for &state in part {
                open[state] = CHECK_TOUR.len();
            }
            while tour.go_to(walked, painter, |state| open[state] > 0)? {
                let key = CHECK_TOUR[CHECK_TOUR.len() - open[tour.at]];
                open[tour.at] -= 1;
                tour.step(walked, painter, key)?;
            }
        }
        Check::Lap { toggled } => {
            for ((code, name), recorded) in [(JUMP_KEY, &page.jump), (HELP_KEY, &page.help)] {
                let shown = press(&mut tour.app, code)?;
                let back = press(&mut tour.app, KeyCode::Esc)?;
                tour.check_opened(walked, painter, name, Some(&shown), Some(recorded))?;
                // A frame that `Esc` does not close counts against its key.
                tour.check(walked, painter, &back, Some(name))?;
            }
            if *toggled {
                tour.step(walked, painter, VIEW_KEY)?;
            }
            let mut visited = vec![false; walked.len()];
            while !visited[tour.at] {
                visited[tour.at] = true;
                check_overlays(page, &mut tour)?;
                tour.step(walked, painter, DOWN_KEY)?;
            }
        }
    }
    Ok(())
}

/// Fail when the overlay keys do not open the recorded frames over the state
/// `tour` is in. A page without overlays passes.
fn check_overlays(page: &WalkedPage, tour: &mut Tour) -> io::Result<()> {
    let Some(recorded) = page.overlays.get(tour.at) else {
        return Ok(());
    };
    let (walked, painter) = (&page.states[..], &page.painter);
    let base = &walked[tour.at].frame;
    let shown = overlays_at(tour, base, painter, &OVERLAY_KEYS)?;
    for ((shown, recorded), (_, name)) in shown.iter().zip(recorded).zip(OVERLAY_KEYS) {
        tour.check_opened(walked, painter, name, shown.as_ref(), recorded.as_ref())?;
    }
    Ok(())
}

/// The states of a page in parts of [`STATES_PER_PART`]. The states of a part
/// were met one after the other, so a tour of the part takes few extra steps.
fn parts_of(walked: &[Walked]) -> Vec<Vec<usize>> {
    let mut states: Vec<usize> = (0..walked.len()).collect();
    states.sort_unstable_by_key(|&state| walked[state].met);
    states.chunks(STATES_PER_PART).map(<[_]>::to_vec).collect()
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

/// The frame each of `keys` opens over the state `tour` is in, whose own
/// frame is `base`. A key that leaves the frame as it is gives `None`. After
/// each key, `Esc` has to give the frame of the state back.
fn overlays_at(
    tour: &mut Tour,
    base: &Frame,
    painter: &RowPainter,
    keys: &[(KeyCode, &str)],
) -> io::Result<Vec<Option<Buffer>>> {
    let app = &mut tour.app;
    let mut out = Vec::with_capacity(keys.len());
    for &(code, name) in keys {
        let mut over = press(app, code)?;
        if painter.first_difference(&over, base).is_none() {
            out.push(None);
            continue;
        }
        if hold_warning(app) {
            over = render(app)?;
        }
        press(app, KeyCode::Esc)?;
        // A warning toast raised by the key outlives Esc and is not part of
        // the state behind the overlay.
        app.status_center
            .drop_toasts_where(|toast| toast.class == MessageClass::Warning);
        if painter.first_difference(&render(app)?, base).is_some() {
            return Err(io::Error::other(messages::cli::demo_bundle_overlay_stays(
                tour.source.name(),
                name,
                tour.at,
            )));
        }
        out.push(Some(over));
    }
    Ok(out)
}

/// The frames the overlay keys open over one state, in the order of
/// [`OVERLAY_KEYS`].
type Overlays = [Option<Opened>; OVERLAY_KEYS.len()];

/// The overlays of the states in `part`, each with the index of its state. The
/// painter has to be the one of the walk or a copy of it.
fn overlays_of(
    source: Source,
    walked: &[Walked],
    part: &[usize],
    painter: &mut RowPainter,
) -> io::Result<Vec<(usize, Overlays)>> {
    let mut tour = Tour::start(source, walked, painter)?;
    let mut open = vec![false; walked.len()];
    for &state in part {
        open[state] = true;
    }
    let mut out = Vec::with_capacity(part.len());
    while tour.go_to(walked, painter, |state| open[state])? {
        let base = &walked[tour.at].frame;
        let frames = overlays_at(&mut tour, base, painter, &OVERLAY_KEYS)?;
        let mut overlays = Overlays::default();
        for (slot, buf) in overlays.iter_mut().zip(&frames) {
            *slot = buf.as_ref().map(|buf| Opened::of(buf, painter));
        }
        open[tour.at] = false;
        out.push((tour.at, overlays));
    }
    Ok(out)
}

/// Threads to use here: one per core up to [`MAX_WORKERS`].
fn worker_count() -> usize {
    std::thread::available_parallelism().map_or(1, |cores| cores.get().min(MAX_WORKERS))
}

/// Run `work` on each of `jobs` with at most `workers` threads. The results
/// come in the order of the jobs, and so does the first error.
fn in_parallel<J: Sync, R: Send>(
    jobs: &[J],
    workers: usize,
    work: impl Fn(&J) -> io::Result<R> + Sync,
) -> io::Result<Vec<R>> {
    if workers <= 1 || jobs.len() <= 1 {
        return jobs.iter().map(work).collect();
    }
    let next = AtomicUsize::new(0);
    let (tx, rx) = mpsc::channel();
    std::thread::scope(|scope| {
        for _ in 0..workers.min(jobs.len()) {
            let (tx, next, work) = (tx.clone(), &next, &work);
            scope.spawn(move || {
                loop {
                    let index = next.fetch_add(1, Ordering::Relaxed);
                    let Some(job) = jobs.get(index) else {
                        break;
                    };
                    if tx.send((index, work(job))).is_err() {
                        break;
                    }
                }
            });
        }
    });
    drop(tx);
    let mut results: Vec<(usize, io::Result<R>)> = rx.into_iter().collect();
    results.sort_unstable_by_key(|(index, _)| *index);
    results.into_iter().map(|(_, result)| result).collect()
}

/// Stores each distinct row and each distinct element once and hands out
/// their indexes.
#[derive(Default)]
struct RowTable {
    elements: Vec<String>,
    element_index: HashMap<String, usize>,
    rows: Vec<Vec<usize>>,
    row_index: HashMap<Arc<str>, usize>,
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

    fn frame(&mut self, fragments: &Fragments) -> Vec<usize> {
        fragments
            .iter()
            .map(|row| {
                if let Some(&known) = self.row_index.get(row) {
                    return known;
                }
                let ids = fragment_elements(row)
                    .into_iter()
                    .map(|element| self.element(element))
                    .collect();
                let index = self.rows.len();
                self.rows.push(ids);
                self.row_index.insert(Arc::clone(row), index);
                index
            })
            .collect()
    }
}

/// A page after its walk, with the painter that numbered its rows.
struct WalkedPage<'a> {
    source: Source<'a>,
    painter: RowPainter<'a>,
    states: Vec<Walked>,
    /// The frames that `:` and `?` open at the start of the page.
    jump: Opened,
    help: Opened,
    /// The overlays of each state. A page without overlays has none.
    overlays: Vec<Overlays>,
}

impl<'a> WalkedPage<'a> {
    /// Walk the page of `source` and open Jump and the help at its start.
    fn walk(source: Source<'a>, max_states: usize, opts: &'a SvgOpts) -> io::Result<Self> {
        let mut painter = RowPainter::new(opts);
        let states = walk_page(source, max_states, &mut painter)?;
        let mut opened_by = |(code, _): (KeyCode, &str)| -> io::Result<Opened> {
            let mut tour = Tour::start(source, &states, &painter)?;
            let buf = press(&mut tour.app, code)?;
            Ok(Opened::of(&buf, &mut painter))
        };
        let jump = opened_by(JUMP_KEY)?;
        let help = opened_by(HELP_KEY)?;
        Ok(Self {
            source,
            painter,
            states,
            jump,
            help,
            overlays: Vec::new(),
        })
    }

    /// Draw the overlays of every state with at most `workers` threads.
    fn draw_overlays(&mut self, workers: usize) -> io::Result<()> {
        let parts = parts_of(&self.states);
        let drawn = in_parallel(&parts, workers, |part| {
            let mut painter = self.painter.clone();
            overlays_of(self.source, &self.states, part, &mut painter)
        })?;
        let mut overlays: Vec<(usize, Overlays)> = drawn.into_iter().flatten().collect();
        overlays.sort_unstable_by_key(|(state, _)| *state);
        self.overlays = overlays.into_iter().map(|(_, drawn)| drawn).collect();
        Ok(())
    }
}

/// The bundle entry of `state` with its frames stored in `table`. The
/// overlays go in first.
fn build_state(
    state: &Walked,
    overlays: Overlays,
    painter: &RowPainter,
    table: &mut RowTable,
) -> State {
    let [i, t, c] = overlays.map(|opened| opened.map(|opened| table.frame(&opened.rows)));
    let [j, k, v] = state.next;
    State {
        rows: table.frame(&painter.fragments(&state.frame)),
        j,
        k,
        v,
        i,
        t,
        c,
        regions: state.regions.clone(),
    }
}

/// The bundle entry of `page` with its frames stored in `table`: the states
/// first, then Jump and the help.
fn build_page(page: WalkedPage, table: &mut RowTable) -> Page {
    let overlays = page
        .overlays
        .into_iter()
        .chain(std::iter::repeat_with(Overlays::default));
    let states = page
        .states
        .iter()
        .zip(overlays)
        .map(|(state, overlays)| build_state(state, overlays, &page.painter, table))
        .collect();
    Page {
        name: page.source.name(),
        states,
        jump: table.frame(&page.jump.rows),
        help: table.frame(&page.help.rows),
    }
}

/// The brand look, whatever terminal this runs in: truecolor and Purple.
fn use_brand_look() {
    ui::theme::set_color_mode(2);
    ui::theme::set_theme(ui::theme::ThemeDef::purple());
}

/// How to make a bundle.
struct Plan<'a> {
    build_app: BuildApp<'a>,
    max_states: usize,
    max_bytes: usize,
    laps: usize,
    workers: usize,
}

/// Build the bundle for `pages` (indexes into [`PAGE_NAMES`]) and return its
/// JSON text.
pub fn build(pages: &[usize]) -> io::Result<(String, BundleStats)> {
    let plan = Plan {
        build_app: &demo_app,
        max_states: MAX_STATES_PER_PAGE,
        max_bytes: MAX_BUNDLE_BYTES,
        laps: LAPS_PER_PAGE,
        workers: worker_count(),
    };
    build_with(pages, &plan)
}

/// Workers walk the pages, draw the overlays and check all of it, one step
/// after the other. One thread then stores the frames in the order of
/// `pages`, so the JSON is the same for every number of workers.
fn build_with(pages: &[usize], plan: &Plan) -> io::Result<(String, BundleStats)> {
    use_brand_look();
    let opts = SvgOpts::default();
    let mut table = RowTable::default();
    let mut out_pages = Vec::with_capacity(pages.len());
    let mut state_count = 0;

    let mut walked = in_parallel(pages, plan.workers, |&page| {
        let build_app = plan.build_app;
        let source = Source { page, build_app };
        WalkedPage::walk(source, plan.max_states, &opts)
    })?;
    for page in &mut walked {
        if page.source.page == HOSTS_PAGE {
            page.draw_overlays(plan.workers)?;
        }
    }

    let checks: Vec<(&WalkedPage, Check)> = walked
        .iter()
        .flat_map(|page| {
            let checks = checks_of(&page.states, plan.laps);
            checks.into_iter().map(move |check| (page, check))
        })
        .collect();
    in_parallel(&checks, plan.workers, |(page, check)| {
        check_page(page, check)
    })?;

    for page in walked {
        state_count += page.states.len();
        out_pages.push(build_page(page, &mut table));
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
    if json.len() > plan.max_bytes {
        return Err(io::Error::other(messages::cli::demo_bundle_too_large(
            json.len(),
            plan.max_bytes,
        )));
    }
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

    /// Holds the lock and leaves demo mode when it goes, a panic included.
    struct DemoGuard {
        _lock: std::sync::MutexGuard<'static, ()>,
    }

    impl Drop for DemoGuard {
        fn drop(&mut self) {
            crate::demo_flag::disable();
        }
    }

    fn demo_guard() -> DemoGuard {
        let lock = crate::demo_flag::GLOBAL_TEST_LOCK.lock();
        DemoGuard {
            _lock: lock.unwrap_or_else(|e| e.into_inner()),
        }
    }

    fn source(page: usize) -> Source<'static> {
        Source {
            page,
            build_app: &demo_app,
        }
    }

    fn app_on_page(page: usize) -> io::Result<(App, Buffer)> {
        source(page).open()
    }

    /// The frame reached on `page` by pressing the walk keys in `path` in a
    /// fresh app. This is the frame a state has to have.
    fn frame_at(page: usize, path: &[usize]) -> Buffer {
        let (mut app, mut buf) = app_on_page(page).expect("page");
        for &key in path {
            buf = press(&mut app, WALK_KEYS[key]).expect("key");
        }
        buf
    }

    /// Hosts and snippets in the lists of [`short_app`].
    const SHORT_LIST: usize = 2;
    /// SSH keys in [`short_app`]: enough for `j` and `k` to lead from the
    /// first row to different rows.
    const SHORT_KEYS: usize = 3;

    /// A demo app with short lists, so that the pages have a handful of
    /// states.
    fn short_app() -> App {
        let mut app = demo_app();
        app.keys.list_mut().truncate(SHORT_KEYS);
        app.snippets.store_mut().snippets.truncate(SHORT_LIST);
        let mut hosts = 0;
        app.hosts_state.display_list_mut().retain(|item| {
            hosts += usize::from(item.is_selectable());
            hosts <= SHORT_LIST
        });
        app
    }

    fn short_source(page: usize) -> Source<'static> {
        Source {
            page,
            build_app: &short_app,
        }
    }

    /// A plan with the limits of a real build.
    fn plan_for(build_app: BuildApp, laps: usize, workers: usize) -> Plan {
        Plan {
            build_app,
            max_states: MAX_STATES_PER_PAGE,
            max_bytes: MAX_BUNDLE_BYTES,
            laps,
            workers,
        }
    }

    /// A bundle of the short lists with one lap per page, enough where the
    /// test is not about differences between apps.
    fn build_short(pages: &[usize], workers: usize) -> (String, BundleStats) {
        build_with(pages, &plan_for(&short_app, 1, workers)).expect("build")
    }

    /// The bundle of the Keys page, built once for all tests that read it.
    /// The caller holds the lock.
    fn keys_bundle() -> &'static (String, BundleStats) {
        static BUNDLE: std::sync::OnceLock<(String, BundleStats)> = std::sync::OnceLock::new();
        let plan = plan_for(&demo_app, 1, SEVERAL_WORKERS);
        BUNDLE.get_or_init(|| build_with(&[KEYS_PAGE], &plan).expect("build"))
    }

    fn walk(page: usize, max_states: usize) -> io::Result<Vec<Walked>> {
        let opts = SvgOpts::default();
        walk_page(source(page), max_states, &mut RowPainter::new(&opts))
    }

    /// A short page after its walk, with its overlays where it has them.
    fn short_page(page: usize, opts: &SvgOpts) -> WalkedPage<'_> {
        let source = short_source(page);
        let mut walked = WalkedPage::walk(source, MAX_STATES_PER_PAGE, opts).expect("walk");
        if page == HOSTS_PAGE {
            walked.draw_overlays(1).expect("overlays");
        }
        walked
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
        let _demo = demo_guard();
        for (index, name) in PAGE_NAMES.iter().enumerate() {
            let (app, _) = app_on_page(index).expect("page");
            assert_eq!(
                format!("{:?}", app.top_page).to_lowercase(),
                *name,
                "Tab pressed {index} times"
            );
        }
    }

    #[test]
    fn walking_the_keys_page_finds_each_row_once() {
        let _demo = demo_guard();
        let walked = walk(KEYS_PAGE, MAX_STATES_PER_PAGE).expect("walk");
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
    }

    #[test]
    fn walking_stops_with_an_error_at_the_state_limit() {
        let _demo = demo_guard();
        let err = walk(KEYS_PAGE, 2).err().expect("limit hit");
        assert_eq!(
            err.to_string(),
            messages::cli::demo_bundle_too_many_states("keys", 2)
        );
    }

    #[test]
    fn the_view_key_leads_somewhere_on_a_page_that_has_it() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut painter = RowPainter::new(&opts);
        let mut walk =
            Walk::start(source(SNIPPETS_PAGE), MAX_STATES_PER_PAGE, &mut painter).expect("start");
        walk.follow(V, &mut painter).expect("v");
        assert_ne!(walk.found[0].next[2], 0, "v changes the Snippets page");
    }

    #[test]
    fn bundle_has_the_agreed_shape() {
        let _demo = demo_guard();
        let (json, stats) = keys_bundle();
        let value: serde_json::Value = serde_json::from_str(json).expect("valid json");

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
    }

    /// A key no screen binds, so it changes nothing.
    const UNBOUND_KEY: KeyCode = KeyCode::F(24);

    /// The overlays `keys` open in a fresh app after the walk keys in `path`,
    /// with the frame below them.
    fn overlays_after(
        page: usize,
        path: &[usize],
        keys: &[(KeyCode, &str)],
    ) -> io::Result<(Buffer, Vec<Option<Buffer>>)> {
        overlays_in(source(page), path, keys)
    }

    fn overlays_in(
        source: Source,
        path: &[usize],
        keys: &[(KeyCode, &str)],
    ) -> io::Result<(Buffer, Vec<Option<Buffer>>)> {
        let opts = SvgOpts::default();
        let mut painter = RowPainter::new(&opts);
        let (app, mut buf) = source.open()?;
        let at = START;
        let mut tour = Tour { source, app, at };
        for &key in path {
            buf = press(&mut tour.app, WALK_KEYS[key])?;
        }
        let base = painter.frame(&buf);
        let frames = overlays_at(&mut tour, &base, &painter, keys)?;
        Ok((buf, frames))
    }

    #[test]
    fn the_first_host_opens_three_different_overlays() {
        let _demo = demo_guard();
        let (start, frames) = overlays_after(HOSTS_PAGE, &[], &OVERLAY_KEYS).expect("overlays");
        let frames: Vec<_> = frames
            .iter()
            .map(|f| f.as_ref().expect("an overlay opens"))
            .collect();
        assert_ne!(frames[0], frames[1]);
        assert_ne!(frames[1], frames[2]);
        assert_ne!(frames[0], frames[2]);
        assert!(frames.iter().all(|f| **f != start));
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
        let _demo = demo_guard();
        let (mut app, _) = app_on_page(HOSTS_PAGE).expect("page");
        let mut path = Vec::new();
        while app.selected_host().is_none_or(|h| h.stale.is_none()) {
            assert!(
                path.len() < MAX_STATES_PER_PAGE,
                "the demo has a stale host"
            );
            press(&mut app, WALK_KEYS[0]).expect("j");
            path.push(0);
        }
        let (_, frames) = overlays_after(HOSTS_PAGE, &path, &OVERLAY_KEYS).expect("overlays");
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
    }

    #[test]
    fn each_overlay_frame_is_stored_under_its_own_field() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut table = RowTable::default();
        let mut painter = RowPainter::new(&opts);
        let walk = Walk::start(source(HOSTS_PAGE), 1, &mut painter).expect("start");
        let (_, overlays) = overlays_of(source(HOSTS_PAGE), &walk.found, &[START], &mut painter)
            .expect("overlays")
            .remove(0);
        let state = build_state(&walk.found[START], overlays, &painter, &mut table);

        let mut stored = |buf: &Buffer| {
            let rows = buffer_row_fragments(buf, &opts);
            table.frame(&rows.into_iter().map(Arc::from).collect())
        };
        let (start, frames) = overlays_after(HOSTS_PAGE, &[], &OVERLAY_KEYS).expect("overlays");
        let expected: Vec<_> = frames.iter().map(|f| f.as_ref().map(&mut stored)).collect();
        assert!(expected.iter().all(Option::is_some));
        assert_eq!(vec![state.i, state.t, state.c], expected);
        assert_eq!(state.rows, stored(&start));
    }

    #[test]
    fn a_key_that_changes_nothing_gives_no_overlay() {
        let _demo = demo_guard();
        let (_, frames) =
            overlays_after(KEYS_PAGE, &[], &[(UNBOUND_KEY, "F24")]).expect("overlays");
        assert!(frames[0].is_none());
    }

    #[test]
    fn a_key_that_esc_does_not_undo_fails_the_build() {
        let _demo = demo_guard();
        let moved = [(KeyCode::Char('j'), "j")];
        let err = overlays_after(KEYS_PAGE, &[], &moved).expect_err("error");
        assert_eq!(
            err.to_string(),
            messages::cli::demo_bundle_overlay_stays("keys", "j", 0)
        );
    }

    #[test]
    fn the_json_names_each_overlay_field_and_writes_null_without_a_frame() {
        let _demo = demo_guard();
        let (json, _) = keys_bundle();
        let value: serde_json::Value = serde_json::from_str(json).expect("json");
        for state in value["pages"][0]["states"].as_array().expect("states") {
            for key in ["i", "t", "c"] {
                assert_eq!(state.get(key), Some(&serde_json::Value::Null), "{key}");
            }
        }
    }

    #[test]
    fn rows_join_back_to_the_drawn_fragments() {
        let _demo = demo_guard();
        let (json, _) = keys_bundle();
        use_brand_look();
        let value: serde_json::Value = serde_json::from_str(json).expect("json");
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
    }

    /// The Containers page, with more rows than fit the frame.
    const CONTAINERS_PAGE: usize = 2;
    /// Walk keys as indexes into [`WALK_KEYS`].
    const J: usize = 0;
    const K: usize = 1;
    const V: usize = 2;
    /// Steps down that scroll the list and stay short of its end. The bars
    /// around a list take more than the rows left out here.
    const DOWN: usize = DEMO_ROWS as usize - 4;
    /// A few steps in one direction, fewer than a page of rows.
    const FEW_STEPS: usize = 2;
    /// The `v` key switches the Snippets page between two views.
    const SNIPPET_VIEWS: usize = 2;
    /// Laps where a test changes the app of the last one.
    const FEW_LAPS: usize = 2;
    /// More threads than one, whatever machine runs the test.
    const SEVERAL_WORKERS: usize = 3;
    /// More jobs than threads, so each thread takes several.
    const JOBS: usize = 9;
    /// Long enough for the other jobs, which do no work, to end first.
    const SLOW_JOB: std::time::Duration = std::time::Duration::from_millis(20);

    /// The first visible row of the list on `page`.
    fn scroll_offset(app: &App, page: usize) -> usize {
        if page == HOSTS_PAGE {
            app.ui.list_state().offset()
        } else {
            app.ui.containers_overview_state().offset()
        }
    }

    #[test]
    fn a_state_met_on_tour_has_the_frame_of_a_full_replay() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let pages = [HOSTS_PAGE, CONTAINERS_PAGE];
        in_parallel(&pages, pages.len(), |&page| {
            let mut painter = RowPainter::new(&opts);
            let mut walk =
                Walk::start(source(page), MAX_STATES_PER_PAGE, &mut painter).expect("start");

            walk.follow(K, &mut painter).expect("k");
            assert!(
                scroll_offset(&walk.tour.app, page) > 0,
                "k on the first row wraps to the end of the list"
            );
            let last = walk.tour.at;
            walk.follow(J, &mut painter).expect("j");
            assert_eq!(walk.tour.at, START, "j on the last row wraps back");

            for _ in 0..DOWN {
                walk.follow(J, &mut painter).expect("j");
            }
            assert!(
                scroll_offset(&walk.tour.app, page) > 0,
                "the list has scrolled"
            );
            let before = walk.tour.at;
            walk.follow(V, &mut painter).expect("v");
            assert_ne!(walk.tour.at, before, "v shows another view");
            for _ in 0..FEW_STEPS {
                walk.follow(K, &mut painter).expect("k");
            }

            let end = walk.tour.at;
            // The way to the last state passes the scrolling and the toggle.
            for sample in [last, end] {
                let path = route(&walk.found, START, &|state| state == sample).expect("route");
                let replayed = frame_at(page, &path);
                assert_eq!(
                    painter.frame(&replayed),
                    walk.found[sample].frame,
                    "{} after {path:?}",
                    PAGE_NAMES[page]
                );
            }
            Ok(())
        })
        .expect("both pages");
    }

    /// A page walked the plain way: breadth first, each state replayed from
    /// a fresh app. Gives each frame with where its keys lead.
    fn walk_by_replay(source: Source) -> Vec<(Buffer, [usize; WALK_KEYS.len()])> {
        let mut paths: Vec<Vec<usize>> = vec![Vec::new()];
        let (_, start) = source.open().expect("page");
        let mut out = vec![(start, [UNKNOWN; WALK_KEYS.len()])];
        let mut from = START;
        while from < out.len() {
            for key in 0..WALK_KEYS.len() {
                let mut path = paths[from].clone();
                path.push(key);
                let (mut app, mut buf) = source.open().expect("page");
                for &key in &path {
                    buf = press(&mut app, WALK_KEYS[key]).expect("key");
                }
                let to = out
                    .iter()
                    .position(|(known, _)| *known == buf)
                    .unwrap_or(out.len());
                if to == out.len() {
                    out.push((buf, [UNKNOWN; WALK_KEYS.len()]));
                    paths.push(path);
                }
                out[from].1[key] = to;
            }
            from += 1;
        }
        out
    }

    #[test]
    fn the_walk_numbers_states_like_a_breadth_first_replay() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        // The Snippets page has a view toggle and stops at the top. On the
        // Keys page `k` wraps, so `j` and `k` both find a state from the start.
        let pages = [
            (SNIPPETS_PAGE, SHORT_LIST * SNIPPET_VIEWS),
            (KEYS_PAGE, SHORT_KEYS),
        ];
        in_parallel(&pages, pages.len(), |&(page, count)| {
            let name = PAGE_NAMES[page];
            let source = short_source(page);
            let mut painter = RowPainter::new(&opts);
            let walked = walk_page(source, MAX_STATES_PER_PAGE, &mut painter)?;
            let replayed = walk_by_replay(source);
            assert_eq!(walked.len(), count, "{name}");
            assert_eq!(replayed.len(), count, "{name}");
            for (index, (state, (buf, next))) in walked.iter().zip(&replayed).enumerate() {
                assert_eq!(state.frame, painter.frame(buf), "{name}: frame {index}");
                assert_eq!(state.next, *next, "{name}: keys of state {index}");
                assert_eq!(state.regions, find_boxes(buf), "{name}: boxes {index}");
            }
            Ok(())
        })
        .expect("both pages");
    }

    #[test]
    fn a_state_out_of_reach_is_reached_from_a_fresh_app() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut painter = RowPainter::new(&opts);
        let mut walk =
            Walk::start(source(KEYS_PAGE), MAX_STATES_PER_PAGE, &mut painter).expect("start");
        walk.follow(J, &mut painter).expect("j");
        assert_ne!(walk.tour.at, START);

        // No key is known in the second state, so no route leads back.
        let reached = walk
            .tour
            .go_to(&walk.found, &painter, |state| state == START)
            .expect("tour");
        assert!(reached);
        assert_eq!(walk.tour.at, START);
        let shown = render(&mut walk.tour.app).expect("frame");
        assert_eq!(painter.frame(&shown), walk.found[START].frame);

        let reached = walk
            .tour
            .go_to(&walk.found, &painter, |_| false)
            .expect("tour");
        assert!(!reached, "no state is wanted");
    }

    #[test]
    fn a_key_with_another_effect_than_recorded_fails_the_check() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut page = short_page(KEYS_PAGE, &opts);
        let whole = Check::Keys((0..page.states.len()).collect());
        check_page(&page, &whole).expect("a steady page");

        // One key at a time is recorded as leading to another state than it
        // does: `j` and `k` stay on the first row, `v` goes to the second.
        let second = page.states[START].next[J];
        let first_state = Check::Keys(vec![START]);
        for (key, name, wrong) in [(J, "j", START), (K, "k", START), (V, "v", second)] {
            let right = std::mem::replace(&mut page.states[START].next[key], wrong);
            let err = check_page(&page, &first_state).expect_err(name);
            let (mut app, _) = page.source.open().expect("page");
            let shown = press(&mut app, WALK_KEYS[key]).expect(name);
            let row = page
                .painter
                .first_difference(&shown, &page.states[wrong].frame)
                .expect("another frame");
            assert_eq!(
                err.to_string(),
                messages::cli::demo_bundle_unsteady_page(
                    "keys",
                    Some(name),
                    row + 1,
                    row_text(&shown, row as u16).trim_matches(BORDER)
                )
            );
            page.states[START].next[key] = right;
        }
    }

    #[test]
    fn a_lap_goes_through_the_list_in_its_own_view() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut page = short_page(SNIPPETS_PAGE, &opts);
        let other_view = page.states[START].next[V];
        assert_ne!(other_view, START, "v changes the view");

        // A wrong record in one view fails the laps of that view alone.
        for (first_row, failing) in [(START, false), (other_view, true)] {
            let right = std::mem::replace(&mut page.states[first_row].next[J], first_row);
            for toggled in [false, true] {
                let lap = check_page(&page, &Check::Lap { toggled });
                assert_eq!(
                    lap.is_err(),
                    toggled == failing,
                    "toggled {toggled}, wrong in state {first_row}"
                );
            }
            page.states[first_row].next[J] = right;
        }
    }

    /// A mark no row has by chance, to stand for a frame another app drew.
    const OTHER_MARK: u64 = 0;

    #[test]
    fn a_lap_opens_jump_and_the_help() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut page = short_page(KEYS_PAGE, &opts);
        let lap = Check::Lap { toggled: false };
        check_page(&page, &lap).expect("a steady page");
        assert_ne!(page.jump, page.help);

        // The recorded frame gets another first line than the app draws.
        for ((code, name), jump) in [(JUMP_KEY, true), (HELP_KEY, false)] {
            let (mut app, _) = page.source.open().expect("page");
            let shown = press(&mut app, code).expect(name);
            let opened = if jump { &mut page.jump } else { &mut page.help };
            let right = std::mem::replace(&mut opened.marks[0], OTHER_MARK);
            let err = check_page(&page, &lap).expect_err(name);
            assert_eq!(
                err.to_string(),
                messages::cli::demo_bundle_unsteady_page(
                    "keys",
                    Some(name),
                    1,
                    row_text(&shown, 0).trim_matches(BORDER)
                )
            );
            let opened = if jump { &mut page.jump } else { &mut page.help };
            opened.marks[0] = right;
        }
    }

    #[test]
    fn a_lap_opens_the_overlays_of_each_state_in_its_view() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut page = short_page(HOSTS_PAGE, &opts);
        assert_eq!(page.overlays.len(), page.states.len());
        let other_view = page.states[START].next[V];
        assert_ne!(other_view, START, "v changes the view");
        for toggled in [false, true] {
            check_page(&page, &Check::Lap { toggled }).expect("a steady page");
        }

        // A wrong overlay in one view fails the laps of that view alone, with
        // the key that opens it. An overlay that is missing fails them too.
        // Each case names a state, a place in OVERLAY_KEYS and its key.
        for (state, failing, slot, name, missing) in [
            (START, false, 0, "i", false),
            (START, false, 1, "T", true),
            (other_view, true, 2, "C", false),
        ] {
            let right = page.overlays[state][slot].take().expect("an overlay");
            if !missing {
                let mut wrong = right.clone();
                wrong.marks[0] = OTHER_MARK;
                page.overlays[state][slot] = Some(wrong);
            }
            for toggled in [false, true] {
                let lap = check_page(&page, &Check::Lap { toggled });
                assert_eq!(lap.is_err(), toggled == failing, "{name} in {state}");
                if let Err(err) = lap {
                    let text = err.to_string();
                    assert!(text.contains(&format!("after key '{name}'")), "{text}");
                }
            }
            page.overlays[state][slot] = Some(right);
        }
    }

    #[test]
    fn a_key_that_opens_nothing_fails_against_a_recorded_frame() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let page = short_page(KEYS_PAGE, &opts);
        let (states, painter) = (&page.states[..], &page.painter);
        let mut tour = Tour::start(page.source, states, painter).expect("tour");
        let (name, jump) = ("F24", Some(&page.jump));
        let unchanged = tour.check_opened(states, painter, name, None, None);
        unchanged.expect("nothing opened and nothing recorded");
        let err = tour.check_opened(states, painter, name, None, jump);
        let text = err.expect_err("a frame was recorded").to_string();
        assert!(text.contains("after key 'F24'"), "{text}");
    }

    /// What a changed app shows in place of a text of the demo.
    const CHANGED: &str = "changed-text";

    /// Builds `page` from short apps, where `change` is applied to each app
    /// whose number `is_changed` accepts. The numbers follow the build order.
    /// Gives the result with the number of apps built.
    fn build_with_changed_apps(
        page: usize,
        change: impl Fn(&mut App) + Sync,
        is_changed: impl Fn(usize) -> bool + Sync,
    ) -> (io::Result<(String, BundleStats)>, usize) {
        let built = AtomicUsize::new(0);
        let build_app = || {
            let mut app = short_app();
            if is_changed(built.fetch_add(1, Ordering::Relaxed)) {
                change(&mut app);
            }
            app
        };
        let result = build_with(&[page], &plan_for(&build_app, FEW_LAPS, 1));
        (result, built.load(Ordering::Relaxed))
    }

    /// Another comment on the last SSH key, which shows once it is selected.
    fn change_last_key(app: &mut App) {
        let last = app.keys.list_mut().last_mut().expect("a key");
        last.comment = CHANGED.to_string();
    }

    /// Another image on each container of the first host. Only the list that
    /// `C` opens shows the image of a container.
    fn change_container_images(app: &mut App) {
        let alias = app.selected_host().expect("a host").alias.clone();
        let mut entry = app.container_state.cache_entry(&alias).cloned();
        for container in &mut entry.as_mut().expect("containers").containers {
            container.image = CHANGED.to_string();
        }
        app.container_state
            .insert_cache_entry(alias, entry.expect("containers"));
    }

    #[test]
    fn a_page_that_differs_between_apps_fails_the_build() {
        let _demo = demo_guard();
        let (steady, apps) = build_with_changed_apps(KEYS_PAGE, change_last_key, |_| false);
        steady.expect("a steady page");
        // The last apps do the laps and the one before them presses all keys.
        let key_check = apps - FEW_LAPS - 1;
        for (name, changed) in [("key check", key_check), ("last lap", apps - 1)] {
            let (built, _) =
                build_with_changed_apps(KEYS_PAGE, change_last_key, |app| app == changed);
            let text = built.expect_err(name).to_string();
            assert!(text.starts_with("Demo page 'keys'"), "{name}: {text}");
            // The start frame is the same, so only a key can show the change.
            assert!(text.contains("after key '"), "{name}: {text}");
            assert!(text.contains(CHANGED), "{name}: {text}");
        }
    }

    #[test]
    fn an_overlay_that_differs_between_apps_fails_the_build() {
        let _demo = demo_guard();
        let change = change_container_images;
        let (steady, apps) = build_with_changed_apps(HOSTS_PAGE, change, |_| false);
        steady.expect("a steady page");
        let (built, _) = build_with_changed_apps(HOSTS_PAGE, change, |app| app == apps - 1);
        let text = built.expect_err("the last lap").to_string();
        assert!(text.starts_with("Demo page 'hosts'"), "{text}");
        assert!(text.contains("after key 'C'"), "{text}");
    }

    #[test]
    fn a_bundle_over_the_size_limit_fails_the_build() {
        let _demo = demo_guard();
        let (_, stats) = build_short(&[KEYS_PAGE], 1);
        let build = |max_bytes: usize| {
            let plan = Plan {
                max_bytes,
                ..plan_for(&short_app, 1, 1)
            };
            build_with(&[KEYS_PAGE], &plan)
        };
        build(stats.bytes).expect("a bundle of exactly the limit");
        let err = build(stats.bytes - 1).expect_err("one byte over");
        assert_eq!(
            err.to_string(),
            messages::cli::demo_bundle_too_large(stats.bytes, stats.bytes - 1)
        );
    }

    /// The value of the constant `name` in the script of the site build. It
    /// is a number or a product of numbers.
    fn site_build_constant(name: &str) -> usize {
        let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("scripts/site/build.mjs");
        let script = std::fs::read_to_string(path).expect("the site build script");
        let start = format!("const {name} = ");
        let value = script
            .lines()
            .find_map(|line| line.strip_prefix(&start)?.strip_suffix(';'))
            .unwrap_or_else(|| panic!("no constant {name} in the site build"));
        let factors = value.split('*').map(|n| n.trim().parse::<usize>());
        factors.map(|n| n.expect("a number")).product()
    }

    #[test]
    fn the_site_build_accepts_what_a_build_writes() {
        let opts = SvgOpts::default();
        let frame = |cells: u16, size: u32| u32::from(cells) * size + 2 * PANEL_PAD;
        for (name, here) in [
            ("DEMO_BUNDLE_VERSION", BUNDLE_VERSION as usize),
            ("MAX_DEMO_BUNDLE_BYTES", MAX_BUNDLE_BYTES),
            ("DEMO_PAGE_COUNT", PAGE_NAMES.len()),
            ("FRAME_WIDTH", frame(DEMO_COLS, opts.cell_w) as usize),
            ("FRAME_HEIGHT", frame(DEMO_ROWS, opts.cell_h) as usize),
        ] {
            assert_eq!(site_build_constant(name), here, "{name}");
        }
    }

    #[test]
    fn every_state_is_in_one_part_and_half_of_the_laps_switch_the_view() {
        // States numbered the other way around than the walk met them.
        let states = 2 * STATES_PER_PART + 1;
        let walked: Vec<Walked> = (0..states)
            .map(|state| Walked {
                met: states - 1 - state,
                frame: Vec::new(),
                regions: Vec::new(),
                next: [UNKNOWN; WALK_KEYS.len()],
            })
            .collect();
        let (mut covered, mut toggled) = (Vec::new(), Vec::new());
        for check in checks_of(&walked, LAPS_PER_PAGE) {
            match check {
                Check::Keys(part) => covered.extend(part),
                Check::Lap { toggled: view } => toggled.push(view),
            }
        }
        assert!(covered.into_iter().eq((0..states).rev()));
        assert_eq!(toggled.len(), LAPS_PER_PAGE);
        let switched = toggled.iter().filter(|view| **view).count();
        assert_eq!(switched, LAPS_PER_PAGE / 2);
    }

    #[test]
    fn overlays_do_not_depend_on_the_states_visited_before() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let mut painter = RowPainter::new(&opts);
        let hosts = source(HOSTS_PAGE);
        let mut walk = Walk::start(hosts, MAX_STATES_PER_PAGE, &mut painter).expect("start");
        for _ in 0..FEW_STEPS {
            walk.follow(J, &mut painter).expect("j");
        }
        let found = &walk.found;
        let all: Vec<usize> = (0..found.len()).collect();
        let (first, second) = all.split_at(all.len() / 2);
        let parts = [&all[..], first, second];
        let mut drawn = in_parallel(&parts, parts.len(), |part| {
            overlays_of(hosts, found, part, &mut painter.clone())
        })
        .expect("overlays");
        let whole = drawn.remove(0);
        assert_eq!(whole.len(), found.len());
        assert_eq!(whole, drawn.concat(), "the halves make up the whole");

        for (state, overlays) in &whole {
            let (_, fresh) = overlays_after(HOSTS_PAGE, &vec![J; *state], &OVERLAY_KEYS)
                .expect("fresh overlays");
            for (overlay, buf) in overlays.iter().zip(&fresh) {
                let drawn: Option<Fragments> = buf.as_ref().map(|buf| {
                    let rows = buffer_row_fragments(buf, &opts);
                    rows.into_iter().map(Arc::from).collect()
                });
                let stored = overlay.as_ref().map(|opened| &opened.rows);
                assert_eq!(stored, drawn.as_ref(), "state {state}");
            }
        }
    }

    #[test]
    fn the_number_of_workers_does_not_change_the_bytes() {
        let _demo = demo_guard();
        let pages = [SNIPPETS_PAGE, KEYS_PAGE];
        let counts = [1, SEVERAL_WORKERS];
        let built = in_parallel(&counts, counts.len(), |&workers| {
            Ok(build_short(&pages, workers))
        })
        .expect("both builds");
        assert_eq!(built[0], built[1]);
    }

    #[test]
    fn each_state_of_the_bundle_has_the_overlays_of_its_own_host() {
        let _demo = demo_guard();
        let opts = SvgOpts::default();
        let (json, stats) = build_short(&[HOSTS_PAGE], SEVERAL_WORKERS);
        let value: serde_json::Value = serde_json::from_str(&json).expect("json");
        let list = |value: &serde_json::Value| -> Vec<usize> {
            let ids = value.as_array().expect("a list").iter();
            ids.map(|id| id.as_u64().expect("index") as usize).collect()
        };
        let drawn = |frame: &serde_json::Value| -> Vec<String> {
            let element = |id: usize| value["elements"][id].as_str().expect("element");
            let row = |id: usize| list(&value["rows_table"][id]).into_iter().map(element);
            list(frame)
                .into_iter()
                .map(|id| row(id).collect())
                .collect()
        };

        // Two rows in two views, with the keys that lead to each state.
        let paths = [vec![], vec![J], vec![V], vec![J, V]];
        assert_eq!(stats.states, paths.len());
        let states = &value["pages"][0]["states"];
        in_parallel(&paths, paths.len(), |path| {
            let state = path.iter().fold(START, |state, &key| {
                let name = ["j", "k", "v"][key];
                states[state][name].as_u64().expect("target") as usize
            });
            let (_, fresh) = overlays_in(short_source(HOSTS_PAGE), path, &OVERLAY_KEYS)?;
            for (field, buf) in ["i", "t", "c"].into_iter().zip(&fresh) {
                let buf = buf.as_ref().expect("an overlay opens");
                assert_eq!(
                    drawn(&states[state][field]),
                    buffer_row_fragments(buf, &opts),
                    "{field} of state {state}"
                );
            }
            Ok(())
        })
        .expect("all states");
    }

    #[test]
    fn parallel_results_and_errors_follow_the_order_of_the_jobs() {
        let jobs: Vec<usize> = (0..JOBS).collect();
        // The first job ends last.
        let slow_start = |job: usize| {
            if job == 0 {
                std::thread::sleep(SLOW_JOB);
            }
        };
        for workers in [1, SEVERAL_WORKERS] {
            let doubled = in_parallel(&jobs, workers, |&job| {
                slow_start(job);
                Ok(job * 2)
            });
            let expected: Vec<usize> = jobs.iter().map(|job| job * 2).collect();
            assert_eq!(doubled.expect("results"), expected);

            let failed: io::Result<Vec<usize>> = in_parallel(&jobs, workers, |&job| {
                slow_start(job);
                Err(io::Error::other(job.to_string()))
            });
            assert_eq!(failed.expect_err("error").to_string(), "0");
        }
    }

    #[test]
    fn rows_that_differ_in_style_alone_get_their_own_number() {
        let opts = SvgOpts::default();
        let mut painter = RowPainter::new(&opts);
        let plain = Buffer::empty(Rect::new(0, 0, 10, 1));
        let mut styled = plain.clone();
        styled[(3, 0)].fg = ratatui::style::Color::Red;
        let mut moved = plain.clone();
        moved[(4, 0)].fg = ratatui::style::Color::Red;

        let frames = [&plain, &styled, &moved].map(|buf| painter.frame(buf));
        assert_ne!(frames[0], frames[1]);
        assert_ne!(frames[1], frames[2]);
        assert_ne!(frames[0], frames[2]);
        let mut copy = painter.clone();
        assert_eq!([&plain, &styled, &moved].map(|b| copy.frame(b)), frames);
    }

    #[test]
    fn generate_writes_the_file_it_reports_with_the_bytes_of_another_build() {
        let _demo = demo_guard();
        let tmp = tempfile::tempdir().expect("tempdir");
        let out = tmp.path().join("demo").join("demo.json");
        let stats = generate(&out, &[KEYS_PAGE]).expect("generate");
        let body = std::fs::read_to_string(&out).expect("read");
        assert_eq!(body.len(), stats.bytes);
        assert!(body.starts_with("{\"version\":"), "json object");
        assert_eq!(*keys_bundle(), (body, stats), "two builds are the same");
    }

    #[test]
    fn generate_reports_a_path_it_cannot_write() {
        let _demo = demo_guard();
        let tmp = tempfile::tempdir().expect("tempdir");
        let blocker = tmp.path().join("blocker");
        std::fs::write(&blocker, "").expect("blocker");
        let result = generate(&blocker.join("demo.json"), &[]);
        assert!(result.is_err(), "a file cannot be a parent directory");
    }
}
