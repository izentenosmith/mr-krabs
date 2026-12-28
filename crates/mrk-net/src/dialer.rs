use std::net::SocketAddr;

use crate::{Limits, NetError, Session, StaticKey, Trust};

/// Dials the paired Mac. Calling [`Dialer::next`] in a loop is the reconnection.
pub struct Dialer {}

impl Dialer {
    pub fn new(_key: &StaticKey, _trust: Trust, _limits: Limits) -> Self {
        todo!()
    }

    /// Waits its turn, then tries once.
    pub fn next(&mut self, _address: SocketAddr) -> Result<Session, NetError> {
        todo!()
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
