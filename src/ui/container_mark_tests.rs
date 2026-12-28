//! One container shows one mark. Every test draws a screen and compares it
//! with the row the Containers tab draws for the same container in the same app.

use std::collections::HashMap;

use ratatui::Terminal;
use ratatui::backend::TestBackend;
use ratatui::buffer::Buffer;
use ratatui::style::Style;

use crate::app::{App, HostListItem, Screen, TopPage, ViewMode};
use crate::containers::{ContainerCacheEntry, ContainerInfo, ContainerInspect, ContainerRuntime};

/// Wide and tall enough for the list, the detail panel and all its cards.
const WIDTH: u16 = 200;
const HEIGHT: u16 = 120;
/// A tick where the pulsing dot differs from its look at tick zero.
const TICK: u64 = 7;
/// The mark and the space behind it.
const MARK_W: u16 = 2;
/// A host from the demo data, so the host list can select it.
const ALIAS: &str = "aws-api-staging";
const NAME: &str = "probe";
const ID: &str = "0123456789ab";

struct Case {
    label: &'static str,
    state: &'static str,
    status: &'static str,
    inspect: Inspect,
}

/// What the inspect cache holds for the container.
enum Inspect {
    Missing,
    Failed,
    Done {
        exit_code: i32,
        health: Option<&'static str>,
    },
}

const fn done(exit_code: i32, health: Option<&'static str>) -> Inspect {
    Inspect::Done { exit_code, health }
}

const fn case(
    label: &'static str,
    state: &'static str,
    status: &'static str,
    inspect: Inspect,
) -> Case {
    Case {
        label,
        state,
        status,
        inspect,
    }
}

const CASES: &[Case] = &[
    case(
        "restarting",
        "restarting",
        "Restarting (1) 5s ago",
        Inspect::Missing,
    ),
    case("paused", "paused", "Up 2 hours (Paused)", Inspect::Missing),
    case("dead", "dead", "Dead", Inspect::Missing),
    case(
        "exited, code 0",
        "exited",
        "Exited (0) 1m ago",
        done(0, None),
    ),
    case("exited, inspect code", "exited", "Exited", done(137, None)),
    case(
        "exited, status code only",
        "exited",
        "Exited (1) 1m ago",
        Inspect::Missing,
    ),
    case(
        "exited, inspect failed",
        "exited",
        "Exited (1)",
        Inspect::Failed,
    ),
    case("podman, empty status", "exited", "", done(137, None)),
    // No exit code anywhere, so the mark shows how a failed inspect reads.
    case("podman, inspect failed", "exited", "", Inspect::Failed),
    case(
        "running, unhealthy",
        "running",
        "Up 1m",
        done(0, Some("unhealthy")),
    ),
    case(
        "running, starting",
        "running",
        "Up 1m",
        done(0, Some("starting")),
    ),
    case("running", "running", "Up 1m", Inspect::Missing),
];

type Mark = (String, Style);

fn info(case: &Case) -> ContainerInfo {
    ContainerInfo {
        id: ID.to_string(),
        names: NAME.to_string(),
        image: "img".to_string(),
        state: case.state.to_string(),
        status: case.status.to_string(),
        ports: String::new(),
    }
}

fn app_for(case: &Case) -> App {
    let mut app = crate::demo::build_demo_app();
    let entry = ContainerCacheEntry {
        timestamp: 0,
        runtime: ContainerRuntime::Docker,
        engine_version: None,
        containers: vec![info(case)],
    };
    app.container_state
        .set_cache(HashMap::from([(ALIAS.to_string(), entry)]));
    let result = match case.inspect {
        Inspect::Missing => None,
        Inspect::Failed => Some(Err("no such object".to_string())),
        Inspect::Done { exit_code, health } => Some(Ok(ContainerInspect {
            exit_code,
            health: health.map(str::to_string),
            ..Default::default()
        })),
    };
    if let Some(result) = result {
        app.containers_overview.inspect_cache_mut().entries.insert(
            ID.to_string(),
            crate::app::InspectCacheEntry {
                timestamp: 0,
                result,
            },
        );
    }
    app
}

fn draw(app: &mut App) -> Buffer {
    let mut terminal = Terminal::new(TestBackend::new(WIDTH, HEIGHT)).expect("terminal");
    let mut anim = crate::animation::AnimationState {
        spinner_tick: TICK,
        ..Default::default()
    };
    terminal
        .draw(|frame| super::render(frame, app, &mut anim))
        .expect("draw");
    terminal.backend().buffer().clone()
}

/// First cell of the only place that shows `needle`.
fn find(buf: &Buffer, needle: &str) -> (u16, u16) {
    let hits: Vec<(u16, u16)> = (0..HEIGHT)
        .flat_map(|y| (0..WIDTH).map(move |x| (x, y)))
        .filter(|&(x, y)| {
            needle
                .chars()
                .zip(x..)
                .all(|(ch, x)| x < WIDTH && buf[(x, y)].symbol() == ch.to_string())
        })
        .collect();
    assert_eq!(hits.len(), 1, "{needle:?} is on the screen once: {hits:?}");
    hits[0]
}

fn cell(buf: &Buffer, x: u16, y: u16) -> Mark {
    (buf[(x, y)].symbol().to_string(), buf[(x, y)].style())
}

fn mark_before_name(buf: &Buffer) -> Mark {
    let (x, y) = find(buf, NAME);
    cell(buf, x - MARK_W, y)
}

/// The mark on the Containers tab. The host divider holds the cursor, so the
/// row keeps its own colors.
fn list_row_mark(app: &mut App) -> Mark {
    app.screen = Screen::HostList;
    app.top_page = TopPage::Containers;
    app.ui.containers_overview_state_mut().select(Some(0));
    mark_before_name(&draw(app))
}

/// The host list without its panel, as a background that holds no container.
fn open_over_host_list(app: &mut App, screen: Screen) {
    app.top_page = TopPage::Hosts;
    app.hosts_state.set_view_mode(ViewMode::Compact);
    app.screen = screen;
}

/// Holds the shared test lock and turns the demo flag off on drop, panics
/// included. The flag goes off before the lock is released.
struct DemoGuard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

impl Drop for DemoGuard {
    fn drop(&mut self) {
        crate::demo_flag::disable();
    }
}

/// Runs `check` for every case and reports all cases that fail together.
fn for_each_case(check: impl Fn(&mut App, &Case) -> Result<(), String>) {
    let _guard = DemoGuard(
        crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner()),
    );
    super::theme::init_with_mode(1);
    super::theme::set_theme(super::theme::ThemeDef::purple());
    let failures: Vec<String> = CASES
        .iter()
        .filter_map(|case| {
            check(&mut app_for(case), case)
                .err()
                .map(|e| format!("{}: {e}", case.label))
        })
        .collect();
    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}

fn same(what: &str, site: &Mark, row: &Mark) -> Result<(), String> {
    if site == row {
        return Ok(());
    }
    let show = |(glyph, style): &Mark| format!("{glyph} {:?} {:?}", style.fg, style.add_modifier);
    Err(format!("{what} {} but row {}", show(site), show(row)))
}

fn same_style(what: &str, site: &Mark, row: &Mark) -> Result<(), String> {
    same(what, &(row.0.clone(), site.1), row)
}

#[test]
fn a_panic_in_a_case_leaves_demo_mode_off() {
    let outcome = std::panic::catch_unwind(|| for_each_case(|_, _| panic!("a case that panics")));
    assert!(outcome.is_err());
    let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    assert!(!crate::demo_flag::is_demo());
}

#[test]
fn detail_header_mark_and_text_match_the_container_row() {
    for_each_case(|app, _| {
        let row = list_row_mark(app);
        app.ui.containers_overview_state_mut().select(Some(1));
        let buf = draw(app);
        let (x, y) = find(&buf, &format!("on {ALIAS}"));
        same("mark", &cell(&buf, x, y + 1), &row)?;
        same_style("text", &cell(&buf, x + MARK_W, y + 1), &row)
    });
}

#[test]
fn host_panel_mark_matches_the_container_row() {
    for_each_case(|app, _| {
        let row = list_row_mark(app);
        app.top_page = TopPage::Hosts;
        app.hosts_state.set_view_mode(ViewMode::Detailed);
        let selected = app.hosts_state.display_list().iter().position(|item| {
            matches!(item, HostListItem::Host { index }
                if app.hosts_state.list()[*index].alias == ALIAS)
        });
        app.ui.list_state_mut().select(selected);
        same("mark", &mark_before_name(&draw(app)), &row)
    });
}

#[test]
fn host_overlay_state_word_matches_the_container_row() {
    for_each_case(|app, case| {
        let row = list_row_mark(app);
        open_over_host_list(
            app,
            Screen::Containers {
                alias: ALIAS.to_string(),
            },
        );
        app.container_session = Some(crate::app::ContainerSession {
            alias: ALIAS.to_string(),
            askpass: None,
            runtime: None,
            containers: vec![info(case)],
            list_state: Default::default(),
            loading: false,
            error: None,
            action_in_progress: None,
            confirm_action: None,
        });
        let buf = draw(app);
        let (_, y) = find(&buf, NAME);
        let line: String = (0..WIDTH).map(|x| buf[(x, y)].symbol()).collect();
        let at = line.find(case.state).expect("state word");
        let x = line[..at].chars().count() as u16;
        same_style("state word", &cell(&buf, x, y), &row)
    });
}

/// Opens a bulk confirm dialog with the one container as its member.
fn open_bulk_confirm(app: &mut App, screen: Screen, kind: crate::app::BulkConfirmKind) {
    app.containers_overview
        .set_pending_bulk_confirm(crate::app::BulkConfirmContext {
            kind,
            alias: ALIAS.to_string(),
            project: None,
            members: vec![crate::app::StackMember {
                container_id: ID.to_string(),
                container_name: NAME.to_string(),
                uptime: None,
            }],
        });
    open_over_host_list(app, screen);
}

#[test]
fn bulk_confirm_member_marks_match_the_container_row() {
    use crate::app::BulkConfirmKind;
    for_each_case(|app, _| {
        let row = list_row_mark(app);
        for (screen, kind) in [
            (Screen::ConfirmStackRestart, BulkConfirmKind::StackRestart),
            (
                Screen::ConfirmHostRestartAll,
                BulkConfirmKind::HostRestartAll,
            ),
            (Screen::ConfirmHostStopAll, BulkConfirmKind::HostStopAll),
        ] {
            let what = format!("{screen:?}");
            open_bulk_confirm(app, screen, kind);
            same(&what, &mark_before_name(&draw(app)), &row)?;
        }
        Ok(())
    });
}

/// Members ran when the dialog opened, so one that left the listing keeps the
/// mark of a running container.
#[test]
fn bulk_confirm_member_outside_the_listing_reads_as_running() {
    for_each_case(|app, case| {
        if case.label != "running" {
            return Ok(());
        }
        let row = list_row_mark(app);
        app.container_state.set_cache(HashMap::new());
        open_bulk_confirm(
            app,
            Screen::ConfirmHostStopAll,
            crate::app::BulkConfirmKind::HostStopAll,
        );
        same("mark", &mark_before_name(&draw(app)), &row)
    });
}
