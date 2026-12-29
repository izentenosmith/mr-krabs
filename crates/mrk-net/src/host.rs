use std::io::ErrorKind;
use std::net::SocketAddr;
use std::time::Duration;

use crate::{Closer, Code, Limits, NetError, OtherMac, PairingError, ThisMac};

pub(crate) fn todo<T>() -> Result<T, PairingError> {
    Err(NetError::Io(ErrorKind::Unsupported).into())
}

/// Why a code stopped being valid without having been used.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Gone {
    Expired,
    UsedUp,
}

#[derive(Debug)]
pub enum HostEvent {
    AttemptFailed { why: PairingError, tries_left: u8 },
    CodeGone(Gone),
    Ended(PairingError),
    Proved(HostPairing),
}

pub struct PairingHost(Code);

impl PairingHost {
    pub fn start(_: SocketAddr, _: &ThisMac, _: Limits) -> Result<Self, PairingError> {
        todo()
    }
    pub fn code(&self) -> &Code {
        &self.0
    }
    pub fn local_address(&self) -> SocketAddr {
        ([0, 0, 0, 0], 0).into()
    }
    pub fn time_left(&self) -> Duration {
        Duration::ZERO
    }
    pub fn tries_left(&self) -> u8 {
        0
    }
    pub fn next(&self, _wait: Duration) -> Result<Option<HostEvent>, PairingError> {
        todo()
    }
    pub fn close(&self) {}
}

#[derive(Debug)]
pub struct HostPairing(OtherMac, Closer);

impl HostPairing {
    pub fn other_mac(&self) -> &OtherMac {
        &self.0
    }
    pub fn next(&self, _wait: Duration) -> Result<Option<Confirmed>, PairingError> {
        todo()
    }
    pub fn refuse(self, _reason: u8) {}
    pub fn closer(&self) -> Closer {
        self.1.clone()
    }
}

#[derive(Debug)]
pub struct Confirmed(());

impl Confirmed {
    pub fn accept(self) -> Result<(), PairingError> {
        todo()
    }
    pub fn refuse(self, _reason: u8) {}
}
