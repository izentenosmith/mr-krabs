use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{IpAddr, Shutdown, SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use tracing::{debug, warn};

use crate::discovery::{Interfaces, home_interfaces};
use crate::door::Door;
use crate::{Closer, Limits, NetError, Session, StaticKey, Trust, handshake, lock, wait_while};

/// Between looks at an empty queue of connections, and after a failure to accept one.
const PAUSE: Duration = Duration::from_millis(100);
/// What the caller may leave untaken before newcomers are turned away.
const MAX_ARRIVED: usize = 4;

/// Accepts the paired Mac's connections. Dropping it closes it; its sessions go on.
pub struct Listener {
    shared: Arc<Shared>,
    address: SocketAddr,
    accepting: Mutex<Option<JoinHandle<()>>>,
}

struct Shared {
    door: Door,
    key: StaticKey,
    trust: Trust,
    limits: Limits,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    is_closed: bool,
    /// Handshakes in progress.
    greeting: Vec<Arc<Guest>>,
    /// What the caller has not taken yet.
    arrived: VecDeque<Result<Session, NetError>>,
    /// The last session, which the next one replaces.
    current: Option<Closer>,
}

/// Someone who has connected and not yet proved who they are.
struct Guest {
    stream: Arc<TcpStream>,
    address: IpAddr,
}

/// A guest's place among the handshakes in progress, given back when dropped, however the
/// handshake ends.
struct Place {
    shared: Arc<Shared>,
    guest: Arc<Guest>,
}

impl Place {
    fn greet(self) {
        let shared = self.shared.clone();
        let since = Instant::now();
        let outcome = shared.shake_hands(&self.guest);
        drop(self);
        if let Err(e) = &outcome {
            let ms = since.elapsed().as_millis();
            debug!(code = e.code(), ms, "incoming connection refused");
        }
        shared.pass_on(outcome);
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut state = lock(&self.shared.state);
        state.greeting.retain(|one| !Arc::ptr_eq(one, &self.guest));
    }
}

impl Listener {
    /// Listens on exactly this address, and the caller chooses the interface; or on every one,
    /// and then only the home network is served.
    pub fn start(
        address: SocketAddr,
        key: &StaticKey,
        trust: Trust,
        limits: Limits,
    ) -> Result<Self, NetError> {
        Self::start_among(Some(home_interfaces()), address, key, trust, limits)
    }

    /// For the tests: with these interfaces as this Mac's, or with nobody turned away.
    #[doc(hidden)]
    pub fn start_among(
        interfaces: Option<Interfaces>,
        address: SocketAddr,
        key: &StaticKey,
        trust: Trust,
        limits: Limits,
    ) -> Result<Self, NetError> {
        let door = interfaces.map_or(Door::Open, |all| Door::of(address, all));
        let socket = TcpListener::bind(address)?;
        // Waiting for a connection can't be interrupted, and closing must be prompt.
        socket.set_nonblocking(true)?;
        let address = socket.local_addr()?;
        let shared = Arc::new(Shared {
            door,
            key: key.clone(),
            trust,
            limits,
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let accepting = shared.clone();
        let accepting = thread::Builder::new()
            .spawn(move || accepting.accept(&socket))
            .map_err(NetError::no_thread)?;
        Ok(Self {
            shared,
            address,
            accepting: Mutex::new(Some(accepting)),
        })
    }

    pub fn local_address(&self) -> SocketAddr {
        self.address
    }

    /// The next session, or `None` after `wait`. Two errors: [`NetError::UpdateNeeded`], from a
    /// trusted Mac, after which the listener goes on, and [`NetError::Closed`], which is final.
    /// Other failed attempts are only logged.
    pub fn next(&self, wait: Duration) -> Result<Option<Session>, NetError> {
        let is_waiting = |state: &mut State| state.arrived.is_empty() && !state.is_closed;
        let mut state = self.shared.wait(wait, is_waiting);
        if state.is_closed {
            return Err(NetError::Closed);
        }
        state.arrived.pop_front().transpose()
    }

    /// Frees the port, and ends the handshakes in progress and the sessions not taken yet. A
    /// handshake that is asking about trust ends once answered, and nobody waits for it.
    ///
    /// A session already taken goes on, and another listener doesn't know of it: close it before
    /// starting one.
    pub fn close(&self) {
        let mut state = lock(&self.shared.state);
        state.is_closed = true;
        state.arrived.clear();
        for guest in &state.greeting {
            // It fails only when the guest has left already.
            let _ = guest.stream.shutdown(Shutdown::Both);
        }
        drop(state);
        self.shared.changed.notify_all();
        if let Some(accepting) = lock(&self.accepting).take() {
            let _ = accepting.join();
        }
    }
}

impl Drop for Listener {
    fn drop(&mut self) {
        self.close();
    }
}

impl Shared {
    fn wait(
        &self,
        most: Duration,
        is_waiting: impl FnMut(&mut State) -> bool,
    ) -> MutexGuard<'_, State> {
        wait_while(&self.changed, &self.state, most, is_waiting)
    }

    /// Until the listener closes.
    fn accept(self: &Arc<Self>, socket: &TcpListener) {
        while !lock(&self.state).is_closed {
            match socket.accept() {
                Ok((stream, from)) => self.admit(stream, from.ip()),
                Err(e) => {
                    if e.kind() != ErrorKind::WouldBlock {
                        warn!(reason = %e.kind(), "accept failed");
                    }
                    drop(self.wait(PAUSE, |state| !state.is_closed));
                }
            }
        }
    }

    /// Greets a guest on a thread of its own, or hangs up on one from outside the home network, or
    /// when there is no place left.
    fn admit(self: &Arc<Self>, stream: TcpStream, from: IpAddr) {
        if !self.door.admits(&stream) {
            debug!("a connection from outside the home network");
            return;
        }
        let guest = Arc::new(Guest {
            stream: Arc::new(stream),
            address: from,
        });
        let mut state = lock(&self.state);
        if state.is_closed {
            return;
        }
        if !has_place(&state.greeting, guest.address, &self.limits) {
            debug!("no place for an incoming connection");
            return;
        }
        state.greeting.push(guest.clone());
        drop(state);
        let shared = self.clone();
        let place = Place { shared, guest };
        // A thread that can't start drops the place with it.
        if let Err(e) = thread::Builder::new().spawn(move || place.greet()) {
            warn!(reason = %e.kind(), "an incoming connection got no thread");
        }
    }

    fn shake_hands(&self, guest: &Guest) -> Result<Session, NetError> {
        let stream = &guest.stream;
        // macOS gives it the listener's non-blocking mode.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        let agreed = handshake::answer(stream, &self.key, &self.trust, self.limits.handshake)?;
        Session::start(stream.clone(), agreed, false, &self.limits)
    }

    /// Passes on what the caller should know.
    fn pass_on(&self, outcome: Result<Session, NetError>) {
        let mut state = lock(&self.state);
        if state.is_closed {
            return;
        }
        if let Ok(session) = &outcome {
            // One Mac is paired, so what came before is its own, and out of date.
            state.arrived.clear();
            if let Some(older) = state.current.replace(session.closer()) {
                older.close();
            }
        } else if !matches!(outcome, Err(NetError::UpdateNeeded { .. })) {
            return;
        }
        if state.arrived.len() < MAX_ARRIVED {
            state.arrived.push_back(outcome);
            self.changed.notify_all();
        }
    }
}

/// Counts exact addresses, so a device with several can still take every place, until their time
/// is up. Counting IPv6 by /64 would be worse: a home shares one, so a stranger could shut out the
/// paired Mac.
fn has_place(greeting: &[Arc<Guest>], address: IpAddr, limits: &Limits) -> bool {
    let from_there = greeting.iter().filter(|one| one.address == address).count();
    greeting.len() < limits.handshakes && from_there < limits.handshakes_per_address
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::tests::pair;

    #[test]
    fn a_handshake_that_ends_after_the_listener_is_closed_brings_nothing() {
        let (listener, late, far) = pair(&Limits::default());
        listener.close();
        listener.shared.pass_on(Ok(late));
        assert!(lock(&listener.shared.state).arrived.is_empty());
        let (_sender, mut receiver) = far.split();
        assert_eq!(receiver.recv(), Err(NetError::Disconnected));
    }
}
