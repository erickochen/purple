//! State of the AI tab: the limits the MCP server applies plus the list
//! cursor. The policy file is the source of truth. This is its copy in memory.

use std::time::{Duration, Instant, SystemTime};

use ratatui::widgets::ListState;

use crate::app::App;
use crate::mcp_approvals::{self, Request};
use crate::mcp_feed::{self, Feed, FeedRow};
use crate::mcp_install::{ClientId, ClientState, Connected, InstallReport, NoStateDir};
use crate::mcp_policy::{self, HostTags, Limit, Policy};
use crate::runtime::env::Paths;

/// One row of the limits list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LimitRow {
    /// The tag. `None` is the row every other host falls under.
    pub tag: Option<String>,
    /// How many hosts this row decides for.
    pub hosts: usize,
    pub limit: Limit,
}

pub struct AiState {
    pub(in crate::app) policy: Policy,
    /// The policy file exists but could not be used. Every host is read only.
    pub(in crate::app) unreadable: bool,
    /// Cursor of the limits overlay.
    pub(in crate::app) list_state: ListState,
    /// The newest calls from the audit log.
    pub(in crate::app) feed: Feed,
    /// The modification time of the audit log when `feed` was read.
    pub(in crate::app) feed_mtime: Option<SystemTime>,
    /// When the audit log was last looked at.
    pub(in crate::app) feed_checked: Option<Instant>,
    /// Cursor of whichever picker of the tab is open.
    pub(in crate::app) picker_state: ListState,
    /// The row the limit picker is open for. `None` is the default row.
    pub(in crate::app) picker_tag: Option<String>,
    /// The tags the tag picker offers.
    pub(in crate::app) tag_choices: Vec<String>,
    /// The tag whose removal waits for a yes or no.
    pub(in crate::app) pending_remove: Option<String>,
    /// Cursor of the activity list on the page.
    pub(in crate::app) activity_state: ListState,
    /// The page shows only the calls that did not run cleanly.
    pub(in crate::app) problems_only: bool,
    /// The search typed in the limits overlay. `None` when it is closed.
    pub(in crate::app) limits_query: Option<String>,
    /// The limit picker was opened from the call detail and goes back there.
    pub(in crate::app) picker_from_detail: bool,
    /// The call the activity detail shows.
    pub(in crate::app) detail: Option<FeedRow>,
    /// The calls that wait for a yes or no, oldest first.
    pub(in crate::app) requests: Vec<Request>,
    /// When the approvals directory was last looked at.
    pub(in crate::app) requests_checked: Option<Instant>,
    /// The user put the waiting call off with Esc. Its toast stays away
    /// until another call comes in.
    pub(in crate::app) waiting_toast_put_off: bool,
    /// The ids of the requests a toast was raised for.
    pub(in crate::app) announced: Vec<String>,
    /// The id of the request the approval dialog shows.
    pub(in crate::app) approval_id: Option<String>,
    /// The request the dialog last drew, and whether all of it fit.
    pub(in crate::app) approval_drawn: Option<(String, bool)>,
    /// The modification time of the policy file as last read or written.
    pub(in crate::app) policy_mtime: Option<SystemTime>,
    /// Where each client stands. `None` until the first check came back.
    pub(in crate::app) clients: Option<Vec<ClientState>>,
    /// A client check is queued or running.
    pub(in crate::app) clients_requested: bool,
    /// Work for a worker thread that the event loop picks up, in the order
    /// it was asked for.
    pub(in crate::app) pending_work: std::collections::VecDeque<AiWork>,
    /// The rows checked in the connect overlay.
    pub(in crate::app) connect_checked: Vec<ClientId>,
    /// What the last connect run did, shown under the client rows.
    pub(in crate::app) connect_outcome: Vec<ConnectLine>,
    /// The outcome came in behind another screen and was not shown yet.
    pub(in crate::app) connect_outcome_unseen: bool,
}

/// One line of what a connect run did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectLine {
    /// A client was connected.
    Done(String),
    /// What the user has to do for the client above it.
    Note(String),
    /// A client could not be connected.
    Failed(String),
}

/// Slow work the AI tab hands to a worker thread.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AiWork {
    /// Ask every client whether purple is connected.
    CheckClients,
    /// Connect these clients.
    Connect(Vec<ClientId>),
}

/// How often purple looks for calls that wait for an answer.
const REQUEST_POLL: Duration = Duration::from_millis(500);

/// How often the tab looks whether the audit log changed.
const FEED_POLL: Duration = Duration::from_secs(1);

impl Default for AiState {
    fn default() -> Self {
        let mut list_state = ListState::default();
        list_state.select(Some(0));
        let mut activity_state = ListState::default();
        activity_state.select(Some(0));
        Self {
            policy: Policy::default(),
            unreadable: false,
            list_state,
            feed: Feed::default(),
            feed_mtime: None,
            feed_checked: None,
            picker_state: ListState::default(),
            picker_tag: None,
            tag_choices: Vec::new(),
            pending_remove: None,
            activity_state,
            problems_only: false,
            limits_query: None,
            picker_from_detail: false,
            detail: None,
            requests: Vec::new(),
            requests_checked: None,
            waiting_toast_put_off: false,
            announced: Vec::new(),
            approval_id: None,
            approval_drawn: None,
            policy_mtime: None,
            clients: None,
            clients_requested: false,
            pending_work: std::collections::VecDeque::new(),
            connect_checked: Vec::new(),
            connect_outcome: Vec::new(),
            connect_outcome_unseen: false,
        }
    }
}

impl AiState {
    /// Reads the policy file. Demo mode and a missing home start from the
    /// default policy and read nothing.
    pub fn load(paths: Option<&Paths>) -> Self {
        let mut state = Self::default();
        if crate::demo_flag::is_demo() {
            return state;
        }
        if let Some(paths) = paths {
            let file = paths.mcp_policy();
            state.policy_mtime = crate::app::reload_state::get_mtime(&file);
            let loaded = mcp_policy::load(&file);
            state.policy = loaded.policy;
            state.unreadable = loaded.unreadable;
        }
        state
    }

    pub fn policy(&self) -> &Policy {
        &self.policy
    }

    pub fn policy_mut(&mut self) -> &mut Policy {
        &mut self.policy
    }

    pub fn unreadable(&self) -> bool {
        self.unreadable
    }

    pub fn list_state(&self) -> &ListState {
        &self.list_state
    }

    pub fn list_state_mut(&mut self) -> &mut ListState {
        &mut self.list_state
    }

    pub fn feed(&self) -> &Feed {
        &self.feed
    }

    pub fn picker_state(&self) -> &ListState {
        &self.picker_state
    }

    pub fn picker_state_mut(&mut self) -> &mut ListState {
        &mut self.picker_state
    }

    /// The row the limit picker is open for. `None` is the default row.
    pub fn picker_tag(&self) -> Option<&str> {
        self.picker_tag.as_deref()
    }

    pub fn tag_choices(&self) -> &[String] {
        &self.tag_choices
    }

    pub fn pending_remove(&self) -> Option<&str> {
        self.pending_remove.as_deref()
    }

    pub fn activity_state(&self) -> &ListState {
        &self.activity_state
    }

    pub fn activity_state_mut(&mut self) -> &mut ListState {
        &mut self.activity_state
    }

    /// The search typed in the limits overlay. `None` when it is closed.
    pub fn limits_query(&self) -> Option<&str> {
        self.limits_query.as_deref()
    }

    pub fn set_limits_query(&mut self, query: Option<String>) {
        self.limits_query = query;
    }

    /// Whether the page shows only the calls that did not run cleanly.
    pub fn problems_only(&self) -> bool {
        self.problems_only
    }

    /// Flips the filter on the calls that did not run cleanly. The cursor
    /// starts over at the newest call.
    pub fn toggle_problems(&mut self) {
        self.problems_only = !self.problems_only;
        self.activity_state.select(Some(0));
        log::debug!("[purple] AI activity: problems_only={}", self.problems_only);
    }

    /// The screen the limit picker goes back to.
    pub fn picker_return(&self) -> crate::app::Screen {
        if self.picker_from_detail {
            crate::app::Screen::AiActivityDetail
        } else {
            crate::app::Screen::AiLimits
        }
    }

    /// The call the activity detail shows.
    pub fn detail(&self) -> Option<&FeedRow> {
        self.detail.as_ref()
    }

    /// The calls that wait for a yes or no, oldest first.
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }

    /// Where each client stands. `None` until the first check came back.
    pub fn clients(&self) -> Option<&[ClientState]> {
        self.clients.as_deref()
    }

    /// Replaces what is known about the clients. Demo mode and tests seed it
    /// this way.
    pub fn set_clients(&mut self, clients: Vec<ClientState>) {
        self.clients = Some(clients);
        self.clients_requested = false;
    }

    /// The clients purple is connected to, in table order.
    pub fn connected_clients(&self) -> Vec<ClientId> {
        self.clients()
            .unwrap_or_default()
            .iter()
            .filter(|state| {
                use Connected::{Outdated, StalePath, Twice, Yes};
                matches!(state.connected, Yes | Outdated | StalePath | Twice)
            })
            .map(|state| state.id)
            .collect()
    }

    /// The rows checked in the connect overlay.
    pub fn connect_checked(&self) -> &[ClientId] {
        &self.connect_checked
    }

    /// What the last connect run did.
    pub fn connect_outcome(&self) -> &[ConnectLine] {
        &self.connect_outcome
    }

    /// Replaces the outcome of the last connect run. Tests seed it this way.
    pub fn set_connect_outcome(&mut self, outcome: Vec<ConnectLine>) {
        self.connect_outcome = outcome;
    }

    /// Hands the queued work to the caller, which starts it.
    pub fn take_pending_work(&mut self) -> Option<AiWork> {
        self.pending_work.pop_front()
    }

    /// Replaces the waiting calls. Tests seed them this way.
    pub fn set_requests(&mut self, requests: Vec<Request>) {
        self.requests = requests;
    }

    /// The request the approval dialog shows, with its place among the
    /// waiting ones counted from 1.
    pub fn approval(&self) -> Option<(usize, &Request)> {
        let id = self.approval_id.as_deref()?;
        self.requests
            .iter()
            .enumerate()
            .find(|(_, request)| request.id == id)
            .map(|(index, request)| (index + 1, request))
    }

    /// Replaces the feed. Demo mode and tests seed it this way.
    pub fn set_feed(&mut self, feed: Feed) {
        self.feed = feed;
    }
}

/// What the title of the activity list counts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct RecentCounts {
    pub calls: usize,
    pub blocked: usize,
    pub failed: usize,
    /// The feed was cut inside the window, so there may be more.
    pub at_least: bool,
}

/// The window the title of the activity list counts over.
pub const RECENT_WINDOW_SECS: u64 = 24 * 60 * 60;

/// Counts the calls of the last `RECENT_WINDOW_SECS` before `now`.
pub fn recent_counts(feed: &Feed, now: u64) -> RecentCounts {
    use crate::mcp_feed::CallResult;
    let since = now.saturating_sub(RECENT_WINDOW_SECS);
    let mut counts = RecentCounts::default();
    for call in feed.rows.iter().filter(|call| call.at >= since) {
        counts.calls += 1;
        match call.result() {
            CallResult::Blocked => counts.blocked += 1,
            CallResult::Failed(_)
            | CallResult::SshFailed
            | CallResult::NoAnswer
            | CallResult::Errored => {
                counts.failed += 1;
            }
            _ => {}
        }
    }
    // The oldest row that was read still falls inside the window.
    counts.at_least = feed.cut && feed.rows.last().is_some_and(|call| call.at >= since);
    counts
}

/// The rows of the limits list: one row per tag that has an entry, the
/// strictest limit first, then the row every other host falls under.
/// `host_tags` holds the tags of each host.
pub fn limit_rows(policy: &Policy, host_tags: &[HostTags]) -> Vec<LimitRow> {
    let mut rows: Vec<LimitRow> = policy
        .tags
        .iter()
        .map(|(tag, limit)| LimitRow {
            tag: Some(tag.clone()),
            hosts: host_tags.iter().filter(|tags| tags.carries(tag)).count(),
            limit: *limit,
        })
        .collect();
    // The sort is stable, so tags of one limit stay in name order.
    rows.sort_by_key(|row| row.limit);
    let undecided = host_tags
        .iter()
        .filter(|tags| policy.limit_for_host(tags).1.is_none())
        .count();
    rows.push(LimitRow {
        tag: None,
        hosts: undecided,
        limit: policy.default,
    });
    rows
}

/// What a toast or the AI tab says about a call that waits, safe to print.
fn waiting_text(request: &Request) -> String {
    let client = request.client.as_deref().map(mcp_approvals::client_name);
    crate::messages::ai::approval_waiting(
        client.as_deref(),
        &mcp_approvals::printable(request.host()),
    )
}

impl App {
    /// The tags of every host as the MCP server matches a limit on them.
    pub fn ai_host_tags(&self) -> Vec<HostTags> {
        self.hosts_state
            .list()
            .iter()
            .map(|host| HostTags {
                certain: host.limit_tags(),
                possible: host.possible_tags.clone(),
            })
            .collect()
    }

    /// What an AI client may do on one host, for the detail panel of the
    /// Hosts page: the limit plus the tag that set it. `None` while the
    /// policy is the untouched default, so a user who set no limit sees no
    /// line.
    pub fn ai_limit_line(&self, host: &crate::ssh_config::model::HostEntry) -> Option<String> {
        let policy = self.ai.policy();
        if *policy == Policy::default() && !self.ai.unreadable {
            return None;
        }
        // Every block of the alias counts, as it does for the server.
        let alias = crate::ssh_config::pattern::unquote_pattern_token(&host.alias);
        let tags = HostTags::of_alias(self.hosts_state.list(), &alias).unwrap_or_default();
        let (limit, tag) = policy.limit_for_host(&tags);
        Some(match tag {
            _ if policy.paused => crate::messages::ai::host_limit_paused(limit.label()),
            Some(tag) => crate::messages::ai::host_limit_by_tag(limit.label(), &tag),
            None => limit.label().to_string(),
        })
    }

    /// Flips whether commands are written to the audit log, and saves.
    pub fn ai_toggle_log_commands(&mut self) {
        if self.ai_change_policy(|policy| policy.log_commands = !policy.log_commands) {
            let log_commands = self.ai.policy.log_commands;
            log::debug!("[purple] MCP policy: log_commands={log_commands}");
            self.notify(if log_commands {
                crate::messages::ai::COMMANDS_SHOWN
            } else {
                crate::messages::ai::COMMANDS_HIDDEN
            });
        }
    }

    /// The limits list as shown. A search narrows it to the matching tag rows.
    pub fn ai_limit_rows(&self) -> Vec<LimitRow> {
        let rows = limit_rows(self.ai.policy(), &self.ai_host_tags());
        let Some(query) = self.ai.limits_query().filter(|query| !query.is_empty()) else {
            return rows;
        };
        let needle = query.to_lowercase();
        rows.into_iter()
            .filter(|row| {
                row.tag
                    .as_ref()
                    .is_some_and(|tag| tag.to_lowercase().contains(&needle))
            })
            .collect()
    }

    /// When the newest call reached a host of each row, in the order of
    /// `rows`, in seconds since the epoch. 0 for a row without one. The
    /// hosts of the feed are looked up once for all rows.
    pub fn ai_last_calls(&self, rows: &[LimitRow]) -> Vec<u64> {
        use std::collections::{HashMap, HashSet};
        let calls: Vec<&FeedRow> = self
            .ai
            .feed
            .rows
            .iter()
            .filter(|call| call.reaches_host())
            .collect();
        let in_feed: HashSet<&str> = calls
            .iter()
            .filter_map(|call| call.host.as_deref())
            .collect();
        // A call names a host without quotes, so `Host "web"` counts as `web`.
        let mut tags_of: HashMap<String, Vec<String>> = HashMap::new();
        for host in self.hosts_state.list() {
            let alias = crate::ssh_config::pattern::unquote_pattern_token(&host.alias);
            if in_feed.contains(&*alias) {
                let tags = tags_of.entry(alias.into_owned()).or_default();
                tags.extend(host.limit_tags());
                tags.extend(host.possible_tags.iter().cloned());
            }
        }
        rows.iter()
            .map(|row| {
                let newest = calls.iter().find(|call| match &row.tag {
                    None => true,
                    Some(tag) => call
                        .host
                        .as_deref()
                        .and_then(|host| tags_of.get(host))
                        .is_some_and(|tags| tags.contains(tag)),
                });
                newest.map_or(0, |call| call.at)
            })
            .collect()
    }

    /// The line that says a call waits, for the oldest waiting call.
    pub fn ai_waiting_line(&self) -> Option<String> {
        self.ai.requests.first().map(waiting_text)
    }

    /// Rereads the audit log when it changed since the last look. Called on
    /// every tick and cheap between polls. Demo mode reads nothing.
    pub fn ai_refresh_feed(&mut self) {
        if self.demo_mode {
            return;
        }
        if self
            .ai
            .feed_checked
            .is_some_and(|at| at.elapsed() < FEED_POLL)
        {
            return;
        }
        self.ai.feed_checked = Some(Instant::now());
        // The same rhythm keeps the limits in step with the file.
        self.ai_reload_policy_if_changed();
        let Some(path) = self.env().paths().map(|paths| paths.mcp_audit_log()) else {
            return;
        };
        let mtime = crate::app::reload_state::get_mtime(&path);
        if mtime == self.ai.feed_mtime {
            return;
        }
        self.ai.feed_mtime = mtime;
        // A new call may wait: look at the requests first, so its row does
        // not read as answered until the next look.
        self.ai.requests_checked = None;
        self.ai_poll_requests();
        let feed = mcp_feed::read_tail(
            &path,
            mcp_feed::AI_FEED_TAIL_BYTES,
            mcp_feed::AI_FEED_MAX_ROWS,
        );
        self.ai_take_feed(feed);
        log::debug!("[purple] MCP feed: {} calls read", self.ai.feed.rows.len());
    }

    /// Replaces the feed and keeps the cursor of the page on the call it
    /// stood on, so a new call on top moves nothing under the user. A cursor
    /// on the newest call stays there and shows what comes in.
    pub fn ai_take_feed(&mut self, feed: Feed) {
        // An open detail holds its call, on the newest row too.
        let detail_open = matches!(self.screen, crate::app::Screen::AiActivityDetail);
        let at = self
            .ai
            .activity_state
            .selected()
            .filter(|index| *index > 0 || detail_open);
        let under_cursor = at.and_then(|_| self.ai_selected_call().cloned());
        self.ai.feed = feed;
        self.ai_remark(under_cursor);
    }

    /// Works out again which calls still wait, then puts the cursor of the
    /// page back on `anchor` and brings the open detail up to date.
    fn ai_remark(&mut self, anchor: Option<FeedRow>) {
        self.ai_mark_waiting();
        if let Some(index) = anchor.and_then(|call| self.ai_index_of(&call)) {
            self.ai.activity_state.select(Some(index));
        }
        if let Some(mut shown) = self.ai.detail.take() {
            let now = self
                .ai_index_of(&shown)
                .and_then(|index| self.ai_page_rows().get(index).map(|row| (*row).clone()));
            // A call that left the page has no open question to show.
            shown.still_waiting = false;
            self.ai.detail = Some(now.unwrap_or(shown));
        }
    }

    /// Where `call` stands on the page: the row under the cursor when that
    /// is the call, otherwise the first row that is. Two calls can be alike
    /// to the letter, so the cursor is asked first.
    fn ai_index_of(&self, call: &FeedRow) -> Option<usize> {
        let rows = self.ai_page_rows();
        let under_cursor = self
            .ai
            .activity_state
            .selected()
            .filter(|index| rows.get(*index).is_some_and(|row| row.same_as(call)));
        under_cursor.or_else(|| rows.iter().position(|row| row.same_as(call)))
    }

    /// Marks the calls in the feed whose question is still open: for each
    /// request that waits, the call that raised it nearest to its time and
    /// not taken by another request. Every other call that once waited
    /// reads as asked.
    pub(crate) fn ai_mark_waiting(&mut self) {
        for row in &mut self.ai.feed.rows {
            row.still_waiting = false;
        }
        for request in &self.ai.requests {
            let nearest = self
                .ai
                .feed
                .rows
                .iter_mut()
                .filter(|row| !row.still_waiting && row.raised(request))
                .min_by_key(|row| row.at.abs_diff(request.created));
            if let Some(row) = nearest {
                row.still_waiting = true;
            }
        }
    }

    /// Looks for calls that wait for a yes or no. Called on every tick of
    /// every page. Cheap between polls. Demo mode reads nothing.
    ///
    /// A new request raises one sticky toast and shows in the tab bar count.
    /// It never opens the dialog: the user does that with a key of their own.
    pub fn ai_poll_requests(&mut self) {
        if self.demo_mode {
            return;
        }
        if self
            .ai
            .requests_checked
            .is_some_and(|at| at.elapsed() < REQUEST_POLL)
        {
            return;
        }
        self.ai.requests_checked = Some(Instant::now());
        let Some(dir) = self.env().paths().map(|paths| paths.mcp_approvals()) else {
            return;
        };
        let open = mcp_approvals::open_requests(&dir, mcp_approvals::unix_now());
        self.ai_take_requests(open);
    }

    /// Takes the waiting calls as they stand now: announces the new ones and
    /// keeps the dialog on a request that is still there.
    pub fn ai_take_requests(&mut self, open: Vec<Request>) {
        // A call that was not there at the last look.
        let fresh = open
            .iter()
            .find(|request| !self.ai.announced.contains(&request.id))
            .map(|request| request.id.clone());
        if open.len() != self.ai.requests.len() {
            log::debug!("[purple] MCP approvals: {} waiting", open.len());
        }
        self.ai.announced = open.iter().map(|request| request.id.clone()).collect();
        let under_cursor = self.ai_selected_call().cloned();
        self.ai.requests = open;
        self.ai_remark(under_cursor);
        // A new call ends an earlier "later".
        if fresh.is_some() {
            self.ai.waiting_toast_put_off = false;
        }
        self.ai_settle_waiting_toast(fresh.is_some());
        // The request in the open dialog went away. The dialog closes. It
        // never swaps to another request under the user's fingers.
        if matches!(self.screen, crate::app::Screen::AiApproval) && self.ai.approval().is_none() {
            self.ai_close_approval();
            self.notify_warning(crate::messages::cli::MCP_APPROVE_GONE);
        }
    }

    /// Opens the approval dialog on the oldest waiting call. With nothing
    /// waiting it says so and opens nothing.
    pub fn ai_open_approval(&mut self) {
        let Some(first) = self.ai.requests.first() else {
            self.notify(crate::messages::cli::MCP_APPROVE_NONE);
            return;
        };
        self.ai.approval_id = Some(first.id.clone());
        self.ai.approval_drawn = None;
        // The toast did its work once the dialog is open.
        self.ai_drop_waiting_toast();
        self.set_screen(crate::app::Screen::AiApproval);
    }

    /// Records that the dialog drew a request, and whether all of it fit on
    /// the screen. An answer counts only for a request that was drawn.
    pub fn ai_note_approval_drawn(&mut self, id: &str, in_full: bool) {
        self.ai.approval_drawn = Some((id.to_string(), in_full));
    }

    /// Whether the request the dialog shows was on screen, and in full.
    /// `None` until it was drawn.
    pub fn ai_approval_in_full(&self) -> Option<bool> {
        let id = self.ai.approval_id.as_deref()?;
        match &self.ai.approval_drawn {
            Some((drawn, in_full)) if drawn == id => Some(*in_full),
            _ => None,
        }
    }

    /// Keeps the toast for a waiting call in step with what waits. Called
    /// before every frame, so a key that changes the page never draws the
    /// toast where it does not belong.
    pub fn ai_sync_waiting_toast(&mut self) {
        self.ai_settle_waiting_toast(false);
    }

    /// True when a key goes to the page itself, so a toast may name one. The
    /// same test a dialog uses before it takes the screen: it knows every
    /// typing mode and question that lives inside a page.
    pub(crate) fn page_has_the_keys(&self) -> bool {
        matches!(self.screen, crate::app::Screen::HostList) && self.can_open_dialog()
    }

    /// What the toast says now, or `None` when it should not show: nothing
    /// waits, the user put the question off, the AI tab is open (the line
    /// above the list names the call there) or something else has the
    /// keys: an overlay, the jump bar, a field that is being typed in or a
    /// question on the page.
    fn ai_waiting_toast_text(&self) -> Option<String> {
        let on_ai_tab = matches!(self.top_page, crate::app::TopPage::Ai);
        if !self.page_has_the_keys() || on_ai_tab || self.ai.waiting_toast_put_off {
            return None;
        }
        self.ai.requests.first().map(waiting_text)
    }

    /// Makes the toast match `ai_waiting_toast_text`. There is one toast at
    /// most, it names the call W opens and it stands behind any other
    /// warning or error. `fresh` says a call just came in: then the toast
    /// shows at once. Otherwise it waits for a free slot.
    fn ai_settle_waiting_toast(&mut self, fresh: bool) {
        if self.ai.requests.is_empty() {
            self.ai.waiting_toast_put_off = false;
        }
        let hint = crate::messages::ai::APPROVAL_KEY_HINT;
        let is_waiting = |toast: &crate::app::StatusMessage| toast.text.starts_with(hint);
        let Some(text) = self.ai_waiting_toast_text() else {
            self.ai_drop_waiting_toast();
            return;
        };
        if !self.status_center.any_toast(|toast| toast.text == text) {
            // No toast, or one that names a call that is gone.
            let had_one = self.status_center.any_toast(is_waiting);
            self.ai_drop_waiting_toast();
            // A passing message is left to finish. One that stays, such as
            // the note after an update, gives way as it does to a new call.
            let slot_free = self
                .status_center
                .toast()
                .is_none_or(crate::app::StatusMessage::is_lasting_note);
            if fresh || had_one || slot_free {
                self.ai_raise_waiting_toast(text);
            }
            return;
        }
        let in_front = self.status_center.toast().is_some_and(is_waiting);
        if in_front && self.status_center.toasts_queued() > 0 {
            // Another message waits behind it. That one goes first.
            self.ai_drop_waiting_toast();
            self.ai_raise_waiting_toast(text);
        }
    }

    fn ai_raise_waiting_toast(&mut self, text: String) {
        self.status_center.push_toast(crate::app::StatusMessage {
            text,
            class: crate::app::MessageClass::Warning,
            tick_count: 0,
            sticky: true,
            created_at: Instant::now(),
        });
    }

    /// Esc in the approval dialog: the call keeps waiting and its toast
    /// stays away until another call comes in.
    pub fn ai_put_off_approval(&mut self) {
        self.ai.waiting_toast_put_off = true;
        self.ai_close_approval();
    }

    /// Opens the approval dialog on the request the call in the detail
    /// raised. A call that does not wait opens nothing.
    pub fn ai_answer_shown_call(&mut self) {
        let asked = self.ai.detail.as_ref().and_then(|call| {
            call.still_waiting
                .then(|| {
                    self.ai
                        .requests
                        .iter()
                        .filter(|request| call.raised(request))
                        .min_by_key(|request| call.at.abs_diff(request.created))
                })
                .flatten()
                .map(|request| request.id.clone())
        });
        let Some(id) = asked else {
            return;
        };
        self.ai.approval_id = Some(id);
        self.ai.approval_drawn = None;
        self.ai_drop_waiting_toast();
        self.set_screen(crate::app::Screen::AiApproval);
    }

    /// Takes away the toast that says a call waits.
    pub(crate) fn ai_drop_waiting_toast(&mut self) {
        let ask = crate::messages::ai::APPROVAL_KEY_HINT;
        self.status_center
            .drop_toasts_where(|toast| toast.text.starts_with(ask));
    }

    /// Closes the approval dialog and leaves its request waiting.
    pub fn ai_close_approval(&mut self) {
        self.ai.approval_id = None;
        self.ai.approval_drawn = None;
        self.set_screen(crate::app::Screen::HostList);
    }

    /// Writes a yes or no into the request the dialog shows, then closes the
    /// dialog. The next call that waits needs its own key press, so one
    /// answer never lands on a request that was not read.
    ///
    /// Nothing is written for a request that was not drawn yet. A yes also
    /// needs the whole request on screen.
    pub fn ai_answer_approval(&mut self, approve: bool) {
        let Some(id) = self.ai.approval_id.clone() else {
            return;
        };
        match self.ai_approval_in_full() {
            None => return,
            Some(false) if approve => {
                self.notify_warning(crate::messages::ai::APPROVAL_TOO_LONG_TOAST);
                return;
            }
            Some(_) => {}
        }
        let Some(dir) = self.env().paths().map(|paths| paths.mcp_approvals()) else {
            return;
        };
        let answered = mcp_approvals::answer(&dir, &id, approve, mcp_approvals::unix_now());
        if let Err(e) = &answered {
            log::warn!("[config] MCP approval not written: {id}: {e}");
            self.notify_error(crate::messages::ai::approval_not_saved(&e.to_string()));
            return;
        }
        let under_cursor = self.ai_selected_call().cloned();
        self.ai.requests.retain(|request| request.id != id);
        self.ai_remark(under_cursor);
        // An answer ends an earlier "later" for the calls that still wait.
        self.ai.waiting_toast_put_off = false;
        self.ai_close_approval();
        let left = self.ai.requests.len();
        match answered {
            Ok(true) => {
                log::debug!("[purple] MCP approval answered: {id} approve={approve}");
                let said = if approve {
                    crate::messages::cli::MCP_APPROVE_APPROVED
                } else {
                    crate::messages::cli::MCP_APPROVE_DECLINED
                };
                self.notify(crate::messages::ai::approval_answered(said, left));
            }
            _ => self.notify_warning(crate::messages::cli::MCP_APPROVE_GONE),
        }
    }

    /// Queues a check of every client, unless one is under way. Demo mode
    /// asks no client.
    pub fn ai_request_client_check(&mut self) {
        if self.demo_mode || self.ai.clients_requested {
            return;
        }
        self.ai.clients_requested = true;
        self.ai.pending_work.push_back(AiWork::CheckClients);
    }

    /// Queued work could not start. Puts the state back so the work can be
    /// asked for again, and says so for a connect run.
    pub fn ai_work_failed(&mut self, work: &AiWork, error: &str) {
        log::warn!("[purple] MCP client work could not start: {error}");
        self.ai.clients_requested = false;
        if matches!(work, AiWork::Connect(_)) {
            // Ends the progress line.
            self.notify_error(crate::messages::ai::connect_not_started(error));
        } else if self.ai.clients.is_none() {
            // Nothing is known, which reads as no client here. The tick does
            // not ask again by itself. Opening connect does.
            self.ai.clients = Some(Vec::new());
        }
    }

    /// Opens the connect overlay with nothing checked. An outcome shows once:
    /// one that was not seen yet stays for this opening.
    pub fn ai_open_connect(&mut self) {
        self.ai.connect_checked.clear();
        if !std::mem::take(&mut self.ai.connect_outcome_unseen) {
            self.ai.connect_outcome.clear();
        }
        self.ai.picker_state.select(Some(0));
        // The rows show where each client stands now.
        self.ai_request_client_check();
        self.set_screen(crate::app::Screen::AiConnect);
    }

    fn ai_client_is_found(&self, id: ClientId) -> bool {
        self.ai
            .clients()
            .unwrap_or_default()
            .iter()
            .any(|state| state.id == id && state.found)
    }

    /// Checks or unchecks the row under the cursor of the connect overlay. A
    /// client that is not on this machine cannot be checked.
    pub fn ai_toggle_connect_row(&mut self) {
        let Some(id) = self
            .ai
            .picker_state
            .selected()
            .and_then(|index| ClientId::ALL.get(index).copied())
        else {
            return;
        };
        if let Some(at) = self.ai.connect_checked.iter().position(|c| *c == id) {
            self.ai.connect_checked.remove(at);
        } else if self.ai_client_is_found(id) {
            self.ai.connect_checked.push(id);
        } else {
            self.notify_warning(crate::messages::cli::mcp_client_missing(id.label()));
        }
    }

    /// Checks every client that is on this machine.
    pub fn ai_check_all_found(&mut self) {
        self.ai.connect_checked = ClientId::ALL
            .into_iter()
            .filter(|id| self.ai_client_is_found(*id))
            .collect();
    }

    /// Queues the checked clients for connecting and closes the overlay.
    pub fn ai_apply_connect(&mut self) {
        if self.ai.connect_checked.is_empty() {
            self.notify_warning(crate::messages::ai::CONNECT_NONE_CHECKED);
            return;
        }
        if self.demo_mode {
            self.notify_warning(crate::messages::ai::DEMO_CONNECT_DISABLED);
            return;
        }
        // In table order, whatever order they were checked in.
        let ids: Vec<ClientId> = ClientId::ALL
            .into_iter()
            .filter(|id| self.ai.connect_checked.contains(id))
            .collect();
        log::debug!("[purple] MCP connect queued: {} client(s)", ids.len());
        let progress = if crate::mcp_install::may_ask_in_desktop(&ids) {
            crate::messages::ai::CONNECTING_DESKTOP
        } else {
            crate::messages::ai::CONNECTING
        };
        self.ai.pending_work.push_back(AiWork::Connect(ids));
        self.ai.connect_checked.clear();
        self.set_screen(crate::app::Screen::HostList);
        self.notify_progress(progress);
    }

    /// Takes what a connect run did and shows it in the connect overlay: one
    /// line per client, each note under its client. A toast is too short for
    /// a note. Asks the clients again afterwards.
    pub fn ai_take_connect_report(&mut self, report: Result<InstallReport, NoStateDir>) {
        // Ends the progress line. A toast or the overlay tells the result.
        // A status something else put there stays.
        let progress = self.status_center.status().is_some_and(|status| {
            status.text == crate::messages::ai::CONNECTING
                || status.text == crate::messages::ai::CONNECTING_DESKTOP
        });
        if progress {
            self.clear_status();
        }
        let Ok((server, results)) = report else {
            self.notify_error(crate::messages::cli::MCP_NO_STATE_DIR);
            return;
        };
        let mut outcome = Vec::new();
        let mut connected = Vec::new();
        for (id, result) in results {
            match result {
                Ok(done) => {
                    if let crate::mcp_install::Change::Offered { connected } = done.change {
                        let line = crate::messages::cli::mcp_install_offered(id.label(), connected);
                        outcome.push(ConnectLine::Note(line));
                    } else {
                        connected.push(id.label());
                        outcome.push(ConnectLine::Done(crate::messages::ai::connected(&[
                            id.label()
                        ])));
                    }
                    if let Some(note) = done.note {
                        outcome.push(ConnectLine::Note(note.to_string()));
                    }
                }
                Err(error) => {
                    let text = crate::cli::mcp_failure_line(id, &error, &server);
                    // The first line says why. The fragment under it is for
                    // a terminal. In the overlay `y` copies it.
                    let first = text.lines().next().unwrap_or_default().to_string();
                    log::debug!("[purple] MCP connect failed: {}: {first}", id.as_str());
                    outcome.push(ConnectLine::Failed(first));
                }
            }
        }
        let failed = outcome
            .iter()
            .any(|line| matches!(line, ConnectLine::Failed(_)));
        // Every client connected and none has a next step: a toast says it.
        let plain = outcome
            .iter()
            .all(|line| matches!(line, ConnectLine::Done(_)));
        if plain {
            // An outcome nobody saw yet keeps waiting for connect to open.
            if !self.ai.connect_outcome_unseen {
                self.ai.connect_outcome.clear();
            }
            log::debug!(
                "[purple] MCP connect outcome: {} connected",
                connected.len()
            );
            if !connected.is_empty() {
                self.notify(crate::messages::ai::connected(&connected));
            }
            self.ai.clients_requested = false;
            self.ai_request_client_check();
            return;
        }
        self.ai.connect_outcome = outcome;
        // A note or a failure needs room, so the overlay comes back with
        // it. On a top page only: behind another screen a toast points at
        // the overlay and the outcome waits until connect opens again.
        let on_top_page = matches!(self.screen, crate::app::Screen::HostList);
        // An open connect overlay draws the outcome as it comes in.
        let overlay_open = matches!(self.screen, crate::app::Screen::AiConnect);
        self.ai.connect_outcome_unseen = !on_top_page && !overlay_open;
        if on_top_page {
            self.ai.picker_state.select(Some(0));
            self.set_screen(crate::app::Screen::AiConnect);
        } else if overlay_open {
        } else if failed {
            self.notify_error(crate::messages::ai::CONNECT_FAILED_SEE_OVERLAY);
        } else {
            self.notify(crate::messages::ai::CONNECT_NOTE_SEE_OVERLAY);
        }
        log::debug!(
            "[purple] MCP connect outcome: {} lines, shown={on_top_page}",
            self.ai.connect_outcome.len()
        );
        self.ai.clients_requested = false;
        self.ai_request_client_check();
    }

    /// The calls the page lists, newest first: the feed, narrowed by the
    /// search over host, command, client and the words for the result, then
    /// by the filter on calls that did not run cleanly.
    pub fn ai_page_rows(&self) -> Vec<&FeedRow> {
        let needle = self.search.query().unwrap_or("").to_lowercase();
        let problems_only = self.ai.problems_only;
        self.ai
            .feed
            .rows
            .iter()
            .filter(|call| !problems_only || call.needs_a_look())
            .filter(|call| {
                if needle.is_empty() {
                    return true;
                }
                let result = crate::messages::ai::result_words(&call.decision, call.result());
                [
                    call.host.as_deref(),
                    Some(call.summary()),
                    call.client.as_deref(),
                    Some(result.as_str()),
                ]
                .into_iter()
                .flatten()
                .any(|field| field.to_lowercase().contains(&needle))
            })
            .collect()
    }

    /// The call under the cursor of the page.
    pub fn ai_selected_call(&self) -> Option<&FeedRow> {
        let index = self.ai.activity_state.selected()?;
        self.ai_page_rows().into_iter().nth(index)
    }

    /// What the title of the activity list counts, as of now.
    pub fn ai_recent_counts(&self) -> RecentCounts {
        recent_counts(&self.ai.feed, crate::demo_flag::clock_secs())
    }

    /// Opens the detail of the call under the cursor of the page.
    pub fn ai_open_detail(&mut self) {
        let Some(call) = self.ai_selected_call().cloned() else {
            return;
        };
        self.ai.detail = Some(call);
        self.set_screen(crate::app::Screen::AiActivityDetail);
    }

    /// Moves the open detail to the call below or above it on the page. The
    /// cursor of the page moves along. At either end nothing happens.
    pub fn ai_step_detail(&mut self, delta: i64) {
        // From the call that is shown, which a new call may have moved.
        let shown = self
            .ai
            .detail
            .as_ref()
            .and_then(|call| self.ai_index_of(call));
        let rows = self.ai_page_rows();
        let next = match (shown, self.ai.activity_state.selected()) {
            (Some(now), _) => now as i64 + delta,
            // The shown call left the page. The cursor already stands on
            // the call that came after it.
            (None, Some(cursor)) => cursor as i64 + delta.min(0),
            (None, None) => return,
        };
        if next < 0 || next >= rows.len() as i64 {
            return;
        }
        let call = rows[next as usize].clone();
        self.ai.activity_state.select(Some(next as usize));
        self.ai.detail = Some(call);
    }

    /// Opens the limits overlay with the cursor on the row that decided the
    /// call under the cursor of the page: the row of its tag, otherwise the
    /// row for all other hosts. Without a call it is the first row.
    pub fn ai_open_limits(&mut self) {
        self.ai.limits_query = None;
        let call = self.ai_selected_call().map(|call| call.tag.clone());
        let rows = self.ai_limit_rows();
        let index = call.and_then(|tag| {
            rows.iter()
                .position(|row| tag.is_some() && row.tag == tag)
                .or_else(|| rows.iter().position(|row| row.tag.is_none()))
        });
        self.ai.list_state.select(Some(index.unwrap_or(0)));
        self.set_screen(crate::app::Screen::AiLimits);
    }

    /// Whether the call in the detail was refused by a limit, so its row can
    /// be edited from there. A refusal no limit decided has no row to edit.
    pub fn ai_detail_is_denied(&self) -> bool {
        self.ai.detail.as_ref().is_some_and(|call| {
            call.decision == crate::mcp::DECISION_DENIED && call.limit.is_some()
        })
    }

    /// From the detail of a denied call: opens the limit picker for the row
    /// that decided. A tag that has no limit by now gets a notice.
    pub fn ai_edit_deciding_limit(&mut self) {
        if !self.ai_detail_is_denied() {
            return;
        }
        let tag = self.ai.detail.as_ref().and_then(|call| call.tag.clone());
        if tag
            .as_ref()
            .is_some_and(|tag| !self.ai.policy.tags.contains_key(tag))
        {
            self.notify_warning(crate::messages::ai::DECIDING_TAG_GONE);
            return;
        }
        self.ai_open_limit_picker_for(tag);
        self.ai.picker_from_detail = true;
    }

    /// Writes the policy. Demo mode keeps the change in memory.
    pub fn ai_save_policy(&self) -> std::io::Result<()> {
        if self.demo_mode {
            return Ok(());
        }
        let Some(paths) = self.env().paths() else {
            return Err(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                crate::messages::ai::NO_CONFIG_DIR,
            ));
        };
        mcp_policy::save(&paths.mcp_policy(), self.ai.policy())
    }

    /// Reads the policy file again when it changed since purple last read or
    /// wrote it, so an edit made outside the tab is shown and never written
    /// over. Demo mode reads nothing.
    pub fn ai_reload_policy_if_changed(&mut self) {
        if self.demo_mode {
            return;
        }
        let Some(file) = self.env().paths().map(|paths| paths.mcp_policy()) else {
            return;
        };
        let mtime = crate::app::reload_state::get_mtime(&file);
        if mtime == self.ai.policy_mtime {
            return;
        }
        let loaded = mcp_policy::load(&file);
        log::debug!(
            "[purple] MCP policy reloaded: tags={} unreadable={}",
            loaded.policy.tags.len(),
            loaded.unreadable
        );
        // The list sorts on the limit, so a changed file can move the rows.
        let under_cursor = self.ai_selected_row().map(|row| row.tag);
        self.ai.policy = loaded.policy;
        self.ai.unreadable = loaded.unreadable;
        self.ai.policy_mtime = mtime;
        self.ai_keep_cursor_on(under_cursor);
    }

    /// Puts the cursor back on the row it stood on after the rows moved.
    /// `row` is the tag of that row, `Some(None)` for the default row. A row
    /// that is gone leaves the cursor where it is.
    fn ai_keep_cursor_on(&mut self, row: Option<Option<String>>) {
        let index = row.and_then(|tag| {
            self.ai_limit_rows()
                .iter()
                .position(|candidate| candidate.tag == tag)
        });
        if let Some(index) = index {
            self.ai.list_state.select(Some(index));
        }
    }

    /// Applies one change to the policy and saves it. A failed save puts the
    /// old policy back and says so. A policy file that could not be read is
    /// never written over: the user fixes the file first.
    fn ai_change_policy(&mut self, change: impl FnOnce(&mut Policy)) -> bool {
        // The change lands on what the file holds now.
        self.ai_reload_policy_if_changed();
        if self.ai.unreadable {
            self.notify_warning(crate::messages::ai::POLICY_UNREADABLE);
            return false;
        }
        let before = self.ai.policy.clone();
        change(&mut self.ai.policy);
        match self.ai_save_policy() {
            Ok(()) => {
                if !self.demo_mode {
                    let file = self.env().paths().map(|paths| paths.mcp_policy());
                    self.ai.policy_mtime =
                        file.and_then(|file| crate::app::reload_state::get_mtime(&file));
                }
                true
            }
            Err(e) => {
                self.ai.policy = before;
                self.notify_error(crate::messages::ai::policy_not_saved(&e.to_string()));
                false
            }
        }
    }

    /// Flips pause and saves.
    pub fn ai_toggle_pause(&mut self) {
        if self.ai_change_policy(|policy| policy.paused = !policy.paused) {
            let paused = self.ai.policy.paused;
            log::debug!("[purple] MCP policy: paused={paused}");
            self.notify(if paused {
                crate::messages::ai::PAUSED
            } else {
                crate::messages::ai::RESUMED
            });
        }
    }

    /// The row under the cursor of the limits list.
    pub fn ai_selected_row(&self) -> Option<LimitRow> {
        let index = self.ai.list_state.selected()?;
        self.ai_limit_rows().into_iter().nth(index)
    }

    /// Opens the limit picker for the row under the cursor, with its current
    /// limit preselected.
    pub fn ai_open_limit_picker(&mut self) {
        let Some(row) = self.ai_selected_row() else {
            return;
        };
        self.ai_open_limit_picker_for(row.tag);
    }

    /// Opens the limit picker for one row. `None` is the default row.
    pub fn ai_open_limit_picker_for(&mut self, tag: Option<String>) {
        let current = match &tag {
            Some(tag) => self.ai.policy.tags.get(tag).copied(),
            None => Some(self.ai.policy.default),
        };
        let Some(current) = current else {
            return;
        };
        let index = Limit::ALL.iter().position(|limit| *limit == current);
        self.ai.picker_state.select(index.or(Some(0)));
        self.ai.picker_tag = tag;
        self.ai.picker_from_detail = false;
        self.set_screen(crate::app::Screen::AiLimitPicker);
    }

    /// Sets the limit of one row and saves. `None` is the default row.
    pub fn ai_set_limit(&mut self, tag: Option<&str>, limit: Limit) {
        // Compared against what the file holds now.
        self.ai_reload_policy_if_changed();
        let before = match tag {
            Some(tag) => self.ai.policy.tags.get(tag).copied(),
            None => Some(self.ai.policy.default),
        };
        let Some(before) = before.filter(|before| *before != limit) else {
            return;
        };
        // The list sorts on the limit, so the row under the cursor can move.
        let under_cursor = self.ai_selected_row().map(|row| row.tag);
        let changed = self.ai_change_policy(|policy| match tag {
            Some(tag) => {
                policy.tags.insert(tag.to_string(), limit);
            }
            None => policy.default = limit,
        });
        if changed {
            self.ai_keep_cursor_on(under_cursor);
            let row = tag.unwrap_or(crate::messages::ai::ROW_ALL_OTHER_HOSTS);
            log::debug!(
                "[purple] MCP policy: {row} {} -> {}",
                before.as_str(),
                limit.as_str()
            );
            self.notify(crate::messages::ai::limit_changed(
                row,
                before.label(),
                limit.label(),
            ));
        }
    }

    /// Every tag in the config that has no limit yet, sorted.
    pub fn ai_addable_tags(&self) -> Vec<String> {
        let mut tags: Vec<String> = self
            .ai_host_tags()
            .into_iter()
            .flat_map(|tags| tags.certain.into_iter().chain(tags.possible))
            .filter(|tag| !self.ai.policy.tags.contains_key(tag))
            .collect();
        tags.sort();
        tags.dedup();
        tags
    }

    /// Opens the tag picker. With no tag left to add it says so and opens
    /// nothing.
    pub fn ai_open_tag_picker(&mut self) {
        let choices = self.ai_addable_tags();
        if choices.is_empty() {
            self.notify_warning(crate::messages::ai::NO_TAGS_TO_ADD);
            return;
        }
        self.ai.tag_choices = choices;
        self.ai.picker_state.select(Some(0));
        self.set_screen(crate::app::Screen::AiTagPicker);
    }

    /// Gives a tag the limit new tags start on and moves the cursor to it.
    pub fn ai_add_tag(&mut self, tag: &str) {
        const NEW_TAG_LIMIT: Limit = Limit::AskAlways;
        // A tag that got a limit elsewhere in the meantime keeps it.
        let added = self.ai_change_policy(|policy| {
            policy.tags.entry(tag.to_string()).or_insert(NEW_TAG_LIMIT);
        });
        if !added {
            return;
        }
        log::debug!("[purple] MCP policy: tag {tag} added");
        self.ai.limits_query = None;
        let index = self
            .ai_limit_rows()
            .iter()
            .position(|row| row.tag.as_deref() == Some(tag));
        self.ai.list_state.select(index.or(Some(0)));
        let limit = self
            .ai
            .policy
            .tags
            .get(tag)
            .copied()
            .unwrap_or(NEW_TAG_LIMIT);
        self.notify(crate::messages::ai::tag_added(tag, limit.label()));
    }

    /// Asks before removing the tag under the cursor. The default row stays.
    pub fn ai_request_remove(&mut self) {
        match self.ai_selected_row().map(|row| row.tag) {
            Some(Some(tag)) => self.ai.pending_remove = Some(tag),
            Some(None) => self.notify_warning(crate::messages::ai::DEFAULT_ROW_STAYS),
            None => {}
        }
    }

    /// Answers the removal that waits. `false` keeps the tag.
    pub fn ai_answer_remove(&mut self, remove: bool) {
        let Some(tag) = self.ai.pending_remove.take() else {
            return;
        };
        if !remove {
            return;
        }
        let removed = self.ai_change_policy(|policy| {
            policy.tags.remove(&tag);
        });
        if removed {
            log::debug!("[purple] MCP policy: tag {tag} removed");
            let last = self.ai_limit_rows().len().saturating_sub(1);
            let cursor = self.ai.list_state.selected().unwrap_or(0).min(last);
            self.ai.list_state.select(Some(cursor));
            self.notify(crate::messages::ai::tag_removed(&tag));
        }
    }
}

#[cfg(test)]
#[path = "ai_state_tests.rs"]
mod tests;
