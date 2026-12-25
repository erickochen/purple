//! Key handler for the AI tab (`TopPage::Ai`, `Screen::HostList`).

use crossterm::event::{KeyCode, KeyEvent};

use crate::app::{App, Screen};

/// How far PgUp and PgDn move the cursor.
const PAGE_ROWS: i64 = 10;

/// Moves a list cursor by `delta` rows and stops at both ends.
fn step(state: &mut ratatui::widgets::ListState, count: usize, delta: i64) {
    if count == 0 {
        return;
    }
    let current = state.selected().unwrap_or(0) as i64;
    let next = (current + delta).clamp(0, count as i64 - 1) as usize;
    state.select(Some(next));
}

fn move_cursor(app: &mut App, count: usize, delta: i64) {
    step(app.ai.list_state_mut(), count, delta);
}

fn move_activity(app: &mut App, count: usize, delta: i64) {
    step(app.ai.activity_state_mut(), count, delta);
}

/// Keys of the activity overlay: scroll, search and open one call.
pub(super) fn handle_activity_key(app: &mut App, key: KeyEvent) {
    let count = app.ai_activity_rows().len();
    if let Some(query) = app.ai.activity_query().map(str::to_string) {
        let mut query = query;
        match key.code {
            KeyCode::Esc => app.ai.set_activity_query(None),
            KeyCode::Down => return move_activity(app, count, 1),
            KeyCode::Up => return move_activity(app, count, -1),
            KeyCode::Enter => return app.ai_open_detail(),
            KeyCode::Backspace => {
                query.pop();
                app.ai.set_activity_query(Some(query));
            }
            KeyCode::Char(c) => {
                query.push(c);
                app.ai.set_activity_query(Some(query));
            }
            _ => return,
        }
        // The matches changed, so the cursor starts over.
        app.ai.activity_state_mut().select(Some(0));
        return;
    }
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.set_screen(Screen::HostList),
        KeyCode::Char('j') | KeyCode::Down => move_activity(app, count, 1),
        KeyCode::Char('k') | KeyCode::Up => move_activity(app, count, -1),
        KeyCode::PageDown => move_activity(app, count, PAGE_ROWS),
        KeyCode::PageUp => move_activity(app, count, -PAGE_ROWS),
        KeyCode::Home | KeyCode::Char('g') => move_activity(app, count, -(count as i64)),
        KeyCode::End | KeyCode::Char('G') => move_activity(app, count, count as i64),
        KeyCode::Char('/') => {
            app.ai.set_activity_query(Some(String::new()));
            app.ai.activity_state_mut().select(Some(0));
        }
        KeyCode::Enter => app.ai_open_detail(),
        _ => {}
    }
}

/// Keys of the approval dialog. `y` runs the call and `n` declines it. Esc
/// closes the dialog and leaves the call waiting. Nothing else does anything.
pub(super) fn handle_approval_key(app: &mut App, key: KeyEvent) {
    if key.code == KeyCode::Esc {
        app.ai_close_approval();
        return;
    }
    match super::route_confirm_key(key) {
        super::ConfirmAction::Yes => app.ai_answer_approval(true),
        super::ConfirmAction::No => app.ai_answer_approval(false),
        super::ConfirmAction::Ignored => {}
    }
}

/// Puts the config for a client purple does not connect itself on the
/// clipboard.
fn copy_fragment(app: &mut App) {
    use crate::mcp_install;
    let Ok(running) = mcp_install::running_binary() else {
        app.notify_error(crate::messages::cli::MCP_NO_BINARY);
        return;
    };
    let server = mcp_install::server_path(app.env(), &running);
    let fragment = mcp_install::fragment(&server.to_string_lossy());
    match crate::clipboard::copy_to_clipboard(&fragment) {
        Ok(()) => app.notify(crate::messages::ai::FRAGMENT_COPIED),
        Err(e) => app.notify_error(crate::messages::ai::fragment_copy_failed(&e)),
    }
}

/// Keys of the connect overlay: check clients with Space, connect with Enter.
pub(super) fn handle_connect_key(app: &mut App, key: KeyEvent) {
    let count = crate::mcp_install::ClientId::ALL.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.set_screen(Screen::HostList),
        KeyCode::Char('j') | KeyCode::Down => move_picker(app, count, true),
        KeyCode::Char('k') | KeyCode::Up => move_picker(app, count, false),
        // SPACE GUARD MUST PRECEDE any generic Char(c) arm added here.
        KeyCode::Char(' ') => app.ai_toggle_connect_row(),
        KeyCode::Char('a') => app.ai_check_all_found(),
        KeyCode::Char('y') => copy_fragment(app),
        KeyCode::Enter => app.ai_apply_connect(),
        _ => {}
    }
}

/// Keys of the activity detail: back to the list, plus `e` on a denied call.
pub(super) fn handle_detail_key(app: &mut App, key: KeyEvent) {
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') | KeyCode::Enter => {
            app.set_screen(Screen::AiActivity);
        }
        KeyCode::Char('e') => app.ai_edit_deciding_limit(),
        _ => {}
    }
}

fn handle_search_key(app: &mut App, key: KeyEvent) {
    let count = app.ai_limit_rows().len();
    match key.code {
        // Esc clears the filter and returns to the list keys.
        KeyCode::Esc => {
            app.search.set_query(None);
            app.ai.list_state_mut().select(Some(0));
            return;
        }
        // The arrows keep moving the cursor while the filter is open.
        KeyCode::Down => return move_cursor(app, count, 1),
        KeyCode::Up => return move_cursor(app, count, -1),
        // Enter acts on the match under the cursor.
        KeyCode::Enter => return app.ai_open_limit_picker(),
        KeyCode::Tab => {
            app.search.set_query(None);
            return app.cycle_top_page_next();
        }
        KeyCode::BackTab => {
            app.search.set_query(None);
            return app.cycle_top_page_prev();
        }
        KeyCode::Backspace => {
            if let Some(query) = app.search.query() {
                let mut query = query.to_string();
                query.pop();
                app.search.set_query(Some(query));
            }
        }
        KeyCode::Char(c) => {
            if let Some(query) = app.search.query() {
                let mut query = query.to_string();
                query.push(c);
                app.search.set_query(Some(query));
            }
        }
        _ => return,
    }
    // The filter changed, so the cursor starts over at the first match.
    let count = app.ai_limit_rows().len();
    app.ai
        .list_state_mut()
        .select(if count == 0 { None } else { Some(0) });
}

/// Moves a picker cursor one step and stops at both ends.
fn move_picker(app: &mut App, count: usize, down: bool) {
    step(app.ai.picker_state_mut(), count, if down { 1 } else { -1 });
}

/// Keys of the limit picker: choose a limit for a row.
pub(super) fn handle_limit_picker_key(app: &mut App, key: KeyEvent) {
    let count = crate::mcp_policy::Limit::ALL.len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.set_screen(Screen::HostList),
        KeyCode::Char('j') | KeyCode::Down => move_picker(app, count, true),
        KeyCode::Char('k') | KeyCode::Up => move_picker(app, count, false),
        KeyCode::Enter => {
            let chosen = app
                .ai
                .picker_state()
                .selected()
                .and_then(|index| crate::mcp_policy::Limit::ALL.get(index).copied());
            let tag = app.ai.picker_tag().map(str::to_string);
            app.set_screen(Screen::HostList);
            if let Some(limit) = chosen {
                app.ai_set_limit(tag.as_deref(), limit);
            }
        }
        _ => {}
    }
}

/// Keys of the tag picker: choose a tag to give a limit.
pub(super) fn handle_tag_picker_key(app: &mut App, key: KeyEvent) {
    let count = app.ai.tag_choices().len();
    match key.code {
        KeyCode::Esc | KeyCode::Char('q') => app.set_screen(Screen::HostList),
        KeyCode::Char('j') | KeyCode::Down => move_picker(app, count, true),
        KeyCode::Char('k') | KeyCode::Up => move_picker(app, count, false),
        KeyCode::Enter => {
            let chosen = app
                .ai
                .picker_state()
                .selected()
                .and_then(|index| app.ai.tag_choices().get(index).cloned());
            app.set_screen(Screen::HostList);
            if let Some(tag) = chosen {
                app.ai_add_tag(&tag);
            }
        }
        _ => {}
    }
}

pub(super) fn handle_key(app: &mut App, key: KeyEvent) {
    // A removal that waits for its answer owns the keys.
    if app.ai.pending_remove().is_some() {
        match super::route_confirm_key(key) {
            super::ConfirmAction::Yes => app.ai_answer_remove(true),
            super::ConfirmAction::No => app.ai_answer_remove(false),
            super::ConfirmAction::Ignored => {}
        }
        return;
    }
    if app.search.query().is_some() {
        handle_search_key(app, key);
        return;
    }
    let count = app.ai_limit_rows().len();
    match key.code {
        KeyCode::Tab => {
            app.cycle_top_page_next();
            app.search.set_query(None);
        }
        KeyCode::BackTab => {
            app.cycle_top_page_prev();
            app.search.set_query(None);
        }
        KeyCode::Char('j') | KeyCode::Down => move_cursor(app, count, 1),
        KeyCode::Char('k') | KeyCode::Up => move_cursor(app, count, -1),
        KeyCode::PageDown => move_cursor(app, count, PAGE_ROWS),
        KeyCode::PageUp => move_cursor(app, count, -PAGE_ROWS),
        KeyCode::Home | KeyCode::Char('g') if count > 0 => {
            app.ai.list_state_mut().select(Some(0));
        }
        KeyCode::End | KeyCode::Char('G') if count > 0 => {
            app.ai.list_state_mut().select(Some(count - 1));
        }
        KeyCode::Char('/') => {
            app.search.set_query(Some(String::new()));
            if count > 0 {
                app.ai.list_state_mut().select(Some(0));
            }
        }
        KeyCode::Enter | KeyCode::Char('e') => app.ai_open_limit_picker(),
        KeyCode::Char('a') => app.ai_open_tag_picker(),
        KeyCode::Char('d') => app.ai_request_remove(),
        KeyCode::Char('l') => app.ai_open_activity(),
        KeyCode::Char('c') => app.ai_open_connect(),
        KeyCode::Char('W') => app.ai_open_approval(),
        // A setting. It shows in the jump palette and in help.
        KeyCode::Char('H') => app.ai_toggle_log_commands(),
        KeyCode::Char('p') => app.ai_toggle_pause(),
        KeyCode::Char('v') => app.ai.toggle_view_mode(),
        KeyCode::Char('?') => {
            // The help overlay reads `app.top_page` to pick the AI columns.
            app.set_screen(Screen::Help {
                return_screen: Box::new(Screen::HostList),
            });
        }
        KeyCode::Char(':') => {
            log::debug!("[purple] jump: opened from ai overview");
            app.open_jump(crate::app::JumpMode::Ai);
        }
        KeyCode::Char('n') => {
            super::whats_new::dismiss_whats_new_toast(app);
            app.set_screen(Screen::WhatsNew(crate::app::WhatsNewState::default()));
        }
        KeyCode::Char('q') => {
            app.running = false;
        }
        KeyCode::Esc
            if !app.ui.esc_quit_hint_shown()
                && !app.status_center.toast().is_some_and(|t| t.sticky) =>
        {
            app.notify(crate::messages::ESC_QUIT_HINT);
            app.ui.set_esc_quit_hint_shown(true);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::TopPage;
    use crate::ssh_config::model::SshConfigFile;
    use crossterm::event::KeyModifiers;

    fn make_app() -> App {
        let scratch = tempfile::tempdir().expect("tempdir").keep();
        let config = SshConfigFile {
            elements: SshConfigFile::parse_content("Host h1\n  HostName 1.1.1.1\n"),
            path: scratch.join("cfg"),
            crlf: false,
            bom: false,
        };
        let mut app = App::new(config);
        app.top_page = TopPage::Ai;
        app
    }

    fn k(code: KeyCode) -> KeyEvent {
        KeyEvent::new(code, KeyModifiers::NONE)
    }

    #[test]
    fn tab_wraps_to_hosts_and_backtab_goes_to_keys() {
        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Tab));
        assert_eq!(app.top_page, TopPage::Hosts);
        app.top_page = TopPage::Ai;
        handle_key(&mut app, k(KeyCode::BackTab));
        assert_eq!(app.top_page, TopPage::Keys);
    }

    #[test]
    fn the_cross_page_keys_work() {
        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Char('?')));
        assert!(matches!(app.screen, Screen::Help { .. }));

        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Char(':')));
        assert_eq!(
            app.jump.as_ref().map(|jump| jump.mode()),
            Some(crate::app::JumpMode::Ai)
        );

        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Char('n')));
        assert!(matches!(app.screen, Screen::WhatsNew(_)));

        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Char('q')));
        assert!(!app.running);
    }

    fn with_tags(mut app: App) -> App {
        use crate::mcp_policy::Limit;
        let policy = app.ai.policy_mut();
        policy.tags.insert("prod".into(), Limit::ReadOnly);
        policy.tags.insert("staging".into(), Limit::NeverAsk);
        app
    }

    #[test]
    fn the_cursor_moves_within_the_rows() {
        let mut app = with_tags(make_app());
        assert_eq!(app.ai.list_state().selected(), Some(0));
        handle_key(&mut app, k(KeyCode::Char('j')));
        handle_key(&mut app, k(KeyCode::Down));
        handle_key(&mut app, k(KeyCode::Down));
        assert_eq!(app.ai.list_state().selected(), Some(2), "stops at the end");
        handle_key(&mut app, k(KeyCode::Char('k')));
        assert_eq!(app.ai.list_state().selected(), Some(1));
        handle_key(&mut app, k(KeyCode::Char('g')));
        assert_eq!(app.ai.list_state().selected(), Some(0));
        handle_key(&mut app, k(KeyCode::Char('G')));
        assert_eq!(app.ai.list_state().selected(), Some(2));
        handle_key(&mut app, k(KeyCode::PageUp));
        assert_eq!(app.ai.list_state().selected(), Some(0));
        handle_key(&mut app, k(KeyCode::PageDown));
        assert_eq!(app.ai.list_state().selected(), Some(2));
    }

    #[test]
    fn the_arrows_left_and_right_change_nothing() {
        let mut app = with_tags(make_app());
        let before = app.ai.policy().clone();
        handle_key(&mut app, k(KeyCode::Left));
        handle_key(&mut app, k(KeyCode::Right));
        assert_eq!(app.ai.policy(), &before);
        assert_eq!(app.ai.list_state().selected(), Some(0));
    }

    #[test]
    fn search_filters_moves_and_clears() {
        let mut app = with_tags(make_app());
        handle_key(&mut app, k(KeyCode::Char('/')));
        assert_eq!(app.search.query(), Some(""));
        for c in "p".chars() {
            handle_key(&mut app, k(KeyCode::Char(c)));
        }
        // `p` went into the filter. It did not pause.
        assert!(!app.ai.policy().paused);
        assert_eq!(app.search.query(), Some("p"));
        assert_eq!(app.ai_limit_rows().len(), 1);
        handle_key(&mut app, k(KeyCode::Backspace));
        handle_key(&mut app, k(KeyCode::Char('s')));
        assert_eq!(app.ai_limit_rows()[0].tag.as_deref(), Some("staging"));
        handle_key(&mut app, k(KeyCode::Backspace));
        handle_key(&mut app, k(KeyCode::Down));
        assert_eq!(app.ai.list_state().selected(), Some(1));
        handle_key(&mut app, k(KeyCode::Esc));
        assert_eq!(app.search.query(), None);
        assert_eq!(app.ai.list_state().selected(), Some(0));
        assert!(!app.ui.esc_quit_hint_shown(), "Esc closed the search only");
    }

    #[test]
    fn tab_leaves_the_search_behind() {
        let mut app = with_tags(make_app());
        handle_key(&mut app, k(KeyCode::Char('/')));
        handle_key(&mut app, k(KeyCode::Char('x')));
        handle_key(&mut app, k(KeyCode::Tab));
        assert_eq!(app.top_page, TopPage::Hosts);
        assert_eq!(app.search.query(), None);
    }

    #[test]
    fn p_pauses_and_resumes() {
        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Char('p')));
        assert!(app.ai.policy().paused);
        handle_key(&mut app, k(KeyCode::Char('p')));
        assert!(!app.ai.policy().paused);
    }

    #[test]
    fn enter_and_e_open_the_limit_picker_and_enter_there_sets_the_limit() {
        for open in [KeyCode::Enter, KeyCode::Char('e')] {
            // The strictest row stands first: prod.
            let mut app = with_tags(make_app());
            handle_key(&mut app, k(open));
            assert!(matches!(app.screen, Screen::AiLimitPicker));
            // prod is on Read only, the first of the three.
            assert_eq!(app.ai.picker_state().selected(), Some(0));
            handle_limit_picker_key(&mut app, k(KeyCode::Up));
            assert_eq!(
                app.ai.picker_state().selected(),
                Some(0),
                "stops at the top"
            );
            for _ in 0..9 {
                handle_limit_picker_key(&mut app, k(KeyCode::Char('j')));
            }
            assert_eq!(app.ai.picker_state().selected(), Some(2), "and at the end");
            handle_limit_picker_key(&mut app, k(KeyCode::Char('k')));
            handle_limit_picker_key(&mut app, k(KeyCode::Enter));
            assert!(matches!(app.screen, Screen::HostList));
            assert_eq!(
                app.ai.policy().tags["prod"],
                crate::mcp_policy::Limit::AskAlways
            );
        }
    }

    #[test]
    fn esc_in_a_picker_changes_nothing() {
        let mut app = with_tags(make_app());
        let before = app.ai.policy().clone();
        handle_key(&mut app, k(KeyCode::Enter));
        handle_limit_picker_key(&mut app, k(KeyCode::Down));
        handle_limit_picker_key(&mut app, k(KeyCode::Esc));
        assert!(matches!(app.screen, Screen::HostList));
        assert_eq!(app.ai.policy(), &before);
    }

    #[test]
    fn enter_in_a_search_opens_the_picker_for_the_match() {
        let mut app = with_tags(make_app());
        handle_key(&mut app, k(KeyCode::Char('/')));
        for c in "stag".chars() {
            handle_key(&mut app, k(KeyCode::Char(c)));
        }
        handle_key(&mut app, k(KeyCode::Enter));
        assert!(matches!(app.screen, Screen::AiLimitPicker));
        assert_eq!(app.ai.picker_tag(), Some("staging"));
    }

    fn tagged_app() -> App {
        let scratch = tempfile::tempdir().expect("tempdir").keep();
        let content = "Host a\n  HostName 1.1.1.1\n  # purple:tags web,db\n";
        let config = SshConfigFile {
            elements: SshConfigFile::parse_content(content),
            path: scratch.join("cfg"),
            crlf: false,
            bom: false,
        };
        let mut app = App::new(config);
        app.top_page = TopPage::Ai;
        app
    }

    #[test]
    fn a_opens_the_tag_picker_and_enter_there_adds_the_tag() {
        let mut app = tagged_app();
        handle_key(&mut app, k(KeyCode::Char('a')));
        assert!(matches!(app.screen, Screen::AiTagPicker));
        assert_eq!(app.ai.tag_choices(), ["db", "web"]);
        handle_tag_picker_key(&mut app, k(KeyCode::Down));
        handle_tag_picker_key(&mut app, k(KeyCode::Down));
        handle_tag_picker_key(&mut app, k(KeyCode::Enter));
        assert!(matches!(app.screen, Screen::HostList));
        assert!(app.ai.policy().tags.contains_key("web"));
        assert!(!app.ai.policy().tags.contains_key("db"));

        handle_key(&mut app, k(KeyCode::Char('a')));
        handle_tag_picker_key(&mut app, k(KeyCode::Esc));
        assert!(!app.ai.policy().tags.contains_key("db"));
    }

    #[test]
    fn a_without_a_tag_to_add_opens_nothing() {
        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Char('a')));
        assert!(matches!(app.screen, Screen::HostList));
    }

    #[test]
    fn d_asks_and_only_y_removes() {
        let mut app = with_tags(make_app());
        handle_key(&mut app, k(KeyCode::Char('d')));
        assert_eq!(app.ai.pending_remove(), Some("prod"));
        // Any other key leaves the question standing.
        for other in [
            KeyCode::Char('j'),
            KeyCode::Enter,
            KeyCode::Tab,
            KeyCode::Char('q'),
        ] {
            handle_key(&mut app, k(other));
        }
        assert_eq!(app.ai.pending_remove(), Some("prod"));
        assert_eq!(app.top_page, TopPage::Ai);
        assert!(app.running);
        handle_key(&mut app, k(KeyCode::Esc));
        assert_eq!(app.ai.pending_remove(), None);
        assert!(app.ai.policy().tags.contains_key("prod"));

        handle_key(&mut app, k(KeyCode::Char('d')));
        handle_key(&mut app, k(KeyCode::Char('n')));
        assert!(app.ai.policy().tags.contains_key("prod"));

        handle_key(&mut app, k(KeyCode::Char('d')));
        handle_key(&mut app, k(KeyCode::Char('y')));
        assert!(!app.ai.policy().tags.contains_key("prod"));
    }

    fn with_calls(mut app: App) -> App {
        let call = |host: &str, command: &str, decision: &str| crate::mcp_feed::FeedRow {
            tool: "run_command".into(),
            host: Some(host.into()),
            command: Some(command.into()),
            decision: decision.into(),
            ..Default::default()
        };
        app.ai.set_feed(crate::mcp_feed::Feed {
            rows: vec![
                call("h1", "df -h", "ran"),
                call("h1", "uptime", "ran"),
                call("h1", "reboot", "denied"),
            ],
            cut: false,
        });
        app
    }

    #[test]
    fn l_opens_the_activity_and_esc_walks_back_out() {
        let mut app = with_calls(with_tags(make_app()));
        // The last row stands for all other hosts and holds every call.
        handle_key(&mut app, k(KeyCode::Char('G')));
        handle_key(&mut app, k(KeyCode::Char('l')));
        assert!(matches!(app.screen, Screen::AiActivity));
        handle_activity_key(&mut app, k(KeyCode::Char('G')));
        assert_eq!(app.ai.activity_state().selected(), Some(2));
        handle_activity_key(&mut app, k(KeyCode::Char('j')));
        assert_eq!(
            app.ai.activity_state().selected(),
            Some(2),
            "stops at the end"
        );
        handle_activity_key(&mut app, k(KeyCode::Enter));
        assert!(matches!(app.screen, Screen::AiActivityDetail));
        assert_eq!(app.ai.detail().unwrap().summary(), "reboot");
        handle_detail_key(&mut app, k(KeyCode::Esc));
        assert!(matches!(app.screen, Screen::AiActivity));
        handle_activity_key(&mut app, k(KeyCode::Char('g')));
        assert_eq!(app.ai.activity_state().selected(), Some(0));
        handle_activity_key(&mut app, k(KeyCode::Esc));
        assert!(matches!(app.screen, Screen::HostList));
    }

    #[test]
    fn the_activity_search_types_moves_and_clears() {
        let mut app = with_calls(with_tags(make_app()));
        handle_key(&mut app, k(KeyCode::Char('G')));
        handle_key(&mut app, k(KeyCode::Char('l')));
        handle_activity_key(&mut app, k(KeyCode::Char('/')));
        // Letters that are keys outside the search go into the query here.
        for c in "qj".chars() {
            handle_activity_key(&mut app, k(KeyCode::Char(c)));
        }
        assert_eq!(app.ai.activity_query(), Some("qj"));
        assert!(matches!(app.screen, Screen::AiActivity));
        handle_activity_key(&mut app, k(KeyCode::Backspace));
        handle_activity_key(&mut app, k(KeyCode::Backspace));
        handle_activity_key(&mut app, k(KeyCode::Char('u')));
        assert_eq!(app.ai_activity_rows().len(), 1);
        handle_activity_key(&mut app, k(KeyCode::Enter));
        assert_eq!(app.ai.detail().unwrap().summary(), "uptime");
        handle_detail_key(&mut app, k(KeyCode::Esc));
        handle_activity_key(&mut app, k(KeyCode::Esc));
        assert_eq!(app.ai.activity_query(), None, "the first Esc clears");
        assert!(matches!(app.screen, Screen::AiActivity));
    }

    #[test]
    fn e_in_the_detail_of_a_denied_call_opens_the_limit_picker() {
        let mut app = with_calls(with_tags(make_app()));
        handle_key(&mut app, k(KeyCode::Char('G')));
        handle_key(&mut app, k(KeyCode::Char('l')));
        handle_activity_key(&mut app, k(KeyCode::Enter));
        handle_detail_key(&mut app, k(KeyCode::Char('e')));
        assert!(
            matches!(app.screen, Screen::AiActivityDetail),
            "a call that ran has nothing to edit"
        );
        handle_detail_key(&mut app, k(KeyCode::Esc));
        handle_activity_key(&mut app, k(KeyCode::Char('G')));
        handle_activity_key(&mut app, k(KeyCode::Enter));
        handle_detail_key(&mut app, k(KeyCode::Char('e')));
        assert!(matches!(app.screen, Screen::AiLimitPicker));
    }

    #[test]
    fn the_approval_dialog_takes_y_n_and_esc_and_nothing_else() {
        let request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "h1", "command": "reboot"}),
            std::path::Path::new("/cfg"),
            1,
        );
        let mut app = make_app();
        app.ai.set_requests(vec![request]);
        handle_key(&mut app, k(KeyCode::Char('W')));
        assert!(matches!(app.screen, Screen::AiApproval));
        for other in [
            KeyCode::Enter,
            KeyCode::Backspace,
            KeyCode::Char('a'),
            KeyCode::Char('q'),
            KeyCode::Tab,
            KeyCode::Down,
        ] {
            handle_approval_key(&mut app, k(other));
            assert!(matches!(app.screen, Screen::AiApproval), "{other:?}");
            assert_eq!(app.ai.requests().len(), 1, "{other:?}");
        }
        handle_approval_key(&mut app, k(KeyCode::Esc));
        assert!(matches!(app.screen, Screen::HostList));
        assert_eq!(app.ai.requests().len(), 1, "Esc answers nothing");
        assert!(app.running);
    }

    /// Puts one waiting call on disk and in the app, opens its dialog with
    /// `W` and draws a frame, as the event loop does before a key arrives.
    /// Returns the path of the request file.
    fn waiting_call_on_screen(app: &mut App) -> std::path::PathBuf {
        let request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "h1", "command": "reboot"}),
            std::path::Path::new("/cfg"),
            crate::mcp_approvals::unix_now(),
        );
        let dir = app.env().paths().expect("sandbox paths").mcp_approvals();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{}.json", request.id));
        std::fs::write(&file, serde_json::to_vec(&request).unwrap()).unwrap();
        app.ai.set_requests(vec![request]);
        handle_key(app, k(KeyCode::Char('W')));
        assert!(matches!(app.screen, Screen::AiApproval));

        // The render reads the theme, which other tests swap.
        let _lock = crate::demo_flag::GLOBAL_TEST_LOCK
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        const WIDTH: u16 = 100;
        const HEIGHT: u16 = 30;
        let backend = ratatui::backend::TestBackend::new(WIDTH, HEIGHT);
        let mut terminal = ratatui::Terminal::new(backend).expect("terminal");
        let mut anim = crate::animation::AnimationState::new();
        terminal
            .draw(|frame| crate::ui::render(frame, app, &mut anim))
            .expect("draw");
        file
    }

    fn status_in(file: &std::path::Path) -> String {
        let body = std::fs::read_to_string(file).unwrap();
        let value: serde_json::Value = serde_json::from_str(&body).unwrap();
        value["status"].as_str().unwrap().to_string()
    }

    #[test]
    fn y_approves_the_call_on_screen_and_n_declines_it() {
        for (key, status) in [('y', "approved"), ('n', "declined")] {
            let mut app = make_app();
            let file = waiting_call_on_screen(&mut app);
            assert_eq!(status_in(&file), "pending");
            handle_approval_key(&mut app, k(KeyCode::Char(key)));
            assert_eq!(status_in(&file), status, "{key}");
            assert!(matches!(app.screen, Screen::HostList), "{key}");
            assert!(app.ai.requests().is_empty(), "{key}");
        }
    }

    #[test]
    fn y_on_a_dialog_that_was_never_drawn_answers_nothing() {
        let request = crate::mcp_approvals::Request::open(
            "run_command",
            &serde_json::json!({"alias": "h1", "command": "reboot"}),
            std::path::Path::new("/cfg"),
            crate::mcp_approvals::unix_now(),
        );
        let mut app = make_app();
        let dir = app.env().paths().expect("sandbox paths").mcp_approvals();
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join(format!("{}.json", request.id));
        std::fs::write(&file, serde_json::to_vec(&request).unwrap()).unwrap();
        app.ai.set_requests(vec![request]);
        handle_key(&mut app, k(KeyCode::Char('W')));
        for key in ['y', 'n'] {
            handle_approval_key(&mut app, k(KeyCode::Char(key)));
            assert_eq!(status_in(&file), "pending", "{key}");
            assert!(matches!(app.screen, Screen::AiApproval), "{key}");
        }
    }

    #[test]
    fn y_before_the_first_frame_answers_nothing() {
        let mut app = make_app();
        let file = waiting_call_on_screen(&mut app);
        // Opened again, the dialog has not drawn this request yet.
        handle_approval_key(&mut app, k(KeyCode::Esc));
        handle_key(&mut app, k(KeyCode::Char('W')));
        handle_approval_key(&mut app, k(KeyCode::Char('y')));
        assert_eq!(status_in(&file), "pending");
        assert!(matches!(app.screen, Screen::AiApproval));
    }

    #[test]
    fn c_opens_connect_and_its_keys_check_and_apply() {
        use crate::mcp_install::{ClientId, ClientState, Connected};
        let mut app = make_app();
        app.ai.set_clients(
            ClientId::ALL
                .into_iter()
                .map(|id| ClientState {
                    id,
                    found: id == ClientId::Codex || id == ClientId::Cursor,
                    connected: Connected::No,
                })
                .collect(),
        );
        handle_key(&mut app, k(KeyCode::Char('c')));
        assert!(matches!(app.screen, Screen::AiConnect));

        handle_connect_key(&mut app, k(KeyCode::Enter));
        assert!(
            matches!(app.screen, Screen::AiConnect),
            "nothing checked, nothing to apply"
        );

        handle_connect_key(&mut app, k(KeyCode::Down));
        handle_connect_key(&mut app, k(KeyCode::Char(' ')));
        assert_eq!(app.ai.connect_checked(), [ClientId::Codex]);
        handle_connect_key(&mut app, k(KeyCode::Char('a')));
        assert_eq!(
            app.ai.connect_checked(),
            [ClientId::Codex, ClientId::Cursor]
        );

        // The key that opened the overlay does nothing inside it.
        let toast_before = app.status_center.toast().map(|toast| toast.text.clone());
        handle_connect_key(&mut app, k(KeyCode::Char('c')));
        assert!(matches!(app.screen, Screen::AiConnect));
        let toast_after = app.status_center.toast().map(|toast| toast.text.clone());
        assert_eq!(toast_after, toast_before, "no copy toast");

        handle_connect_key(&mut app, k(KeyCode::Esc));
        assert!(matches!(app.screen, Screen::HostList));
        // Opening asked the clients where they stand. Esc connected nothing.
        let queued: Vec<_> = std::iter::from_fn(|| app.ai.take_pending_work()).collect();
        assert_eq!(queued, [crate::app::AiWork::CheckClients]);

        handle_key(&mut app, k(KeyCode::Char('c')));
        assert!(app.ai.connect_checked().is_empty(), "it opens unchecked");
        handle_connect_key(&mut app, k(KeyCode::Char('a')));
        handle_connect_key(&mut app, k(KeyCode::Enter));
        assert!(matches!(app.screen, Screen::HostList));
        let queued: Vec<_> = std::iter::from_fn(|| app.ai.take_pending_work()).collect();
        assert_eq!(
            queued.last(),
            Some(&crate::app::AiWork::Connect(vec![
                ClientId::Codex,
                ClientId::Cursor
            ]))
        );
    }

    #[test]
    fn a_held_y_approves_one_call_and_never_the_next() {
        let request = |alias: &str| {
            crate::mcp_approvals::Request::open(
                "run_command",
                &serde_json::json!({"alias": alias, "command": "reboot"}),
                std::path::Path::new("/cfg"),
                1,
            )
        };
        let mut app = make_app();
        app.ai.set_requests(vec![request("a"), request("b")]);
        handle_key(&mut app, k(KeyCode::Char('W')));
        // No frame was drawn yet: the key press writes nothing.
        handle_approval_key(&mut app, k(KeyCode::Char('y')));
        assert_eq!(app.ai.requests().len(), 2);
        assert!(matches!(app.screen, Screen::AiApproval));
    }

    #[test]
    fn idle_esc_shows_the_quit_hint_once() {
        let mut app = make_app();
        handle_key(&mut app, k(KeyCode::Esc));
        assert!(app.ui.esc_quit_hint_shown());
        assert!(app.running);
    }
}
