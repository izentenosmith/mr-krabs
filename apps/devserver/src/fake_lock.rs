//! The app lock's fakes, to look at the lock screen in a browser (docs/08). The desktop app has none
//! of this.

use std::collections::VecDeque;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use mr_krabs_core::{DatabaseKey, KeyRefusal, KeySource, MacReading, MacState};

/// What the person takes to answer, to see the screen meanwhile.
const ANSWERING: Duration = Duration::from_secs(3);
const UNTIL_LOCKED: u64 = 30;

/// A person who gives each answer in turn, and then the last one for ever, at a Mac that is always
/// used and that locks for a moment some time after each approval.
pub struct FakeLock {
    started: Instant,
    until_locked: Duration,
    state: Mutex<State>,
}

struct State {
    answers: VecDeque<Result<(), KeyRefusal>>,
    locks_at: Option<Instant>,
}

impl FakeLock {
    /// `MRK_FAKE_LOCK`, such as `cancelled,approved`, and `MRK_FAKE_LOCK_SECONDS`. Without them there
    /// is no chip, which only matters with a `database-key` beside the database.
    pub fn from_env() -> Result<Self, String> {
        let answers = match std::env::var("MRK_FAKE_LOCK") {
            Ok(names) => names.split(',').map(answer).collect::<Result<_, _>>()?,
            Err(_) => VecDeque::from([Err(KeyRefusal::NoChip)]),
        };
        let seconds = match std::env::var("MRK_FAKE_LOCK_SECONDS") {
            Ok(seconds) => seconds
                .parse()
                .map_err(|_| "MRK_FAKE_LOCK_SECONDS is not a number of seconds")?,
            Err(_) => UNTIL_LOCKED,
        };
        Ok(Self {
            started: Instant::now(),
            until_locked: Duration::from_secs(seconds),
            state: Mutex::new(State {
                answers,
                locks_at: None,
            }),
        })
    }
}

fn answer(name: &str) -> Result<Result<(), KeyRefusal>, String> {
    Ok(match name.trim() {
        "approved" => Ok(()),
        "cancelled" => Err(KeyRefusal::Cancelled),
        "not_now" => Err(KeyRefusal::NotNow),
        "too_new" => Err(KeyRefusal::TooNew),
        "cannot_open" => Err(KeyRefusal::CannotOpen),
        other => return Err(format!("MRK_FAKE_LOCK has no answer {other:?}")),
    })
}

impl KeySource for FakeLock {
    fn key(&self) -> Result<DatabaseKey, KeyRefusal> {
        std::thread::sleep(ANSWERING);
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let answer = match state.answers.len() {
            0 | 1 => state.answers.front().copied(),
            _ => state.answers.pop_front(),
        };
        answer.unwrap_or(Err(KeyRefusal::NotNow))?;
        state.locks_at = Some(Instant::now() + self.until_locked);
        Ok(DatabaseKey::new([0; DatabaseKey::LEN]))
    }
}

impl MacState for FakeLock {
    fn read(&self) -> MacReading {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let is_locked = state.locks_at.is_some_and(|at| Instant::now() >= at);
        if is_locked {
            state.locks_at = None;
        }
        let now = self.started.elapsed();
        MacReading {
            is_in_front: true,
            since_input: Duration::ZERO,
            is_locked,
            awake: now,
            elapsed: now,
        }
    }
}
