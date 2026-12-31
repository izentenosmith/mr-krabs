//! Bytes on the wire: records outside the encryption, frames inside it.
//!
//! A record is its kind (1 byte), the length of its Noise message (2, big-endian) and the
//! message. A frame is its kind (1 byte), the length of its body (4), `remaining` (8) and the
//! body. It starts on a new record and fills every record but its last, so it has exactly one
//! encoding, and nobody can trickle empty or tiny records.
//!
//! Records of kind 2 are pairing's. Its first messages are not frames, nor all encrypted: see
//! `proof.rs`.

use std::borrow::Cow;
use std::fmt;
use std::io::Read;

use crate::{Farewell, JoinWord, Limits, NetError, Stop};

const RECORD_HEADER: usize = 3;
const FRAME_HEADER: usize = 13;
/// What the encryption adds to each record.
pub(crate) const TAG: usize = 16;
/// The largest plaintext in a record: Noise messages end at 65,535 bytes.
const FULL: usize = 65_535 - TAG;

/// One message between the Macs. The bytes are the sync engine's, never read here. Which may come
/// when is the caller's to check (docs/05).
#[derive(Clone, PartialEq, Eq)]
pub enum Frame {
    Hello(Vec<u8>),
    /// `remaining` is how many rows are still to send after it.
    Batch {
        bytes: Vec<u8>,
        remaining: u64,
    },
    Receipt(Vec<u8>),
    /// There is nothing more to send for what the other Mac said last that it has.
    NothingMore,
    Stopped(Stop),
    /// The last one of whoever sends it.
    Closing(Farewell),
    Word(JoinWord),
    /// What the word says is stored.
    Heard(JoinWord),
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
            Self::NothingMore => f.write_str("NothingMore"),
            Self::Stopped(stop) => write!(f, "Stopped({stop:?})"),
            Self::Closing(why) => write!(f, "Closing({why:?})"),
            Self::Word(word) => write!(f, "Word({word:?})"),
            Self::Heard(word) => write!(f, "Heard({word:?})"),
        }
    }
}

/// What a frame decodes to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Message {
    Frame(Frame),
    /// Says only that the peer is there.
    Ping,
    /// The other person's no, with a reason for the caller. This and the next two are pairing's.
    Refused(u8),
    /// The joiner's yes.
    Confirmed,
    /// The host's, which pairs them.
    Accepted,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Hello = 1,
    Batch = 2,
    Receipt = 3,
    Ping = 4,
    Refused = 5,
    Confirmed = 6,
    Accepted = 7,
    NothingMore = 8,
    Stopped = 9,
    Closing = 10,
    Word = 11,
    Heard = 12,
}

impl Kind {
    /// The kind this byte says, if it may come at this stage.
    fn of(byte: u8, stage: Stage) -> Option<Self> {
        let kinds: &[Self] = if stage == Stage::Session {
            &[
                Self::Hello,
                Self::Batch,
                Self::Receipt,
                Self::Ping,
                Self::NothingMore,
                Self::Stopped,
                Self::Closing,
                Self::Word,
                Self::Heard,
            ]
        } else {
            &[Self::Ping, Self::Refused, Self::Confirmed, Self::Accepted]
        };
        kinds.iter().find(|kind| **kind as u8 == byte).copied()
    }

    /// The length of its body, when it can have only one.
    fn len(self) -> Option<usize> {
        match self {
            Self::Hello | Self::Batch | Self::Receipt => None,
            Self::Refused | Self::Stopped | Self::Closing | Self::Word | Self::Heard => Some(1),
            Self::Ping | Self::Confirmed | Self::Accepted | Self::NothingMore => Some(0),
        }
    }

    /// The largest body it may have.
    fn cap(self, limits: &Limits) -> usize {
        match self {
            Self::Hello | Self::Receipt => limits.small_body,
            Self::Batch => limits.batch_body,
            Self::Refused | Self::Stopped | Self::Closing | Self::Word | Self::Heard => 1,
            Self::Ping | Self::Confirmed | Self::Accepted | Self::NothingMore => 0,
        }
    }
}

impl Message {
    fn parts(&self) -> (Kind, u64, Cow<'_, [u8]>) {
        let byte = |byte: u8| Cow::Owned(vec![byte]);
        let none = Cow::Borrowed(&[][..]);
        match self {
            Self::Frame(Frame::Hello(bytes)) => (Kind::Hello, 0, bytes.into()),
            Self::Frame(Frame::Batch { bytes, remaining }) => {
                (Kind::Batch, *remaining, bytes.into())
            }
            Self::Frame(Frame::Receipt(bytes)) => (Kind::Receipt, 0, bytes.into()),
            Self::Frame(Frame::NothingMore) => (Kind::NothingMore, 0, none),
            Self::Frame(Frame::Stopped(stop)) => (Kind::Stopped, 0, byte(*stop as u8)),
            Self::Frame(Frame::Closing(why)) => (Kind::Closing, 0, byte(*why as u8)),
            Self::Frame(Frame::Word(word)) => (Kind::Word, 0, byte(*word as u8)),
            Self::Frame(Frame::Heard(word)) => (Kind::Heard, 0, byte(*word as u8)),
            Self::Ping => (Kind::Ping, 0, none),
            Self::Refused(reason) => (Kind::Refused, 0, byte(*reason)),
            Self::Confirmed => (Kind::Confirmed, 0, none),
            Self::Accepted => (Kind::Accepted, 0, none),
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
            Self::Pairing | Self::PairingCard => 2,
            Self::Session => 3,
        }
    }

    /// The shortest message. Pairing's are not all encrypted.
    fn least(self) -> usize {
        match self {
            Self::Pairing | Self::PairingCard => 1,
            Self::Handshake | Self::Session => TAG,
        }
    }

    /// The longest Noise message. A handshake's are at most 98 bytes; until it ends, this is all
    /// a stranger can make this Mac hold.
    fn cap(self) -> usize {
        match self {
            Self::Handshake | Self::Pairing => 128,
            Self::PairingCard => PAIRING_CARD,
            Self::Session => FULL + TAG,
        }
    }
}

/// The host's introduction with the largest card: its answer, a fresh key, its identity, and then
/// its version, device id and card.
pub(crate) const PAIRING_CARD: usize = 1 + 32 + (32 + TAG) + (2 + 16 + crate::MAX_CARD + TAG);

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
    if len < stage.least() {
        return Err(NetError::Malformed);
    }
    into.clear();
    // Exactly, so that what a peer makes this Mac hold is what the caps say.
    into.reserve_exact(len);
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
    stage: Stage,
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
        Self::for_stage(Stage::Session, limits)
    }

    pub(crate) fn for_stage(stage: Stage, limits: &Limits) -> Self {
        Self {
            stage,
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
            Kind::Refused => Message::Refused(*bytes.first().ok_or(NetError::Malformed)?),
            Kind::Confirmed => Message::Confirmed,
            Kind::Accepted => Message::Accepted,
            Kind::NothingMore => Message::Frame(Frame::NothingMore),
            Kind::Stopped => Message::Frame(Frame::Stopped(Stop::read(&bytes)?)),
            Kind::Closing => Message::Frame(Frame::Closing(Farewell::read(&bytes)?)),
            Kind::Word => Message::Frame(Frame::Word(JoinWord::read(&bytes)?)),
            Kind::Heard => Message::Frame(Frame::Heard(JoinWord::read(&bytes)?)),
        }))
    }

    /// Reserves for a body only once its length is known to be within its cap.
    fn begin(&self, header: &[u8; FRAME_HEADER]) -> Result<Begun, NetError> {
        let [kind, l0, l1, l2, l3, remaining @ ..] = *header;
        let kind = Kind::of(kind, self.stage).ok_or(NetError::Malformed)?;
        let remaining = u64::from_be_bytes(remaining);
        if remaining != 0 && kind != Kind::Batch {
            return Err(NetError::Malformed);
        }
        let len = u32::from_be_bytes([l0, l1, l2, l3]) as usize;
        if kind.len().is_some_and(|only| only != len) {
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
