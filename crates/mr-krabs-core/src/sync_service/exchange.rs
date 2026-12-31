//! One connection with the paired Mac: this Mac's side of the exchange, as docs/05 describes it.
//! One thread calls the engine and sends; another reads, and never waits for that one.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::{Closer, Farewell, Frame, JoinWord, Receiver, Sender, Session, Stop};
use mrk_sync::{
    MAX_BATCH_BYTES, MAX_HELLO_BYTES, MAX_RECEIPT_BYTES, PeerId, SyncEngine, SyncError,
};

use super::health::{Health, Phase};
use super::talk::{End, Talk};
use super::{Joining, Shared};
use crate::api::SyncProblem;
use crate::peers::Peer;
use crate::support::lock;

/// Between looks at whether something changed here.
const LOOK: Duration = Duration::from_secs(1);

/// For the other Mac to hear that it is no longer paired.
const FAREWELL: Duration = Duration::from_secs(1);

/// What a connection needs, the same for all of them while the pairing lasts.
pub(super) struct Terms {
    pub engine: Arc<dyn SyncEngine>,
    pub joining: Option<Arc<dyn Joining>>,
    pub peer: PeerId,
    /// [`super::RENEW_AFTER`], or less in a test. A connection where something stopped is closed after this long, to try again.
    pub renew_after: Duration,
    pub health: Mutex<Health>,
}

/// A connection, for the thread that serves it and for whoever cuts it.
pub(super) struct Line {
    talk: Talk,
    sender: Mutex<Sender>,
    closer: Closer,
}

impl Line {
    pub fn new(session: Session) -> (Arc<Self>, Receiver) {
        let closer = session.closer();
        let (sender, receiver) = session.split();
        let line = Self {
            talk: Talk::default(),
            sender: Mutex::new(sender),
            closer,
        };
        (Arc::new(line), receiver)
    }

    pub fn cut(&self) {
        self.closer.close();
    }

    /// From here on nothing more is sent, but that it is no longer paired. That takes
    /// [`FAREWELL`] at most, on another thread: the one that serves may be waiting for the engine.
    pub fn unpair(self: Arc<Self>) {
        if !self.talk.unpair() {
            return self.cut();
        }
        let line = self.clone();
        let telling = thread::Builder::new().spawn(move || {
            let _ = lock(&line.sender).send(Frame::Closing(Farewell::Unpaired));
        });
        let closer = self.closer.clone();
        let cutting = thread::Builder::new().spawn(move || {
            thread::sleep(FAREWELL);
            closer.close();
        });
        if telling.is_err() || cutting.is_err() {
            self.cut();
        }
    }
}

/// Runs it to its end.
pub(super) fn run(shared: &Shared, terms: &Terms, line: &Arc<Line>, mut receiver: Receiver) {
    // Another link's may still be waiting for the engine.
    let _one_at_a_time = lock(&shared.serving);
    let since = Instant::now();
    let listening = line.clone();
    let reading = thread::Builder::new().spawn(move || listening.talk.listen(|| receiver.recv()));
    let reading = match reading {
        Ok(reading) => reading,
        Err(e) => {
            tracing::warn!(reason = %e.kind(), "a session got no thread");
            return line.cut();
        }
    };
    lock(&terms.health).phase = Phase::Busy;
    let mut side = Side {
        shared,
        terms,
        line,
        state: None,
        in_flight: None,
        unmoved: None,
        must_look: false,
        position: 0,
        stopped: [false; 2],
        stopped_since: None,
        batches: [0; 2],
    };
    let end = side.go_on();
    let [taken, sent] = side.batches;
    // Whoever unpaired it cuts it, once the other Mac has been told.
    if !line.talk.is_unpaired() {
        line.cut();
    }
    let _ = reading.join();
    let mut health = lock(&terms.health);
    health.phase = Phase::Apart;
    let problem = match end {
        Err(End::Broken) => Some(SyncProblem::Unreadable),
        Err(End::Told(why)) => Some(told(why)),
        Ok(()) | Err(End::Lost | End::Unpaired | End::Closed) => None,
    };
    if let Some(problem) = problem {
        health.failed_whole(problem);
    }
    drop(health);
    let seconds = since.elapsed().as_secs();
    tracing::info!(?end, seconds, taken, sent, "exchange ended");
}

/// What the other Mac's last message means here.
fn told(why: Farewell) -> SyncProblem {
    match why {
        Farewell::Unpaired => SyncProblem::UnpairedByOther,
        Farewell::UpdateYours => SyncProblem::UpdateThisMac,
        Farewell::UpdateMine => SyncProblem::UpdateOtherMac,
        Farewell::OtherHousehold => SyncProblem::OtherHousehold,
        Farewell::PairAgain => SyncProblem::OtherMustPairAgain,
    }
}

struct Side<'a> {
    shared: &'a Shared,
    terms: &'a Terms,
    line: &'a Line,
    /// The other Mac's: its hello, and then its last receipt. Never kept for another connection.
    state: Option<Vec<u8>>,
    /// The batch without an answer.
    in_flight: Option<Vec<u8>>,
    /// The last batch, if its receipt didn't move.
    unmoved: Option<Vec<u8>>,
    /// Whether to ask for a batch although nothing changed here.
    must_look: bool,
    /// The engine's, when it was last asked for a batch.
    position: u64,
    /// By either Mac: what this one takes, and what it sends.
    stopped: [bool; 2],
    stopped_since: Option<Instant>,
    /// Taken and sent.
    batches: [u32; 2],
}

/// `Ok` when this Mac ended it.
type Ended = Result<(), End>;

impl Side<'_> {
    fn go_on(&mut self) -> Ended {
        let mut word = None;
        loop {
            if word.is_none()
                && let Some(joining) = &self.terms.joining
            {
                word = joining.to_say(&self.terms.peer);
                if let Some(word) = word {
                    self.say(Frame::Word(word))?;
                }
            }
            let is_leaving = word == Some(JoinWord::Leaving);
            match self.line.talk.next(LOOK)? {
                None => {}
                Some(Frame::Word(word)) => {
                    if self.hear(word)? {
                        return Ok(());
                    }
                }
                Some(Frame::Heard(word)) => {
                    if let Some(joining) = &self.terms.joining {
                        joining.confirmed(&self.terms.peer, word);
                    }
                }
                // Who isn't joining neither takes nor sends anything.
                Some(_) if is_leaving => {}
                Some(Frame::Hello(state)) => self.greet(state)?,
                Some(Frame::Batch { bytes, .. }) => self.take(&bytes)?,
                Some(Frame::Receipt(state)) => self.follow(state)?,
                Some(Frame::NothingMore) => self.went_well(Stop::Taking),
                // What the other doesn't take is what this one sends.
                Some(Frame::Stopped(Stop::Taking)) => self.stopped_there(Stop::Sending),
                Some(Frame::Stopped(Stop::Sending)) => self.stopped_there(Stop::Taking),
                // `Talk` gives it as an end.
                Some(Frame::Closing(why)) => return Err(End::Told(why)),
            }
            if !is_leaving {
                self.look()?;
            }
            self.note_phase();
            let is_due = |since: Instant| since.elapsed() >= self.terms.renew_after;
            if self.stopped_since.is_some_and(is_due) {
                return Ok(());
            }
        }
    }

    fn say(&mut self, frame: Frame) -> Ended {
        self.line.talk.begin(&frame)?;
        let sent = lock(&self.line.sender).send(frame);
        self.line.talk.sent();
        // The reader knows why, unless it was this Mac's own system that failed.
        sent.map_err(|_| End::Lost)
    }

    /// The engine asks too, in its own transaction. This is for one that didn't.
    fn check_paired(&self) -> Ended {
        let peer = self.shared.peers.known().peer;
        let is_it = |peer: Peer| peer.has_joined && peer.device == self.terms.peer.as_str();
        if peer.is_some_and(is_it) {
            Ok(())
        } else {
            Err(End::Lost)
        }
    }

    // ---- What arrives ----

    fn greet(&mut self, state: Vec<u8>) -> Ended {
        self.check_paired()?;
        let hello = self.terms.engine.hello(&self.terms.peer);
        match hello.and_then(|bytes| within(bytes, MAX_HELLO_BYTES)) {
            Ok(hello) => {
                self.say(Frame::Hello(hello))?;
                self.state = Some(state);
                self.must_look = true;
                Ok(())
            }
            Err(e) => {
                self.refuse(Stop::Taking, &e)?;
                self.refuse(Stop::Sending, &e)
            }
        }
    }

    fn take(&mut self, batch: &[u8]) -> Ended {
        self.check_paired()?;
        let applied = self.terms.engine.apply(&self.terms.peer, batch);
        match applied.and_then(|applied| within(applied.receipt, MAX_RECEIPT_BYTES)) {
            Ok(receipt) => {
                self.batches[0] += 1;
                self.went_well(Stop::Taking);
                lock(&self.terms.health).got_through();
                self.say(Frame::Receipt(receipt))
            }
            Err(e) => self.refuse(Stop::Taking, &e),
        }
    }

    /// Only a receipt that moves is progress: neither other bytes nor fewer rows left are.
    fn follow(&mut self, state: Vec<u8>) -> Ended {
        let sent = self.in_flight.take();
        if self.state.as_ref() == Some(&state) {
            if self.unmoved.is_some() {
                return self.stop(Stop::Sending, SyncProblem::Unreadable);
            }
            self.unmoved = sent;
        } else {
            self.unmoved = None;
            self.state = Some(state);
            self.went_well(Stop::Sending);
            lock(&self.terms.health).got_through();
        }
        self.must_look = true;
        Ok(())
    }

    /// Whether the connection is over.
    fn hear(&mut self, word: JoinWord) -> Result<bool, End> {
        let joining = self.terms.joining.as_ref();
        if joining.is_some_and(|joining| joining.heard(&self.terms.peer, word)) {
            self.say(Frame::Heard(word))?;
            if word == JoinWord::Leaving {
                self.say(Frame::Closing(Farewell::Unpaired))?;
                return Ok(true);
            }
        }
        if word == JoinWord::Leaving {
            self.state = None;
        }
        Ok(false)
    }

    // ---- What this Mac sends ----

    /// Sends the next batch, or says once that there is none. A change that the other Mac may not
    /// see sends nothing at all, so that it can't tell that there was one.
    fn look(&mut self) -> Ended {
        let Some(state) = &self.state else {
            return Ok(());
        };
        // Before asking: what changes meanwhile is looked at again.
        let position = self.terms.engine.position();
        let has_changed = self.must_look || position != self.position;
        if self.in_flight.is_some() || self.stopped[at(Stop::Sending)] || !has_changed {
            return Ok(());
        }
        self.check_paired()?;
        self.position = position;
        self.must_look = false;
        let batch = match self.terms.engine.next_batch(&self.terms.peer, state) {
            Ok(Some(batch)) if batch.bytes.len() > MAX_BATCH_BYTES => Err(SyncError::Storage),
            other => other,
        };
        match batch {
            Err(e) => self.refuse(Stop::Sending, &e),
            Ok(None) => {
                self.went_well(Stop::Sending);
                if self.line.talk.has_said_nothing_more() {
                    return Ok(());
                }
                self.say(Frame::NothingMore)
            }
            Ok(Some(batch)) if self.unmoved.as_ref() == Some(&batch.bytes) => {
                self.stop(Stop::Sending, SyncProblem::Unreadable)
            }
            Ok(Some(batch)) => {
                self.batches[1] += 1;
                self.in_flight = Some(batch.bytes.clone());
                self.say(Frame::Batch {
                    bytes: batch.bytes,
                    remaining: batch.remaining,
                })
            }
        }
    }

    // ---- What goes wrong ----

    /// The other Mac hears only what its person has to do something about. What it could use to
    /// learn something private is one word for all, and the cause stays here.
    fn refuse(&mut self, what: Stop, error: &SyncError) -> Ended {
        let (problem, farewell) = match error {
            SyncError::UpdateNeeded { this_mac: true } => {
                (SyncProblem::UpdateThisMac, Farewell::UpdateMine)
            }
            SyncError::UpdateNeeded { this_mac: false } => {
                (SyncProblem::UpdateOtherMac, Farewell::UpdateYours)
            }
            SyncError::OtherHousehold => (SyncProblem::OtherHousehold, Farewell::OtherHousehold),
            SyncError::IdentityReset => (SyncProblem::PairAgain, Farewell::PairAgain),
            SyncError::UnknownPeer => {
                self.say(Frame::Closing(Farewell::Unpaired))?;
                return Err(End::Closed);
            }
            SyncError::ClockAhead => return self.stop(what, SyncProblem::ClocksApart),
            SyncError::Malformed => return self.stop(what, SyncProblem::Unreadable),
            SyncError::Storage => return self.stop(what, SyncProblem::ThisMacsData),
            SyncError::TooLarge { id, .. } => {
                self.stop(what, SyncProblem::TooLarge)?;
                // Only then: looking for it may take long, and the other Mac could tell by that.
                // A hello or a receipt that is too large has no transaction to show (M7/N-744).
                if what == Stop::Sending {
                    let which = self.shared.too_large(id);
                    lock(&self.terms.health).too_large = which;
                }
                return Ok(());
            }
        };
        lock(&self.terms.health).failed_whole(problem);
        self.say(Frame::Closing(farewell))?;
        Err(End::Closed)
    }

    /// That way goes no further until the next connection, whatever the cause.
    fn stop(&mut self, what: Stop, problem: SyncProblem) -> Ended {
        tracing::warn!(?what, ?problem, "syncing stopped");
        self.note_stop(what, problem);
        self.say(Frame::Stopped(what))
    }

    fn stopped_there(&mut self, what: Stop) {
        self.in_flight = None;
        self.note_stop(what, SyncProblem::StoppedThere);
    }

    fn note_stop(&mut self, what: Stop, problem: SyncProblem) {
        self.stopped[at(what)] = true;
        self.stopped_since.get_or_insert_with(Instant::now);
        lock(&self.terms.health).failed(what, problem);
    }

    // ---- What the screens show ----

    fn went_well(&self, what: Stop) {
        lock(&self.terms.health).went_well(what);
    }

    fn note_phase(&self) {
        let is_done = self.line.talk.is_up_to_date();
        let phase = if is_done {
            Phase::UpToDate
        } else {
            Phase::Busy
        };
        let mut health = lock(&self.terms.health);
        let before = std::mem::replace(&mut health.phase, phase);
        if is_done {
            health.got_through();
        }
        drop(health);
        if is_done && before != phase {
            self.shared.synced();
        }
    }
}

fn at(what: Stop) -> usize {
    match what {
        Stop::Taking => 0,
        Stop::Sending => 1,
    }
}

/// The engine keeps its caps; if it didn't, the network would refuse the message.
fn within(bytes: Vec<u8>, most: usize) -> Result<Vec<u8>, SyncError> {
    if bytes.len() > most {
        return Err(SyncError::Storage);
    }
    Ok(bytes)
}
