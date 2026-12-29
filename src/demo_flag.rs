//! Tells the rest of the program that the demo runs, and what time it is there.

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

/// On while the demo runs. Code that saves user state checks it first and
/// code that draws dates picks its clock by it.
static DEMO_MODE: AtomicBool = AtomicBool::new(false);

/// The demo clock where output has to be the same on every run:
/// 2026-12-28 12:00:00 UTC. Tests and `purple gen-assets` use it.
pub(crate) const PINNED_NOW_SECS: u64 = 1_798_459_200;

/// Value of `CLOCK_SECS` before the first read of the demo clock.
const CLOCK_NOT_STARTED: u64 = 0;

/// Where the demo clock begins. Unit tests start pinned, so no test has to
/// ask for it.
const CLOCK_START: u64 = if cfg!(test) {
    PINNED_NOW_SECS
} else {
    CLOCK_NOT_STARTED
};

/// The demo clock in seconds since the Unix epoch. It stands still once it
/// has a value.
static CLOCK_SECS: AtomicU64 = AtomicU64::new(CLOCK_START);

/// Returns true if demo mode is active (no disk writes).
pub fn is_demo() -> bool {
    DEMO_MODE.load(Ordering::Relaxed)
}

/// Enable demo mode. `demo::build_demo_app()` does this for every app it
/// builds.
pub fn enable() {
    DEMO_MODE.store(true, Ordering::Relaxed);
}

/// Disable demo mode and pin the demo clock. Tests reset both this way.
#[cfg(test)]
pub fn disable() {
    DEMO_MODE.store(false, Ordering::Relaxed);
    set_clock(PINNED_NOW_SECS);
}

/// Test mutex serializing any test that mutates global process state: the
/// demo flag, the demo clock, the theme, the working directory, etc.
/// `preferences::GLOBAL_TEST_IO_LOCK` is an alias for the same lock.
pub static GLOBAL_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn wall_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

/// The demo clock. Every timestamp in the demo data is set from it and every
/// age of such a timestamp counts to it. The first read takes the real time
/// and later reads return that same instant, unless `pin_clock` has set it.
pub(crate) fn now_secs() -> u64 {
    let started = CLOCK_SECS.load(Ordering::Relaxed);
    if started != CLOCK_NOT_STARTED {
        return started;
    }
    let now = wall_secs();
    match CLOCK_SECS.compare_exchange(CLOCK_NOT_STARTED, now, Ordering::Relaxed, Ordering::Relaxed)
    {
        Ok(_) => now,
        // Another thread started the clock first.
        Err(started) => started,
    }
}

/// Seconds since the Unix epoch for anything drawn against stored timestamps:
/// the demo clock in demo mode, the wall clock otherwise.
pub(crate) fn clock_secs() -> u64 {
    if is_demo() { now_secs() } else { wall_secs() }
}

/// Hold the demo clock at `PINNED_NOW_SECS`. Call it before any demo data is
/// built.
pub(crate) fn pin_clock() {
    CLOCK_SECS.store(PINNED_NOW_SECS, Ordering::Relaxed);
    log::debug!("[purple] demo clock pinned at {PINNED_NOW_SECS}");
}

/// The time of the demo clock while `pin_clock` holds it.
pub(crate) fn pinned_secs() -> Option<u64> {
    (CLOCK_SECS.load(Ordering::Relaxed) == PINNED_NOW_SECS).then_some(PINNED_NOW_SECS)
}

/// Hold the demo clock at `secs`. `disable` pins it again.
#[cfg(test)]
pub(crate) fn set_clock(secs: u64) {
    CLOCK_SECS.store(secs, Ordering::Relaxed);
}

/// Let the demo clock take the real time at its next read, as in
/// `purple --demo`. `disable` pins it again.
#[cfg(test)]
pub(crate) fn unpin_clock() {
    set_clock(CLOCK_NOT_STARTED);
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    /// Just over one second, the resolution of the clock, so the wall clock
    /// moves past the frozen one.
    const PAST_ONE_TICK: Duration = Duration::from_millis(1100);

    /// Holds the shared test lock and resets the demo state on drop, panics
    /// included.
    struct Guard(#[allow(dead_code)] std::sync::MutexGuard<'static, ()>);

    impl Drop for Guard {
        fn drop(&mut self) {
            disable();
        }
    }

    fn locked() -> Guard {
        Guard(GLOBAL_TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner()))
    }

    #[test]
    fn a_test_starts_with_a_pinned_demo_clock() {
        let _guard = locked();
        enable();
        assert_eq!(now_secs(), PINNED_NOW_SECS);
        assert_eq!(clock_secs(), PINNED_NOW_SECS);
    }

    #[test]
    fn the_pin_is_noon_on_28_december_2026() {
        assert_eq!(
            crate::mcp::format_iso8601_utc(PINNED_NOW_SECS),
            "2026-12-28T12:00:00Z"
        );
    }

    #[test]
    fn clock_secs_is_frozen_in_demo_mode_and_live_outside_it() {
        let _guard = locked();
        unpin_clock();
        enable();
        let before = wall_secs();
        let frozen = now_secs();
        assert!(
            (before..=wall_secs()).contains(&frozen),
            "an unpinned demo clock starts at the real time"
        );
        std::thread::sleep(PAST_ONE_TICK);
        assert_eq!(clock_secs(), frozen, "demo mode reads the frozen clock");
        disable();

        assert!(clock_secs() > frozen, "outside demo mode the clock is live");
    }

    #[test]
    fn the_pin_wins_over_a_running_clock() {
        let _guard = locked();
        unpin_clock();
        enable();
        assert_ne!(now_secs(), PINNED_NOW_SECS);
        pin_clock();
        assert_eq!(now_secs(), PINNED_NOW_SECS);
    }

    #[test]
    fn outside_demo_mode_the_wall_clock_is_used() {
        let _guard = locked();
        pin_clock();
        let before = wall_secs();
        let read = clock_secs();
        assert!((before..=wall_secs()).contains(&read));
    }
}
