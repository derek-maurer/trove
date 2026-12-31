use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

/// Hybrid logical clock: (wall-clock milliseconds, logical counter, device id).
/// Ordering is total and deterministic; the device id breaks ties.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, Hash)]
pub struct Hlc {
    pub millis: u64,
    pub counter: u32,
    pub device: String,
}

impl Hlc {
    pub fn zero(device: impl Into<String>) -> Self {
        Self {
            millis: 0,
            counter: 0,
            device: device.into(),
        }
    }

    /// Advance the clock for a local event and return the timestamp to stamp on it.
    pub fn next(&mut self, now_ms: u64) -> Self {
        if now_ms > self.millis {
            self.millis = now_ms;
            self.counter = 0;
        } else {
            self.counter = self.counter.saturating_add(1);
        }
        self.clone()
    }

    /// Absorb a remote timestamp so subsequent local events sort after it.
    pub fn observe(&mut self, remote: &Hlc) {
        if remote.millis > self.millis {
            self.millis = remote.millis;
            self.counter = remote.counter;
        } else if remote.millis == self.millis && remote.counter > self.counter {
            self.counter = remote.counter;
        }
    }
}

impl PartialOrd for Hlc {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Hlc {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.millis
            .cmp(&other.millis)
            .then(self.counter.cmp(&other.counter))
            .then(self.device.cmp(&other.device))
    }
}

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn advances_monotonically_under_clock_skew() {
        let mut c = Hlc::zero("a");
        let t1 = c.next(1_000);
        let t2 = c.next(1_000);
        let t3 = c.next(900);
        let t4 = c.next(2_000);
        assert!(t1 < t2 && t2 < t3 && t3 < t4);
        assert_eq!(t1.millis, 1_000);
        assert_eq!(t2.counter, 1);
        assert_eq!(t3.counter, 2);
        assert_eq!(t4.millis, 2_000);
    }

    #[test]
    fn observe_remote_moves_forward_and_tie_breaks_by_device() {
        let mut c = Hlc::zero("a");
        let remote = Hlc {
            millis: 5_000,
            counter: 3,
            device: "b".into(),
        };
        c.observe(&remote);
        let local = c.next(4_000);
        assert!(remote < local);
        let mut same = Hlc {
            millis: 1,
            counter: 0,
            device: "a".into(),
        };
        let other = Hlc {
            millis: 1,
            counter: 0,
            device: "b".into(),
        };
        assert!(same < other);
        same.observe(&other);
        assert!(same.next(1) > other);
    }
}
