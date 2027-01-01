//! How many tool calls one client connection may make.

use std::time::Instant;

/// Calls a client can make at once after a quiet spell. Room for a sweep
/// over a large fleet.
const BURST: u32 = 120;
/// Calls that come back each second. A client that loops is held to this.
const CALLS_PER_SECOND: u32 = 5;

/// Counts down one per call and fills up again over time.
#[derive(Debug)]
pub(crate) struct RateLimit {
    left: f64,
    filled_at: Instant,
}

impl RateLimit {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            left: f64::from(BURST),
            filled_at: now,
        }
    }

    /// Takes one call. False when it does not fit. The next one then fits
    /// within a second.
    pub(crate) fn take(&mut self, now: Instant) -> bool {
        self.take_many(now, 1)
    }

    /// Takes `count` calls together. False when they do not all fit. None
    /// is taken then.
    pub(crate) fn take_many(&mut self, now: Instant, count: u32) -> bool {
        let passed = now.saturating_duration_since(self.filled_at).as_secs_f64();
        let back = passed * f64::from(CALLS_PER_SECOND);
        self.left = (self.left + back).min(f64::from(BURST));
        self.filled_at = now;
        let fits = self.left >= f64::from(count);
        if fits {
            self.left -= f64::from(count);
        }
        fits
    }

    /// A limit with `left` calls. For tests.
    #[cfg(test)]
    pub(crate) fn with_left(now: Instant, left: u32) -> Self {
        Self {
            left: f64::from(left),
            filled_at: now,
        }
    }

    /// The calls that are left. For tests.
    #[cfg(test)]
    pub(crate) fn left(&self) -> f64 {
        self.left
    }

    /// A limit with nothing left. For tests.
    #[cfg(test)]
    pub(crate) fn spent(now: Instant) -> Self {
        Self {
            left: 0.0,
            filled_at: now,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_burst_fits_and_the_next_call_waits() {
        let start = Instant::now();
        let mut limit = RateLimit::new(start);
        for call in 0..BURST {
            assert!(limit.take(start), "call {call}");
        }
        // A refused call costs nothing: a second later there is room again.
        assert!(!limit.take(start));
        assert!(!limit.take(start));
        let later = start + Duration::from_secs(1);
        for call in 0..CALLS_PER_SECOND {
            assert!(limit.take(later), "call {call}");
        }
        assert!(!limit.take(later));
    }

    #[test]
    fn several_calls_are_taken_together_or_not_at_all() {
        let start = Instant::now();
        let mut limit = RateLimit::with_left(start, 5);
        assert!(!limit.take_many(start, 6));
        // The refusal took nothing.
        assert!(limit.take_many(start, 5));
        assert!(!limit.take(start));
        assert!(limit.take_many(start, 0));
    }

    #[test]
    fn a_quiet_spell_fills_no_more_than_a_burst() {
        let start = Instant::now();
        let mut limit = RateLimit::spent(start);
        let much_later = start + Duration::from_secs(3600);
        let fits = (0..BURST * 2)
            .take_while(|_| limit.take(much_later))
            .count();
        assert_eq!(fits, BURST as usize);
    }
}
