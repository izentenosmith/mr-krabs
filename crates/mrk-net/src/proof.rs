//! How two Macs that don't know each other prove the typed code, and only then say who they are.
//! SPAKE2 turns the code into a key that nobody can test guesses against, and Noise takes it as
//! its pre-shared key. Nothing here is cryptography of ours. The first four messages are frozen,
//! and the version at the start of what each Mac says: see the crate's documentation.

use std::io::{ErrorKind, Write};
use std::net::TcpStream;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::Duration;

use snow::{HandshakeState, TransportState};
use spake2::{Ed25519Group, Identity, Password, Spake2};
use zeroize::Zeroizing;

use crate::handshake::update_needed;
use crate::timed::Timed;
use crate::wire::{PAIRING_CARD, Stage, read_record, record};
use crate::{
    Code, MAX_CARD, NetError, OtherMac, PairingError, PublicKey, TRANSPORT_VERSION, ThisMac,
};

/// ADR-0004's algorithms, with the pre-shared key before all else: whoever hasn't proved the code
/// is never told who this Mac is.
const NOISE: &str = "Noise_XXpsk0_25519_ChaChaPoly_BLAKE2s";
/// Ties the exchange to its purpose: a session's handshake can't be used here.
const PROLOGUE: &[u8] = b"mr-krabs/lan/pairing";
/// The two roles, so that a message can't be sent back to whoever said it.
const JOINER: &[u8] = b"mr-krabs/lan/pairing/joiner";
const HOST: &[u8] = b"mr-krabs/lan/pairing/host";

/// SPAKE2's message: the side and a point.
const SHARE: usize = 1 + 32;
/// Noise's first message: a fresh key and the tag that proves the code.
const PROOF: usize = 32 + 16;

/// Starts each of the host's two messages, and is all of the last one.
#[derive(Clone, Copy)]
enum Answer {
    GoesOn = 1,
    WrongCode = 2,
    CodeGone = 3,
}

/// Both Macs know the code. What follows is encrypted.
pub(crate) struct Proven<'a> {
    stream: Timed<'a>,
    noise: HandshakeState,
}

/// Who the other Mac is, and the keys of what comes next.
pub(crate) type Met = (OtherMac, TransportState);

/// The host waits for whoever connected to start an attempt, which is one whole message.
pub(crate) fn hear_start(stream: &TcpStream, within: Duration) -> Result<[u8; SHARE], NetError> {
    let start = hear(&mut Timed::new(stream, within), Stage::Pairing)?;
    start.try_into().map_err(|_| NetError::Malformed)
}

/// The host answers an attempt that the code no longer allows.
pub(crate) fn decline(stream: &TcpStream, within: Duration) -> Result<(), NetError> {
    answer(&mut Timed::new(stream, within), Answer::CodeGone, &[])
}

/// The host's half of the proof.
pub(crate) fn check<'a>(
    stream: &'a TcpStream,
    this_mac: &ThisMac,
    code: &Code,
    start: &[u8; SHARE],
    within: Duration,
) -> Result<Proven<'a>, PairingError> {
    let mut stream = Timed::new(stream, within);
    let (joiner, host) = (Identity::new(JOINER), Identity::new(HOST));
    let password = Password::new(code.as_bytes());
    let (spake, share) = no_panic(|| Spake2::<Ed25519Group>::start_b(&password, &joiner, &host))?;
    let mut noise = handshake(spake, start, this_mac, |b| b.build_responder())?;
    answer(&mut stream, Answer::GoesOn, &share)?;

    let proof = hear(&mut stream, Stage::Pairing)?;
    if proof.len() != PROOF {
        return Err(NetError::Malformed.into());
    }
    if noise.read_message(&proof, &mut [0; PROOF]).is_err() {
        // The joiner may have left; the code was wrong all the same.
        let _ = answer(&mut stream, Answer::WrongCode, &[]);
        return Err(PairingError::WrongCode);
    }
    Ok(Proven { stream, noise })
}

impl Proven<'_> {
    /// The host says who it is, and learns who the joiner is.
    pub(crate) fn meet(mut self, this_mac: &ThisMac) -> Result<Met, PairingError> {
        let introduction = introduction(&mut self.noise, this_mac)?;
        answer(&mut self.stream, Answer::GoesOn, &introduction)?;
        let theirs = hear(&mut self.stream, Stage::PairingCard)?;
        let theirs = open(&mut self.noise, &theirs)?;
        self.finish(this_mac, &theirs)
    }

    /// Each Mac checks the same, in the same order, so both find the same refusal.
    fn finish(self, this_mac: &ThisMac, theirs: &[u8]) -> Result<Met, PairingError> {
        // Nothing after the version is read when it differs: another one may say it otherwise.
        let (version, rest) = theirs.split_first_chunk().ok_or(NetError::Malformed)?;
        let version = u16::from_be_bytes(*version);
        if version != TRANSPORT_VERSION {
            return Err(update_needed(version).into());
        }
        let key = self.noise.get_remote_static().ok_or(NetError::BadCrypto)?;
        let key = PublicKey::try_from(key)?;
        let (device_id, card) = rest.split_first_chunk().ok_or(NetError::Malformed)?;
        if card.len() > MAX_CARD {
            return Err(NetError::TooLarge.into());
        }
        if *device_id == this_mac.device_id || key == this_mac.key.public() {
            return Err(PairingError::SameDevice);
        }
        let other_mac = OtherMac {
            key,
            device_id: *device_id,
            card: card.to_vec(),
        };
        let noise = self.noise.into_transport_mode().map_err(NetError::from)?;
        Ok((other_mac, noise))
    }
}

/// All of the joiner's part. `guessed` is told just before the message that gives a false host its
/// guess at the code.
pub(crate) fn join(
    stream: &TcpStream,
    this_mac: &ThisMac,
    code: &Code,
    within: Duration,
    guessed: impl FnOnce(),
) -> Result<Met, PairingError> {
    let mut stream = Timed::new(stream, within);
    let (joiner, host) = (Identity::new(JOINER), Identity::new(HOST));
    let password = Password::new(code.as_bytes());
    let (spake, share) = no_panic(|| Spake2::<Ed25519Group>::start_a(&password, &joiner, &host))?;
    say(&mut stream, &share)?;
    let share = hear_answer(&mut stream, Stage::Pairing)?;
    if share.len() != SHARE {
        return Err(NetError::Malformed.into());
    }

    let mut noise = handshake(spake, &share, this_mac, |b| b.build_initiator())?;
    let proof = seal(&mut noise, &[])?;
    guessed();
    say(&mut stream, &proof)?;
    let theirs = hear_answer(&mut stream, Stage::PairingCard)?;
    let theirs = open(&mut noise, &theirs)?;

    // Said even to a Mac about to be refused, which finds the reason by itself.
    let introduction = introduction(&mut noise, this_mac)?;
    let said = say(&mut stream, &introduction);
    let met = Proven { stream, noise }.finish(this_mac, &theirs)?;
    said?;
    Ok(met)
}

/// The rest of the host's answer, if it goes on.
fn hear_answer(stream: &mut Timed, stage: Stage) -> Result<Vec<u8>, PairingError> {
    let mut answer = hear(stream, stage)?;
    match (answer.remove(0), answer.is_empty()) {
        (goes_on, false) if goes_on == Answer::GoesOn as u8 => Ok(answer),
        (wrong, true) if wrong == Answer::WrongCode as u8 && stage == Stage::PairingCard => {
            Err(PairingError::WrongCode)
        }
        (gone, true) if gone == Answer::CodeGone as u8 && stage == Stage::Pairing => {
            Err(PairingError::CodeGone)
        }
        _ => Err(NetError::Malformed.into()),
    }
}

fn handshake(
    spake: Spake2<Ed25519Group>,
    share: &[u8],
    this_mac: &ThisMac,
    build: fn(snow::Builder) -> Result<HandshakeState, snow::Error>,
) -> Result<HandshakeState, NetError> {
    let shared = spake.finish(share).map_err(|_| NetError::Malformed)?;
    let shared = Zeroizing::new(shared);
    let shared = shared[..].try_into().map_err(|_| NetError::BadCrypto)?;
    let private = this_mac.key.to_bytes();
    let builder = snow::Builder::new(NOISE.parse()?)
        .prologue(PROLOGUE)?
        .local_private_key(&private[..])?
        .psk(0, shared)?;
    Ok(build(builder)?)
}

/// `spake2` panics when the system gives no random bytes. That must end an attempt and nothing more.
fn no_panic<T>(spake: impl FnOnce() -> T) -> Result<T, NetError> {
    catch_unwind(AssertUnwindSafe(spake)).map_err(|_| NetError::Io(ErrorKind::Other))
}

fn introduction(noise: &mut HandshakeState, this_mac: &ThisMac) -> Result<Vec<u8>, NetError> {
    let version = TRANSPORT_VERSION.to_be_bytes();
    seal(
        noise,
        &[&version[..], &this_mac.device_id, &this_mac.card].concat(),
    )
}

fn seal(noise: &mut HandshakeState, payload: &[u8]) -> Result<Vec<u8>, NetError> {
    let mut message = vec![0; PAIRING_CARD];
    let len = noise.write_message(payload, &mut message)?;
    message.truncate(len);
    Ok(message)
}

fn open(noise: &mut HandshakeState, message: &[u8]) -> Result<Vec<u8>, NetError> {
    let mut payload = vec![0; message.len()];
    let len = noise.read_message(message, &mut payload)?;
    payload.truncate(len);
    Ok(payload)
}

fn answer(stream: &mut Timed, answer: Answer, rest: &[u8]) -> Result<(), NetError> {
    say(stream, &[&[answer as u8], rest].concat())
}

/// Whichever the stage, a pairing's record looks the same; only what is heard has a cap.
fn say(stream: &mut Timed, message: &[u8]) -> Result<(), NetError> {
    Ok(stream.write_all(&record(Stage::Pairing, message)?)?)
}

/// The next message, of at least one byte.
fn hear(stream: &mut Timed, stage: Stage) -> Result<Vec<u8>, NetError> {
    let mut message = Vec::new();
    read_record(stream, stage, &mut message)?;
    Ok(message)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_random_source_ends_the_attempt_and_not_the_thread() {
        let failed = no_panic(|| -> u8 { panic!("no random bytes") });
        assert_eq!(failed, Err(NetError::Io(ErrorKind::Other)));
        assert_eq!(no_panic(|| 1), Ok(1));
    }
}
