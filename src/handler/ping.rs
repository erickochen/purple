use std::sync::mpsc;

use super::ctx::Notify;
use crate::app::{App, HostState, PingState, StatusCenter};
use crate::event::AppEvent;
use crate::ping;

/// The slice of App the ping handlers touch: the per-host ping state, the host
/// list (read-only, for the ProxyJump bastion lookup) and the status center
/// (for the "pinging…" and "ping skipped" toasts). The currently selected
/// host is resolved in the thin wrapper while it still holds `&App`, because
/// `App::selected_host` reads search, ui and hosts together; the slice never
/// reaches into search, ui or any other domain.
struct PingCtx<'a> {
    ping: &'a mut PingState,
    hosts: &'a HostState,
    status: &'a mut StatusCenter,
}

impl Notify for PingCtx<'_> {
    fn status_mut(&mut self) -> &mut StatusCenter {
        self.status
    }
}

/// Re-ping the selected host in the background when its last result is older
/// than `STALE_REFRESH_AFTER` (or never recorded). No toast, just sets the
/// status to `Checking` and schedules a single-host TCP probe. Skips when
/// `auto_ping` is off so the user's "no network noise" intent is respected.
pub(crate) fn refresh_selected_if_stale(app: &mut App, events_tx: &mpsc::Sender<AppEvent>) {
    // The demo runs without a network, so it never probes.
    if app.demo_mode {
        return;
    }
    if !app.ping.auto_ping() {
        return;
    }
    let Some(host) = app.selected_host().cloned() else {
        return;
    };
    refresh_host(app, &host, events_tx);
}

/// Check the host the form just saved, the same way selecting it would. A
/// host whose address changed has no result left, so it is checked at once.
pub(crate) fn drain_queued_ping_refresh(app: &mut App, events_tx: &mpsc::Sender<AppEvent>) {
    let Some(alias) = app.ping.take_queued_refresh() else {
        return;
    };
    if !app.ping.auto_ping() {
        log::debug!("[purple] saved-host refresh: {alias} skipped, auto-ping is off");
        return;
    }
    let Some(host) = app
        .hosts_state
        .list()
        .iter()
        .find(|h| h.alias == alias)
        .cloned()
    else {
        log::debug!("[purple] saved-host refresh: {alias} is not a host in the list");
        return;
    };
    refresh_host(app, &host, events_tx);
}

fn refresh_host(
    app: &mut App,
    host: &crate::ssh_config::model::HostEntry,
    events_tx: &mpsc::Sender<AppEvent>,
) {
    let mut ctx = PingCtx {
        ping: &mut app.ping,
        hosts: &app.hosts_state,
        status: &mut app.status_center,
    };
    refresh_stale(&mut ctx, host, events_tx);
}

fn refresh_stale(
    ctx: &mut PingCtx,
    host: &crate::ssh_config::model::HostEntry,
    events_tx: &mpsc::Sender<AppEvent>,
) {
    let alias = host.alias.clone();
    if !ctx.ping.is_stale(&alias) {
        return;
    }
    let (ping_alias, target) = match crate::app::probe_route(host, ctx.hosts.list()) {
        crate::app::ProbeRoute::Proxied => {
            // Reached through a helper process or a jump host a ping cannot check.
            log::debug!("[purple] stale-refresh: {alias} has no address to probe, marked proxied");
            ctx.ping
                .insert_status(alias, crate::app::PingStatus::Skipped);
            return;
        }
        crate::app::ProbeRoute::Own(target) if target.hostname.is_empty() => return,
        crate::app::ProbeRoute::Own(target) => (alias, target),
        crate::app::ProbeRoute::Bastion {
            alias: bastion,
            target,
        } => (bastion, target),
    };
    let (hostname, port) = (target.hostname.clone(), target.port);
    if matches!(
        ctx.ping.status_of(&ping_alias),
        Some(crate::app::PingStatus::Checking)
    ) {
        return;
    }
    log::debug!(
        "[external] stale-refresh: marking {} Checking and probing {}:{}",
        ping_alias,
        hostname,
        port
    );
    ctx.ping.start_check(ping_alias.clone(), target);
    ping::ping_host(
        ping_alias,
        hostname,
        port,
        events_tx.clone(),
        ctx.ping.generation(),
    );
}

/// Ping the currently selected host (shared by 'p' key and Ctrl+P in search mode).
pub(super) fn ping_selected_host(
    app: &mut App,
    events_tx: &mpsc::Sender<AppEvent>,
    show_hint: bool,
) {
    let Some((alias, target)) = mark_selected_for_ping(app, show_hint) else {
        return;
    };
    ping::ping_host(
        alias,
        target.hostname,
        target.port,
        events_tx.clone(),
        app.ping.generation(),
    );
}

/// Mark the selected host as being checked and return the probe to send:
/// the alias the answer comes back under and the address. None when the host
/// has nothing to probe.
pub(super) fn mark_selected_for_ping(
    app: &mut App,
    show_hint: bool,
) -> Option<(String, crate::app::ProbeTarget)> {
    let host = app.selected_host().cloned()?;
    let mut ctx = PingCtx {
        ping: &mut app.ping,
        hosts: &app.hosts_state,
        status: &mut app.status_center,
    };
    mark_for_ping(&mut ctx, &host, show_hint)
}

fn mark_for_ping(
    ctx: &mut PingCtx,
    host: &crate::ssh_config::model::HostEntry,
    show_hint: bool,
) -> Option<(String, crate::app::ProbeTarget)> {
    let alias = host.alias.clone();
    // A ProxyJump host is checked through its bastion. The result reaches
    // every host behind that bastion when it arrives.
    let (ping_alias, target) = match crate::app::probe_route(host, ctx.hosts.list()) {
        crate::app::ProbeRoute::Proxied => {
            log::debug!("[purple] ping skipped for {alias}: no address to probe, marked proxied");
            ctx.ping
                .insert_status(alias.clone(), crate::app::PingStatus::Skipped);
            if host.has_proxy_command {
                ctx.notify(crate::messages::ping_skipped_proxied(&alias));
            } else {
                ctx.notify(crate::messages::ping_skipped_jump(&alias));
            }
            return None;
        }
        crate::app::ProbeRoute::Own(target) => (alias, target),
        crate::app::ProbeRoute::Bastion {
            alias: bastion,
            target,
        } => {
            ctx.ping.start_check(alias, target.clone());
            (bastion, target)
        }
    };
    ctx.ping.start_check(ping_alias.clone(), target.clone());
    if show_hint && !ctx.ping.has_pinged() {
        ctx.notify(crate::messages::pinging_host(&ping_alias, true));
        ctx.ping.set_has_pinged(true);
    } else {
        ctx.notify(crate::messages::pinging_host(&ping_alias, false));
    }
    Some((ping_alias, target))
}
