use std::net::SocketAddr;
use std::sync::Arc;
use std::time::{Duration, Instant};

use tracing::debug;

use crate::calls::Calls;
use crate::{Closer, Limits, NetError, Session, StaticKey, Trust, handshake};

/// Dials the paired Mac. Calling [`Dialer::next`] in a loop is the reconnection.
pub struct Dialer {
    key: StaticKey,
    trust: Trust,
    limits: Limits,
    waits: Waits,
    calls: Arc<Calls>,
}

impl Dialer {
    pub fn new(key: &StaticKey, trust: Trust, limits: Limits) -> Self {
        Self {
            key: key.clone(),
            trust,
            limits,
            waits: Waits::default(),
            calls: Arc::default(),
        }
    }

    /// Waits its turn, then tries once. The wait is none at first and grows with each attempt,
    /// until a session has lasted.
    pub fn next(&mut self, address: SocketAddr) -> Result<Session, NetError> {
        let wait = self.waits.next(Instant::now(), &self.limits);
        self.calls.wait(wait)?;
        let since = Instant::now();
        let session = self.attempt(address);
        if let Err(e) = &session {
            let ms = since.elapsed().as_millis();
            debug!(code = e.code(), ms, "dial failed");
        }
        self.calls.finish()?;
        match session {
            Ok(_) => self.waits.succeeded(Instant::now()),
            Err(_) => self.waits.failed(),
        }
        session
    }

    fn attempt(&self, address: SocketAddr) -> Result<Session, NetError> {
        let stream = self.calls.connect(address, self.limits.connect)?;
        let agreed = handshake::dial(&stream, &self.key, &self.trust, self.limits.handshake)?;
        Session::start(stream, agreed, true, &self.limits)
    }

    pub fn closer(&self) -> Closer {
        Closer::of_calls(&self.calls)
    }
}

/// How long to wait before each attempt.
#[derive(Default)]
struct Waits {
    /// Attempts since the last session that lasted.
    tries: u32,
    session_since: Option<Instant>,
}

impl Waits {
    fn next(&mut self, now: Instant, limits: &Limits) -> Duration {
        if let Some(since) = self.session_since.take() {
            let has_lasted = now.duration_since(since) >= limits.steady_after;
            self.tries = if has_lasted {
                0
            } else {
                self.tries.saturating_add(1)
            };
        }
        let Some(doublings) = self.tries.checked_sub(1) else {
            return Duration::ZERO;
        };
        let times = 2_u32.saturating_pow(doublings);
        limits
            .first_wait
            .saturating_mul(times)
            .min(limits.longest_wait)
    }

    fn failed(&mut self) {
        self.tries = self.tries.saturating_add(1);
    }

    fn succeeded(&mut self, now: Instant) {
        self.session_since = Some(now);
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn seconds(waits: &mut Waits, now: Instant, count: usize) -> Vec<u64> {
        let mut one = || {
            let wait = waits.next(now, &Limits::default()).as_secs();
            waits.failed();
            wait
        };
        (0..count).map(|_| one()).collect()
    }

    #[test]
    fn the_waits_double_to_a_minute_and_stay_there() {
        let mut waits = Waits::default();
        let now = Instant::now();
        let expected = [0, 1, 2, 4, 8, 16, 32, 60, 60];
        assert_eq!(seconds(&mut waits, now, 9), expected);
        waits.tries = u32::MAX;
        assert_eq!(seconds(&mut waits, now, 2), [60, 60]);
    }

    #[test]
    fn a_session_of_a_minute_starts_them_over_and_a_shorter_one_does_not() {
        let now = Instant::now();
        for (age, expected) in [(59, [8, 16]), (60, [0, 1])] {
            let mut waits = Waits::default();
            assert_eq!(seconds(&mut waits, now, 3), [0, 1, 2]);
            waits.next(now, &Limits::default());
            waits.succeeded(now);
            let later = now + Duration::from_secs(age);
            assert_eq!(seconds(&mut waits, later, 2), expected);
        }
    }
}
