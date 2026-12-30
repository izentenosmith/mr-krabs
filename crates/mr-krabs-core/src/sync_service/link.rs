//! While paired: this Mac listens, says so on the network, and holds the session that the other
//! opens. Nothing is exchanged yet.

use std::net::SocketAddr;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use mrk_net::{
    Announcement, Announcing, Closer, Discovery, Listener, NetError, PublicKey, Session, StaticKey,
    Trust,
};

use super::{Shared, lock};

/// Closing the listener ends the wait.
const LONG: Duration = Duration::from_secs(60 * 60);

/// Dropping it cuts everything at once.
pub(super) struct Link {
    /// This Mac's, and the other's.
    keys: (PublicKey, PublicKey),
    listener: Arc<Listener>,
    session: Option<Closer>,
    _announcing: Announcing,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.listener.close();
        if let Some(session) = &self.session {
            session.close();
        }
    }
}

impl Link {
    pub fn is_of(&self, key: &StaticKey, peer: &PublicKey) -> bool {
        self.keys == (key.public(), *peer)
    }

    pub fn open(
        shared: &Arc<Shared>,
        discovery: &Discovery,
        key: &StaticKey,
        peer: PublicKey,
    ) -> Result<Self, NetError> {
        let peers = shared.peers.clone();
        let trust: Trust = Arc::new(move |key: &PublicKey| peers.trusts(key));
        let network = &shared.network;
        let address = SocketAddr::from((network.address, 0));
        let listener = Listener::start(address, key, trust, network.limits.clone())?;
        let listener = Arc::new(listener);
        let announcement = Announcement::paired(listener.local_address().port());
        let link = Self {
            keys: (key.public(), peer),
            listener: listener.clone(),
            session: None,
            _announcing: discovery.announce(announcement)?,
        };
        let shared = shared.clone();
        thread::Builder::new()
            .spawn(move || welcome(&shared, &listener))
            .map_err(NetError::from)?;
        Ok(link)
    }
}

/// Until the listener closes.
fn welcome(shared: &Shared, listener: &Arc<Listener>) {
    loop {
        match listener.next(LONG) {
            Ok(Some(session)) => receive(shared, listener, session),
            Err(NetError::Closed) => return,
            Ok(None) | Err(_) => {}
        }
    }
}

fn receive(shared: &Shared, listener: &Arc<Listener>, session: Session) {
    let closer = session.closer();
    let mut state = lock(&shared.state);
    match &mut state.link {
        // Whatever cuts the link from here on finds the closer.
        Some(link) if Arc::ptr_eq(&link.listener, listener) => link.session = Some(closer),
        // Cut since it arrived. Dropping the session closes it.
        _ => return,
    }
    drop(state);
    // Its first frame, whatever it says, is its last.
    let hold = move || {
        let (_sender, mut receiver) = session.split();
        let _ = receiver.recv();
    };
    if let Err(e) = thread::Builder::new().spawn(hold) {
        tracing::warn!(reason = %e.kind(), "a session got no thread");
    }
}
