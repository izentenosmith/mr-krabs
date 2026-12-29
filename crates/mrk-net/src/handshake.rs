//! Noise XX, with each Mac's transport version inside it, and then the listener's verdict. All
//! of it is frozen: see the crate's documentation.

use std::io::Write;
use std::net::TcpStream;
use std::time::Duration;

use snow::{HandshakeState, TransportState};

use crate::key::NOISE;
use crate::timed::Timed;
use crate::wire::{Stage, TAG, read_record, record};
use crate::{NetError, PublicKey, StaticKey, TRANSPORT_VERSION, Trust};

/// Ties a handshake to its purpose: one made for pairing can't be used here.
const PROLOGUE: &[u8] = b"mr-krabs/lan/session";

const VERSION: usize = size_of::<u16>();
/// The three messages: fresh key; fresh key, identity and version; identity and version.
const FIRST: usize = 32;
const SECOND: usize = 32 + (32 + TAG) + (VERSION + TAG);
const THIRD: usize = (32 + TAG) + (VERSION + TAG);

/// The listener's last word. Without it the dialler, which finishes Noise first, could send
/// application bytes to a Mac about to refuse it.
#[derive(Clone, Copy)]
enum Verdict {
    Accepted = 1,
    NotPaired = 2,
    VersionDiffers = 3,
}

/// Who the peer is, and the keys of the session.
pub(crate) type Agreed = (PublicKey, TransportState);

struct Exchange<'a> {
    stream: Timed<'a>,
    noise: HandshakeState,
}

impl<'a> Exchange<'a> {
    fn new(
        stream: &'a TcpStream,
        key: &StaticKey,
        within: Duration,
        build: fn(snow::Builder) -> Result<HandshakeState, snow::Error>,
    ) -> Result<Self, NetError> {
        let private = key.to_bytes();
        let builder = snow::Builder::new(NOISE.parse()?)
            .prologue(PROLOGUE)?
            .local_private_key(&private[..])?;
        Ok(Self {
            stream: Timed::new(stream, within),
            noise: build(builder)?,
        })
    }

    fn say(&mut self, payload: &[u8]) -> Result<(), NetError> {
        let mut message = [0; SECOND];
        let len = self.noise.write_message(payload, &mut message)?;
        let record = record(Stage::Handshake, &message[..len])?;
        Ok(self.stream.write_all(&record)?)
    }

    /// Reads the next message, of exactly `len` bytes, and gives its payload.
    fn hear<const N: usize>(&mut self, len: usize) -> Result<[u8; N], NetError> {
        let message = read_exactly(&mut self.stream, len)?;
        let mut payload = [0; SECOND];
        self.noise.read_message(&message, &mut payload)?;
        payload.first_chunk().copied().ok_or(NetError::Malformed)
    }

    /// The peer's identity, once heard.
    fn peer(&self) -> Result<PublicKey, NetError> {
        let key = self.noise.get_remote_static().ok_or(NetError::BadCrypto)?;
        PublicKey::try_from(key)
    }
}

fn read_exactly(stream: &mut Timed, len: usize) -> Result<Vec<u8>, NetError> {
    let mut message = Vec::new();
    read_record(stream, Stage::Handshake, &mut message)?;
    if message.len() == len {
        Ok(message)
    } else {
        Err(NetError::Malformed)
    }
}

pub(crate) fn update_needed(theirs: u16) -> NetError {
    NetError::UpdateNeeded {
        this_mac: TRANSPORT_VERSION < theirs,
    }
}

/// The side that connected. It hangs up on a stranger before saying who it is.
pub(crate) fn dial(
    stream: &TcpStream,
    key: &StaticKey,
    trust: &Trust,
    within: Duration,
) -> Result<Agreed, NetError> {
    let mut exchange = Exchange::new(stream, key, within, |b| b.build_initiator())?;
    exchange.say(&[])?;
    let theirs = u16::from_be_bytes(exchange.hear(SECOND)?);
    let peer = exchange.peer()?;
    if !trust(&peer) {
        return Err(NetError::UnknownPeer);
    }
    exchange.say(&TRANSPORT_VERSION.to_be_bytes())?;

    let mut noise = exchange.noise.into_transport_mode()?;
    let sealed = read_exactly(&mut exchange.stream, 1 + TAG)?;
    let mut verdict = [0];
    noise.read_message(&sealed, &mut verdict)?;
    let is_same = theirs == TRANSPORT_VERSION;
    match verdict[0] {
        v if v == Verdict::Accepted as u8 && is_same => Ok((peer, noise)),
        v if v == Verdict::NotPaired as u8 => Err(NetError::RefusedByPeer),
        v if v == Verdict::VersionDiffers as u8 && !is_same => Err(update_needed(theirs)),
        _ => Err(NetError::Malformed),
    }
}

/// The side that was connected to. The key is judged before the version, so a stranger can't
/// make this Mac ask for an update.
pub(crate) fn answer(
    stream: &TcpStream,
    key: &StaticKey,
    trust: &Trust,
    within: Duration,
) -> Result<Agreed, NetError> {
    let mut exchange = Exchange::new(stream, key, within, |b| b.build_responder())?;
    let [] = exchange.hear(FIRST)?;
    exchange.say(&TRANSPORT_VERSION.to_be_bytes())?;
    let theirs = u16::from_be_bytes(exchange.hear(THIRD)?);
    let peer = exchange.peer()?;
    let (verdict, outcome) = if !trust(&peer) {
        (Verdict::NotPaired, Err(NetError::UnknownPeer))
    } else if theirs != TRANSPORT_VERSION {
        (Verdict::VersionDiffers, Err(update_needed(theirs)))
    } else {
        (Verdict::Accepted, Ok(peer))
    };

    let mut noise = exchange.noise.into_transport_mode()?;
    let mut sealed = [0; 1 + TAG];
    noise.write_message(&[verdict as u8], &mut sealed)?;
    let said = exchange
        .stream
        .write_all(&record(Stage::Handshake, &sealed)?);
    // A peer that hung up on a refusal is still refused for the reason found.
    let peer = outcome?;
    said?;
    Ok((peer, noise))
}
