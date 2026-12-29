//! The calls one side makes, one at a time, and how another thread stops them.

use std::io;
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::thread;
use std::time::Duration;

use crate::{NetError, lock, wait_while};

#[derive(Default)]
pub(crate) struct Calls {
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
    Talking(Arc<TcpStream>),
}

/// `None` when the calls were closed meanwhile.
type Connected = Option<io::Result<TcpStream>>;

impl Calls {
    pub(crate) fn wait(&self, most: Duration) -> Result<(), NetError> {
        let state = wait_while(&self.changed, &self.state, most, |state| !state.is_closed);
        state.check_open()
    }

    /// Connects, and from then until [`finish`](Self::finish) closing cuts the connection.
    ///
    /// On a thread of its own, because nothing can interrupt it: when the calls are closed, that
    /// thread is left to end by itself.
    pub(crate) fn connect(
        &self,
        address: SocketAddr,
        within: Duration,
    ) -> Result<Arc<TcpStream>, NetError> {
        let (tell, told) = mpsc::channel();
        self.set(Attempt::Connecting(tell.clone()))?;
        thread::Builder::new()
            .spawn(move || {
                // Nobody listens any more if the calls were closed.
                let _ = tell.send(Some(TcpStream::connect_timeout(&address, within)));
            })
            .map_err(NetError::no_thread)?;
        let stream = match told.recv() {
            Ok(Some(Ok(stream))) => Arc::new(stream),
            Ok(Some(Err(e))) => return Err(NetError::no_connection(&e)),
            Ok(None) | Err(_) => return Err(NetError::Closed),
        };
        self.set(Attempt::Talking(stream.clone()))?;
        stream.set_nodelay(true)?;
        Ok(stream)
    }

    /// The attempt is over: closing no longer touches its connection. Fails if closed already.
    pub(crate) fn finish(&self) -> Result<(), NetError> {
        self.set(Attempt::None)
    }

    fn set(&self, attempt: Attempt) -> Result<(), NetError> {
        let mut state = lock(&self.state);
        state.attempt = attempt;
        state.check_open()
    }

    pub(crate) fn close(&self) {
        let mut state = lock(&self.state);
        state.is_closed = true;
        // Either fails only when the attempt has just ended by itself.
        match &state.attempt {
            Attempt::None => {}
            Attempt::Connecting(tell) => drop(tell.send(None)),
            Attempt::Talking(stream) => drop(stream.shutdown(Shutdown::Both)),
        }
        drop(state);
        self.changed.notify_all();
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
