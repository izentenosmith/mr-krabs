//! What has arrived on one connection and is still to be seen to, with the rules of docs/05 on what
//! may come when. They also bound it: one of each message at most, whatever the other Mac sends.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use crate::{Farewell, Frame, JoinWord, NetError, Stop, lock};

/// One thread [`listen`](Self::listen)s. Another takes the [`next`](Self::next) message, and says
/// what it is about to send with [`begin`](Self::begin). Whatever cuts it may call the rest.
#[derive(Default)]
pub struct Talk {
    state: Mutex<State>,
    changed: Condvar,
}

/// Why there is nothing more to expect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    /// The connection ended, for whatever reason.
    Lost,
    /// The other Mac broke the rules.
    Broken,
    /// The other Mac's last message.
    Told(Farewell),
    /// This Mac's person unpaired it.
    Unpaired,
    /// This Mac said its last message, or cut it.
    Closed,
    /// This Mac was about to break the rules itself, and didn't send it.
    OutOfTurn,
}

#[derive(Default)]
struct State {
    came: VecDeque<Frame>,
    end: Option<End>,
    is_sending: bool,
    ours: Side,
    theirs: Side,
}

/// What one of the two has said.
#[derive(Default)]
struct Side {
    has_greeted: bool,
    /// Its batch has no answer yet.
    awaits: bool,
    /// Its last word on what it sends: a batch takes it back, and so does saying
    /// that it can't go on or isn't joining.
    has_nothing_more: bool,
    stopped_taking: bool,
    stopped_sending: bool,
    word: Option<JoinWord>,
    has_heard: bool,
}

impl Side {
    /// Notes that this side says `frame`, `other` being the one that hears it. Whether it may.
    fn say(&mut self, other: &mut Self, frame: &Frame) -> bool {
        // Who isn't joining only answers, and ends it.
        let is_answer = matches!(frame, Frame::Heard(_) | Frame::Closing(_));
        if self.word == Some(JoinWord::Leaving) && !is_answer {
            return false;
        }
        let may_send = self.has_greeted && other.has_greeted && !self.awaits;
        let may_send = may_send && !self.stopped_sending && !other.stopped_taking;
        match frame {
            Frame::Hello(_) => !std::mem::replace(&mut self.has_greeted, true),
            Frame::Batch { .. } => {
                self.has_nothing_more = false;
                self.awaits = true;
                may_send
            }
            Frame::Receipt(_) => std::mem::take(&mut other.awaits),
            Frame::NothingMore => !std::mem::replace(&mut self.has_nothing_more, true) && may_send,
            // In a receipt's place, or in the hello's.
            Frame::Stopped(Stop::Taking) => {
                let may = std::mem::take(&mut other.awaits) || !self.has_greeted;
                !std::mem::replace(&mut self.stopped_taking, true) && may
            }
            Frame::Stopped(Stop::Sending) => {
                self.has_nothing_more = false;
                !std::mem::replace(&mut self.stopped_sending, true) && !self.awaits
            }
            Frame::Closing(_) => true,
            Frame::Word(word) => {
                self.has_nothing_more &= *word == JoinWord::Staying;
                self.word.replace(*word).is_none()
            }
            Frame::Heard(word) => {
                other.word == Some(*word) && !std::mem::replace(&mut self.has_heard, true)
            }
        }
    }
}

impl State {
    fn finish(&mut self, end: End) {
        self.end = Some(end);
        // After the other Mac's last message nobody may come back to repeat these.
        let is_kept = matches!(end, End::Told(_) | End::Lost);
        let is_word = |frame: &Frame| matches!(frame, Frame::Word(_) | Frame::Heard(_));
        self.came.retain(|frame| is_kept && is_word(frame));
    }
}

impl Talk {
    /// Takes in what arrives until the connection ends or the other Mac may say no more. It never
    /// sends nor waits for who does. Close the connection when it returns: it may still be open.
    pub fn listen(&self, mut receive: impl FnMut() -> Result<Frame, NetError>) {
        while self.hear(receive()) {}
    }

    /// Whether to go on reading.
    fn hear(&self, got: Result<Frame, NetError>) -> bool {
        let mut state = lock(&self.state);
        if state.end.is_some() {
            // Read only so that this Mac's last message isn't destroyed on its way.
            return got.is_ok();
        }
        match got {
            Ok(Frame::Closing(why)) => state.finish(End::Told(why)),
            Ok(frame) => {
                let State { ours, theirs, .. } = &mut *state;
                if theirs.say(ours, &frame) {
                    state.came.push_back(frame);
                } else {
                    state.finish(End::Broken);
                }
            }
            Err(NetError::Malformed | NetError::TooLarge) => state.finish(End::Broken),
            // Only this Mac's own cut gives it.
            Err(NetError::Closed) => state.finish(End::Closed),
            Err(_) => state.finish(End::Lost),
        }
        let goes_on = state.end.is_none();
        drop(state);
        self.changed.notify_all();
        goes_on
    }

    /// The next message, or `None` after `wait`. A word that came before the end comes before it.
    pub fn next(&self, wait: Duration) -> Result<Option<Frame>, End> {
        let state = lock(&self.state);
        let is_waiting = |s: &mut State| s.came.is_empty() && s.end.is_none();
        let waited = self.changed.wait_timeout_while(state, wait, is_waiting);
        let mut state = waited.unwrap_or_else(std::sync::PoisonError::into_inner).0;
        match (state.came.pop_front(), state.end) {
            (None, Some(end)) => Err(end),
            (frame, _) => Ok(frame),
        }
    }

    /// Before sending `frame`, and noted before it can be answered. An error says not to send it:
    /// it has ended, or `frame` would break the rules, and that ends it. Take
    /// [`next`](Self::next) until its error before leaving, or a word that waits is lost.
    pub fn begin(&self, frame: &Frame) -> Result<(), End> {
        let mut state = lock(&self.state);
        if let Some(end) = state.end {
            return Err(end);
        }
        let State { ours, theirs, .. } = &mut *state;
        if !ours.say(theirs, frame) {
            state.finish(End::OutOfTurn);
            return Err(End::OutOfTurn);
        }
        state.is_sending = true;
        if matches!(frame, Frame::Closing(_)) {
            state.finish(End::Closed);
        }
        Ok(())
    }

    /// After sending it, however that went. If it failed, too large included, end the connection:
    /// its answer would never come.
    pub fn sent(&self) {
        lock(&self.state).is_sending = false;
    }

    /// Ends it here, whatever ended it before. Whether there is time for a last message: not with
    /// one halfway.
    pub fn unpair(&self) -> bool {
        let mut state = lock(&self.state);
        let has_time = state.end.is_none() && !state.is_sending;
        state.finish(End::Unpaired);
        drop(state);
        self.changed.notify_all();
        has_time
    }

    pub fn is_unpaired(&self) -> bool {
        lock(&self.state).end == Some(End::Unpaired)
    }

    pub fn has_said_nothing_more(&self) -> bool {
        lock(&self.state).ours.has_nothing_more
    }

    /// Neither has anything left to send, nothing is in hand, and it goes on.
    pub fn is_up_to_date(&self) -> bool {
        let state = lock(&self.state);
        let is_quiet = state.came.is_empty() && state.end.is_none();
        is_quiet && state.ours.has_nothing_more && state.theirs.has_nothing_more
    }
}

#[cfg(test)]
mod tests {
    use std::thread;
    use std::time::Instant;

    use pretty_assertions::assert_eq;
    use proptest::prelude::*;

    use super::*;

    const BATCH: Frame = Frame::Batch {
        bytes: Vec::new(),
        remaining: 0,
    };
    const HELLO: Frame = Frame::Hello(Vec::new());
    const RECEIPT: Frame = Frame::Receipt(Vec::new());

    /// How it ends once these have arrived and then the connection drops. `here` is what this Mac
    /// said before.
    fn end_of(here: &[Frame], there: &[Frame]) -> End {
        let talk = Talk::default();
        let (mut here, mut there) = (here.iter().peekable(), there.iter().cloned());
        // Its batch goes once the other Mac has greeted.
        while let Some(frame) = here.next_if(|frame| **frame != BATCH) {
            talk.begin(frame).unwrap();
        }
        talk.listen(|| {
            let frame = there.next();
            if frame != Some(HELLO)
                && let Some(batch) = here.next()
            {
                talk.begin(batch).unwrap();
            }
            frame.ok_or(NetError::Disconnected)
        });
        while let Ok(frame) = talk.next(Duration::ZERO) {
            assert!(frame.is_some());
        }
        talk.next(Duration::ZERO).unwrap_err()
    }

    /// After both hellos and these: `true` is this Mac's.
    fn after(said: &[(bool, Frame)]) -> Talk {
        let talk = Talk::default();
        for (is_ours, frame) in [&[(true, HELLO), (false, HELLO)], said].concat() {
            if is_ours {
                talk.begin(&frame).unwrap();
                talk.sent();
            } else {
                assert!(talk.hear(Ok(frame.clone())), "{frame:?} breaks the rules");
                assert_eq!(talk.next(Duration::ZERO), Ok(Some(frame)));
            }
        }
        talk
    }

    #[test]
    fn a_live_connection_goes_round_as_often_as_something_changes() {
        let round = [
            (false, Frame::NothingMore),
            (true, Frame::NothingMore),
            (false, BATCH),
            (true, RECEIPT),
            (true, BATCH),
            (false, RECEIPT),
        ];
        after(&[&round[..], &round, &round].concat());
    }

    #[test]
    fn what_this_mac_refused_isnt_sent_again_and_the_other_way_goes_on() {
        let refused = [(false, BATCH), (true, Frame::Stopped(Stop::Taking))];
        assert!(!after(&refused).hear(Ok(BATCH)));
        let goes_on = [(true, BATCH), (false, RECEIPT)];
        after(&[&refused[..], &goes_on].concat());
        // The other can't go on by itself, and says so.
        after(&[&refused[..], &[(false, Frame::Stopped(Stop::Sending))]].concat());
    }

    #[test]
    fn it_is_up_to_date_only_while_neither_has_anything_left() {
        let done = [(true, Frame::NothingMore), (false, Frame::NothingMore)];
        assert!(!after(&[]).is_up_to_date());
        assert!(!after(&[]).has_said_nothing_more());
        assert!(after(&done[..1]).has_said_nothing_more());
        assert!(!after(&done[..1]).is_up_to_date());
        assert!(!after(&done[1..]).is_up_to_date());
        assert!(after(&done).is_up_to_date());
        for is_ours in [true, false] {
            let leaving = Frame::Word(JoinWord::Leaving);
            for more in [BATCH, Frame::Stopped(Stop::Sending), leaving] {
                let talk = after(&[&done[..], &[(is_ours, more.clone())]].concat());
                assert!(!talk.is_up_to_date(), "{is_ours} {more:?}");
            }
        }
        assert!(!after(&[(true, BATCH), (false, Frame::NothingMore)]).is_up_to_date());
        let talk = after(&done);
        talk.unpair();
        assert!(!talk.is_up_to_date());
        // Not taken yet, and then the connection drops.
        let talk = after(&done);
        assert!(talk.hear(Ok(Frame::Word(JoinWord::Staying))));
        assert!(!talk.is_up_to_date());
        assert!(!talk.hear(Err(NetError::Disconnected)));
        assert!(!talk.is_up_to_date());
    }

    #[test]
    fn a_word_that_came_before_the_end_is_still_given() {
        let leaving = Frame::Word(JoinWord::Leaving);
        let heard = Frame::Heard(JoinWord::Leaving);
        let told = Frame::Closing(Farewell::Unpaired);
        for (last, end) in [
            (Ok(told), End::Told(Farewell::Unpaired)),
            (Err(NetError::Disconnected), End::Lost),
        ] {
            let talk = Talk::default();
            talk.begin(&leaving).unwrap();
            for frame in [HELLO, leaving.clone(), heard.clone()] {
                assert!(talk.hear(Ok(frame)));
            }
            assert!(!talk.hear(last));
            // The hello isn't: there is nobody left to answer.
            assert_eq!(talk.next(Duration::ZERO), Ok(Some(leaving.clone())));
            assert_eq!(talk.begin(&heard), Err(end));
            assert_eq!(talk.next(Duration::ZERO), Ok(Some(heard.clone())));
            assert_eq!(talk.next(Duration::ZERO), Err(end));
        }
        // Whoever broke the rules is believed nothing.
        let talk = Talk::default();
        assert!(talk.hear(Ok(leaving)));
        assert!(!talk.hear(Err(NetError::Malformed)));
        assert_eq!(talk.next(Duration::ZERO), Err(End::Broken));
    }

    /// A restored database must not hear what was said to the one before.
    #[test]
    fn nothing_that_waits_is_given_once_this_mac_cuts_it() {
        for end in [End::Unpaired, End::Closed] {
            let talk = after(&[]);
            for frame in [BATCH, Frame::Word(JoinWord::Staying)] {
                assert!(talk.hear(Ok(frame)));
            }
            if end == End::Unpaired {
                talk.unpair();
            } else {
                assert!(!talk.hear(Err(NetError::Closed)));
            }
            assert_eq!(talk.next(Duration::ZERO), Err(end));
        }
    }

    #[test]
    fn what_cant_be_read_breaks_the_rules() {
        for error in [NetError::Malformed, NetError::TooLarge] {
            let talk = Talk::default();
            assert!(!talk.hear(Err(error)));
            assert_eq!(talk.next(Duration::ZERO), Err(End::Broken));
        }
    }

    #[test]
    fn after_this_mac_ends_it_what_comes_is_read_and_dropped() {
        for is_unpaired in [true, false] {
            let talk = after(&[]);
            let end = if is_unpaired {
                talk.unpair();
                End::Unpaired
            } else {
                talk.begin(&Frame::Closing(Farewell::PairAgain)).unwrap();
                End::Closed
            };
            // Out of turn too: nobody judges it any more.
            for frame in [BATCH, BATCH, HELLO] {
                assert!(talk.hear(Ok(frame)));
            }
            assert_eq!(talk.next(Duration::ZERO), Err(end));
            assert!(!talk.hear(Err(NetError::Closed)));
        }
    }

    #[test]
    fn what_this_mac_may_not_say_is_refused_and_ends_it() {
        for wrong in [RECEIPT, HELLO, Frame::Stopped(Stop::Taking)] {
            let talk = after(&[]);
            assert_eq!(talk.begin(&wrong), Err(End::OutOfTurn), "{wrong:?}");
            assert_eq!(talk.next(Duration::ZERO), Err(End::OutOfTurn));
        }
        let talk = after(&[(true, Frame::Word(JoinWord::Leaving)), (false, BATCH)]);
        assert_eq!(talk.begin(&RECEIPT), Err(End::OutOfTurn));
    }

    #[test]
    fn who_waits_is_woken_by_what_comes_and_by_unpairing() {
        for is_unpaired in [false, true] {
            let talk = Talk::default();
            let start = Instant::now();
            let got = thread::scope(|scope| {
                let waiting = scope.spawn(|| talk.next(Duration::from_secs(20)));
                thread::sleep(Duration::from_millis(200));
                if is_unpaired {
                    talk.unpair();
                } else {
                    talk.hear(Ok(HELLO));
                }
                waiting.join().unwrap()
            });
            let expected = if is_unpaired {
                Err(End::Unpaired)
            } else {
                Ok(Some(HELLO))
            };
            assert_eq!(got, expected);
            assert!(start.elapsed() < Duration::from_secs(10));
        }
    }

    /// A batch of the other Mac may be being applied: who applies it asks before it is kept.
    #[test]
    fn unpairing_counts_whatever_ended_it_before() {
        let ends: [fn(&Talk); 4] = [
            |talk| assert!(!talk.hear(Err(NetError::Disconnected))),
            |talk| assert!(!talk.hear(Err(NetError::Malformed))),
            |talk| assert!(!talk.hear(Ok(Frame::Closing(Farewell::UpdateYours)))),
            |talk| talk.begin(&Frame::Closing(Farewell::PairAgain)).unwrap(),
        ];
        for end in ends {
            let talk = after(&[]);
            end(&talk);
            assert!(!talk.is_unpaired());
            assert!(!talk.unpair(), "there is no time left");
            assert!(talk.is_unpaired());
            assert_eq!(talk.next(Duration::ZERO), Err(End::Unpaired));
        }
    }

    #[test]
    fn what_may_come_is_taken_and_one_step_further_breaks_the_rules() {
        use Frame::{Heard, NothingMore, Stopped, Word};
        use JoinWord::{Leaving, Staying};
        let none: &[Frame] = &[];
        let greeted = &[HELLO][..];
        let sent = &[HELLO, BATCH][..];
        let cases: [(&[Frame], &[Frame], Frame); 20] = [
            (greeted, &[HELLO], HELLO),
            (greeted, &[HELLO, BATCH], BATCH),
            (greeted, &[HELLO, BATCH], NothingMore),
            (greeted, &[HELLO, BATCH], Stopped(Stop::Sending)),
            (greeted, &[HELLO, NothingMore], NothingMore),
            (greeted, &[HELLO, Stopped(Stop::Sending)], BATCH),
            (greeted, &[HELLO, Stopped(Stop::Sending)], NothingMore),
            (greeted, &[Stopped(Stop::Taking)], Stopped(Stop::Taking)),
            (greeted, &[HELLO], Stopped(Stop::Taking)),
            // It takes nothing, and may still send.
            (greeted, &[Stopped(Stop::Taking), HELLO, BATCH], BATCH),
            (
                greeted,
                &[HELLO, Stopped(Stop::Sending)],
                Stopped(Stop::Sending),
            ),
            (sent, &[HELLO, Stopped(Stop::Taking)], Stopped(Stop::Taking)),
            (sent, &[HELLO, RECEIPT], RECEIPT),
            (greeted, &[HELLO], RECEIPT),
            (greeted, none, BATCH),
            (none, &[HELLO], BATCH),
            (none, &[HELLO], NothingMore),
            (none, &[Word(Staying)], Word(Leaving)),
            (none, &[Word(Leaving)], HELLO),
            (&[Word(Staying)], &[Heard(Staying)], Heard(Staying)),
        ];
        for (here, there, wrong) in cases {
            let what = format!("{here:?} {there:?} {wrong:?}");
            assert_eq!(end_of(here, there), End::Lost, "{what}");
            let all = [there, &[wrong]].concat();
            assert_eq!(end_of(here, &all), End::Broken, "{what}");
        }
        // Nobody asked for these.
        assert_eq!(end_of(greeted, &[Heard(Staying)]), End::Broken);
        assert_eq!(end_of(&[Word(Staying)], &[Heard(Leaving)]), End::Broken);
    }

    #[test]
    fn a_batch_is_taken_again_only_once_the_one_before_is_answered() {
        let talk = Talk::default();
        talk.begin(&HELLO).unwrap();
        let mut frames = [HELLO, BATCH].into_iter();
        // It says this once those two are in.
        let mut last = Some(BATCH);
        talk.listen(|| {
            if let Some(frame) = frames.next() {
                return Ok(frame);
            }
            if last.is_some() {
                talk.begin(&RECEIPT).unwrap();
            }
            last.take().ok_or(NetError::Disconnected)
        });
        assert_eq!(talk.next(Duration::ZERO), Err(End::Lost));
    }

    /// Each has to be able to tell the other that it heard, and close.
    #[test]
    fn both_macs_may_leave_at_once() {
        let leaving = Frame::Word(JoinWord::Leaving);
        let talk = Talk::default();
        talk.begin(&leaving).unwrap();
        let mut frames = [leaving].into_iter();
        talk.listen(|| {
            frames.next().ok_or_else(|| {
                talk.begin(&Frame::Heard(JoinWord::Leaving)).unwrap();
                talk.begin(&Frame::Closing(Farewell::Unpaired)).unwrap();
                NetError::Disconnected
            })
        });
        assert_eq!(talk.next(Duration::ZERO), Err(End::Closed));
    }

    /// This Mac's thread, as the core has it: it answers what it takes, and sends when it may.
    #[derive(Default)]
    struct Worker {
        has_greeted: bool,
        in_flight: bool,
        is_stopped: bool,
        has_nothing_more: bool,
    }

    impl Worker {
        fn take(&mut self, talk: &Talk) {
            match talk.next(Duration::ZERO) {
                Ok(Some(Frame::Hello(_))) => {
                    talk.begin(&HELLO).unwrap();
                    self.has_greeted = true;
                }
                Ok(Some(Frame::Batch { .. })) => talk.begin(&RECEIPT).unwrap(),
                Ok(Some(Frame::Receipt(_))) => self.in_flight = false,
                Ok(Some(Frame::Stopped(Stop::Taking))) => {
                    (self.is_stopped, self.in_flight) = (true, false);
                }
                Ok(Some(Frame::Word(word))) => talk.begin(&Frame::Heard(word)).unwrap(),
                _ => {}
            }
        }
        fn send(&mut self, talk: &Talk, is_batch: bool) {
            if !self.has_greeted || self.in_flight || self.is_stopped {
                return;
            }
            if is_batch {
                talk.begin(&BATCH).unwrap();
                (self.in_flight, self.has_nothing_more) = (true, false);
            } else if !std::mem::replace(&mut self.has_nothing_more, true) {
                talk.begin(&Frame::NothingMore).unwrap();
            }
        }
    }

    #[derive(Debug, Clone)]
    enum Step {
        Comes(Frame),
        Takes,
        Sends { is_batch: bool },
    }

    fn steps() -> impl Strategy<Value = Vec<Step>> {
        let words = prop_oneof![Just(JoinWord::Staying), Just(JoinWord::Leaving)];
        let one = prop_oneof![
            4 => Just(Step::Takes),
            2 => any::<bool>().prop_map(|is_batch| Step::Sends { is_batch }),
            2 => Just(Step::Comes(HELLO)),
            3 => Just(Step::Comes(BATCH)),
            3 => Just(Step::Comes(RECEIPT)),
            2 => Just(Step::Comes(Frame::NothingMore)),
            1 => prop_oneof![Just(Stop::Taking), Just(Stop::Sending)]
                .prop_map(|stop| Step::Comes(Frame::Stopped(stop))),
            1 => (words, any::<bool>()).prop_map(|(word, is_word)| {
                Step::Comes(if is_word { Frame::Word(word) } else { Frame::Heard(word) })
            }),
        ];
        // Mostly past the hellos, where there is more to break.
        let greeted = vec![Step::Comes(HELLO), Step::Takes];
        let begun = prop_oneof![3 => Just(greeted), 1 => Just(Vec::new())];
        (begun, prop::collection::vec(one, 0..40)).prop_map(|(a, b)| [a, b].concat())
    }

    proptest! {
        /// Nothing else limits what the other Mac can make this one keep.
        #[test]
        fn no_order_of_messages_keeps_two_of_a_kind(steps in steps()) {
            let talk = Talk::default();
            let mut worker = Worker::default();
            let mut steps = steps.into_iter();
            let mut most = 0;
            talk.listen(|| loop {
                let state = lock(&talk.state);
                for frame in &state.came {
                    let same = state.came.iter().filter(|other| *other == frame).count();
                    most = most.max(same);
                }
                if state.end.is_some() {
                    return Err(NetError::Disconnected);
                }
                drop(state);
                match steps.next() {
                    Some(Step::Comes(frame)) => return Ok(frame),
                    Some(Step::Takes) => worker.take(&talk),
                    Some(Step::Sends { is_batch }) => worker.send(&talk, is_batch),
                    None => return Err(NetError::Disconnected),
                }
            });
            prop_assert!(most <= 1, "{most} of a kind");
        }
    }

    /// One of two honest Macs, with what it has sent and the other hasn't got yet.
    #[derive(Default)]
    struct Honest {
        talk: Talk,
        on_its_way: VecDeque<Frame>,
        has_theirs: bool,
        in_flight: bool,
        refuses: bool,
        /// It took or sent something that then stopped, or heard that the other did.
        is_stopped: bool,
        may_not_send: bool,
        word: Option<JoinWord>,
        was_heard: bool,
        end: Option<End>,
    }

    impl Honest {
        fn is_leaving(&self) -> bool {
            self.word == Some(JoinWord::Leaving)
        }

        fn say(&mut self, frame: Frame) {
            match self.talk.begin(&frame) {
                Ok(()) => self.on_its_way.push_back(frame),
                Err(End::Told(_)) => {}
                Err(end) => panic!("{end:?} on saying {frame:?}"),
            }
            self.talk.sent();
        }

        fn stop_sending(&mut self) {
            if self.in_flight || self.may_not_send || self.is_leaving() || self.end.is_some() {
                return;
            }
            (self.may_not_send, self.is_stopped) = (true, true);
            self.say(Frame::Stopped(Stop::Sending));
        }

        fn say_word(&mut self, word: JoinWord) {
            if self.word.is_none() && self.end.is_none() {
                self.word = Some(word);
                self.say(Frame::Word(word));
            }
        }

        fn send(&mut self, is_batch: bool) {
            let may = self.has_theirs && !self.in_flight && !self.may_not_send;
            if !may || self.is_leaving() || self.end.is_some() {
                return;
            }
            if is_batch {
                self.in_flight = true;
                self.say(BATCH);
            } else if !self.talk.has_said_nothing_more() {
                self.say(Frame::NothingMore);
            }
        }

        /// Whether there was anything.
        fn take(&mut self) -> bool {
            if self.end.is_some() {
                return false;
            }
            let frame = match self.talk.next(Duration::ZERO) {
                Ok(None) => return false,
                Ok(Some(frame)) => frame,
                Err(end) => {
                    self.end = Some(end);
                    return true;
                }
            };
            match frame {
                Frame::Word(word) => {
                    self.say(Frame::Heard(word));
                    if word == JoinWord::Leaving {
                        self.say(Frame::Closing(Farewell::Unpaired));
                        // Told, it goes on taking what came before that.
                        self.end = lock(&self.talk.state).end.filter(|end| *end == End::Closed);
                    }
                }
                Frame::Heard(word) => {
                    assert_eq!(self.word, Some(word));
                    self.was_heard = true;
                }
                _ if self.is_leaving() => {}
                Frame::Hello(_) => {
                    if !lock(&self.talk.state).ours.has_greeted {
                        if self.refuses {
                            self.is_stopped = true;
                            self.say(Frame::Stopped(Stop::Taking));
                            return true;
                        }
                        self.say(HELLO);
                    }
                    self.has_theirs = true;
                }
                Frame::Batch { .. } if self.refuses => {
                    self.is_stopped = true;
                    self.say(Frame::Stopped(Stop::Taking));
                }
                Frame::Batch { .. } => self.say(RECEIPT),
                Frame::Receipt(_) => self.in_flight = false,
                Frame::Stopped(stop) => {
                    self.is_stopped = true;
                    if stop == Stop::Taking {
                        (self.in_flight, self.may_not_send) = (false, true);
                    }
                }
                Frame::NothingMore => {}
                Frame::Closing(_) => unreachable!("it is an end"),
            }
            true
        }
    }

    #[derive(Debug, Clone)]
    enum Act {
        Arrives,
        Takes,
        Sends { is_batch: bool },
        Refuses,
        StopsSending,
        Says(JoinWord),
    }

    fn arrives(macs: &mut [Honest; 2], to: usize) -> bool {
        let Some(frame) = macs[1 - to].on_its_way.pop_front() else {
            return false;
        };
        let talk = &macs[to].talk;
        talk.hear(Ok(frame.clone()));
        let end = lock(&talk.state).end;
        assert_ne!(end, Some(End::Broken), "{frame:?} from an honest Mac");
        true
    }

    proptest! {
        /// Whatever crosses on the way.
        #[test]
        fn two_honest_macs_never_break_the_rules_and_end_up_to_date(
            acts in prop::collection::vec((0..2usize, prop_oneof![
                12 => Just(Act::Arrives),
                12 => Just(Act::Takes),
                6 => any::<bool>().prop_map(|is_batch| Act::Sends { is_batch }),
                1 => Just(Act::Refuses),
                1 => Just(Act::StopsSending),
                1 => prop_oneof![Just(JoinWord::Staying), Just(JoinWord::Leaving)]
                    .prop_map(Act::Says),
            ]), 0..80)
        ) {
            let mut macs = [Honest::default(), Honest::default()];
            macs[0].say(HELLO);
            for (who, act) in acts {
                let mac = &mut macs[who];
                match act {
                    Act::Arrives => _ = arrives(&mut macs, who),
                    Act::Takes => _ = mac.take(),
                    Act::Sends { is_batch } => mac.send(is_batch),
                    Act::Refuses => mac.refuses = true,
                    Act::StopsSending => mac.stop_sending(),
                    Act::Says(word) => mac.say_word(word),
                }
            }
            let mut goes_on = true;
            while goes_on {
                goes_on = false;
                for who in 0..2 {
                    goes_on |= arrives(&mut macs, who) | macs[who].take();
                    macs[who].send(false);
                    goes_on |= !macs[who].on_its_way.is_empty();
                }
            }
            let has_ended = macs.iter().any(|mac| mac.end.is_some());
            let is_stopped = macs.iter().any(|mac| mac.is_stopped);
            for mac in &macs {
                prop_assert_eq!(mac.talk.is_up_to_date(), !has_ended && !is_stopped);
                let has_closed = mac.end == Some(End::Closed);
                prop_assert!(mac.word.is_none() || mac.was_heard || has_closed);
            }
        }
    }

    #[test]
    fn unpairing_ends_it_and_says_whether_a_last_message_fits() {
        for is_sending in [false, true] {
            let talk = Talk::default();
            talk.begin(&HELLO).unwrap();
            if !is_sending {
                talk.sent();
            }
            assert_eq!(talk.unpair(), !is_sending);
            assert_eq!(talk.begin(&BATCH), Err(End::Unpaired));
            assert!(!talk.unpair(), "twice");
        }
    }
}
