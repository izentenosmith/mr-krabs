use std::io;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Condvar, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use tracing::debug;

use crate::{Limits, NetError, Session, StaticKey, Trust, handshake, lock};

/// Dials the paired Mac. Calling [`Dialer::next`] in a loop is the reconnection.
pub struct Dialer {
    key: StaticKey,
    trust: Trust,
    limits: Limits,
    waits: Waits,
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    is_closed: bool,
    attempt: Attempt,
}

/// What closing has to interrupt.
#[derive(Default)]
enum Attempt {
    #[default]
    None,
    Connecting(mpsc::Sender<Connected>),
    ShakingHands(Arc<TcpStream>),
}

/// `None` when the dialler was closed meanwhile.
type Connected = Option<io::Result<TcpStream>>;

impl Dialer {
    pub fn new(key: &StaticKey, trust: Trust, limits: Limits) -> Self {
        Self {
            key: key.clone(),
            trust,
            limits,
            waits: Waits::default(),
            shared: Arc::default(),
        }
    }

    /// Waits its turn, then tries once. The wait is none at first and grows with each attempt,
    /// until a session has lasted.
    pub fn next(&mut self, address: SocketAddr) -> Result<Session, NetError> {
        let wait = self.waits.next(Instant::now(), &self.limits);
        self.shared.wait(wait)?;
        let since = Instant::now();
        let session = self.attempt(address);
        if let Err(e) = &session {
            let ms = since.elapsed().as_millis();
            debug!(code = e.code(), ms, "dial failed");
        }
        self.shared.set(Attempt::None)?;
        match session {
            Ok(_) => self.waits.succeeded(Instant::now()),
            Err(_) => self.waits.failed(),
        }
        session
    }

    fn attempt(&self, address: SocketAddr) -> Result<Session, NetError> {
        let stream = Arc::new(self.connect(address)?);
        self.shared.set(Attempt::ShakingHands(stream.clone()))?;
        stream.set_nodelay(true)?;
        let agreed = handshake::dial(&stream, &self.key, &self.trust, self.limits.handshake)?;
        Session::start(stream, agreed, true, &self.limits)
    }

    /// On a thread of its own, because nothing can interrupt it: when the dialler is closed, that
    /// thread is left to end by itself.
    fn connect(&self, address: SocketAddr) -> Result<TcpStream, NetError> {
        let (tell, told) = mpsc::channel();
        self.shared.set(Attempt::Connecting(tell.clone()))?;
        let within = self.limits.connect;
        thread::Builder::new().spawn(move || {
            // Nobody listens any more if the dialler was closed.
            let _ = tell.send(Some(TcpStream::connect_timeout(&address, within)));
        })?;
        match told.recv() {
            Ok(Some(Ok(stream))) => Ok(stream),
            Ok(Some(Err(e))) if e.kind() == io::ErrorKind::TimedOut => Err(NetError::TimedOut),
            Ok(Some(Err(_))) => Err(NetError::Unreachable),
            Ok(None) | Err(_) => Err(NetError::Closed),
        }
    }

    pub fn closer(&self) -> DialerCloser {
        DialerCloser(self.shared.clone())
    }
}

impl Shared {
    fn wait(&self, most: Duration) -> Result<(), NetError> {
        let state = lock(&self.state);
        let waited = self
            .changed
            .wait_timeout_while(state, most, |state| !state.is_closed);
        let (state, _) = waited.unwrap_or_else(PoisonError::into_inner);
        state.check_open()
    }

    fn set(&self, attempt: Attempt) -> Result<(), NetError> {
        let mut state = lock(&self.state);
        state.attempt = attempt;
        state.check_open()
    }
}

impl State {
    fn check_open(&self) -> Result<(), NetError> {
        if self.is_closed {
            Err(NetError::Closed)
        } else {
            Ok(())
        }
    }
}

/// Ends a dialer's wait or attempt at once, and refuses the next ones with [`NetError::Closed`].
/// A session already given goes on.
#[derive(Clone)]
pub struct DialerCloser(Arc<Shared>);

impl DialerCloser {
    pub fn close(&self) {
        let mut state = lock(&self.0.state);
        state.is_closed = true;
        // Either fails only when the attempt has just ended by itself.
        match &state.attempt {
            Attempt::None => {}
            Attempt::Connecting(tell) => drop(tell.send(None)),
            Attempt::ShakingHands(stream) => drop(stream.shutdown(Shutdown::Both)),
        }
        drop(state);
        self.0.changed.notify_all();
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
