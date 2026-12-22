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

/// The address a ping of `host` checks. A ProxyJump host is checked through
/// its bastion and gets the bastion's address. It gets None when that bastion
/// is not in `hosts`. A ProxyCommand host has nothing to check and gets None.
pub fn probe_target(host: &HostEntry, hosts: &[HostEntry]) -> Option<ProbeTarget> {
    probe_target_with(host, |alias| hosts.iter().find(|h| h.alias == alias))
}

fn probe_target_with<'a>(
    host: &HostEntry,
    find: impl FnOnce(&str) -> Option<&'a HostEntry>,
) -> Option<ProbeTarget> {
    if host.has_proxy_command {
        return None;
    }
    if host.proxy_jump.is_empty() {
        return Some(ProbeTarget::new(host.hostname.as_str(), host.port));
    }
    find(&host.proxy_jump).map(|b| ProbeTarget::new(b.hostname.as_str(), b.port))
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

    /// Drop each status whose host now has another address than the one it
    /// was checked against, so an old result never shows for a changed host.
    /// A host other hosts jump through is also checked on its own address
    /// for them, whatever its own route, so that address counts too. A
    /// proxied mark goes once the host has no ProxyCommand and no ProxyJump.
    /// A ProxyJump host keeps it until its bastion answers.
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
        // A ProxyCommand host is never checked through its ProxyJump.
        let bastions: std::collections::HashSet<&str> = hosts
            .iter()
            .filter(|h| !h.proxy_jump.is_empty() && !h.has_proxy_command)
            .map(|h| h.proxy_jump.as_str())
            .collect();
        let mut moved: Vec<String> = self
            .targets
            .iter()
            .filter(|(alias, target)| {
                let Some(h) = by_alias.get(alias.as_str()) else {
                    return true;
                };
                let own = || h.hostname == target.hostname && h.port == target.port;
                let routed = probe_target_with(h, |a| by_alias.get(a).copied());
                let still_valid = routed.as_ref() == Some(*target)
                    || (bastions.contains(alias.as_str()) && own());
                !still_valid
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
                        .is_some_and(|h| !h.has_proxy_command && h.proxy_jump.is_empty())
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

/// Propagate a ping result to all hosts that use the given alias as ProxyJump
/// bastion, except the ones in `waiting`.
pub fn propagate_ping_to_dependents(
    hosts: &[HostEntry],
    ping_status: &mut HashMap<String, PingStatus>,
    bastion_alias: &str,
    status: &PingStatus,
    waiting: &HashSet<String>,
) {
    for h in hosts {
        if h.proxy_jump == bastion_alias && !waiting.contains(&h.alias) {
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
    fn forget_moved_keeps_the_direct_result_of_a_proxied_bastion() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        checked(&mut state, "web", "1.1.1.1", 22);
        let bastion = HostEntry {
            has_proxy_command: true,
            ..host("bastion", "1.1.1.1", 22)
        };
        let dropped = state.forget_moved(&[bastion, behind("web", "bastion")]);
        assert!(dropped.is_empty());
    }

    #[test]
    fn forget_moved_keeps_the_direct_result_of_a_bastion_behind_a_bastion() {
        let mut state = PingState::default();
        checked(&mut state, "bastion", "1.1.1.1", 22);
        let bastion = HostEntry {
            hostname: "1.1.1.1".into(),
            ..behind("bastion", "gateway")
        };
        let hosts = vec![
            host("gateway", "9.9.9.9", 22),
            bastion,
            behind("web", "bastion"),
        ];
        assert!(state.forget_moved(&hosts).is_empty());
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
