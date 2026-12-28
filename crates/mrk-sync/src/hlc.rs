//! Hybrid Logical Clock packed into a `u64`: 48 bits of wall-clock milliseconds and a
//! 16-bit logical counter. Total order across devices is `(Hlc, device_id)` (ADR-0005).

use std::fmt;

use serde::{Deserialize, Serialize};

const COUNTER_BITS: u32 = 16;
const COUNTER_MASK: u64 = (1 << COUNTER_BITS) - 1;
/// Remote clocks further ahead than this are rejected (24 h).
pub const MAX_DRIFT_MS: u64 = 24 * 60 * 60 * 1000;

#[derive(
    Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug, Default, Serialize, Deserialize,
)]
#[serde(into = "u64", try_from = "u64")]
pub struct Hlc(u64);

impl Hlc {
    pub fn new(millis: u64, counter: u16) -> Self {
        Self((millis << COUNTER_BITS) | u64::from(counter))
    }
    pub const fn from_u64(raw: u64) -> Self {
        Self(raw)
    }
    pub const fn as_u64(self) -> u64 {
        self.0
    }
    pub const fn millis(self) -> u64 {
        self.0 >> COUNTER_BITS
    }
    pub const fn counter(self) -> u16 {
        (self.0 & COUNTER_MASK) as u16
    }

    /// The first stamp after this one that is not behind the wall clock. A full counter goes on
    /// in the next millisecond (ADR-0005).
    fn next(self, now_ms: u64) -> Result<Self, HlcError> {
        if now_ms > self.millis() {
            return Ok(Self::new(now_ms, 0));
        }
        let next = self.0.checked_add(1).ok_or(HlcError::CounterOverflow)?;
        Ok(Self(next))
    }
}

impl From<Hlc> for u64 {
    fn from(hlc: Hlc) -> Self {
        hlc.0
    }
}

/// Reads a stamp another Mac sent: only what SQLite can hold.
impl TryFrom<u64> for Hlc {
    type Error = std::num::TryFromIntError;
    fn try_from(raw: u64) -> Result<Self, Self::Error> {
        i64::try_from(raw).map(|_| Self(raw))
    }
}

impl fmt::Display for Hlc {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.millis(), self.counter())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HlcError {
    /// No stamp is left after the last one.
    CounterOverflow,
    RemoteTooFarAhead {
        remote_ms: u64,
        local_ms: u64,
    },
}

impl fmt::Display for HlcError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::CounterOverflow => write!(f, "HLC counter overflow"),
            Self::RemoteTooFarAhead {
                remote_ms,
                local_ms,
            } => write!(f, "remote clock {remote_ms} too far ahead of {local_ms}"),
        }
    }
}

impl std::error::Error for HlcError {}

/// Stateful clock. Wall time is passed in so the logic is deterministic and testable.
#[derive(Debug, Default)]
pub struct HlcClock {
    last: Hlc,
}

impl HlcClock {
    pub fn new(last: Hlc) -> Self {
        Self { last }
    }

    pub fn last(&self) -> Hlc {
        self.last
    }

    /// Timestamp for a local event (or a send).
    pub fn tick(&mut self, now_ms: u64) -> Result<Hlc, HlcError> {
        self.last = self.last.next(now_ms)?;
        Ok(self.last)
    }

    /// Merges a remote timestamp on receive; the result is greater than both inputs.
    pub fn observe(&mut self, remote: Hlc, now_ms: u64) -> Result<Hlc, HlcError> {
        if remote.millis() > now_ms.saturating_add(MAX_DRIFT_MS) {
            return Err(HlcError::RemoteTooFarAhead {
                remote_ms: remote.millis(),
                local_ms: now_ms,
            });
        }
        self.last = self.last.max(remote).next(now_ms)?;
        Ok(self.last)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packs_and_unpacks() {
        let h = Hlc::new(1_732_000_000_000, 7);
        assert_eq!(h.millis(), 1_732_000_000_000);
        assert_eq!(h.counter(), 7);
        assert_eq!(Hlc::from_u64(h.as_u64()), h);
    }

    #[test]
    fn tick_is_monotonic_even_if_wall_clock_goes_back() {
        let mut c = HlcClock::default();
        let a = c.tick(1_000).unwrap();
        let b = c.tick(1_000).unwrap();
        let d = c.tick(900).unwrap(); // clock moved backwards
        let e = c.tick(2_000).unwrap();
        assert!(a < b && b < d && d < e);
        assert_eq!(d, Hlc::new(1_000, 2));
        assert_eq!(e, Hlc::new(2_000, 0));
    }

    #[test]
    fn observe_moves_past_remote() {
        let mut c = HlcClock::new(Hlc::new(1_000, 3));
        let remote = Hlc::new(5_000, 9);
        let merged = c.observe(remote, 2_000).unwrap();
        assert!(merged > remote);
        assert_eq!(merged, Hlc::new(5_000, 10));
        // Local wall clock ahead of everyone resets the counter.
        let merged = c.observe(Hlc::new(10, 0), 9_000).unwrap();
        assert_eq!(merged, Hlc::new(9_000, 0));
    }

    #[test]
    fn observe_never_goes_back_to_an_older_remote() {
        let local = Hlc::new(1_000, 3);
        for (remote, next) in [
            (Hlc::new(500, 9), Hlc::new(1_000, 4)),
            (Hlc::new(1_000, 1), Hlc::new(1_000, 4)),
            (Hlc::new(1_000, 7), Hlc::new(1_000, 8)),
        ] {
            let mut c = HlcClock::new(local);
            assert_eq!(c.observe(remote, 900), Ok(next), "{remote}");
        }
    }

    #[test]
    fn rejects_far_future_remote() {
        let mut c = HlcClock::default();
        let remote = Hlc::new(1_000 + MAX_DRIFT_MS + 1, 0);
        assert!(matches!(
            c.observe(remote, 1_000),
            Err(HlcError::RemoteTooFarAhead { .. })
        ));
    }

    #[test]
    fn a_full_counter_goes_on_in_the_next_millisecond() {
        let full = Hlc::new(1_000, u16::MAX);
        // The wall clock behind the last stamp, at it, and past it.
        for (now, next) in [(900, 1_001), (1_000, 1_001), (1_001, 1_001), (5_000, 5_000)] {
            let mut c = HlcClock::new(full);
            assert_eq!(c.tick(now), Ok(Hlc::new(next, 0)), "{now}");
            let mut c = HlcClock::new(full);
            assert_eq!(c.observe(full, now), Ok(Hlc::new(next, 0)), "{now}");
            let mut c = HlcClock::default();
            assert_eq!(c.observe(full, now), Ok(Hlc::new(next, 0)), "{now}");
        }
    }

    #[test]
    fn stamps_keep_increasing_past_a_full_counter() {
        for now in [0, 1_000] {
            let mut c = HlcClock::new(Hlc::new(1_000, 0));
            let mut last = c.last();
            for _ in 0..200_000 {
                let next = c.tick(now).unwrap();
                assert!(next > last);
                last = next;
            }
            assert_eq!(last.millis(), 1_003);
            // Once the wall clock is past them, it counts again.
            assert_eq!(c.tick(1_003), Ok(Hlc::new(1_003, last.counter() + 1)));
            assert_eq!(c.tick(1_004), Ok(Hlc::new(1_004, 0)));
        }
    }

    #[test]
    fn the_last_stamp_of_all_has_no_next() {
        let mut c = HlcClock::new(Hlc::from_u64(u64::MAX));
        assert_eq!(c.tick(1_000), Err(HlcError::CounterOverflow));
    }
}
