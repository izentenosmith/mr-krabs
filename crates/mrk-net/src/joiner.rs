use std::net::SocketAddr;
use std::time::Duration;

use crate::host::todo;
use crate::{Closer, Code, Limits, OtherMac, PairingError, ThisMac};

pub struct Joiner(Closer);

impl Joiner {
    pub fn new(_: &ThisMac, _: Limits) -> Result<Self, PairingError> {
        todo()
    }
    pub fn next(&mut self, _: SocketAddr, _: &Code) -> Result<JoinerPairing, PairingError> {
        todo()
    }
    pub fn closer(&self) -> Closer {
        self.0.clone()
    }
}

#[derive(Debug)]
pub struct JoinerPairing(OtherMac, Closer);

impl JoinerPairing {
    pub fn other_mac(&self) -> &OtherMac {
        &self.0
    }
    pub fn check(&self, _wait: Duration) -> Result<(), PairingError> {
        todo()
    }
    pub fn confirm(self) -> Result<OtherMac, PairingError> {
        todo()
    }
    pub fn refuse(self, _reason: u8) {}
    pub fn closer(&self) -> Closer {
        self.1.clone()
    }
}
