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
        self.say_last(&Message::Accepted)?;
        info!("paired");
        Ok(())
    }

    pub(crate) fn refuse(&self, reason: u8) {
        // Otherwise it had ended already: by the other Mac, or by this one's accepting it.
        if self.say_last(&Message::Refused(reason)).is_ok() {
            info!(reason, "pairing refused here");
        }
    }

    /// Says it, gives the other Mac a moment to take it, and closes. Closing at once could destroy
    /// it on the way: TCP does so when something unread, such as a ping, has crossed it.
    fn say_last(&self, message: &Message) -> Result<(), PairingError> {
        let link = &self.open.0;
        link.write_last(message).map_err(|e| self.fail(e))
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
        link.close();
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
