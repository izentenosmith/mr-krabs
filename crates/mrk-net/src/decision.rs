//! The connection while the two people decide, and the last words on it.

use std::net::TcpStream;
use std::sync::{Arc, Condvar, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use snow::TransportState;
use tracing::info;

use crate::code::Moment;
use crate::session::{Link, Open};
use crate::wire::{Message, Stage};
use crate::{Closer, Limits, NetError, PairingError, lock, wait_while};

/// One Mac's side of it. The connection closes when this is dropped.
pub(crate) struct Decision {
    open: Open,
    heard: Arc<Heard>,
    /// How long the joiner waits for its answer.
    answer: Duration,
}

/// What the other Mac has said, as its reader finds it.
struct Heard {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    word: Word,
    /// When the word came.
    came: Option<Moment>,
    ended: Option<PairingError>,
}

/// The one word that this side waits for: the confirmation at the host, its answer at the joiner.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Word {
    /// It would answer something not yet said.
    NotDue,
    Due,
    Come,
    Taken,
}

impl Decision {
    /// The host's side: the joiner may confirm at any moment.
    pub(crate) fn of_host(
        stream: Arc<TcpStream>,
        noise: TransportState,
        limits: &Limits,
    ) -> Result<Self, NetError> {
        Self::start(stream, noise, limits, Message::Confirmed, Word::Due)
    }

    pub(crate) fn of_joiner(
        stream: Arc<TcpStream>,
        noise: TransportState,
        limits: &Limits,
    ) -> Result<Self, NetError> {
        Self::start(stream, noise, limits, Message::Accepted, Word::NotDue)
    }

    fn start(
        stream: Arc<TcpStream>,
        noise: TransportState,
        limits: &Limits,
        expected: Message,
        word: Word,
    ) -> Result<Self, NetError> {
        // A ping that takes longer has nobody at the other end, and would keep the last word waiting.
        let limits = Limits {
            send_frame: limits.farewell,
            ..limits.clone()
        };
        let open = Open::start(stream, noise, Stage::Pairing, &limits)?;
        let heard = Arc::new(Heard {
            state: Mutex::new(State {
                word,
                came: None,
                ended: None,
            }),
            changed: Condvar::new(),
        });
        let (link, hearing) = (open.0.clone(), heard.clone());
        thread::Builder::new()
            .spawn(move || hearing.listen(&link, &expected))
            .map_err(NetError::no_thread)?;
        Ok(Self {
            open,
            heard,
            answer: limits.answer,
        })
    }

    /// Waits up to `most` for the end, which is the error.
    pub(crate) fn check(&self, most: Duration) -> Result<(), PairingError> {
        self.wait(most, |_| false).map(drop)
    }

    /// The host waits for the confirmation, given once.
    pub(crate) fn confirmation(&self, most: Duration) -> Result<bool, PairingError> {
        self.wait(most, |word| {
            let has_come = *word == Word::Come;
            if has_come {
                *word = Word::Taken;
            }
            has_come
        })
    }

    /// Waits until `is_done` or the end, which goes first.
    fn wait(
        &self,
        most: Duration,
        mut is_done: impl FnMut(&mut Word) -> bool,
    ) -> Result<bool, PairingError> {
        let mut done = false;
        let heard = &self.heard;
        let state = wait_while(&heard.changed, &heard.state, most, |state| {
            done = state.ended.is_none() && is_done(&mut state.word);
            state.ended.is_none() && !done
        });
        state.ended.map_or(Ok(done), Err)
    }

    /// The joiner confirms, and waits for the host to accept.
    pub(crate) fn confirm(&self) -> Result<(), PairingError> {
        let since = Instant::now();
        let within = self.answer;
        let mut state = lock(&self.heard.state);
        if let Some(ended) = state.ended {
            return Err(ended);
        }
        state.word = Word::Due;
        drop(state);

        let link = &self.open.0;
        // The reader may not have noticed yet. The host has heard nothing, so it can't accept.
        link.check_open().map_err(|e| self.fail(e))?;
        let answer = match link.write_most(within, &Message::Confirmed) {
            Ok(()) => {
                let left = within.saturating_sub(since.elapsed());
                self.wait(left, |word| *word == Word::Come)
            }
            Err(e) => Err(self.fail(e)),
        };
        // From here on the host may have accepted, whatever else went wrong.
        let outcome = match answer {
            Ok(true) => Ok(()),
            Err(refused @ PairingError::Refused { .. }) => Err(refused),
            Ok(false) | Err(_) => Err(PairingError::NoAnswer),
        };
        link.close();
        if let Err(e) = &outcome {
            info!(code = e.code(), "not paired");
        } else {
            info!("paired");
        }
        outcome
    }

    /// The host's answer to the confirmation.
    pub(crate) fn accept(&self) -> Result<(), PairingError> {
        self.check(Duration::ZERO)?;
        let came = lock(&self.heard.state).came;
        // The joiner's wait began before its word came here, so it has given up by now.
        if came.is_none_or(|came| Moment::now().since(came) >= self.answer) {
            return Err(self.fail(NetError::TimedOut));
        }
        let said = self.open.0.write_last(&Message::Accepted);
        said.map_err(|e| self.fail(e))?;
        info!("paired");
        Ok(())
    }

    pub(crate) fn refuse(&self, reason: u8) {
        let link = &self.open.0;
        // It fails when all has ended already: by the other Mac, or by this one's accepting it.
        match link.write_last(&Message::Refused(reason)) {
            Ok(()) => info!(reason, "refusal sent"),
            Err(e) => drop(link.end(e)),
        }
    }

    /// Why it ended, once writing has failed: the other Mac may have said it.
    fn fail(&self, error: NetError) -> PairingError {
        let ended = self.open.0.end(error);
        // The reader finds the connection closed, and says so at once.
        let told = self.check(Duration::from_secs(1));
        told.err().unwrap_or(ended.into())
    }

    pub(crate) fn closer(&self) -> Closer {
        Closer::of_connection(&self.open.0)
    }
}

impl Heard {
    /// Until the end, or the joiner's until the answer.
    fn listen(&self, link: &Link, expected: &Message) {
        let ended = loop {
            match link.hear() {
                Ok(Message::Ping) => {}
                Ok(Message::Refused(reason)) => break PairingError::Refused { reason },
                Ok(word) if word == *expected && self.take() => {
                    if word == Message::Accepted {
                        link.close();
                        return;
                    }
                }
                Ok(_) => break link.end(NetError::Malformed).into(),
                Err(e) => break e.into(),
            }
        };
        info!(code = ended.code(), "pairing ended");
        lock(&self.state).ended = Some(ended);
        self.changed.notify_all();
        link.close_between_sends();
    }

    /// Notes that the word has come, if it was due.
    fn take(&self) -> bool {
        let mut state = lock(&self.state);
        let is_due = state.word == Word::Due;
        if is_due {
            state.word = Word::Come;
            state.came = Some(Moment::now());
            self.changed.notify_all();
        }
        is_due
    }
}

#[cfg(test)]
mod tests {
    use std::net::TcpListener;

    use pretty_assertions::assert_eq;

    use super::*;

    /// The two sides of one, with keys of nobody.
    fn both() -> (Decision, Decision) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let near = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (far, _) = listener.accept().unwrap();
        let noise = || snow::Builder::new("Noise_NN_25519_ChaChaPoly_BLAKE2s".parse().unwrap());
        let mut host = noise().build_responder().unwrap();
        let mut joiner = noise().build_initiator().unwrap();
        let (mut sent, mut read) = ([0; 100], [0; 100]);
        let len = joiner.write_message(&[], &mut sent).unwrap();
        host.read_message(&sent[..len], &mut read).unwrap();
        let len = host.write_message(&[], &mut sent).unwrap();
        joiner.read_message(&sent[..len], &mut read).unwrap();
        let (host, joiner) = (host.into_transport_mode(), joiner.into_transport_mode());
        let limits = Limits::default();
        (
            Decision::of_host(near.into(), host.unwrap(), &limits).unwrap(),
            Decision::of_joiner(far.into(), joiner.unwrap(), &limits).unwrap(),
        )
    }

    /// Or macOS may say that the answer went out, and drop it: this Mac would be paired alone.
    #[test]
    fn a_refusal_does_not_close_while_the_answer_is_being_sent() {
        let (host, joiner) = both();
        let link = &host.open.0;
        let sending = link.hold_sends();
        let refusing = thread::spawn(move || joiner.refuse(1));
        let ended = wait_while(
            &host.heard.changed,
            &host.heard.state,
            Duration::from_secs(15),
            |state| state.ended.is_none(),
        )
        .ended;
        assert_eq!(ended, Some(PairingError::Refused { reason: 1 }));
        thread::sleep(Duration::from_millis(300));
        assert_eq!(link.check_open(), Ok(()));
        drop(sending);
        let start = Instant::now();
        while link.check_open().is_ok() {
            assert!(start.elapsed() < Duration::from_secs(15), "it stays open");
            thread::sleep(Duration::from_millis(10));
        }
        refusing.join().unwrap();
    }
}
