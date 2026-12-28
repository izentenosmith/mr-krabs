use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use crate::{Limits, NetError, Session, StaticKey, Trust, handshake, lock};

/// Between looks at an empty queue of connections, and after a failure to accept one.
const PAUSE: Duration = Duration::from_millis(100);

/// Accepts the paired Mac's connections. Dropping it closes it; its sessions go on.
pub struct Listener {
    shared: Arc<Shared>,
    address: SocketAddr,
}

struct Shared {
    key: StaticKey,
    trust: Trust,
    limits: Limits,
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    is_closed: bool,
    /// What the caller has not taken yet.
    arrived: VecDeque<Result<Session, NetError>>,
}

impl Listener {
    /// Listens on exactly this address; the caller chooses the interface.
    pub fn start(
        address: SocketAddr,
        key: &StaticKey,
        trust: Trust,
        limits: Limits,
    ) -> Result<Self, NetError> {
        let socket = TcpListener::bind(address)?;
        socket.set_nonblocking(true)?;
        let address = socket.local_addr()?;
        let shared = Arc::new(Shared {
            key: key.clone(),
            trust,
            limits,
            state: Mutex::default(),
            changed: Condvar::new(),
        });
        let accepting = shared.clone();
        thread::Builder::new().spawn(move || accepting.accept(&socket))?;
        Ok(Self { shared, address })
    }

    pub fn local_address(&self) -> SocketAddr {
        self.address
    }

    /// The next session, or `None` after `wait`. The errors are [`NetError::UpdateNeeded`], from
    /// a trusted Mac, and [`NetError::Closed`]; other failed attempts are only logged.
    pub fn next(&self, wait: Duration) -> Result<Option<Session>, NetError> {
        let state = lock(&self.shared.state);
        let is_waiting = |state: &mut State| state.arrived.is_empty() && !state.is_closed;
        let (mut state, _) = self
            .shared
            .changed
            .wait_timeout_while(state, wait, is_waiting)
            .unwrap_or_else(PoisonError::into_inner);
        if state.is_closed {
            return Err(NetError::Closed);
        }
        state.arrived.pop_front().transpose()
    }

    /// Frees the port and ends its threads and the handshakes in progress.
    pub fn close(&self) {
        todo!()
    }
}

impl Shared {
    fn accept(self: &Arc<Self>, socket: &TcpListener) {
        while !lock(&self.state).is_closed {
            match socket.accept() {
                Ok((stream, _)) => {
                    let shared = self.clone();
                    let _ = thread::Builder::new().spawn(move || shared.greet(stream));
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => thread::sleep(PAUSE),
                Err(_) => thread::sleep(PAUSE),
            }
        }
    }

    fn greet(&self, stream: TcpStream) {
        let outcome = self.shake_hands(stream);
        if matches!(outcome, Ok(_) | Err(NetError::UpdateNeeded { .. })) {
            lock(&self.state).arrived.push_back(outcome);
            self.changed.notify_all();
        }
    }

    fn shake_hands(&self, stream: TcpStream) -> Result<Session, NetError> {
        // macOS gives it the listener's non-blocking mode.
        stream.set_nonblocking(false)?;
        stream.set_nodelay(true)?;
        let agreed = handshake::answer(&stream, &self.key, &self.trust, self.limits.handshake)?;
        Session::start(Arc::new(stream), agreed, false, &self.limits)
    }
}
