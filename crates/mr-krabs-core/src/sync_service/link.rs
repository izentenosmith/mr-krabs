//! While paired: this Mac listens, says so on the network, and serves the connection that the other
//! opens. One that arrives later takes its place.

use std::net::SocketAddr;
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use mrk_net::{
    Announcement, Announcing, Discovery, Listener, NetError, PublicKey, Session, StaticKey, Trust,
};

use super::exchange::{self, Line, Terms};
use super::{Shared, lock};

/// Closing the listener ends the wait.
const LONG: Duration = Duration::from_secs(60 * 60);
/// Between the beginnings of two exchanges, however often the other Mac connects.
const APART: Duration = Duration::from_secs(1);

/// Dropping it cuts everything at once.
pub(super) struct Link {
    /// This Mac's, and the other's.
    keys: (PublicKey, PublicKey),
    listener: Arc<Listener>,
    /// `None` when nothing is exchanged: there is no engine, or the pairing doesn't count yet.
    pub terms: Option<Arc<Terms>>,
    line: Option<Arc<Line>>,
    /// Ends once the engine has answered.
    serving: Option<JoinHandle<()>>,
    _announcing: Announcing,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.listener.close();
        if let Some(line) = &self.line {
            line.cut();
        }
    }
}

impl Link {
    pub fn is_of(&self, key: &StaticKey, peer: &PublicKey, is_served: bool) -> bool {
        self.keys == (key.public(), *peer) && self.terms.is_some() == is_served
    }

    pub fn open(
        shared: &Arc<Shared>,
        discovery: &Discovery,
        key: &StaticKey,
        peer: PublicKey,
        terms: Option<Terms>,
    ) -> Result<Self, NetError> {
        let peers = shared.peers.clone();
        let trust: Trust = Arc::new(move |key: &PublicKey| peers.trusts(key));
        let network = &shared.network;
        let address = SocketAddr::from((network.address, 0));
        let listener = Listener::start(address, key, trust, network.limits.clone())?;
        let listener = Arc::new(listener);
        let announcement = Announcement::paired(listener.local_address().port());
        let mut link = Self {
            keys: (key.public(), peer),
            listener: listener.clone(),
            terms: terms.map(Arc::new),
            line: None,
            serving: None,
            _announcing: discovery.announce(announcement)?,
        };
        let (shared, terms) = (shared.clone(), link.terms.clone());
        let serving = thread::Builder::new()
            .spawn(move || welcome(&shared, &listener, terms.as_deref()))
            .map_err(NetError::from)?;
        link.serving = Some(serving);
        Ok(link)
    }

    /// Cuts everything, but first tells the other Mac that it is no longer paired, if it can be told
    /// at once. Doesn't wait for it.
    pub fn unpair(mut self) {
        if let Some(line) = self.line.take_if(|_| self.terms.is_some()) {
            line.unpair();
        }
    }

    /// Cuts everything. Gives the thread that may still be waiting for the engine.
    pub fn close(mut self) -> Option<JoinHandle<()>> {
        self.serving.take()
    }
}

/// Until the listener closes.
fn welcome(shared: &Arc<Shared>, listener: &Arc<Listener>, terms: Option<&Terms>) {
    loop {
        match listener.next(LONG) {
            Ok(Some(session)) => {
                let since = Instant::now();
                receive(shared, listener, terms, session);
                if terms.is_some() {
                    // Of those that come meanwhile, the listener keeps the newest.
                    thread::sleep(APART.saturating_sub(since.elapsed()));
                }
            }
            Err(NetError::Closed) => return,
            Ok(None) | Err(_) => {}
        }
    }
}

fn receive(
    shared: &Arc<Shared>,
    listener: &Arc<Listener>,
    terms: Option<&Terms>,
    session: Session,
) {
    let (line, mut receiver) = Line::new(session);
    let mut state = lock(&shared.state);
    match &mut state.link {
        // Whatever cuts the link from here on finds the line.
        Some(link) if Arc::ptr_eq(&link.listener, listener) => link.line = Some(line.clone()),
        // Cut since it arrived.
        _ => return line.cut(),
    }
    drop(state);
    if let Some(terms) = terms {
        return exchange::run(shared, terms, &line, receiver);
    }
    // Its first frame, whatever it says, is its last.
    let hold = move || {
        let _ = receiver.recv();
        line.cut();
    };
    if let Err(e) = thread::Builder::new().spawn(hold) {
        tracing::warn!(reason = %e.kind(), "a session got no thread");
    }
}
