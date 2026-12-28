use std::net::SocketAddr;
use std::time::Duration;

use crate::{Limits, NetError, Session, StaticKey, Trust};

/// Accepts the paired Mac's connections. Dropping it closes it; its sessions go on.
pub struct Listener {}

impl Listener {
    /// Listens on exactly this address; the caller chooses the interface.
    pub fn start(
        _address: SocketAddr,
        _key: &StaticKey,
        _trust: Trust,
        _limits: Limits,
    ) -> Result<Self, NetError> {
        todo!()
    }

    pub fn local_address(&self) -> SocketAddr {
        todo!()
    }

    /// The next session, or `None` after `wait`. The errors are [`NetError::UpdateNeeded`], from
    /// a trusted Mac, and [`NetError::Closed`]; other failed attempts are only logged.
    pub fn next(&self, _wait: Duration) -> Result<Option<Session>, NetError> {
        todo!()
    }

    /// Frees the port and ends its threads and the handshakes in progress.
    pub fn close(&self) {
        todo!()
    }
}
