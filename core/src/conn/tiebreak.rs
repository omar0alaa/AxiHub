//! Which connection to keep when two exist between the same pair of devices.
//!
//! Two connections happen in two ways:
//!
//! 1. **Simultaneous dial.** Both devices dial each other at about the same moment (both saw the
//!    other appear, or both just finished pairing). Both connections are fresh.
//! 2. **Stale connection.** One device restarted or lost its network and dialled again while the
//!    other still holds the old connection, which looks alive until iroh's idle timeout
//!    (about 35 s, spike S2).
//!
//! The rule, applied by each device independently whenever a second connection finishes its
//! hello:
//!
//! - If both connections were dialled by the **same** device, keep the **newer** one: that device
//!   dialled again because it considers the older one gone.
//! - If they were dialled by **different** devices and became ready more than
//!   `SIMULTANEOUS_WINDOW` (5 s) apart, keep the **newer** one (case 2).
//! - Otherwise (case 1), keep the connection **dialled by the device with the lower device ID**,
//!   comparing the 32-byte public keys as unsigned bytes (the same order as comparing the
//!   lowercase hex IDs as strings).
//!
//! The losing connection is closed gracefully with close code 3 (`DUPLICATE`). Both devices
//! compute the same answer except in the rare case where the two readiness times straddle the
//! 5-second window on one side only. Then both connections may be closed; the connection manager
//! redials and a single connection results.
//!
//! To make case 1 rarer, the device with the higher ID waits `HIGHER_ID_DIAL_DELAY` before an
//! automatic dial triggered by discovery or pairing, giving the lower-ID device the first move.

use std::time::Duration;

pub const SIMULTANEOUS_WINDOW: Duration = Duration::from_secs(5);
pub const HIGHER_ID_DIAL_DELAY: Duration = Duration::from_millis(1500);

/// One of the two connections, as seen by this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Candidate {
    /// This device dialled it.
    pub dialed_by_me: bool,
    /// When its hello completed, in milliseconds on this device's clock.
    pub ready_at_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    First,
    Second,
}

/// Decides between `a` and `b`. `me` and `peer` are the two devices' public keys.
pub fn choose(me: &[u8; 32], peer: &[u8; 32], a: Candidate, b: Candidate) -> Keep {
    let newer = if b.ready_at_ms >= a.ready_at_ms { Keep::Second } else { Keep::First };
    if a.dialed_by_me == b.dialed_by_me {
        return newer;
    }
    if a.ready_at_ms.abs_diff(b.ready_at_ms) > SIMULTANEOUS_WINDOW.as_millis() as u64 {
        return newer;
    }
    let dialer = |c: Candidate| if c.dialed_by_me { me } else { peer };
    if dialer(a) < dialer(b) { Keep::First } else { Keep::Second }
}

/// Whether this device should hold back its automatic dials to `peer` (see module docs).
pub fn should_delay_dial(me: &[u8; 32], peer: &[u8; 32]) -> bool {
    me > peer
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOW: [u8; 32] = [1; 32];
    const HIGH: [u8; 32] = [2; 32];

    fn c(dialed_by_me: bool, ready_at_ms: u64) -> Candidate {
        Candidate { dialed_by_me, ready_at_ms }
    }

    #[test]
    fn simultaneous_dial_keeps_the_lower_ids_connection_on_both_sides() {
        // LOW dialled connection X, HIGH dialled connection Y, 200 ms apart.
        // On LOW: X is dialled_by_me. On HIGH: Y is dialled_by_me.
        let on_low = choose(&LOW, &HIGH, c(true, 1000), c(false, 1200));
        let on_high = choose(&HIGH, &LOW, c(false, 1010), c(true, 1190));
        assert_eq!(on_low, Keep::First); // X
        assert_eq!(on_high, Keep::First); // X as well
        // Argument order does not matter.
        assert_eq!(choose(&LOW, &HIGH, c(false, 1200), c(true, 1000)), Keep::Second);
    }

    #[test]
    fn same_dialer_keeps_the_newer() {
        assert_eq!(choose(&LOW, &HIGH, c(false, 1000), c(false, 1100)), Keep::Second);
        assert_eq!(choose(&LOW, &HIGH, c(true, 9000), c(true, 1100)), Keep::First);
    }

    #[test]
    fn stale_connection_loses_to_a_new_dial_from_the_other_side() {
        // LOW dialled an hour ago; HIGH restarted and dialled now. LOW must take the new one,
        // or HIGH could not connect until LOW's idle timeout.
        let hour = 3_600_000;
        assert_eq!(choose(&LOW, &HIGH, c(true, 1000), c(false, 1000 + hour)), Keep::Second);
        assert_eq!(choose(&HIGH, &LOW, c(false, 1000), c(true, 1000 + hour)), Keep::Second);
    }

    #[test]
    fn window_boundary() {
        let w = SIMULTANEOUS_WINDOW.as_millis() as u64;
        // Exactly at the window: still simultaneous, lower ID's dial wins.
        assert_eq!(choose(&LOW, &HIGH, c(true, 0), c(false, w)), Keep::First);
        assert_eq!(choose(&LOW, &HIGH, c(true, 0), c(false, w + 1)), Keep::Second);
    }

    #[test]
    fn delay_rule() {
        assert!(should_delay_dial(&HIGH, &LOW));
        assert!(!should_delay_dial(&LOW, &HIGH));
    }
}
