//! Per-key rate limit for incoming pairing requests.
//!
//! A single shared limit would let any stranger on the network block pairing (spike S1,
//! finding 9), so each requesting key gets its own window.

use std::{collections::HashMap, hash::Hash, time::{Duration, Instant}};

pub struct RateLimiter<K> {
    interval: Duration,
    last: HashMap<K, Instant>,
    max_keys: usize,
}

impl<K: Eq + Hash + Clone> RateLimiter<K> {
    pub fn new(interval: Duration, max_keys: usize) -> Self {
        RateLimiter { interval, last: HashMap::new(), max_keys }
    }

    /// Records a request from `key` at `now`. Returns `true` if it is allowed: the previous
    /// request from the same key was at least `interval` ago. A refused request also restarts
    /// the window, so a key that keeps retrying stays refused.
    pub fn check(&mut self, key: &K, now: Instant) -> bool {
        if self.last.len() >= self.max_keys {
            let interval = self.interval;
            self.last.retain(|_, t| now.saturating_duration_since(*t) < interval);
        }
        let allowed = self.last.get(key).is_none_or(|t| now.saturating_duration_since(*t) >= self.interval);
        // When the table is full of recent keys, a new key is allowed but not tracked; the cap on
        // pending incoming sessions bounds what such a flood can do.
        if self.last.contains_key(key) || self.last.len() < self.max_keys {
            self.last.insert(key.clone(), now);
        }
        allowed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_per_key() {
        let mut rl = RateLimiter::new(Duration::from_secs(3), 100);
        let t0 = Instant::now();
        assert!(rl.check(&"a", t0));
        assert!(!rl.check(&"a", t0 + Duration::from_secs(1)));
        // Another key is not affected by "a".
        assert!(rl.check(&"b", t0 + Duration::from_secs(1)));
        // The refused retry at t0+1 restarted a's window, and so does the one at t0+3.5.
        assert!(!rl.check(&"a", t0 + Duration::from_millis(3500)));
        assert!(!rl.check(&"a", t0 + Duration::from_secs(5)));
        assert!(rl.check(&"a", t0 + Duration::from_secs(9)));
    }

    #[test]
    fn table_stays_bounded() {
        let mut rl = RateLimiter::new(Duration::from_secs(3), 4);
        let t0 = Instant::now();
        for i in 0..10 {
            assert!(rl.check(&i, t0));
        }
        assert!(rl.last.len() <= 4);
        // After the window, old entries are pruned and new keys are tracked again.
        assert!(rl.check(&100, t0 + Duration::from_secs(4)));
        assert!(!rl.check(&100, t0 + Duration::from_secs(5)));
    }
}
