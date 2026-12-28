//! Bytes on the wire: records outside the encryption, frames inside it.

use std::io::Read;

use crate::{Limits, NetError};

/// One message between the Macs. The bytes are the sync engine's, never read here.
#[derive(Clone, PartialEq, Eq)]
pub enum Frame {
    Hello(Vec<u8>),
    /// `remaining` is how many rows are still to send after it.
    Batch {
        bytes: Vec<u8>,
        remaining: u64,
    },
    Receipt(Vec<u8>),
}

impl std::fmt::Debug for Frame {
    /// Without the bytes, which are the household's.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Hello(bytes) => write!(f, "Hello({} bytes)", bytes.len()),
            Self::Batch { bytes, remaining } => {
                write!(f, "Batch({} bytes, {remaining} remaining)", bytes.len())
            }
            Self::Receipt(bytes) => write!(f, "Receipt({} bytes)", bytes.len()),
        }
    }
}

/// What a frame decodes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Frame(Frame),
    /// Says only that the peer is there.
    Ping,
}

/// Which records may come now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Handshake,
    Session,
}

/// Reads one record's Noise message into `into`, checking its length before any of it is read.
pub fn read_record(
    _from: &mut impl Read,
    _stage: Stage,
    _into: &mut Vec<u8>,
) -> Result<(), NetError> {
    todo!()
}

/// The plaintexts of the records that carry `message`, in order.
pub fn encode(_message: &Message) -> Vec<Vec<u8>> {
    todo!()
}

/// Puts frames together from the plaintexts of their records.
pub struct FrameDecoder {}

impl FrameDecoder {
    pub fn new(_limits: &Limits) -> Self {
        todo!()
    }

    /// Takes the next record; gives the message it completes. After an error it is of no use.
    pub fn push(&mut self, _plaintext: &[u8]) -> Result<Option<Message>, NetError> {
        todo!()
    }

    /// Bytes reserved for the frame being put together.
    pub fn held(&self) -> usize {
        todo!()
    }
}
