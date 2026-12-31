//! The app lock (REQ-909): what runs before the person has approved, and when the app locks again.
//!
//! Declared for the acceptance tests and not built yet: until then nothing locks.

use std::fmt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use serde::Serialize;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::{ApiError, App, OpenAloneError};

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

pub trait MacState: Send + Sync {
    fn read(&self) -> MacReading;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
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
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LockStatusDto {
    pub state: LockState,
    pub problem: Option<LockProblem>,
}

/// Lives beside the app, and before it. Cheap to clone.
#[derive(Clone)]
pub struct AppLock;

impl AppLock {
    /// Takes the one-copy lock of the database at `db_path`. With a sealed `database-key` beside it
    /// the app starts locked and nothing is opened: [`AppLock::unlock`] gives the app. Otherwise it
    /// never locks, and the app is here.
    pub fn start(
        db_path: &Path,
        keys: Arc<dyn KeySource>,
        mac: Arc<dyn MacState>,
    ) -> Result<(Self, Option<App>), OpenAloneError> {
        let _ = (keys, mac);
        Ok((Self, Some(App::open_alone(db_path)?)))
    }

    /// `APP_LOCKED` while locked, for every command that isn't on the short allowed list.
    pub fn check(&self, command: &str) -> Result<(), ApiError> {
        let _ = command;
        Ok(())
    }

    pub fn status(&self) -> LockStatusDto {
        LockStatusDto {
            state: LockState::Unlocked,
            problem: None,
        }
    }

    /// Asks for the key and returns once it is answered. The first approval opens the database, and
    /// `ready` takes the app before any command runs.
    pub fn unlock(&self, ready: impl FnOnce(App)) -> LockStatusDto {
        let _ = ready;
        self.status()
    }
}
