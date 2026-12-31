//! One connection with the paired Mac: this Mac's side of the exchange, as docs/05 describes it.
//! One thread calls the engine and sends; another reads, and never waits for that one.

use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use mrk_net::{Closer, End, Farewell, Frame, JoinWord, Receiver, Sender, Session, Stop, Talk};
use mrk_sync::{
    MAX_BATCH_BYTES, MAX_HELLO_BYTES, MAX_RECEIPT_BYTES, PeerId, SyncEngine, SyncError,
};

use super::health::{Health, Phase};
use super::{Joining, Shared};
use crate::api::SyncProblem;
use crate::peers::Peer;
use crate::support::lock;

/// Between looks at whether something changed here.
const LOOK: Duration = Duration::from_secs(1);

/// What a connection needs, the same for all of them while the pairing lasts.
pub(super) struct Terms {
    pub engine: Arc<dyn SyncEngine>,
    pub joining: Option<Arc<dyn Joining>>,
    pub peer: PeerId,
    /// [`super::RENEW_AFTER`], or less in a test.
    pub renew_after: Duration,
    pub health: Mutex<Health>,
}

/// A connection, for the thread that serves it and for whoever cuts it.
pub(super) struct Line {
    talk: Talk,
    /// Then this Mac says its hello first.
    is_dialer: bool,
    sender: Mutex<Sender>,
    closer: Closer,
}

impl Line {
    pub fn new(session: Session) -> (Arc<Self>, Receiver) {
        let (is_dialer, closer) = (session.is_dialer(), session.closer());
        let (sender, receiver) = session.split();
        let line = Self {
            talk: Talk::default(),
            is_dialer,
            sender: Mutex::new(sender),
            closer,
        };
        (Arc::new(line), receiver)
    }

    pub fn cut(&self) {
        self.closer.close();
    }

    /// From here on nothing more is sent, but that it is no longer paired. That is on another
    /// thread, since the one that serves may be waiting for the engine, and ends the connection in
    /// 3 s at most.
    pub fn unpair(self: Arc<Self>) {
        if !self.talk.unpair() {
            return self.cut();
        }
        let line = self.clone();
        let telling = thread::Builder::new().spawn(move || {
            let _ = lock(&line.sender).send(Frame::Closing(Farewell::Unpaired));
            line.cut();
        });
        if telling.is_err() {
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
    let reading = thread::Builder::new().spawn(move || {
        listening.talk.listen(|| receiver.recv());
        // Now, however long the engine takes.
        listening.cut();
    });
    let Ok(reading) = reading else {
        tracing::warn!("a session got no thread");
        return line.cut();
    };
    lock(&terms.health).phase = Phase::Busy;
    let mut side = Side {
        shared,
        terms,
        line,
        has_greeted: false,
        state: None,
        in_flight: None,
        unmoved: None,
        must_look: false,
        position: 0,
        stopped: [false; 2],
        unsettled_since: None,
        lost_a_word: false,
        batches: [0; 2],
    };
    let end = match side.go_on() {
        Err(end @ (End::Told(_) | End::Lost)) => Err(side.hear_the_last(end)),
        end => end,
    };
    let ([taken, sent], seconds) = (side.batches, since.elapsed().as_secs());
    // Whoever unpaired it cuts it, once the other Mac has been told.
    if !line.talk.is_unpaired() {
        line.cut();
    }
    let _ = reading.join();
    let mut health = lock(&terms.health);
    health.phase = Phase::Apart;
    match end {
        Err(End::Broken) => health.failed_whole(SyncProblem::Unreadable),
        Err(End::Told(why)) => health.failed_whole(told(why)),
        // The last is a fault of this Mac, and the log has it.
        Ok(()) | Err(End::Lost | End::Unpaired | End::Closed | End::OutOfTurn) => {}
    }
    drop(health);
    tracing::info!(?end, line.is_dialer, seconds, taken, sent, "exchange ended");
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
    /// Or has tried to.
    has_greeted: bool,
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
    /// What this Mac takes, and what it sends: whether either Mac stopped it, and how much went.
    stopped: [bool; 2],
    batches: [u32; 2],
    /// Since when it isn't up to date, or a word waits for another connection to be said again.
    unsettled_since: Option<Instant>,
    lost_a_word: bool,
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
            if self.line.is_dialer && !is_leaving {
                self.greet()?;
            }
            let frame = self.line.talk.next(LOOK)?;
            // Also before what may take long.
            self.note_phase();
            match frame {
                None => {}
                Some(frame @ (Frame::Word(_) | Frame::Heard(_))) => {
                    if self.hear(&frame)? {
                        return Ok(());
                    }
                }
                // Who isn't joining neither takes nor sends anything.
                Some(_) if is_leaving => {}
                Some(Frame::Hello(state)) => {
                    self.greet()?;
                    (self.state, self.must_look) = (Some(state), true);
                }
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
            if self.unsettled_since.is_some_and(is_due) {
                return Ok(());
            }
        }
    }

    fn say(&mut self, frame: Frame) -> Ended {
        self.line.talk.begin(&frame)?;
        let sent = lock(&self.line.sender).send(frame);
        self.line.talk.sent();
        // Why, the reader knows: see `hear_the_last`.
        sent.map_err(|_| End::Lost)
    }

    /// The engine asks too, in its own transaction. This is for one that didn't.
    fn check_paired(&self) -> Ended {
        let peer = self.shared.peers.known().peer;
        let is_it = |peer: &Peer| peer.has_joined && peer.device == self.terms.peer.as_str();
        peer.filter(is_it).map(|_| ()).ok_or(End::Unpaired)
    }

    /// Once.
    fn greet(&mut self) -> Ended {
        if std::mem::replace(&mut self.has_greeted, true) {
            return Ok(());
        }
        self.check_paired()?;
        let hello = self.terms.engine.hello(&self.terms.peer);
        match hello.and_then(|bytes| within(bytes, MAX_HELLO_BYTES)) {
            Ok(hello) => self.say(Frame::Hello(hello)),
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
                self.batches[at(Stop::Taking)] += 1;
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

    /// A word about joining, or that this Mac's was heard. Whether the connection is over.
    fn hear(&mut self, frame: &Frame) -> Result<bool, End> {
        self.check_paired()?;
        let (joining, peer) = (self.terms.joining.as_ref(), &self.terms.peer);
        match (frame, joining) {
            (Frame::Heard(word), Some(joining)) => joining.confirmed(peer, *word),
            (Frame::Word(word), _) => {
                let is_leaving = *word == JoinWord::Leaving;
                if is_leaving {
                    self.state = None;
                }
                let is_stored = joining.map(|joining| joining.heard(peer, *word));
                self.lost_a_word |= is_stored == Some(false);
                if is_stored == Some(true) {
                    self.say(Frame::Heard(*word))?;
                    if is_leaving {
                        self.say(Frame::Closing(Farewell::Unpaired))?;
                        return Ok(true);
                    }
                }
            }
            _ => {}
        }
        Ok(false)
    }

    /// What came before the other Mac ended it: it may never come back to say it again. And how it
    /// ended, which who fails to send doesn't know.
    fn hear_the_last(&mut self, end: End) -> End {
        loop {
            match self.line.talk.next(LOOK) {
                // There is nobody left to answer.
                Ok(Some(frame)) => _ = self.hear(&frame),
                Ok(None) => return end,
                Err(end) => return end,
            }
        }
    }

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
        (self.position, self.must_look) = (position, false);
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
                self.batches[at(Stop::Sending)] += 1;
                self.in_flight = Some(batch.bytes.clone());
                self.say(Frame::Batch {
                    bytes: batch.bytes,
                    remaining: batch.remaining,
                })
            }
        }
    }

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
        // This Mac's own cause stays, whatever the other one says later.
        if !std::mem::replace(&mut self.stopped[at(what)], true) {
            lock(&self.terms.health).failed(what, problem);
        }
    }

    fn went_well(&self, what: Stop) {
        lock(&self.terms.health).went_well(what);
    }

    fn note_phase(&mut self) {
        let is_done = self.line.talk.is_up_to_date();
        let since = self.unsettled_since.unwrap_or_else(Instant::now);
        self.unsettled_since = (!is_done || self.lost_a_word).then_some(since);
        let mut health = lock(&self.terms.health);
        let before = std::mem::replace(&mut health.phase, Phase::Busy);
        if !is_done {
            return;
        }
        health.phase = Phase::UpToDate;
        health.got_through();
        drop(health);
        if before != Phase::UpToDate {
            self.shared.synced();
        }
    }
}

fn at(what: Stop) -> usize {
    usize::from(what == Stop::Sending)
}

/// The engine keeps its caps; if it didn't, the network would refuse the message.
fn within(bytes: Vec<u8>, most: usize) -> Result<Vec<u8>, SyncError> {
    if bytes.len() > most {
        return Err(SyncError::Storage);
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::mpsc;

    use mrk_net::{Dialer, Limits, Listener, StaticKey, Trust};
    use mrk_store::DeviceRow;
    use mrk_sync::{Applied, Batch};
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::{App, KeyStore, KeyStoreError, Machine, StoredKey, SyncNetwork, SyncService};

    struct NoKeys;

    impl KeyStore for NoKeys {
        fn load(&self) -> Result<Option<StoredKey>, KeyStoreError> {
            Ok(None)
        }
        fn save(&self, _: &StoredKey) -> Result<(), KeyStoreError> {
            Err(KeyStoreError::Refused)
        }
        fn delete(&self) -> Result<(), KeyStoreError> {
            Ok(())
        }
    }

    /// Counts its hellos, and has nothing else to say.
    #[derive(Default)]
    struct Quiet(AtomicU32);

    impl SyncEngine for Quiet {
        fn hello(&self, _: &PeerId) -> Result<Vec<u8>, SyncError> {
            self.0.fetch_add(1, Ordering::SeqCst);
            Ok(vec![7])
        }
        fn next_batch(&self, _: &PeerId, _: &[u8]) -> Result<Option<Batch>, SyncError> {
            Ok(None)
        }
        fn apply(&self, _: &PeerId, _: &[u8]) -> Result<Applied, SyncError> {
            Err(SyncError::Malformed)
        }
        fn position(&self) -> u64 {
            0
        }
    }

    /// The app doesn't dial yet, so no acceptance test can see this. Nor that it waits for the
    /// exchange of a link that was cut: the engine may still be answering that one.
    #[test]
    fn the_mac_that_dialled_says_its_hello_first_and_only_once() {
        const OTHER: &str = "02020202-0202-0202-0202-020202020202";
        let app = App::open_in_memory().unwrap();
        let row = DeviceRow {
            id: OTHER.to_owned(),
            name: "Mac Inventado".to_owned(),
            public_key: None,
            member_id: None,
            paired_at: Some("2026-12-01T00:00:00.000000Z".to_owned()),
            revoked_at: None,
        };
        app.store.write(|w| w.put_other_device(&row)).unwrap();
        app.reload_peers();
        let machine = Machine {
            keys: Arc::new(NoKeys),
            computer_name: "Otro Mac Inventado".to_owned(),
        };
        let app = Arc::new(Mutex::new(app));
        let service = SyncService::new(app, machine, SyncNetwork::loopback(8_248));

        let trust: Trust = Arc::new(|_| true);
        let anywhere = "127.0.0.1:0".parse().unwrap();
        let far_key = StaticKey::generate().unwrap();
        let far = Listener::start(anywhere, &far_key, trust.clone(), Limits::default()).unwrap();
        let near_key = StaticKey::generate().unwrap();
        let mut dialer = Dialer::new(&near_key, trust, Limits::default());
        let (line, receiver) = Line::new(dialer.next(far.local_address()).unwrap());
        let (mut to_near, mut from_near) = {
            let session = far.next(Duration::from_secs(20)).unwrap();
            session.unwrap().split()
        };

        let engine = Arc::new(Quiet::default());
        let terms = Terms {
            engine: engine.clone(),
            joining: None,
            peer: PeerId::from_device_id(OTHER.to_owned()),
            renew_after: Duration::from_secs(60),
            health: Mutex::default(),
        };
        let (tell, came) = mpsc::channel();
        let another = lock(&service.0.serving);
        let said = thread::scope(|scope| {
            scope.spawn(|| run(&service.0, &terms, &line, receiver));
            scope.spawn(
                move || while from_near.recv().is_ok_and(|frame| tell.send(frame).is_ok()) {},
            );
            let next = || came.recv_timeout(Duration::from_secs(10)).ok();
            let too_soon = came.recv_timeout(Duration::from_millis(500)).ok();
            drop(another);
            // Before the other has said anything.
            let first = next();
            let _ = to_near.send(Frame::Hello(vec![8]));
            let second = next();
            // Whatever came: the scope waits for both threads.
            line.cut();
            [too_soon, first, second]
        });
        let hello = Some(Frame::Hello(vec![7]));
        assert_eq!(said, [None, hello, Some(Frame::NothingMore)]);
        assert_eq!(engine.0.load(Ordering::SeqCst), 1);
    }
}
