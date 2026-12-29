//! What pairing says about each Mac, and why it may end with nothing.

use std::fmt;

use thiserror::Error;

use crate::{NetError, PublicKey, StaticKey};

/// The reason in [`PairingError::Refused`] when a person cancelled. The others are the caller's.
pub const CANCELLED: u8 = 0;

/// The largest card, in bytes.
pub const MAX_CARD: usize = 4_096;

/// What this Mac tells the other one, once that one has proved the code.
#[derive(Clone)]
pub struct ThisMac {
    pub key: StaticKey,
    /// Its UUID's bytes, not its text: letter case can't make one id look like two.
    pub device_id: [u8; 16],
    /// Up to [`MAX_CARD`] bytes for the caller, never read here. The joiner's is sent before its
    /// person has confirmed.
    pub card: Vec<u8>,
}

/// Who the other Mac is: the one that proved the code.
#[derive(Clone, PartialEq, Eq)]
pub struct OtherMac {
    pub key: PublicKey,
    pub device_id: [u8; 16],
    pub card: Vec<u8>,
}

impl ThisMac {
    pub(crate) fn check(&self) -> Result<(), PairingError> {
        if self.card.len() > MAX_CARD {
            return Err(PairingError::CardTooLarge);
        }
        Ok(())
    }
}

impl fmt::Debug for ThisMac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ThisMac { .. }")
    }
}

impl fmt::Debug for OtherMac {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("OtherMac { .. }")
    }
}

/// Why two Macs were not paired.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum PairingError {
    #[error("a code is six digits")]
    NotACode,
    #[error("the code is not the one the other Mac shows")]
    WrongCode,
    /// Expired, used up or used already; or proved three times by this Mac.
    #[error("the other Mac's code is no longer valid")]
    CodeGone,
    /// It has this Mac's device id or its key.
    #[error("the other Mac says it is this one")]
    SameDevice,
    #[error("the card is larger than allowed")]
    CardTooLarge,
    #[error("the other Mac refused, for reason {reason}")]
    Refused { reason: u8 },
    /// This Mac confirmed and heard nothing back. The other one may count them as paired.
    #[error("the other Mac did not answer the confirmation")]
    NoAnswer,
    #[error(transparent)]
    Net(#[from] NetError),
}

impl PairingError {
    pub fn code(&self) -> &'static str {
        match self {
            Self::NotACode => "NOT_A_CODE",
            Self::WrongCode => "WRONG_CODE",
            Self::CodeGone => "CODE_GONE",
            Self::SameDevice => "SAME_DEVICE",
            Self::CardTooLarge => "CARD_TOO_LARGE",
            Self::Refused { .. } => "REFUSED",
            Self::NoAnswer => "NO_ANSWER",
            Self::Net(e) => e.code(),
        }
    }
}
