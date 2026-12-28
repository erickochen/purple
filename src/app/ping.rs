use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use crate::ssh_config::model::HostEntry;

/// Re-ping a focused host whose last result is older than this.
pub const STALE_REFRESH_AFTER: Duration = Duration::from_secs(120);

/// The address a ping checks: a host's own, or its ProxyJump bastion's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProbeTarget {
    pub hostname: String,
    pub port: u16,
}

impl ProbeTarget {
    pub fn new(hostname: impl Into<String>, port: u16) -> Self {
        Self {
            hostname: hostname.into(),
            port,
        }
    }
}

/// The scheme that opens a ProxyJump hop written as a URI.
const SSH_URI_SCHEME: &str = "ssh://";

/// The ProxyJump value that means the host has no jump host.
const NO_JUMP_HOST: &str = "none";

/// True when `host` connects through a jump host.
pub fn has_jump_host(host: &HostEntry) -> bool {
    let value = host.proxy_jump.trim();
    !value.is_empty() && !value.eq_ignore_ascii_case(NO_JUMP_HOST)
}

/// The host and port of the first ProxyJump hop, the one ssh connects to
/// directly. A hop is `[user@]host[:port]` or an `ssh://` URI.
fn first_jump_hop(proxy_jump: &str) -> Option<(&str, Option<u16>)> {
    if proxy_jump.trim().eq_ignore_ascii_case(NO_JUMP_HOST) {
        return None;
    }
    let hop = proxy_jump.split(',').next()?.trim();
    let hop = match hop.strip_prefix(SSH_URI_SCHEME) {
        Some(rest) => rest.split('/').next().unwrap_or(rest),
        None => hop,
    };
    let hop = hop.rsplit_once('@').map_or(hop, |(_, host)| host);
    let (host, port) = match hop.strip_prefix('[') {
        Some(bracketed) => {
            let (host, rest) = bracketed.split_once(']')?;
            (host, rest.strip_prefix(':'))
        }
        None => match hop.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (hop, None),
        },
    };
    let port = match port {
        Some(port) => Some(port.parse().ok()?),
        None => None,
    };
    (!host.is_empty()).then_some((host, port))
}

/// True when `host` takes the ping result of `bastion`: both are checked, the
/// first hop names `bastion` and no other port than the one it is checked on.
pub fn shares_ping_of(host: &HostEntry, bastion: &HostEntry) -> bool {
    let checked = !host.has_proxy_command
        && !bastion.has_proxy_command
        && !bastion.hostname.is_empty()
        && !has_jump_host(bastion);
    checked
        && first_jump_hop(&host.proxy_jump).is_some_and(|(name, port)| {
            name == bastion.alias && port.is_none_or(|port| port == bastion.port)
        })
}

/// What a ping of a host checks.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeRoute {
    /// An address checked for this host alone: its own, or its bastion's on
    /// the port the hop names.
    Own(ProbeTarget),
    /// The address of the bastion named `alias`, whose result the host shares.
    Bastion { alias: String, target: ProbeTarget },
    /// Nothing: the host is only reached through something a ping cannot check.
    Proxied,
}

impl ProbeRoute {
    pub fn target(&self) -> Option<&ProbeTarget> {
        match self {
            Self::Own(target) | Self::Bastion { target, .. } => Some(target),
            Self::Proxied => None,
        }
    }
}

/// What a ping of `host` checks, shared by every way a ping starts. A ProxyJump
/// host is checked through its first hop when that hop is a host in `hosts`
/// that is reached directly.
pub fn probe_route(host: &HostEntry, hosts: &[HostEntry]) -> ProbeRoute {
    probe_route_with(host, |alias| hosts.iter().find(|h| h.alias == alias))
}

/// The address a ping of `host` checks, or None when the host is proxied.
pub fn probe_target(host: &HostEntry, hosts: &[HostEntry]) -> Option<ProbeTarget> {
    probe_route(host, hosts).target().cloned()
}

fn probe_route_with<'a>(
    host: &HostEntry,
    find: impl FnOnce(&str) -> Option<&'a HostEntry>,
) -> ProbeRoute {
    if host.has_proxy_command {
        return ProbeRoute::Proxied;
    }
    if !has_jump_host(host) {
        return ProbeRoute::Own(ProbeTarget::new(host.hostname.as_str(), host.port));
    }
    let Some((name, hop_port)) = first_jump_hop(&host.proxy_jump) else {
        return ProbeRoute::Proxied;
    };
    match find(name) {
        Some(b) if !b.hostname.is_empty() && !has_jump_host(b) && !b.has_proxy_command => {
            match hop_port {
                Some(port) if port != b.port => {
                    ProbeRoute::Own(ProbeTarget::new(b.hostname.as_str(), port))
                }
                _ => ProbeRoute::Bastion {
                    alias: b.alias.clone(),
                    target: ProbeTarget::new(b.hostname.as_str(), b.port),
                },
            }
        }
        _ => ProbeRoute::Proxied,
    }
}

/// Ping/health-check state for all hosts.
pub struct PingState {
    pub(in crate::app) status: HashMap<String, PingStatus>,
    pub(in crate::app) last_checked: HashMap<String, Instant>,
    /// The address each status is checked against. A status without one,
    /// such as demo data or a proxied host, is kept when the config changes.
    pub(in crate::app) targets: HashMap<String, ProbeTarget>,
    /// A host saved in the form, waiting to be checked by the main loop.
    pub(in crate::app) queued_refresh: Option<String>,
    pub(in crate::app) has_pinged: bool,
    pub(in crate::app) generation: u64,
    pub(in crate::app) slow_threshold_ms: u16,
    pub(in crate::app) auto_ping: bool,
    pub(in crate::app) filter_down_only: bool,
    pub(in crate::app) checked_at: Option<Instant>,
}

impl Default for PingState {
    fn default() -> Self {
        Self {
            status: HashMap::new(),
            last_checked: HashMap::new(),
            targets: HashMap::new(),
            queued_refresh: None,
            has_pinged: false,
            generation: 0,
            slow_threshold_ms: 500,
            auto_ping: false,
            filter_down_only: false,
            checked_at: None,
        }
    }
}

impl PingState {
    pub fn status_map(&self) -> &HashMap<String, PingStatus> {
        &self.status
    }

    pub fn status_map_mut(&mut self) -> &mut HashMap<String, PingStatus> {
        &mut self.status
    }

    pub fn status_of(&self, alias: &str) -> Option<&PingStatus> {
        self.status.get(alias)
    }

    pub fn status_contains(&self, alias: &str) -> bool {
        self.status.contains_key(alias)
    }

    pub fn status_len(&self) -> usize {
        self.status.len()
    }

    pub fn status_is_empty(&self) -> bool {
        self.status.is_empty()
    }

    pub fn insert_status(&mut self, alias: String, status: PingStatus) {
        self.status.insert(alias, status);
    }

    pub fn remove_status(&mut self, alias: &str) {
        self.status.remove(alias);
        self.targets.remove(alias);
    }

    /// Mark `alias` as being checked against `target`.
    pub fn start_check(&mut self, alias: String, target: ProbeTarget) {
        self.targets.insert(alias.clone(), target);
        self.status.insert(alias, PingStatus::Checking);
    }

    /// True when a result for `alias` measured the address its status is
    /// checked against. A result for an older address does not count.
    pub fn expects(&self, alias: &str, target: &ProbeTarget) -> bool {
        self.targets.get(alias) == Some(target)
    }

    pub fn record_target(&mut self, alias: String, target: ProbeTarget) {
        self.targets.insert(alias, target);
    }

    pub fn target_of(&self, alias: &str) -> Option<&ProbeTarget> {
        self.targets.get(alias)
    }

    pub fn queue_refresh(&mut self, alias: String) {
        self.queued_refresh = Some(alias);
    }

    pub fn take_queued_refresh(&mut self) -> Option<String> {
        self.queued_refresh.take()
    }

    /// Mark every host for a check of all hosts and return the probes to
    /// send as `(alias, hostname, port)`. A host that shares the result of
    /// its bastion waits for it. A host with nothing to check is proxied.
    pub fn start_all(&mut self, hosts: &[HostEntry]) -> Vec<(String, String, u16)> {
        let mut probes: Vec<(String, String, u16)> = Vec::new();
        let mut proxied = 0usize;
        for h in hosts {
            match probe_route(h, hosts) {
                ProbeRoute::Own(target) if target.hostname.is_empty() => {}
                ProbeRoute::Own(target) => {
                    probes.push((h.alias.clone(), target.hostname.clone(), target.port));
                    self.start_check(h.alias.clone(), target);
                }
                ProbeRoute::Bastion { target, .. } => self.start_check(h.alias.clone(), target),
                ProbeRoute::Proxied => {
                    self.insert_status(h.alias.clone(), PingStatus::Skipped);
                    proxied += 1;
                }
            }
        }
        log::debug!(
            "[purple] check of all hosts: {} probe(s), {proxied} host(s) marked proxied",
            probes.len()
        );
        probes
    }

    /// Drop each status whose host is now checked against another address
    /// than the one it was checked against, or is not checked at all. A
    /// proxied mark goes once the host has an address of its own to check.
    /// Returns the aliases that were dropped.
    pub fn forget_moved(&mut self, hosts: &[HostEntry]) -> Vec<String> {
        let any_skipped = self.status.values().any(|s| *s == PingStatus::Skipped);
        if self.targets.is_empty() && !any_skipped {
            return Vec::new();
        }
        // The first block for an alias wins, the same way ssh reads it.
        let mut by_alias: HashMap<&str, &HostEntry> = HashMap::with_capacity(hosts.len());
        for h in hosts {
            by_alias.entry(h.alias.as_str()).or_insert(h);
        }
        let route = |h: &HostEntry| probe_route_with(h, |a| by_alias.get(a).copied());
        let mut moved: Vec<String> = self
            .targets
            .iter()
            .filter(|(alias, target)| {
                by_alias
                    .get(alias.as_str())
                    .is_none_or(|h| route(h).target() != Some(*target))
            })
            .map(|(alias, _)| alias.clone())
            .collect();
        moved.extend(
            self.status
                .iter()
                .filter(|(_, s)| **s == PingStatus::Skipped)
                .filter(|(alias, _)| {
                    by_alias
                        .get(alias.as_str())
                        .is_some_and(|h| matches!(route(h), ProbeRoute::Own(_)))
                })
                .map(|(alias, _)| alias.clone()),
        );
        moved.sort();
        moved.dedup();
        for alias in &moved {
            self.status.remove(alias);
            self.last_checked.remove(alias);
            self.targets.remove(alias);
        }
        if !moved.is_empty() {
            log::debug!(
                "[purple] reload_hosts: dropped {} ping result(s) that do not fit the host config: {}",
                moved.len(),
                moved.join(", ")
            );
        }
        moved
    }

    pub fn last_checked(&self) -> &HashMap<String, Instant> {
        &self.last_checked
    }

    pub fn last_checked_at(&self, alias: &str) -> Option<&Instant> {
        self.last_checked.get(alias)
    }

    pub fn record_check(&mut self, alias: String, at: Instant) {
        self.last_checked.insert(alias, at);
    }

    pub fn has_pinged(&self) -> bool {
        self.has_pinged
    }

    pub fn set_has_pinged(&mut self, value: bool) {
        self.has_pinged = value;
    }

    pub fn generation(&self) -> u64 {
        self.generation
    }

    pub fn set_generation(&mut self, value: u64) {
        self.generation = value;
    }

    pub fn slow_threshold_ms(&self) -> u16 {
        self.slow_threshold_ms
    }

    pub fn set_slow_threshold_ms(&mut self, value: u16) {
        self.slow_threshold_ms = value;
    }

    pub fn auto_ping(&self) -> bool {
        self.auto_ping
    }

    pub fn set_auto_ping(&mut self, value: bool) {
        self.auto_ping = value;
    }

    pub fn filter_down_only(&self) -> bool {
        self.filter_down_only
    }

    pub fn set_filter_down_only(&mut self, value: bool) {
        self.filter_down_only = value;
    }

    pub fn checked_at(&self) -> Option<Instant> {
        self.checked_at
    }

    pub fn set_checked_at(&mut self, value: Option<Instant>) {
        self.checked_at = value;
    }

    /// Construct with slow threshold + auto-ping loaded from preferences.
    pub fn from_preferences(paths: Option<&crate::runtime::env::Paths>) -> Self {
        Self {
            slow_threshold_ms: crate::preferences::load_slow_threshold(paths),
            auto_ping: crate::preferences::load_auto_ping(paths),
            ..Self::default()
        }
    }

    /// Clear all ping results and reset the dynamic filter/timestamp state.
    /// Preserves config (slow_threshold_ms, auto_ping) and `has_pinged`.
    /// Bumps `generation` so in-flight ping responses can be discarded.
    pub fn clear_results(&mut self) {
        self.status.clear();
        self.last_checked.clear();
        self.targets.clear();
        self.filter_down_only = false;
        self.checked_at = None;
        self.generation += 1;
    }

    /// True when no ping result exists for `alias`, or the result is older
    /// than `STALE_REFRESH_AFTER`. Used to decide whether selecting a host
    /// should trigger a background refresh.
    pub fn is_stale(&self, alias: &str) -> bool {
        match self.last_checked.get(alias) {
            Some(t) => t.elapsed() >= STALE_REFRESH_AFTER,
            None => !self.status.contains_key(alias),
        }
    }

    /// Drop `status` and `last_checked` entries whose alias is no longer
    /// in `valid_aliases`. Called from `App::reload_hosts` after the new
    /// host list lands so stale ping entries cannot outlive their host.
    pub fn prune_orphans(&mut self, valid_aliases: &std::collections::HashSet<&str>) {
        let pre_status = self.status.len();
        let pre_checked = self.last_checked.len();
        self.status
            .retain(|alias, _| valid_aliases.contains(alias.as_str()));
        self.last_checked
            .retain(|alias, _| valid_aliases.contains(alias.as_str()));
        self.targets
            .retain(|alias, _| valid_aliases.contains(alias.as_str()));
        let dropped = pre_status.saturating_sub(self.status.len())
            + pre_checked.saturating_sub(self.last_checked.len());
        if dropped > 0 {
            log::debug!(
                "[purple] reload_hosts: pruned {} orphan ping entrie(s); {} aliases remain",
                dropped,
                valid_aliases.len()
            );
        }
    }

    /// Move `status` and `last_checked` entries from `old` to `new`.
    /// Called from `App::migrate_alias_keyed_caches` before
    /// `reload_hosts`, whose prune step would otherwise drop entries
    /// still under the old alias. No-op when `old == new`.
    ///
    /// A check still running is dropped rather than moved: its answer comes
    /// back under the old alias, so the new alias would wait for it forever.
    pub fn migrate_alias(&mut self, old: &str, new: &str) {
        if old == new {
            return;
        }
        if self.status.get(old) == Some(&PingStatus::Checking) {
            self.remove_status(old);
            self.last_checked.remove(old);
            log::debug!("[purple] ping: running check of {old} dropped on rename to {new}");
            return;
        }
        if let Some(v) = self.status.remove(old) {
            self.status.insert(new.to_string(), v);
        }
        if let Some(v) = self.last_checked.remove(old) {
            self.last_checked.insert(new.to_string(), v);
        }
        if let Some(v) = self.targets.remove(old) {
            self.targets.insert(new.to_string(), v);
        }
    }
}

/// Ping status for a host.
#[derive(Debug, Clone, PartialEq)]
pub enum PingStatus {
    Checking,
    Reachable { rtt_ms: u32 },
    Slow { rtt_ms: u32 },
    Unreachable,
    Skipped,
}

/// Classify a ping result into a PingStatus based on RTT and threshold.
pub fn classify_ping(rtt_ms: Option<u32>, slow_threshold_ms: u16) -> PingStatus {
    match rtt_ms {
        Some(ms) if ms >= slow_threshold_ms as u32 => PingStatus::Slow { rtt_ms: ms },
        Some(ms) => PingStatus::Reachable { rtt_ms: ms },
        None => PingStatus::Unreachable,
    }
}

/// Propagate a ping result to all hosts that share the result of the bastion
/// named `bastion_alias`, except the ones in `waiting`.
pub fn propagate_ping_to_dependents(
    hosts: &[HostEntry],
    ping_status: &mut HashMap<String, PingStatus>,
    bastion_alias: &str,
    status: &PingStatus,
    waiting: &HashSet<String>,
) {
    let Some(bastion) = hosts.iter().find(|h| h.alias == bastion_alias) else {
        return;
    };
    for h in hosts {
        if shares_ping_of(h, bastion) && !waiting.contains(&h.alias) {
            ping_status.insert(h.alias.clone(), status.clone());
        }
    }
}

/// Sort key for ping status: unreachable first, slow, reachable, unchecked last.
pub fn ping_sort_key(status: Option<&PingStatus>) -> u8 {
    match status {
        Some(PingStatus::Unreachable) => 0,
        Some(PingStatus::Slow { .. }) => 1,
        Some(PingStatus::Reachable { .. }) => 2,
        Some(PingStatus::Checking) => 3,
        Some(PingStatus::Skipped) | None => 4,
    }
}

/// Status glyph for dual encoding (color + shape).
/// ● online, ▲ slow, ✖ down. Checking uses animated spinner via tick.
pub fn status_glyph(status: Option<&PingStatus>, tick: u64) -> &'static str {
    match status {
        Some(PingStatus::Reachable { .. }) => "\u{25CF}", // ●
        Some(PingStatus::Slow { .. }) => "\u{25B2}",      // ▲
        Some(PingStatus::Unreachable) => "\u{2716}",      // ✖
        Some(PingStatus::Checking) => {
            crate::animation::SPINNER_FRAMES
                [(tick as usize) % crate::animation::SPINNER_FRAMES.len()]
        }
        Some(PingStatus::Skipped) => "",
        None => "\u{25CB}", // ○
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_stale_when_no_status_and_no_timestamp() {
        let state = PingState::default();
        assert!(state.is_stale("web1"));
    }

    #[test]
    fn is_fresh_when_just_checked() {
        let mut state = PingState::default();
        state
            .status
            .insert("web1".into(), PingStatus::Reachable { rtt_ms: 5 });
        state.last_checked.insert("web1".into(), Instant::now());
        assert!(!state.is_stale("web1"));
    }

    #[test]
    fn is_stale_after_refresh_window() {
        let mut state = PingState::default();
        state
            .status
            .insert("web1".into(), PingStatus::Reachable { rtt_ms: 5 });
        let past = Instant::now() - STALE_REFRESH_AFTER - Duration::from_secs(1);
        state.last_checked.insert("web1".into(), past);
        assert!(state.is_stale("web1"));
    }

    #[test]
    fn is_not_stale_when_status_present_without_timestamp() {
        // Demo seeds `status` but the timestamp branch handles the freshness
        // decision. Without a timestamp and with a status, we treat the host
        // as fresh so demo mode does not get a refresh storm.
        let mut state = PingState::default();
        state
            .status
            .insert("web1".into(), PingStatus::Reachable { rtt_ms: 5 });
        assert!(!state.is_stale("web1"));
    }

    #[test]
    fn clear_results_empties_status_and_last_checked_and_resets_filter() {
        let mut state = PingState::default();
        state
            .status
            .insert("web1".into(), PingStatus::Reachable { rtt_ms: 5 });
        state.last_checked.insert("web1".into(), Instant::now());
        state.filter_down_only = true;
        state.checked_at = Some(Instant::now());

        state.clear_results();

        assert!(state.status.is_empty());
        assert!(state.last_checked.is_empty());
        assert!(!state.filter_down_only);
        assert!(state.checked_at.is_none());
    }

    #[test]
    fn clear_results_increments_generation() {
        let mut state = PingState {
            generation: 7,
            ..Default::default()
        };
        state.clear_results();
        assert_eq!(state.generation, 8);
    }

    #[test]
    fn clear_results_preserves_config_and_has_pinged() {
        let mut state = PingState {
            slow_threshold_ms: 750,
            auto_ping: true,
            has_pinged: true,
            ..Default::default()
        };

        state.clear_results();

        assert_eq!(state.slow_threshold_ms, 750);
        assert!(state.auto_ping);
        assert!(state.has_pinged);
    }

    #[test]
    fn clear_results_is_idempotent_on_empty_state() {
        let mut state = PingState::default();
        state.clear_results();
        state.clear_results();
        assert!(state.status.is_empty());
        assert!(state.last_checked.is_empty());
        assert!(!state.filter_down_only);
        assert!(state.checked_at.is_none());
        assert_eq!(state.generation, 2);
    }

    #[test]
    fn prune_orphans_drops_only_unknown_aliases() {
        let mut s = PingState::default();
        s.status
            .insert("keep".to_string(), PingStatus::Reachable { rtt_ms: 12 });
        s.status.insert("drop".to_string(), PingStatus::Unreachable);
        s.last_checked.insert("keep".to_string(), Instant::now());
        s.last_checked.insert("drop".to_string(), Instant::now());

        let valid: std::collections::HashSet<&str> = ["keep"].into_iter().collect();
        s.prune_orphans(&valid);

        assert!(s.status.contains_key("keep"));
        assert!(!s.status.contains_key("drop"));
        assert!(s.last_checked.contains_key("keep"));
        assert!(!s.last_checked.contains_key("drop"));
    }

    fn host(alias: &str, hostname: &str, port: u16) -> HostEntry {
        HostEntry {
            alias: alias.to_string(),
            hostname: hostname.to_string(),
            port,
            ..HostEntry::default()
        }
    }

    fn behind(alias: &str, bastion: &str) -> HostEntry {
        HostEntry {
            proxy_jump: bastion.to_string(),
            ..host(alias, "10.0.0.9", 22)
        }
    }

    /// A finished result for `alias`, checked against `hostname:port`.
    fn checked(state: &mut PingState, alias: &str, hostname: &str, port: u16) {
        state.start_check(alias.to_string(), ProbeTarget::new(hostname, port));
        state
            .status
            .insert(alias.to_string(), PingStatus::Unreachable);
        state.last_checked.insert(alias.to_string(), Instant::now());
    }

    #[test]
    fn probe_target_of_a_plain_host_is_its_own_address() {
        let web = host("web", "10.0.0.1", 2222);
        assert_eq!(
            probe_target(&web, std::slice::from_ref(&web)),
            Some(ProbeTarget::new("10.0.0.1", 2222))
        );
    }

    #[test]
    fn probe_target_of_a_proxyjump_host_is_its_bastion_address() {
        let hosts = vec![host("bastion", "1.1.1.1", 2200), behind("web", "bastion")];
        assert_eq!(
            probe_target(&hosts[1], &hosts),
            Some(ProbeTarget::new("1.1.1.1", 2200))
        );
    }

    #[test]
    fn probe_target_is_none_without_its_bastion_or_with_a_proxycommand() {
        let orphan = behind("web", "ghost");
        assert_eq!(probe_target(&orphan, std::slice::from_ref(&orphan)), None);
        let proxied = HostEntry {
            has_proxy_command: true,
            ..host("tp", "node1", 3022)
        };
        assert_eq!(probe_target(&proxied, std::slice::from_ref(&proxied)), None);
    }

    #[test]
    fn first_jump_hop_reads_host_and_port_of_the_first_hop() {
        for (value, hop) in [
            ("gw", Some(("gw", None))),
            ("user@gw", Some(("gw", None))),
            ("gw:2222", Some(("gw", Some(2222)))),
            ("user@gw:2222", Some(("gw", Some(2222)))),
            ("a,b:2222", Some(("a", None))),
            (" a , b", Some(("a", None))),
            ("ssh://user@gw:2222", Some(("gw", Some(2222)))),
            ("ssh://gw/", Some(("gw", None))),
            ("[::1]", Some(("::1", None))),
            ("user@[fe80::1]:2222", Some(("fe80::1", Some(2222)))),
            ("ssh://user@[fe80::1]:2222", Some(("fe80::1", Some(2222)))),
            ("[::1", None),
            ("gw:ssh", None),
            ("gw:70000", None),
            ("user@", None),
            (",b", None),
            ("", None),
            ("none", None),
            ("NONE", None),
            ("none,b", Some(("none", None))),
        ] {
            assert_eq!(first_jump_hop(value), hop, "ProxyJump {value:?}");
        }
    }

    #[test]
    fn probe_route_names_the_bastion_a_proxyjump_host_is_checked_through() {
        let hosts = vec![host("gw", "1.1.1.1", 2200), behind("web", "ops@gw:2200,b")];
        assert_eq!(
            probe_route(&hosts[1], &hosts),
            ProbeRoute::Bastion {
                alias: "gw".to_string(),
                target: ProbeTarget::new("1.1.1.1", 2200),
            }
        );
        assert_eq!(
            probe_route(&hosts[0], &hosts),
            ProbeRoute::Own(ProbeTarget::new("1.1.1.1", 2200))
        );
    }

    #[test]
    fn probe_route_is_proxied_when_the_first_hop_cannot_be_checked() {
        let hosts = vec![
            host("outer", "1.1.1.1", 22),
            behind("inner", "outer"),
            HostEntry {
                has_proxy_command: true,
                ..host("helper", "2.2.2.2", 22)
            },
            host("nameless", "", 22),
        ];
        for value in [
            "inner",
            "helper",
            "nameless",
            "gateway.example",
            "ops@gateway.example:2222",
            "inner,outer",
            "web",
        ] {
            let web = behind("web", value);
            let mut all = hosts.clone();
            all.push(web.clone());
            assert_eq!(
                probe_route(&web, &all),
                ProbeRoute::Proxied,
                "ProxyJump {value}"
            );
        }
    }

    #[test]
    fn probe_route_gives_a_hop_on_another_port_its_own_probe() {
        let gw = host("gw", "1.1.1.1", 22);
        let v6 = host("fe80::1", "2.2.2.2", 22);
        let hosts = vec![gw, v6];
        for value in ["gw:2222", "ops@gw:2222,b", "ssh://ops@gw:2222"] {
            assert_eq!(
                probe_route(&behind("web", value), &hosts),
                ProbeRoute::Own(ProbeTarget::new("1.1.1.1", 2222)),
                "ProxyJump {value}"
            );
        }
        assert_eq!(
            probe_route(&behind("web", "[fe80::1]:2222"), &hosts),
            ProbeRoute::Own(ProbeTarget::new("2.2.2.2", 2222))
        );
        for value in ["gw", "gw:22", "ops@gw:22"] {
            assert_eq!(
                probe_route(&behind("web", value), &hosts),
                ProbeRoute::Bastion {
                    alias: "gw".to_string(),
                    target: ProbeTarget::new("1.1.1.1", 22),
                },
                "ProxyJump {value}"
            );
        }
        assert_eq!(
            probe_route(&behind("web", "gw:ssh"), &hosts),
            ProbeRoute::Proxied
        );
    }

    #[test]
    fn probe_route_reads_none_as_no_jump_host() {
        let hosts = vec![host("none", "1.1.1.1", 22)];
        for value in ["none", "None", "NONE", " none "] {
            assert_eq!(
                probe_route(&behind("db", value), &hosts),
                ProbeRoute::Own(ProbeTarget::new("10.0.0.9", 22)),
                "ProxyJump {value:?}"
            );
        }
    }

    #[test]
    fn forget_moved_drops_the_result_of_a_bastion_that_became_proxied() {
        let mut state = PingState::default();
        checked(&mut state, "gw", "1.1.1.1", 22);
        let gw = HostEntry {
            hostname: "1.1.1.1".into(),
            ..behind("gw", "gateway")
        };
        let hosts = vec![host("gateway", "9.9.9.9", 22), gw, behind("web", "gw")];
        assert_eq!(state.forget_moved(&hosts), vec!["gw".to_string()]);
    }

    #[test]
    fn shares_ping_of_reads_the_first_hop_and_its_port() {
        let gw = host("gw", "1.1.1.1", 22);
        assert!(shares_ping_of(&behind("web", "ops@gw,b"), &gw));
        assert!(shares_ping_of(&behind("web", "gw:22"), &gw));
        assert!(!shares_ping_of(&behind("web", "gw:2222"), &gw));
        assert!(!shares_ping_of(&behind("web", "b,gw"), &gw));
        assert!(!shares_ping_of(&host("web", "10.0.0.9", 22), &gw));
        let none = host("none", "1.1.1.1", 22);
        assert!(!shares_ping_of(&behind("web", "None"), &none));
    }

    #[test]
    fn has_jump_host_is_false_for_an_empty_value_and_for_none() {
        assert!(has_jump_host(&behind("web", "gw")));
        assert!(!has_jump_host(&behind("web", "NONE")));
        assert!(!has_jump_host(&host("web", "10.0.0.9", 22)));
    }

    #[test]
    fn probe_target_reads_the_first_hop_of_a_proxyjump_value() {
        let gw = host("gw", "1.1.1.1", 2200);
        let v6 = host("fe80::1", "2.2.2.2", 22);
        let hosts = vec![gw, v6, host("b", "3.3.3.3", 22)];
        let via_gw = Some(ProbeTarget::new("1.1.1.1", 2200));
        for value in [
            "gw",
            "user@gw",
            "gw:2200",
            "user@gw:2200",
            "gw,b",
            " user@gw:2200 , b",
            "ssh://user@gw:2200",
            "ssh://gw",
        ] {
            let web = behind("web", value);
            assert_eq!(probe_target(&web, &hosts), via_gw, "ProxyJump {value}");
        }
        let web = behind("web", "user@[fe80::1]:22");
        assert_eq!(
            probe_target(&web, &hosts),
            Some(ProbeTarget::new("2.2.2.2", 22))
        );
    }

    #[test]
    fn probe_target_is_none_behind_a_bastion_that_jumps_itself() {
        let hosts = vec![
            host("outer", "1.1.1.1", 22),
            behind("inner", "outer"),
            behind("web", "inner"),
        ];
        assert_eq!(probe_target(&hosts[2], &hosts), None);
        assert_eq!(
            probe_target(&hosts[1], &hosts),
            Some(ProbeTarget::new("1.1.1.1", 22))
        );
    }

    #[test]
    fn start_all_marks_every_host_by_its_route_and_returns_the_probes() {
        let hosts = vec![
            host("gw", "1.1.1.1", 22),
            host("plain", "2.2.2.2", 2200),
            behind("shared", "ops@gw"),
            behind("ported", "gw:2222"),
            behind("chained", "shared"),
            behind("direct", "None"),
            behind("ghost", "gateway.example"),
            HostEntry {
                has_proxy_command: true,
                ..host("helper", "3.3.3.3", 22)
            },
            host("nameless", "", 22),
        ];
        let mut state = PingState::default();
        let probes = state.start_all(&hosts);
        assert_eq!(
            probes,
            vec![
                ("gw".to_string(), "1.1.1.1".to_string(), 22),
                ("plain".to_string(), "2.2.2.2".to_string(), 2200),
                ("ported".to_string(), "1.1.1.1".to_string(), 2222),
                ("direct".to_string(), "10.0.0.9".to_string(), 22),
            ]
        );
        for alias in ["gw", "plain", "shared", "ported", "direct"] {
            assert_eq!(
                state.status_of(alias),
                Some(&PingStatus::Checking),
                "{alias}"
            );
        }
        assert_eq!(
            state.target_of("shared"),
            Some(&ProbeTarget::new("1.1.1.1", 22))
        );
        assert_eq!(
            state.target_of("ported"),
            Some(&ProbeTarget::new("1.1.1.1", 2222))
        );
        for alias in ["chained", "ghost", "helper"] {
            assert_eq!(
                state.status_of(alias),
                Some(&PingStatus::Skipped),
                "{alias}"
            );
        }
        assert!(state.status_of("nameless").is_none());
    }

    #[test]
    fn start_check_expects_only_the_address_it_was_started_for() {
        let mut state = PingState::default();
        state.start_check("web".into(), ProbeTarget::new("10.0.0.1", 2222));
        assert_eq!(state.status_of("web"), Some(&PingStatus::Checking));
        assert!(state.expects("web", &ProbeTarget::new("10.0.0.1", 2222)));
        assert!(!state.expects("web", &ProbeTarget::new("10.0.0.1", 22)));
        assert!(!state.expects("db", &ProbeTarget::new("10.0.0.1", 2222)));
    }

    #[test]
    fn forget_moved_drops_a_result_whose_port_changed() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        let dropped = state.forget_moved(&[host("web", "10.0.0.1", 2222)]);
        assert_eq!(dropped, vec!["web".to_string()]);
        assert!(state.status_of("web").is_none());
        assert!(state.last_checked_at("web").is_none());
        assert!(state.target_of("web").is_none());
    }

    #[test]
    fn forget_moved_drops_a_result_whose_hostname_changed() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        state.forget_moved(&[host("web", "10.0.0.2", 22)]);
        assert!(state.status_of("web").is_none());
    }

    #[test]
    fn forget_moved_drops_a_check_still_running_for_an_old_address() {
        let mut state = PingState::default();
        state.start_check("web".into(), ProbeTarget::new("10.0.0.1", 22));
        state.forget_moved(&[host("web", "10.0.0.1", 2222)]);
        assert!(state.status_of("web").is_none());
        assert!(!state.expects("web", &ProbeTarget::new("10.0.0.1", 22)));
    }

    #[test]
    fn forget_moved_keeps_a_result_whose_address_is_the_same() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        let dropped = state.forget_moved(&[host("web", "10.0.0.1", 22)]);
        assert!(dropped.is_empty());
        assert_eq!(state.status_of("web"), Some(&PingStatus::Unreachable));
        assert!(state.last_checked_at("web").is_some());
    }

    #[test]
    fn forget_moved_keeps_a_status_that_names_no_address() {
        let mut state = PingState::default();
        state
            .status
            .insert("web".into(), PingStatus::Reachable { rtt_ms: 5 });
        state.forget_moved(&[host("web", "10.0.0.2", 2222)]);
        assert!(state.status_of("web").is_some());
    }

    #[test]
    fn forget_moved_drops_the_dependents_of_a_moved_bastion() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        checked(&mut state, "web", "1.1.1.1", 22);
        let hosts = vec![host("bastion", "1.1.1.1", 2200), behind("web", "bastion")];
        let dropped = state.forget_moved(&hosts);
        assert_eq!(dropped, vec!["bastion".to_string(), "web".to_string()]);
    }

    #[test]
    fn forget_moved_drops_a_host_that_moved_to_another_bastion() {
        let mut state = PingState::default();
        checked(&mut state, "web", "1.1.1.1", 22);
        let hosts = vec![
            host("old-bastion", "1.1.1.1", 22),
            host("new-bastion", "2.2.2.2", 22),
            behind("web", "new-bastion"),
        ];
        state.forget_moved(&hosts);
        assert!(state.status_of("web").is_none());
    }

    #[test]
    fn forget_moved_drops_a_host_that_gained_a_proxycommand() {
        let mut state = PingState::default();
        checked(&mut state, "tp", "node1", 22);
        let proxied = HostEntry {
            has_proxy_command: true,
            ..host("tp", "node1", 22)
        };
        state.forget_moved(&[proxied]);
        assert!(state.status_of("tp").is_none());
    }

    #[test]
    fn forget_moved_drops_a_proxied_bastion_and_the_host_behind_it() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        checked(&mut state, "web", "1.1.1.1", 22);
        let bastion = HostEntry {
            has_proxy_command: true,
            ..host("bastion", "1.1.1.1", 22)
        };
        let dropped = state.forget_moved(&[bastion, behind("web", "bastion")]);
        assert_eq!(dropped, vec!["bastion".to_string(), "web".to_string()]);
    }

    #[test]
    fn forget_moved_keeps_a_result_checked_through_a_hop_with_user_and_port() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        checked(&mut state, "web", "1.1.1.1", 22);
        let hosts = vec![
            host("bastion", "1.1.1.1", 22),
            behind("web", "ops@bastion:22,inner"),
        ];
        assert!(state.forget_moved(&hosts).is_empty());
    }

    #[test]
    fn forget_moved_drops_a_shared_result_once_the_hop_names_another_port() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        checked(&mut state, "web", "1.1.1.1", 22);
        let hosts = vec![
            host("bastion", "1.1.1.1", 22),
            behind("web", "bastion:2222"),
        ];
        assert_eq!(state.forget_moved(&hosts), vec!["web".to_string()]);
    }

    #[test]
    fn forget_moved_drops_a_proxied_mark_once_the_host_jumps_through_none() {
        let mut state = PingState::default();
        state.insert_status("db".into(), PingStatus::Skipped);
        let dropped = state.forget_moved(&[behind("db", "none")]);
        assert_eq!(dropped, vec!["db".to_string()]);
    }

    #[test]
    fn forget_moved_drops_a_direct_result_once_the_host_jumps() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        let hosts = vec![
            host("bastion", "1.1.1.1", 22),
            HostEntry {
                hostname: "10.0.0.1".into(),
                ..behind("web", "bastion")
            },
        ];
        state.forget_moved(&hosts);
        assert!(state.status_of("web").is_none());
    }

    #[test]
    fn forget_moved_drops_a_proxied_host_once_nothing_jumps_through_it() {
        let mut state = PingState::default();
        checked(&mut state, "old-bastion", "1.1.1.1", 22);
        let proxied = HostEntry {
            has_proxy_command: true,
            ..host("old-bastion", "1.1.1.1", 22)
        };
        state.forget_moved(&[proxied]);
        assert!(state.status_of("old-bastion").is_none());
    }

    #[test]
    fn forget_moved_drops_a_proxied_mark_once_the_host_is_direct() {
        let mut state = PingState::default();
        state.insert_status("web".into(), PingStatus::Skipped);
        let dropped = state.forget_moved(&[host("web", "10.0.0.1", 22)]);
        assert_eq!(dropped, vec!["web".to_string()]);
    }

    #[test]
    fn forget_moved_drops_a_proxied_mark_with_a_matching_address_once_direct() {
        let mut state = PingState::default();
        state.start_check("web".into(), ProbeTarget::new("10.0.0.1", 22));
        state.insert_status("web".into(), PingStatus::Skipped);
        state.forget_moved(&[host("web", "10.0.0.1", 22)]);
        assert!(state.status_of("web").is_none());
        assert!(state.target_of("web").is_none());
    }

    #[test]
    fn forget_moved_keeps_the_proxied_mark_of_jump_hosts_until_the_bastion_answers() {
        let mut state = PingState::default();
        state.insert_status("b1".into(), PingStatus::Skipped);
        state.insert_status("web".into(), PingStatus::Skipped);
        state.insert_status("db".into(), PingStatus::Skipped);
        let hosts = vec![
            host("b2", "1.1.1.1", 22),
            HostEntry {
                hostname: "2.2.2.2".into(),
                ..behind("b1", "b2")
            },
            behind("web", "b1"),
            // A bastion without a HostName is never pinged.
            host("nameless", "", 22),
            behind("db", "nameless"),
        ];
        assert!(state.forget_moved(&hosts).is_empty());
    }

    #[test]
    fn forget_moved_keeps_a_proxied_mark_while_the_host_is_proxied() {
        let mut state = PingState::default();
        state.insert_status("tp".into(), PingStatus::Skipped);
        state.insert_status("web".into(), PingStatus::Skipped);
        let proxied = HostEntry {
            has_proxy_command: true,
            ..host("tp", "node1", 3022)
        };
        let dropped = state.forget_moved(&[proxied, behind("web", "ghost")]);
        assert!(dropped.is_empty());
    }

    #[test]
    fn forget_moved_keeps_a_direct_bastion_result_after_its_last_dependent_leaves() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        let hosts = vec![host("bastion", "1.1.1.1", 22), host("web", "10.0.0.1", 22)];
        assert!(state.forget_moved(&hosts).is_empty());
    }

    #[test]
    fn forget_moved_does_not_count_a_proxycommand_host_as_jumping() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        let bastion = HostEntry {
            hostname: "1.1.1.1".into(),
            ..behind("bastion", "gateway")
        };
        let proxied = HostEntry {
            has_proxy_command: true,
            ..behind("web", "bastion")
        };
        let hosts = vec![host("gateway", "9.9.9.9", 22), bastion, proxied];
        assert_eq!(state.forget_moved(&hosts), vec!["bastion".to_string()]);
    }

    #[test]
    fn forget_moved_reads_the_first_block_of_a_repeated_alias() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        state.forget_moved(&[host("web", "10.0.0.1", 22), host("web", "10.0.0.9", 22)]);
        assert!(state.status_of("web").is_some());
    }

    #[test]
    fn remove_status_forgets_the_checked_address() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        state.remove_status("web");
        assert!(state.target_of("web").is_none());
    }

    #[test]
    fn clear_results_forgets_checked_addresses() {
        let mut state = PingState::default();
        checked(&mut state, "web", "10.0.0.1", 22);
        state.clear_results();
        assert!(state.target_of("web").is_none());
    }

    #[test]
    fn prune_orphans_forgets_the_address_of_a_gone_host() {
        let mut state = PingState::default();
        checked(&mut state, "gone", "10.0.0.1", 22);
        state.prune_orphans(&std::collections::HashSet::new());
        assert!(state.target_of("gone").is_none());
    }

    #[test]
    fn migrate_alias_moves_the_checked_address() {
        let mut state = PingState::default();
        checked(&mut state, "old", "10.0.0.1", 22);
        state.migrate_alias("old", "new");
        assert!(state.target_of("old").is_none());
        assert_eq!(
            state.target_of("new"),
            Some(&ProbeTarget::new("10.0.0.1", 22))
        );
    }

    #[test]
    fn a_queued_refresh_is_taken_once() {
        let mut state = PingState::default();
        state.queue_refresh("web".into());
        assert_eq!(state.take_queued_refresh().as_deref(), Some("web"));
        assert!(state.take_queued_refresh().is_none());
    }

    #[test]
    fn migrate_alias_moves_status_and_last_checked() {
        let mut s = PingState::default();
        let now = Instant::now();
        s.status
            .insert("old".to_string(), PingStatus::Reachable { rtt_ms: 7 });
        s.last_checked.insert("old".to_string(), now);

        s.migrate_alias("old", "new");

        assert!(!s.status.contains_key("old"));
        assert!(!s.last_checked.contains_key("old"));
        assert!(matches!(
            s.status.get("new"),
            Some(PingStatus::Reachable { rtt_ms: 7 })
        ));
        assert_eq!(s.last_checked.get("new"), Some(&now));
    }
}
