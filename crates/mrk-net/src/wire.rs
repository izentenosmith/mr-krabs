//! Bytes on the wire: records outside the encryption, frames inside it.
//!
//! A record is its kind (1 byte), the length of its Noise message (2, big-endian) and the
//! message. A frame is its kind (1 byte), the length of its body (4), `remaining` (8) and the
//! body. It starts on a new record and fills every record but its last, so it has exactly one
//! encoding, and nobody can trickle empty or tiny records.

use std::fmt;
use std::io::Read;

use crate::{Limits, NetError};

const RECORD_HEADER: usize = 3;
const FRAME_HEADER: usize = 13;
/// What the encryption adds to each record.
pub(crate) const TAG: usize = 16;
/// The largest plaintext in a record: Noise messages end at 65,535 bytes.
const FULL: usize = 65_535 - TAG;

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

impl fmt::Debug for Frame {
    /// Without the bytes, which are the household's.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Hello = 1,
    Batch = 2,
    Receipt = 3,
    Ping = 4,
}

impl Kind {
    fn of(byte: u8) -> Option<Self> {
        [Self::Hello, Self::Batch, Self::Receipt, Self::Ping]
            .into_iter()
            .find(|kind| *kind as u8 == byte)
    }

    /// The largest body it may have.
    fn cap(self, limits: &Limits) -> usize {
        match self {
            Self::Hello | Self::Receipt => limits.small_body,
            Self::Batch => limits.batch_body,
            Self::Ping => 0,
        }
    }
}

impl Message {
    fn parts(&self) -> (Kind, u64, &[u8]) {
        match self {
            Self::Frame(Frame::Hello(bytes)) => (Kind::Hello, 0, bytes),
            Self::Frame(Frame::Batch { bytes, remaining }) => (Kind::Batch, *remaining, bytes),
            Self::Frame(Frame::Receipt(bytes)) => (Kind::Receipt, 0, bytes),
            Self::Ping => (Kind::Ping, 0, &[]),
        }
    }

    pub(crate) fn fits(&self, limits: &Limits) -> bool {
        let (kind, _, body) = self.parts();
        body.len() <= kind.cap(limits)
    }
}

/// Which records may come now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stage {
    Handshake,
    Pairing,
    /// The pairing's two records that carry a card.
    PairingCard,
    Session,
}

impl Stage {
    fn kind(self) -> u8 {
        match self {
            Self::Handshake => 1,
            Self::Pairing | Self::PairingCard => 0,
            Self::Session => 3,
        }
    }

    /// The longest Noise message. A handshake's are at most 98 bytes; until it ends, this is all
    /// a stranger can make this Mac hold.
    fn cap(self) -> usize {
        match self {
            Self::Handshake | Self::Pairing | Self::PairingCard => 128,
            Self::Session => FULL + TAG,
        }
    }
}

/// Reads one record's Noise message into `into`, checking its length before any of it is read.
pub fn read_record(from: &mut impl Read, stage: Stage, into: &mut Vec<u8>) -> Result<(), NetError> {
    let mut header = [0; RECORD_HEADER];
    from.read_exact(&mut header)?;
    let [kind, len @ ..] = header;
    if kind != stage.kind() {
        return Err(NetError::Malformed);
    }
    let len = usize::from(u16::from_be_bytes(len));
    if len > stage.cap() {
        return Err(NetError::TooLarge);
    }
    if len < TAG {
        return Err(NetError::Malformed);
    }
    into.clear();
    into.resize(len, 0);
    from.read_exact(into)?;
    Ok(())
}

/// The record that carries this Noise message.
pub(crate) fn record(stage: Stage, sealed: &[u8]) -> Result<Vec<u8>, NetError> {
    let len = u16::try_from(sealed.len()).map_err(|_| NetError::TooLarge)?;
    let mut record = Vec::with_capacity(RECORD_HEADER + sealed.len());
    record.push(stage.kind());
    record.extend(len.to_be_bytes());
    record.extend(sealed);
    Ok(record)
}

/// The plaintexts of the records that carry `message`, in order. Its body must be within its cap.
pub fn encode(message: &Message) -> Vec<Vec<u8>> {
    let (kind, remaining, body) = message.parts();
    let (first, rest) = body.split_at(body.len().min(FULL - FRAME_HEADER));
    let mut start = Vec::with_capacity(FRAME_HEADER + first.len());
    start.push(kind as u8);
    // No cap reaches 4 GiB.
    start.extend((body.len() as u32).to_be_bytes());
    start.extend(remaining.to_be_bytes());
    start.extend(first);
    let mut records = vec![start];
    records.extend(rest.chunks(FULL).map(<[u8]>::to_vec));
    records
}

/// Puts frames together from the plaintexts of their records.
pub struct FrameDecoder {
    limits: Limits,
    begun: Option<Begun>,
}

struct Begun {
    kind: Kind,
    remaining: u64,
    len: usize,
    body: Vec<u8>,
}

impl FrameDecoder {
    pub fn new(limits: &Limits) -> Self {
        Self {
            limits: limits.clone(),
            begun: None,
        }
    }

    /// Takes the next record; gives the message it completes. After an error it is of no use.
    pub fn push(&mut self, plaintext: &[u8]) -> Result<Option<Message>, NetError> {
        let (mut frame, part, room) = match self.begun.take() {
            Some(frame) => (frame, plaintext, FULL),
            None => {
                let (header, part) = plaintext
                    .split_first_chunk::<FRAME_HEADER>()
                    .ok_or(NetError::Malformed)?;
                (self.begin(header)?, part, FULL - FRAME_HEADER)
            }
        };
        if part.len() != (frame.len - frame.body.len()).min(room) {
            return Err(NetError::Malformed);
        }
        frame.body.extend(part);
        if frame.body.len() < frame.len {
            self.begun = Some(frame);
            return Ok(None);
        }
        let (bytes, remaining) = (frame.body, frame.remaining);
        Ok(Some(match frame.kind {
            Kind::Hello => Message::Frame(Frame::Hello(bytes)),
            Kind::Batch => Message::Frame(Frame::Batch { bytes, remaining }),
            Kind::Receipt => Message::Frame(Frame::Receipt(bytes)),
            Kind::Ping => Message::Ping,
        }))
    }

    /// Reserves for a body only once its length is known to be within its cap.
    fn begin(&self, header: &[u8; FRAME_HEADER]) -> Result<Begun, NetError> {
        let [kind, l0, l1, l2, l3, remaining @ ..] = *header;
        let kind = Kind::of(kind).ok_or(NetError::Malformed)?;
        let remaining = u64::from_be_bytes(remaining);
        if remaining != 0 && kind != Kind::Batch {
            return Err(NetError::Malformed);
        }
        let len = u32::from_be_bytes([l0, l1, l2, l3]) as usize;
        if len != 0 && kind == Kind::Ping {
            return Err(NetError::Malformed);
        }
        if len > kind.cap(&self.limits) {
            return Err(NetError::TooLarge);
        }
        Ok(Begun {
            kind,
            remaining,
            len,
            body: Vec::with_capacity(len),
        })
    }

    /// Bytes reserved for the frame being put together.
    pub fn held(&self) -> usize {
        self.begun.as_ref().map_or(0, |frame| frame.body.capacity())
    }
}
