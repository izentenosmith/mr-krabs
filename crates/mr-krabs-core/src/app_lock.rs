//! The app lock (REQ-909): what runs before the person has approved, and when the app locks again.
//!
//! It lives beside the app, and before it: until the first approval there is no open database.
//! Nothing here runs by itself. The clocks are read each time somebody asks, so a late timer never
//! leaves the app open.
//! **Order of the locks:** the app, then this one's state. Nobody asks for the app, the key or the
//! database while holding the state.

use std::fmt;
use std::fs::File;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use serde::Serialize;
use specta::Type;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::one_copy::keep_others_out;
use crate::support::lock;
use crate::{ApiError, App, ErrorCode, OpenAloneError};

/// Without use, and the app locks.
const UNUSED: Duration = Duration::from_secs(15 * 60);
/// For the person to answer. After that the answer doesn't count.
const TO_ANSWER: Duration = Duration::from_secs(2 * 60);
/// What the two clocks may differ by without the Mac having slept.
const CLOCKS_APART: Duration = Duration::from_secs(2);
/// What the lock screen needs. Every other command is refused, those of a later version too.
const WHILE_LOCKED: [&str; 2] = ["lock_status", "lock_unlock"];
/// The sealed key, beside the database. With it there, the app locks.
const KEY_FILE: &str = "database-key";

/// The key that opens the database.
#[derive(Clone)]
pub struct DatabaseKey(Zeroizing<[u8; Self::LEN]>);

impl DatabaseKey {
    pub const LEN: usize = 32;

    pub fn new(bytes: [u8; Self::LEN]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// For the database only.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0[..]
    }
}

impl fmt::Debug for DatabaseKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("DatabaseKey { .. }")
    }
}

/// Why there is no key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum KeyRefusal {
    #[error("the person cancelled")]
    Cancelled,
    /// Not answering, or any failure that isn't known: it may work later.
    #[error("the key can't be had now")]
    NotNow,
    #[error("the key was sealed by a newer version")]
    TooNew,
    /// Only when it is certain.
    #[error("the key can't be opened on this Mac")]
    CannotOpen,
    #[error("this Mac has no chip")]
    NoChip,
}

/// Asks the person, and the chip, for the key. It may take as long as a person does.
pub trait KeySource: Send + Sync {
    fn key(&self) -> Result<DatabaseKey, KeyRefusal>;
}

/// The Mac at one moment, as the shell reads it from macOS.
#[derive(Debug, Clone, Copy)]
pub struct MacReading {
    /// Mr Krabs's window is the one in use.
    pub is_in_front: bool,
    /// Since anybody last touched the keyboard, the mouse or the trackpad, in any app.
    pub since_input: Duration,
    /// Locked, or showing another user's session.
    pub is_locked: bool,
    /// Of a clock that stops while the Mac sleeps.
    pub awake: Duration,
    /// Of a clock that doesn't.
    pub elapsed: Duration,
}

/// Read with the lock's state held, each time a command asks: it must answer at once, and never wait
/// for the main thread or ask the lock.
pub trait MacState: Send + Sync {
    fn read(&self) -> MacReading;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LockState {
    Unlocked,
    Locked,
    /// macOS's dialog is waiting for the person.
    Asking,
    /// Approved: the database is being opened.
    Opening,
}

/// What the last try to unlock ended in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum LockProblem {
    Cancelled,
    NotAnswering,
    TooNew,
    CannotOpen,
    /// Approved, but the database didn't open.
    OpenFailed,
}

/// `lock_status`: states only, never a name, a path or an amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LockStatusDto {
    pub state: LockState,
    pub problem: Option<LockProblem>,
}

/// Cheap to clone: every clone is the same lock.
#[derive(Clone)]
pub struct AppLock(Option<Arc<Inner>>);

struct Inner {
    db_path: PathBuf,
    keys: Arc<dyn KeySource>,
    mac: Arc<dyn MacState>,
    state: Mutex<State>,
}

struct State {
    is_locked: bool,
    /// The one that is being answered or is opening the database.
    attempt: Option<Attempt>,
    last_attempt: u64,
    problem: Option<LockProblem>,
    /// The one that opened the database: each approval must bring it again.
    key: Option<DatabaseKey>,
    /// Keeps other copies out until there is an app to hold it.
    one_copy: Option<File>,
    /// By the clock that stops while the Mac sleeps.
    last_use: Duration,
    seen: MacReading,
}

struct Attempt {
    id: u64,
    since: Duration,
    is_opening: bool,
    /// The Mac locked or slept meanwhile: the database stays open, and the app locked.
    is_void: bool,
}

impl AppLock {
    /// One that never locks.
    pub fn off() -> Self {
        Self(None)
    }

    /// Takes the one-copy lock of the database at `db_path`. With a sealed `database-key` beside it
    /// the app starts locked and nothing is opened: [`AppLock::unlock`] gives the app. Otherwise it
    /// never locks, and the app is here.
    pub fn start(
        db_path: &Path,
        keys: Arc<dyn KeySource>,
        mac: Arc<dyn MacState>,
    ) -> Result<(Self, Option<App>), OpenAloneError> {
        // Only when it is certain that there is none: a link to nowhere, or a failure, still locks.
        let key_file = std::fs::symlink_metadata(db_path.with_file_name(KEY_FILE));
        if key_file.is_err_and(|e| e.kind() == ErrorKind::NotFound) {
            return Ok((Self::off(), Some(App::open_alone(db_path)?)));
        }
        let one_copy = keep_others_out(db_path)?;
        let seen = mac.read();
        tracing::info!(why = "start", "locked");
        let inner = Inner {
            db_path: db_path.to_owned(),
            keys,
            mac,
            state: Mutex::new(State {
                is_locked: true,
                attempt: None,
                last_attempt: 0,
                problem: None,
                key: None,
                one_copy,
                last_use: seen.awake,
                seen,
            }),
        };
        Ok((Self(Some(Arc::new(inner))), None))
    }

    /// `APP_LOCKED` while locked, for every command that isn't on the short allowed list. Ask before
    /// reading its arguments, and again once it has the app, which it may have waited for
    /// ([`crate::commands::dispatch`] does).
    pub fn check(&self, command: &str) -> Result<(), ApiError> {
        let Some(inner) = &self.0 else { return Ok(()) };
        if WHILE_LOCKED.contains(&command) || !inner.now().is_locked {
            return Ok(());
        }
        Err(ApiError::new(ErrorCode::AppLocked, "the app is locked"))
    }

    pub fn status(&self) -> LockStatusDto {
        match &self.0 {
            Some(inner) => inner.now().status(),
            None => LockStatusDto {
                state: LockState::Unlocked,
                problem: None,
            },
        }
    }

    /// Asks for the key and returns once it is answered, or at once if it is open or being asked
    /// already. The first approval opens the database, and `ready` takes the app before any command
    /// runs.
    pub fn unlock(&self, ready: impl FnOnce(App)) -> LockStatusDto {
        if let Some(inner) = &self.0 {
            // On its own line: in the `if`, the state would stay held while the person answers.
            let attempt = inner.now().begin();
            if let Some(id) = attempt {
                let answer = inner.keys.key();
                inner.answered(id, answer, ready);
            }
        }
        self.status()
    }
}

impl Inner {
    /// The state, once the clocks and the Mac have been looked at.
    fn now(&self) -> MutexGuard<'_, State> {
        let mut state = lock(&self.state);
        // With the state held, so that readings are seen in the order they were taken.
        state.look(self.mac.read());
        state
    }

    fn answered(
        self: &Arc<Self>,
        id: u64,
        answer: Result<DatabaseKey, KeyRefusal>,
        ready: impl FnOnce(App),
    ) {
        let mut state = self.now();
        if state.attempt.as_ref().is_none_or(|now| now.id != id) {
            tracing::info!(reason = "late", "refused");
            return;
        }
        let key = match answer {
            Ok(key) => key,
            Err(refusal) => {
                let (reason, problem) = refusal.says();
                return state.refuse(reason, problem);
            }
        };
        match &state.key {
            Some(held) if held.as_bytes() == key.as_bytes() => state.unlock(),
            // The next start opens with the new one, and says so if it doesn't.
            Some(_) => state.refuse("other_key", LockProblem::NotAnswering),
            None => {
                if let Some(attempt) = &mut state.attempt {
                    attempt.is_opening = true;
                }
                drop(state);
                self.open(key, ready);
            }
        }
    }

    /// The first approval. `key` is at hand here for the day `App` opens an encrypted database.
    fn open(self: &Arc<Self>, key: DatabaseKey, ready: impl FnOnce(App)) {
        let Ok(mut app) = App::open(&self.db_path) else {
            return self.now().refuse("open_failed", LockProblem::OpenFailed);
        };
        app.app_lock = AppLock(Some(self.clone()));
        app.one_copy = lock(&self.state).one_copy.take();
        ready(app);
        let mut state = self.now();
        state.key = Some(key);
        if state.attempt.as_ref().is_some_and(|now| now.is_void) {
            state.attempt = None;
            return;
        }
        state.unlock();
    }
}

impl State {
    /// Locks, or ends the attempt, if what the Mac says now calls for it.
    fn look(&mut self, now: MacReading) {
        let passed = now.elapsed.saturating_sub(self.seen.elapsed);
        let awake = now.awake.saturating_sub(self.seen.awake);
        let has_slept = passed > awake + CLOCKS_APART;
        self.seen = now;
        if self.is_locked {
            self.follow_attempt(now.is_locked || has_slept);
            return;
        }
        let used = now.awake.saturating_sub(now.since_input);
        // Whoever is back after too long finds it locked.
        if now.is_in_front && used.saturating_sub(self.last_use) < UNUSED {
            self.last_use = self.last_use.max(used);
        }
        if let Some(why) = self.why_lock(has_slept) {
            self.is_locked = true;
            tracing::info!(why, "locked");
        }
    }

    fn why_lock(&self, has_slept: bool) -> Option<&'static str> {
        if self.seen.is_locked {
            Some("mac_locked")
        } else if has_slept {
            Some("mac_slept")
        } else if self.seen.awake.saturating_sub(self.last_use) >= UNUSED {
            Some("unused")
        } else {
            None
        }
    }

    /// `has_left`: the Mac locked or slept since the last look.
    fn follow_attempt(&mut self, has_left: bool) {
        let Some(attempt) = &mut self.attempt else {
            return;
        };
        if attempt.is_opening {
            attempt.is_void |= has_left;
        } else if has_left {
            self.attempt = None;
        } else if self.seen.awake.saturating_sub(attempt.since) >= TO_ANSWER {
            self.refuse("no_answer", LockProblem::NotAnswering);
        }
    }

    /// Starts an attempt, unless there is nothing to unlock, or one is under way, or the Mac is
    /// locked.
    fn begin(&mut self) -> Option<u64> {
        if !self.is_locked || self.attempt.is_some() || self.seen.is_locked {
            return None;
        }
        self.problem = None;
        self.last_attempt += 1;
        self.attempt = Some(Attempt {
            id: self.last_attempt,
            since: self.seen.awake,
            is_opening: false,
            is_void: false,
        });
        Some(self.last_attempt)
    }

    fn refuse(&mut self, reason: &'static str, problem: LockProblem) {
        self.attempt = None;
        self.problem = Some(problem);
        tracing::info!(reason, "refused");
    }

    fn unlock(&mut self) {
        self.attempt = None;
        self.is_locked = false;
        self.last_use = self.seen.awake;
        tracing::info!("unlocked");
    }

    fn status(&self) -> LockStatusDto {
        let state = match &self.attempt {
            _ if !self.is_locked => LockState::Unlocked,
            None => LockState::Locked,
            Some(attempt) if attempt.is_opening => LockState::Opening,
            Some(_) => LockState::Asking,
        };
        LockStatusDto {
            state,
            problem: self.problem,
        }
    }
}

impl KeyRefusal {
    /// For the log, and for the screen.
    fn says(self) -> (&'static str, LockProblem) {
        match self {
            Self::Cancelled => ("cancelled", LockProblem::Cancelled),
            Self::NotNow => ("not_now", LockProblem::NotAnswering),
            Self::TooNew => ("too_new", LockProblem::TooNew),
            Self::CannotOpen => ("cannot_open", LockProblem::CannotOpen),
            Self::NoChip => ("no_chip", LockProblem::CannotOpen),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::{Receiver, Sender, channel};

    use pretty_assertions::assert_eq;

    use super::*;

    /// Each answer, when the test sends it. Tells each time it is asked.
    struct Chip {
        asked: Mutex<Sender<()>>,
        answers: Mutex<Receiver<Result<DatabaseKey, KeyRefusal>>>,
    }

    impl KeySource for Chip {
        fn key(&self) -> Result<DatabaseKey, KeyRefusal> {
            lock(&self.asked).send(()).unwrap();
            lock(&self.answers).recv().unwrap()
        }
    }

    struct Desk(Mutex<MacReading>);

    impl MacState for Desk {
        fn read(&self) -> MacReading {
            *lock(&self.0)
        }
    }

    struct Scene {
        folder: PathBuf,
        lock: AppLock,
        desk: Arc<Desk>,
        answer: Sender<Result<DatabaseKey, KeyRefusal>>,
        asked: Receiver<()>,
    }

    impl Drop for Scene {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }

    fn scene(name: &str) -> Scene {
        let folder =
            std::env::temp_dir().join(format!("mrk-app-lock-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join(KEY_FILE), b"sealed").unwrap();
        let (answer, answers) = channel();
        let (asked, was_asked) = channel();
        let desk = Arc::new(Desk(Mutex::new(MacReading {
            is_in_front: true,
            since_input: Duration::ZERO,
            is_locked: false,
            awake: Duration::from_secs(100),
            elapsed: Duration::from_secs(100),
        })));
        let chip = Arc::new(Chip {
            asked: Mutex::new(asked),
            answers: Mutex::new(answers),
        });
        let (app_lock, app) =
            AppLock::start(&folder.join("mrkrabs.sqlite"), chip, desk.clone()).unwrap();
        assert!(app.is_none());
        Scene {
            folder,
            lock: app_lock,
            desk,
            answer,
            asked: was_asked,
        }
    }

    fn key() -> DatabaseKey {
        DatabaseKey::new([9; DatabaseKey::LEN])
    }

    /// The database is open by then, so the app is handed over all the same: sync goes on.
    #[test]
    fn a_mac_that_locks_while_the_database_opens_leaves_the_app_locked() {
        let s = scene("opening");
        s.answer.send(Ok(key())).unwrap();
        let mut app = None;
        let status = s.lock.unlock(|opened| {
            assert_eq!(s.lock.status().state, LockState::Opening);
            lock(&s.desk.0).is_locked = true;
            assert_eq!(s.lock.status().state, LockState::Opening);
            lock(&s.desk.0).is_locked = false;
            app = Some(opened);
        });
        assert_eq!(status.state, LockState::Locked);
        assert!(app.is_some());
        assert!(s.lock.check("tx_list").is_err());

        s.answer.send(Ok(key())).unwrap();
        let status = s.lock.unlock(|_| panic!("a second app"));
        assert_eq!(status.state, LockState::Unlocked);
    }

    #[test]
    fn an_answer_to_an_old_dialog_says_nothing_about_the_new_one() {
        let s = scene("late");
        std::thread::scope(|scope| {
            let old = scope.spawn(|| s.lock.unlock(|_| panic!("a late answer opened it")));
            s.asked.recv().unwrap();
            lock(&s.desk.0).awake += TO_ANSWER;
            lock(&s.desk.0).elapsed += TO_ANSWER;
            assert_eq!(s.lock.status().problem, Some(LockProblem::NotAnswering));

            let new = s.lock.0.as_ref().unwrap().now().begin();
            assert!(new.is_some());
            s.answer.send(Err(KeyRefusal::TooNew)).unwrap();
            assert_eq!(old.join().unwrap().state, LockState::Asking);
            assert_eq!(s.lock.status().problem, None);
        });
    }

    #[test]
    fn a_use_nobody_has_looked_at_yet_counts_unless_it_came_too_late() {
        let s = scene("unseen-use");
        s.answer.send(Ok(key())).unwrap();
        s.lock.unlock(drop);
        let pass = |time: Duration, since_input| {
            let mut now = lock(&s.desk.0);
            now.awake += time;
            now.elapsed += time;
            now.since_input = since_input;
        };
        // Nobody looked for 15 minutes, and a key was pressed one second ago.
        pass(UNUSED, Duration::from_secs(1));
        assert_eq!(s.lock.status().state, LockState::Unlocked);
        // Counted from that key.
        pass(UNUSED - Duration::from_secs(2), UNUSED);
        assert_eq!(s.lock.status().state, LockState::Unlocked);
        // Pressed too late: whoever is back finds it locked.
        pass(Duration::from_secs(1), Duration::ZERO);
        assert_eq!(s.lock.status().state, LockState::Locked);
    }

    #[test]
    fn a_key_file_that_cannot_be_read_about_still_locks() {
        let s = scene("dangling");
        let folder = s.folder.join("other");
        std::fs::create_dir_all(&folder).unwrap();
        std::os::unix::fs::symlink(folder.join("gone"), folder.join(KEY_FILE)).unwrap();
        let chip = s.lock.0.as_ref().unwrap().keys.clone();
        let (app_lock, app) =
            AppLock::start(&folder.join("mrkrabs.sqlite"), chip, s.desk.clone()).unwrap();
        assert!(app.is_none());
        assert_eq!(app_lock.status().state, LockState::Locked);
    }

    #[test]
    fn clocks_that_differ_a_little_are_no_sleep() {
        let s = scene("clocks");
        s.answer.send(Ok(key())).unwrap();
        s.lock.unlock(drop);
        for _ in 0..10 {
            lock(&s.desk.0).elapsed += CLOCKS_APART;
            assert_eq!(s.lock.status().state, LockState::Unlocked);
        }
        lock(&s.desk.0).elapsed += CLOCKS_APART + Duration::from_millis(1);
        assert_eq!(s.lock.status().state, LockState::Locked);
    }
}
