//! What has arrived on one connection and is still to be seen to, with the rules of docs/05 on what
//! may come when. They also bound it: one of each message at most, whatever the other Mac sends.

use std::collections::VecDeque;
use std::sync::{Condvar, Mutex};
use std::time::Duration;

use mrk_net::{Farewell, Frame, JoinWord, NetError, Stop};

use crate::support::lock;

#[derive(Default)]
pub(super) struct Talk {
    state: Mutex<State>,
    changed: Condvar,
}

/// Why there is nothing more to expect.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    Lost,
    /// The other Mac broke the rules.
    Broken,
    Told(Farewell),
    /// This Mac's person unpaired it.
    Unpaired,
    /// This Mac said its last message.
    Closed,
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
    /// Its last word on what it sends.
    has_nothing_more: bool,
    stopped_taking: bool,
    stopped_sending: bool,
    word: Option<JoinWord>,
    has_heard: bool,
}

impl Side {
    /// Notes that this side says `frame`, `other` being the one that hears it. Whether it may.
    fn say(&mut self, other: &mut Self, frame: &Frame) -> bool {
        // Who isn't joining says nothing else.
        if self.word == Some(JoinWord::Leaving) && !matches!(frame, Frame::Heard(_)) {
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
                !std::mem::replace(&mut self.stopped_sending, true) && !self.awaits
            }
            Frame::Closing(_) => true,
            Frame::Word(word) => self.word.replace(*word).is_none(),
            Frame::Heard(word) => {
                other.word == Some(*word) && !std::mem::replace(&mut self.has_heard, true)
            }
        }
    }
}

impl State {
    fn finish(&mut self, end: End) {
        self.end.get_or_insert(end);
        self.came.clear();
    }
}

impl Talk {
    /// Takes in what arrives until the connection ends. It never sends nor waits for who does.
    pub fn listen(&self, mut receive: impl FnMut() -> Result<Frame, NetError>) {
        loop {
            let frame = receive();
            let mut state = lock(&self.state);
            if state.end.is_some() {
                // Read only so that this Mac's last message isn't destroyed on its way.
                if frame.is_err() {
                    return;
                }
                continue;
            }
            match frame {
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
                Err(_) => state.finish(End::Lost),
            }
            let is_over = state.end.is_some();
            drop(state);
            self.changed.notify_all();
            if is_over {
                return;
            }
        }
    }

    /// The next message, or `None` after `wait`.
    pub fn next(&self, wait: Duration) -> Result<Option<Frame>, End> {
        let state = lock(&self.state);
        let is_waiting = |s: &mut State| s.came.is_empty() && s.end.is_none();
        let waited = self.changed.wait_timeout_while(state, wait, is_waiting);
        let mut state = waited.unwrap_or_else(std::sync::PoisonError::into_inner).0;
        match state.end {
            Some(end) => Err(end),
            None => Ok(state.came.pop_front()),
        }
    }

    /// Before sending `frame`, and noted before it can be answered. Refused once it has ended.
    pub fn begin(&self, frame: &Frame) -> Result<(), End> {
        let mut state = lock(&self.state);
        if let Some(end) = state.end {
            return Err(end);
        }
        let State { ours, theirs, .. } = &mut *state;
        let may = ours.say(theirs, frame);
        debug_assert!(may, "this Mac broke the rules");
        state.is_sending = true;
        if matches!(frame, Frame::Closing(_)) {
            state.finish(End::Closed);
        }
        Ok(())
    }

    pub fn sent(&self) {
        lock(&self.state).is_sending = false;
    }

    /// Ends it here. Whether there is time for a last message: not with one halfway.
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

    /// Neither has anything left to send, and nothing is in hand.
    pub fn is_up_to_date(&self) -> bool {
        let state = lock(&self.state);
        let is_done = |side: &Side| side.has_nothing_more && !side.awaits;
        is_done(&state.ours) && is_done(&state.theirs) && state.came.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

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
        for frame in here {
            talk.begin(frame).unwrap();
        }
        let mut frames = there.iter().cloned();
        talk.listen(|| frames.next().ok_or(NetError::Disconnected));
        talk.next(Duration::ZERO).unwrap_err()
    }

    #[test]
    fn what_may_come_is_taken_and_one_step_further_breaks_the_rules() {
        use Frame::{Heard, NothingMore, Stopped, Word};
        use JoinWord::{Leaving, Staying};
        let none: &[Frame] = &[];
        let greeted = &[HELLO][..];
        let cases: [(&[Frame], &[Frame], Frame); 15] = [
            (greeted, &[HELLO], HELLO),
            (greeted, &[HELLO, BATCH], BATCH),
            (greeted, &[HELLO, BATCH], NothingMore),
            (greeted, &[HELLO, BATCH], Stopped(Stop::Sending)),
            (greeted, &[HELLO, NothingMore], NothingMore),
            (greeted, &[HELLO, Stopped(Stop::Sending)], BATCH),
            (greeted, &[HELLO, Stopped(Stop::Sending)], NothingMore),
            (greeted, &[Stopped(Stop::Taking)], Stopped(Stop::Taking)),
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
            last.take().ok_or(NetError::Closed)
        });
        assert_eq!(talk.next(Duration::ZERO), Err(End::Lost));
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
