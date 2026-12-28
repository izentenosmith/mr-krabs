use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;

use crate::{Limits, NetError, Session, StaticKey, Trust, handshake};

/// Dials the paired Mac. Calling [`Dialer::next`] in a loop is the reconnection.
pub struct Dialer {
    key: StaticKey,
    trust: Trust,
    limits: Limits,
}

impl Dialer {
    pub fn new(key: &StaticKey, trust: Trust, limits: Limits) -> Self {
        Self {
            key: key.clone(),
            trust,
            limits,
        }
    }

    /// Waits its turn, then tries once.
    pub fn next(&mut self, address: SocketAddr) -> Result<Session, NetError> {
        let stream = TcpStream::connect_timeout(&address, self.limits.connect)
            .map_err(|_| NetError::Unreachable)?;
        stream.set_nodelay(true)?;
        let agreed = handshake::dial(&stream, &self.key, &self.trust, self.limits.handshake)?;
        Session::start(Arc::new(stream), agreed, true, &self.limits)
    }

    pub fn closer(&self) -> DialerCloser {
        todo!()
    }
}

/// Ends a dialer's wait or attempt at once, and refuses the next ones with [`NetError::Closed`].
#[derive(Clone)]
pub struct DialerCloser {}

impl DialerCloser {
    pub fn close(&self) {
        todo!()
    }
}
