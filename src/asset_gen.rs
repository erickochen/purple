//! Generate marketing and docs SVG screenshots from the live TUI render path.
//!
//! Reuses `demo::build_demo_app` and `ui::render` so the imagery is produced
//! from the same code users run, then serialises each screen's ratatui buffer
//! to SVG via [`crate::ui::svg_export`]. Driven by the hidden `purple
//! gen-assets` subcommand in the release imagery pipeline.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use ratatui::Terminal;
use ratatui::backend::TestBackend;

use ratatui::buffer::Buffer;

use crate::animation::AnimationState;
use crate::app::{App, HostListItem, JumpMode, Screen, TopPage, ViewMode};
use crate::demo;
use crate::mcp_install::ClientId;
use crate::ui;
use crate::ui::svg_export::{AnimFrame, SvgOpts, buffer_to_svg, frames_to_animated_svg};

/// One named screen state to render, at a chosen terminal size.
struct Scene {
    name: &'static str,
    width: u16,
    height: u16,
    setup: fn(&mut App),
}

const SCENES: &[Scene] = &[
    Scene {
        name: "hosts",
        width: 120,
        height: 36,
        setup: setup_hosts,
    },
    Scene {
        name: "search",
        width: 100,
        height: 30,
        setup: setup_search,
    },
    Scene {
        name: "jump",
        width: 100,
        height: 30,
        setup: setup_jump,
    },
    Scene {
        name: "providers",
        width: 100,
        height: 30,
        setup: setup_providers,
    },
    Scene {
        name: "tunnels",
        width: 120,
        height: 36,
        setup: setup_tunnels,
    },
    Scene {
        name: "containers",
        width: 130,
        height: 40,
        setup: setup_containers,
    },
    Scene {
        name: "snippets",
        width: 160,
        height: 40,
        setup: setup_snippets,
    },
    Scene {
        name: "keys",
        width: 130,
        height: 40,
        setup: setup_keys,
    },
    // OG/social share card: the hosts hero view sized to ~1.91:1 (the og:image
    // aspect) so social platforms show it without cropping.
    Scene {
        name: "og-card",
        width: 124,
        height: 30,
        setup: setup_hosts,
    },
];

/// The terminal size of a docs screen, so the pages look alike.
const DOC_SCENE_WIDTH: u16 = 120;
const DOC_SCENE_HEIGHT: u16 = 36;
/// For screens with a long footer or a side panel next to a list with text
/// columns, which clip at the normal width.
const DOC_SCENE_WIDE_WIDTH: u16 = 140;

const fn doc_scene(name: &'static str, setup: fn(&mut App)) -> Scene {
    Scene {
        name,
        width: DOC_SCENE_WIDTH,
        height: DOC_SCENE_HEIGHT,
        setup,
    }
}

const fn wide_doc_scene(name: &'static str, setup: fn(&mut App)) -> Scene {
    Scene {
        width: DOC_SCENE_WIDE_WIDTH,
        ..doc_scene(name, setup)
    }
}

/// The screens on the docs pages, one per feature page.
const DOC_SCENES: &[Scene] = &[
    doc_scene("host-list", setup_hosts),
    doc_scene("search-and-tags", setup_search_and_tags),
    doc_scene("jump", setup_jump_query),
    doc_scene("host-patterns", setup_host_patterns),
    wide_doc_scene("file-explorer", demo::seed_file_browser),
    doc_scene("ssh-config", setup_ssh_config),
    doc_scene("tunnels", setup_tunnels),
    doc_scene("containers", setup_doc_containers),
    wide_doc_scene("snippets", setup_snippets),
    doc_scene("keys", setup_keys),
    doc_scene("ai-clients", setup_ai_clients),
    doc_scene("ai-limits", setup_ai_limits),
    doc_scene("ai-approval", setup_ai_approval),
    doc_scene("providers", setup_providers),
];

/// Margin around every rendered screen, in pixels.
const SCENE_PAD: u32 = 14;

fn setup_hosts(app: &mut App) {
    app.hosts_state.set_view_mode(ViewMode::Detailed);
}

fn setup_search(app: &mut App) {
    app.start_search_with("aws");
}

fn setup_jump(app: &mut App) {
    app.open_jump(JumpMode::Hosts);
}

fn setup_providers(app: &mut App) {
    app.screen = Screen::Providers;
}

fn setup_tunnels(app: &mut App) {
    app.top_page = TopPage::Tunnels;
    demo::seed_tunnel_live_snapshots(app);
    app.ui.tunnels_overview_state_mut().select(Some(0));
}

fn setup_containers(app: &mut App) {
    app.top_page = TopPage::Containers;
    let first_container = crate::ui::containers_overview::visible_items(app)
        .iter()
        .position(|i| i.as_container().is_some())
        .unwrap_or(0);
    app.ui
        .containers_overview_state_mut()
        .select(Some(first_container));
}

fn setup_snippets(app: &mut App) {
    app.top_page = TopPage::Snippets;
    let deploy = app
        .snippets
        .store()
        .snippets
        .iter()
        .position(|s| s.name == "deploy")
        .unwrap_or(0);
    app.snippets.list_state_mut().select(Some(deploy));
}

fn setup_keys(app: &mut App) {
    app.top_page = TopPage::Keys;
    app.keys.list_state_mut().select(Some(0));
}

/// The host group the demo folds.
const DEMO_FOLDED_HOST: &str = "aws-batch-us";

/// A docs screen opens the folded group, so no group looks empty.
fn setup_doc_containers(app: &mut App) {
    if app
        .containers_overview
        .collapsed_hosts()
        .contains(DEMO_FOLDED_HOST)
    {
        app.containers_overview
            .toggle_host_collapsed(DEMO_FOLDED_HOST);
    }
    setup_containers(app);
}

fn setup_search_and_tags(app: &mut App) {
    setup_hosts(app);
    app.start_search_with("tag:production");
}

fn setup_jump_query(app: &mut App) {
    setup_jump(app);
    if let Some(jump) = app.jump.as_mut() {
        for c in "prod".chars() {
            jump.push_query(c);
        }
    }
    app.recompute_jump_hits();
}

fn setup_host_patterns(app: &mut App) {
    setup_hosts(app);
    let pattern = app
        .hosts_state
        .display_list()
        .iter()
        .position(|item| matches!(item, HostListItem::Pattern { .. }));
    app.ui.list_state_mut().select(pattern);
}

fn setup_ssh_config(app: &mut App) {
    app.set_screen(Screen::HostDetail { index: 0 });
}

fn setup_ai_clients(app: &mut App) {
    app.top_page = TopPage::Ai;
    app.ai_open_connect();
    // VS Code is found on the machine and not connected yet.
    let row = ClientId::ALL.iter().position(|id| *id == ClientId::VsCode);
    app.ai.picker_state_mut().select(row);
    app.ai_toggle_connect_row();
}

fn setup_ai_limits(app: &mut App) {
    app.top_page = TopPage::Ai;
    app.ai_open_limits();
}

fn setup_ai_approval(app: &mut App) {
    demo::seed_ai_requests(app);
    app.ai_open_approval();
}

/// The text settings every screen is serialized with. Berkeley Mono is the
/// brand face; JetBrains Mono (embedded) fills the symbol glyphs Berkeley lacks
/// (✓ ⚠ ▲ ▸ ▾) the way a terminal's font fallback would. Box-drawing, blocks,
/// braille and status icons render as crisp SVG shapes (see ui::svg_export), so
/// they need no font. The rasterizer resolves Berkeley from the render
/// environment.
fn svg_opts(font_face_css: String) -> SvgOpts {
    SvgOpts {
        font_family: "'Berkeley Mono','JetBrains Mono',monospace".to_string(),
        font_face_css,
        rounded: true,
        pad: SCENE_PAD,
        ..SvgOpts::default()
    }
}

/// Render every marketing scene to an SVG file in `out_dir`. When `font_dir` is
/// `Some`, the embedded base64 `@font-face` is read from
/// `ui-mono-regular.woff2` / `ui-mono-bold.woff2` there so box-drawing and
/// glyphs render identically inside an `<img>`-embedded SVG.
pub fn generate(out_dir: &Path, font_dir: Option<&Path>) -> io::Result<Vec<PathBuf>> {
    render_scenes(SCENES, out_dir, font_dir)
}

/// Render the docs screens to `out_dir`, one SVG per scene.
pub fn generate_docs(out_dir: &Path, font_dir: Option<&Path>) -> io::Result<Vec<PathBuf>> {
    render_scenes(DOC_SCENES, out_dir, font_dir)
}

fn render_scenes(
    scenes: &[Scene],
    out_dir: &Path,
    font_dir: Option<&Path>,
) -> io::Result<Vec<PathBuf>> {
    fs::create_dir_all(out_dir)?;

    // Force the brand look regardless of the host terminal: truecolor + Purple.
    ui::theme::set_color_mode(2);
    ui::theme::set_theme(ui::theme::ThemeDef::purple());

    let font_face_css = match font_dir {
        Some(dir) => build_font_css(dir),
        None => String::new(),
    };

    let mut written = Vec::with_capacity(scenes.len());
    for scene in scenes {
        let mut app = demo::build_demo_app();
        (scene.setup)(&mut app);

        let backend = TestBackend::new(scene.width, scene.height);
        let mut terminal = Terminal::new(backend).map_err(|e| io::Error::other(e.to_string()))?;
        let mut anim = AnimationState::default();
        terminal
            .draw(|f| ui::render(f, &mut app, &mut anim))
            .map_err(|e| io::Error::other(e.to_string()))?;
        let buf = terminal.backend().buffer().clone();

        let svg = buffer_to_svg(&buf, &svg_opts(font_face_css.clone()));
        let path = out_dir.join(format!("{}.svg", scene.name));
        crate::fs_util::atomic_write(&path, svg.as_bytes())?;
        log::debug!(
            "[purple] gen-assets wrote {} ({} bytes)",
            path.display(),
            svg.len()
        );
        written.push(path);
    }
    Ok(written)
}

/// One terminal size for every hero frame; the animation cross-fades scenes
/// on a single canvas.
const HERO_W: u16 = 120;
const HERO_H: u16 = 34;

/// Render the current app state to a buffer at the hero size.
fn hero_buffer(app: &mut App) -> io::Result<Buffer> {
    let backend = TestBackend::new(HERO_W, HERO_H);
    let mut terminal = Terminal::new(backend).map_err(|e| io::Error::other(e.to_string()))?;
    let mut anim = AnimationState::default();
    terminal
        .draw(|f| ui::render(f, app, &mut anim))
        .map_err(|e| io::Error::other(e.to_string()))?;
    Ok(terminal.backend().buffer().clone())
}

/// The hero storyboard: hosts with a search typing itself, then the four
/// other top pages, each with its detail panel open.
fn hero_frames() -> io::Result<Vec<AnimFrame>> {
    let mut frames = Vec::with_capacity(9);

    let mut app = demo::build_demo_app();
    setup_hosts(&mut app);
    frames.push(AnimFrame {
        buf: hero_buffer(&mut app)?,
        dur_ms: 1600,
        keyframe: true,
    });
    // Each typing step is a full keyframe, not a delta. Deltas overlay on the
    // base frame and erase filtered-out rows with background-fill rects; at the
    // hero's display scale those abutting rects leave faint anti-alias seams
    // that read as an empty cell grid. Self-contained frames carry no erase
    // rects, so the area below the results stays clean.
    for (query, dur_ms) in [("p", 200), ("pr", 200), ("pro", 200), ("prod", 2600)] {
        app.start_search_with(query);
        frames.push(AnimFrame {
            buf: hero_buffer(&mut app)?,
            dur_ms,
            keyframe: true,
        });
    }

    let pages: [fn(&mut App); 4] = [setup_tunnels, setup_containers, setup_snippets, setup_keys];
    for setup in pages {
        let mut app = demo::build_demo_app();
        setup(&mut app);
        frames.push(AnimFrame {
            buf: hero_buffer(&mut app)?,
            dur_ms: 3600,
            keyframe: true,
        });
    }
    Ok(frames)
}

/// Render the looping hero animation (all five tabs, detail panels open, a
/// search typing itself on the hosts tab) to one animated SVG at `out_path`.
/// The reduced-motion fallback is the typed-out hosts scene.
pub fn generate_hero(out_path: &Path, font_dir: Option<&Path>) -> io::Result<()> {
    if let Some(parent) = out_path.parent() {
        fs::create_dir_all(parent)?;
    }

    ui::theme::set_color_mode(2);
    ui::theme::set_theme(ui::theme::ThemeDef::purple());

    let font_face_css = font_dir.map(build_font_css).unwrap_or_default();
    let opts = SvgOpts {
        font_family: "'Berkeley Mono','JetBrains Mono',monospace".to_string(),
        font_face_css,
        rounded: true,
        pad: 14,
        ..SvgOpts::default()
    };
    let frames = hero_frames()?;
    let svg = frames_to_animated_svg(&frames, 0, &opts);
    crate::fs_util::atomic_write(out_path, svg.as_bytes())?;
    log::debug!(
        "[purple] gen-assets wrote {} ({} bytes, {} frames)",
        out_path.display(),
        svg.len(),
        frames.len()
    );
    Ok(())
}

/// Build the `@font-face` CSS embedding the regular and bold woff2 files as
/// base64. The files are a glyph-subset of JetBrains Mono v2.304 (OFL-1.1, see
/// `assets/fonts/OFL.txt`). Missing files are skipped silently (the SVG falls
/// back to the system monospace named in [`SvgOpts::font_family`]).
fn build_font_css(font_dir: &Path) -> String {
    let mut css = String::new();
    if let Ok(bytes) = fs::read(font_dir.join("ui-mono-regular.woff2")) {
        css.push_str(&font_face(400, &bytes));
    }
    if let Ok(bytes) = fs::read(font_dir.join("ui-mono-bold.woff2")) {
        css.push_str(&font_face(700, &bytes));
    }
    css
}

fn font_face(weight: u32, bytes: &[u8]) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(bytes);
    format!(
        "@font-face{{font-family:'JetBrains Mono';font-style:normal;font-weight:{weight};src:url(data:font/woff2;base64,{b64}) format('woff2');}}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generate_hero_writes_one_looping_animated_svg() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let tmp = tempfile::tempdir().expect("tempdir");
        let out = tmp.path().join("hero.svg");
        let font_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
        generate_hero(&out, Some(&font_dir)).expect("generate_hero");

        let body = fs::read_to_string(&out).expect("read hero svg");
        assert!(body.starts_with("<svg"), "svg root");
        assert!(body.contains("</svg>"), "closed svg");
        assert!(body.contains("class=\"panim\""), "animated root class");
        assert!(body.contains("@keyframes"), "css timeline present");
        assert!(
            body.contains("prefers-reduced-motion"),
            "reduced motion fallback present"
        );
        assert!(body.contains("pf-fb"), "static fallback scene marked");
        assert!(body.contains("Berkeley Mono"), "primary face");
        assert!(body.contains("@font-face"), "embedded fallback font");
        // Five tabs: hosts (with four search keyframes typing the query) +
        // tunnels + containers + snippets + keys = 9 frame groups.
        assert_eq!(
            body.matches("<g class=\"pf pf").count(),
            9,
            "expected 9 frame groups"
        );
        // The typing scene reaches search mode. Each frame is a full keyframe
        // rendering the query typed so far, so assert the search UI plus the
        // accumulating query runs (one per keyframe).
        assert!(body.contains(">search:</text>"), "search UI appears");
        for query in ["p", "pr", "pro", "prod"] {
            assert!(
                body.contains(&format!(">{query}</text>")),
                "query '{query}' renders in a search keyframe"
            );
        }

        // Deterministic: a second run produces byte-identical output.
        let out2 = tmp.path().join("hero2.svg");
        generate_hero(&out2, Some(&font_dir)).expect("generate_hero again");
        let body2 = fs::read_to_string(&out2).expect("read second hero svg");
        assert_eq!(body, body2, "hero generation is deterministic");

        crate::demo_flag::disable();
    }

    #[test]
    fn hero_frames_are_all_keyframes() {
        // Every hero frame is self-contained. A delta frame overlays the base
        // and hides filtered-out rows with background-fill rects; at the hero's
        // display scale those abutting rects leave faint anti-alias seams that
        // read as an empty cell grid. Keyframes carry no erase rects.
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        let frames = hero_frames().expect("hero_frames");
        assert!(
            frames.iter().all(|f| f.keyframe),
            "all hero frames must be keyframes so no delta erase rects are emitted"
        );
        crate::demo_flag::disable();
    }

    #[test]
    fn generate_writes_one_svg_per_scene() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let tmp = tempfile::tempdir().expect("tempdir");
        let font_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts");
        let written = generate(tmp.path(), Some(&font_dir)).expect("generate");

        assert_eq!(written.len(), SCENES.len(), "one file per scene");
        let mut saw_brand_purple = false;
        for path in &written {
            let body = fs::read_to_string(path).expect("read svg");
            // set_color_mode(2) forces truecolor, so the brand purple resolves
            // to its #9333ea hex rather than the ANSI 16 magenta fallback.
            saw_brand_purple |= body.contains("#9333ea");
            assert!(body.starts_with("<svg"), "svg root in {}", path.display());
            assert!(body.contains("</svg>"), "closed svg in {}", path.display());
            assert!(
                body.contains("<rect"),
                "has cell rects in {}",
                path.display()
            );
            assert!(
                body.contains("@font-face"),
                "embeds fallback font in {}",
                path.display()
            );
            assert!(
                body.contains("Berkeley Mono"),
                "uses Berkeley Mono as the primary face in {}",
                path.display()
            );
        }
        assert!(
            saw_brand_purple,
            "truecolor mode emits the brand purple #9333ea in at least one scene"
        );

        crate::demo_flag::disable();
    }

    #[test]
    fn doc_scene_names_are_unique() {
        let names: std::collections::HashSet<_> = DOC_SCENES.iter().map(|s| s.name).collect();
        assert_eq!(names.len(), DOC_SCENES.len(), "duplicate docs scene name");
    }

    #[test]
    fn doc_scenes_use_the_named_sizes() {
        for scene in DOC_SCENES {
            assert!(
                [DOC_SCENE_WIDTH, DOC_SCENE_WIDE_WIDTH].contains(&scene.width),
                "{} has its own width",
                scene.name
            );
            assert_eq!(scene.height, DOC_SCENE_HEIGHT, "{}", scene.name);
        }
    }

    #[test]
    fn generate_docs_writes_exactly_one_svg_per_scene() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let tmp = tempfile::tempdir().expect("tempdir");
        let written = generate_docs(tmp.path(), None).expect("generate_docs");

        let mut found: Vec<String> = fs::read_dir(tmp.path())
            .expect("read dir")
            .map(|e| e.expect("entry").file_name().to_string_lossy().into_owned())
            .collect();
        found.sort();
        let mut expected: Vec<String> = DOC_SCENES
            .iter()
            .map(|s| format!("{}.svg", s.name))
            .collect();
        expected.sort();
        assert_eq!(found, expected, "one svg per scene and no other file");
        assert_eq!(written.len(), DOC_SCENES.len());

        crate::demo_flag::disable();
    }

    #[test]
    fn every_doc_scene_has_content() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let tmp = tempfile::tempdir().expect("tempdir");
        let written = generate_docs(tmp.path(), None).expect("generate_docs");
        for (scene, path) in DOC_SCENES.iter().zip(&written) {
            let area = ratatui::layout::Rect::new(0, 0, scene.width, scene.height);
            let empty = buffer_to_svg(&Buffer::empty(area), &svg_opts(String::new()));
            let body = fs::read_to_string(path).expect("read svg");
            assert!(
                body.len() > empty.len(),
                "{} is no bigger than an empty frame",
                path.display()
            );
        }

        crate::demo_flag::disable();
    }

    fn selected_host_item(app: &App) -> Option<&HostListItem> {
        let index = app.ui.list_state().selected()?;
        app.hosts_state.display_list().get(index)
    }

    fn on_page(app: &App, page: TopPage) -> bool {
        app.top_page == page && matches!(app.screen, Screen::HostList)
    }

    /// Fails unless the setup of the docs scene `name` produced its screen. A
    /// scene without an arm here fails too.
    fn assert_doc_scene_state(name: &str, app: &App) {
        match name {
            "host-list" => {
                assert!(on_page(app, TopPage::Hosts), "{name}");
                assert!(app.hosts_state.view_mode() == ViewMode::Detailed, "{name}");
                assert!(app.search.query().is_none() && app.jump.is_none(), "{name}");
            }
            "search-and-tags" => {
                assert!(on_page(app, TopPage::Hosts), "{name}");
                assert_eq!(app.search.query(), Some("tag:production"));
                let found = app.search.filtered_indices().len();
                assert!(
                    found > 0 && found < app.hosts_state.list().len(),
                    "{name}: {found} hosts pass the filter"
                );
            }
            "jump" => {
                let jump = app.jump.as_ref().expect("jump is open");
                assert_eq!(jump.query(), "prod");
            }
            "host-patterns" => {
                assert!(on_page(app, TopPage::Hosts), "{name}");
                assert!(
                    matches!(selected_host_item(app), Some(HostListItem::Pattern { .. })),
                    "{name}: a pattern is selected"
                );
            }
            "file-explorer" => {
                assert!(matches!(app.screen, Screen::FileBrowser { .. }), "{name}");
                let session = app.file_browser_session.as_ref().expect("session");
                assert!(!session.local_entries.is_empty(), "{name}: local pane");
                assert!(!session.remote_entries.is_empty(), "{name}: remote pane");
            }
            "ssh-config" => {
                let Screen::HostDetail { index } = app.screen else {
                    panic!("{name}: not on the directives screen");
                };
                assert_eq!(app.hosts_state.list()[index].alias, "bastion-ams");
            }
            "tunnels" => {
                assert!(on_page(app, TopPage::Tunnels), "{name}");
                assert!(!app.tunnels.demo_live_snapshots().is_empty(), "{name}");
            }
            "containers" => {
                assert!(on_page(app, TopPage::Containers), "{name}");
                assert!(
                    !app.containers_overview
                        .collapsed_hosts()
                        .contains(DEMO_FOLDED_HOST),
                    "{name}: {DEMO_FOLDED_HOST} is open"
                );
                assert!(
                    ui::containers_overview::visible_items(app)
                        .iter()
                        .filter_map(|item| item.as_container())
                        .any(|row| row.alias == DEMO_FOLDED_HOST),
                    "{name}: {DEMO_FOLDED_HOST} lists containers"
                );
            }
            "snippets" => {
                assert!(on_page(app, TopPage::Snippets), "{name}");
                let index = app.snippets.list_state().selected().expect("selection");
                assert_eq!(app.snippets.store().snippets[index].name, "deploy");
            }
            "keys" => {
                assert!(on_page(app, TopPage::Keys), "{name}");
                assert!(!app.keys.list().is_empty(), "{name}");
                assert!(app.keys.list_state().selected().is_some(), "{name}");
            }
            "ai-clients" => {
                assert!(matches!(app.screen, Screen::AiConnect), "{name}");
                let row = app.ai.picker_state().selected().expect("selection");
                assert!(ClientId::ALL[row] == ClientId::VsCode, "{name}: row");
                assert!(app.ai.connect_checked() == [ClientId::VsCode], "{name}");
            }
            "ai-limits" => {
                assert!(app.top_page == TopPage::Ai, "{name}");
                assert!(matches!(app.screen, Screen::AiLimits), "{name}");
                assert!(!app.ai.policy().tags.is_empty(), "{name}: limits");
                assert!(app.ai.list_state().selected().is_some(), "{name}");
            }
            "ai-approval" => {
                assert!(matches!(app.screen, Screen::AiApproval), "{name}");
                assert!(!app.ai.requests().is_empty(), "{name}: calls waiting");
            }
            "providers" => {
                assert!(matches!(app.screen, Screen::Providers), "{name}");
            }
            other => panic!("docs scene '{other}' has no state check"),
        }
    }

    #[test]
    fn every_doc_scene_reaches_its_screen() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        for scene in DOC_SCENES {
            let mut app = demo::build_demo_app();
            (scene.setup)(&mut app);
            assert_doc_scene_state(scene.name, &app);
        }

        crate::demo_flag::disable();
    }

    /// One line per docs screen: its name and the hash of what purple draws.
    const DOC_FINGERPRINTS: &str = "site/docs/src/assets/screens/fingerprints.txt";
    /// Set by `scripts/render-docs-screens.sh` to write the file anew.
    const UPDATE_DOC_FINGERPRINTS: &str = "UPDATE_DOC_FINGERPRINTS";

    fn doc_fingerprints() -> String {
        use sha2::{Digest, Sha256};
        let tmp = tempfile::tempdir().expect("tempdir");
        let written = generate_docs(tmp.path(), None).expect("generate_docs");
        let mut lines = String::new();
        for (scene, path) in DOC_SCENES.iter().zip(&written) {
            let hash = Sha256::digest(fs::read(path).expect("read svg"));
            let hex: String = hash.iter().map(|byte| format!("{byte:02x}")).collect();
            lines.push_str(&format!("{} {hex}\n", scene.name));
        }
        lines
    }

    /// Fails when a docs screen draws differently than the image on the docs
    /// page shows it.
    #[test]
    fn docs_screens_match_their_fingerprints() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let now = doc_fingerprints();
        crate::demo_flag::disable();

        let file = Path::new(env!("CARGO_MANIFEST_DIR")).join(DOC_FINGERPRINTS);
        if std::env::var_os(UPDATE_DOC_FINGERPRINTS).is_some() {
            fs::write(&file, &now).expect("write fingerprints");
            return;
        }
        let kept = fs::read_to_string(&file).expect("fingerprints file exists");
        // A line that is in one of the two and not in the other.
        let differs = |from: &str, other: &str| -> Vec<String> {
            from.lines()
                .filter(|line| !other.lines().any(|old| old == *line))
                .filter_map(|line| line.split(' ').next())
                .map(str::to_string)
                .collect()
        };
        let changed = differs(&now, &kept);
        let gone = differs(&kept, &now);
        assert!(
            changed.is_empty() && gone.is_empty(),
            "the docs screens are out of date. Changed or new: {changed:?}. \
             No scene for: {gone:?}. \
             Run ./scripts/render-docs-screens.sh and commit the images"
        );
    }

    #[test]
    fn generate_with_no_font_dir_omits_embedded_font() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let tmp = tempfile::tempdir().expect("tempdir");
        let written = generate(tmp.path(), None).expect("generate");
        assert!(!written.is_empty(), "scenes written without a font dir");
        let body = fs::read_to_string(&written[0]).expect("read svg");
        assert!(body.starts_with("<svg"), "svg root");
        assert!(body.contains("<rect"), "has cell rects");
        assert!(
            !body.contains("@font-face"),
            "no embedded font without a font dir"
        );

        crate::demo_flag::disable();
    }

    #[test]
    fn build_font_css_skips_absent_weights() {
        // Empty dir: neither weight present, so no @font-face is emitted.
        let empty = tempfile::tempdir().expect("tempdir");
        assert!(build_font_css(empty.path()).is_empty(), "no files, no css");

        // Only the regular weight on disk: the bold @font-face is skipped.
        let partial = tempfile::tempdir().expect("tempdir");
        let regular =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts/ui-mono-regular.woff2");
        fs::copy(&regular, partial.path().join("ui-mono-regular.woff2")).expect("copy regular");
        let css = build_font_css(partial.path());
        assert!(css.contains("font-weight:400"), "regular weight embedded");
        assert!(!css.contains("font-weight:700"), "bold skipped when absent");
    }

    #[test]
    fn demo_app_builds_and_renders_without_a_home_directory() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let env = std::sync::Arc::new(crate::runtime::env::Env::empty());
        let mut app = demo::build_demo_app_with_env(env);
        assert!(app.env().paths().is_none(), "no path to read or write");
        assert!(app.demo_mode, "demo mode is on");
        hero_buffer(&mut app).expect("renders without a home directory");

        crate::demo_flag::disable();
    }

    /// `messages::relative_age` leaves "just now" at 5 s, so wait a bit longer.
    const CLOCK_PROBE: std::time::Duration = std::time::Duration::from_millis(5_100);
    /// gateway-vpn is the fourth demo host and carries a signed certificate.
    const CERT_HOST_INDEX: usize = 3;

    #[test]
    fn demo_host_detail_does_not_follow_the_wall_clock() {
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());

        let mut pinged = demo::build_demo_app();
        setup_hosts(&mut pinged);
        let mut signed = demo::build_demo_app();
        setup_hosts(&mut signed);
        for _ in 0..CERT_HOST_INDEX {
            signed.select_next();
        }
        assert!(
            signed
                .selected_host()
                .is_some_and(|h| h.alias == "gateway-vpn"),
            "the certificate host is selected"
        );

        let pinged_before = hero_buffer(&mut pinged).expect("render");
        let signed_before = hero_buffer(&mut signed).expect("render");
        std::thread::sleep(CLOCK_PROBE);
        let pinged_after = hero_buffer(&mut pinged).expect("render");
        let signed_after = hero_buffer(&mut signed).expect("render");

        assert!(
            pinged_before == pinged_after,
            "the ping age stays the same in demo mode"
        );
        assert!(
            signed_before == signed_after,
            "the certificate time left stays the same in demo mode"
        );
        crate::demo_flag::disable();
    }
}
