//! Retry delays for dialling a paired device: 1 s, 2 s, 4 s ... up to 60 s, with ±20 % jitter so
//! two devices that lost each other at the same moment do not retry in lockstep.

use std::time::Duration;

pub const BASE: Duration = Duration::from_secs(1);
pub const MAX: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, Default)]
pub struct Backoff {
    failures: u32,
}

impl Backoff {
    /// Number of consecutive failed attempts.
    pub fn failures(&self) -> u32 {
        self.failures
    }

    pub fn reset(&mut self) {
        self.failures = 0;
    }

    /// Records a failure and returns how long to wait before the next attempt.
    /// `jitter` is in `[0, 1)`; 0.5 means no jitter.
    pub fn fail(&mut self, jitter: f64) -> Duration {
        let exp = self.failures.min(10);
        self.failures = self.failures.saturating_add(1);
        let base = BASE.saturating_mul(1u32 << exp).min(MAX);
        let factor = 0.8 + 0.4 * jitter.clamp(0.0, 1.0);
        base.mul_f64(factor).min(MAX)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grows_to_the_cap_and_resets() {
        let mut b = Backoff::default();
        let delays: Vec<u64> = (0..10).map(|_| b.fail(0.5).as_secs()).collect();
        assert_eq!(delays, vec![1, 2, 4, 8, 16, 32, 60, 60, 60, 60]);
        assert_eq!(b.failures(), 10);
        b.reset();
        assert_eq!(b.fail(0.5), Duration::from_secs(1));
    }

    #[test]
    fn jitter_stays_within_bounds() {
        let mut lo = Backoff::default();
        let mut hi = Backoff::default();
        assert_eq!(lo.fail(0.0), Duration::from_millis(800));
        assert_eq!(hi.fail(0.999_999).as_millis(), 1199);
        for _ in 0..20 {
            assert!(hi.fail(1.0) <= MAX);
        }
    }
}
