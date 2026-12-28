use crate::{Frame, NetError, PublicKey};

/// An open connection to a paired Mac.
pub struct Session {}

impl Session {
    pub fn peer(&self) -> &PublicKey {
        todo!()
    }

    /// The side that dialled sends its hello first.
    pub fn is_dialer(&self) -> bool {
        todo!()
    }

    pub fn closer(&self) -> Closer {
        todo!()
    }

    /// One half per direction, so that both Macs can send at once. The connection closes when
    /// both are dropped.
    pub fn split(self) -> (Sender, Receiver) {
        todo!()
    }
}

pub struct Sender {}

impl Sender {
    /// Returns once the peer's system has taken it all, which says nothing about its being
    /// applied. A frame over its cap is refused before any byte leaves.
    pub fn send(&mut self, _frame: Frame) -> Result<(), NetError> {
        todo!()
    }
}

pub struct Receiver {}

impl Receiver {
    /// Waits for the next frame.
    pub fn recv(&mut self) -> Result<Frame, NetError> {
        todo!()
    }
}

/// Ends a session at once, from any thread.
#[derive(Clone)]
pub struct Closer {}

impl Closer {
    pub fn close(&self) {
        todo!()
    }
}
