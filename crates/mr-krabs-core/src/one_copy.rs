//! One running copy of the app per database (X-926). A restore puts a new file in the place of the
//! live one, so another copy that still had the old file open would lose what it writes.

use std::fs::{File, OpenOptions, TryLockError};
use std::io;
use std::path::Path;

use crate::{ApiError, App};

/// Why [`App::open_alone`] gave no app.
#[derive(Debug, thiserror::Error)]
pub enum OpenAloneError {
    #[error("Mr Krabs is already open on this database")]
    AlreadyOpen,
    #[error(transparent)]
    Failed(#[from] ApiError),
}

/// What a second copy says before it closes (DEC-972).
pub struct AlreadyOpenMessage {
    pub title: &'static str,
    pub message: &'static str,
    pub button: &'static str,
}

/// The message in English when `language`, a tag such as `en-US`, is English; in Spanish for any
/// other language or none. The app's own language is in the database, which this copy can't open.
pub fn already_open_message(language: Option<&str>) -> AlreadyOpenMessage {
    let primary = language.and_then(|tag| tag.split('-').next());
    if primary.is_some_and(|primary| primary.eq_ignore_ascii_case("en")) {
        AlreadyOpenMessage {
            title: "Mr Krabs is already open",
            message: "This copy will close to protect your data. \
                      Keep using the window you already have open.",
            button: "Close",
        }
    } else {
        AlreadyOpenMessage {
            title: "Mr Krabs ya está abierto",
            message: "Esta copia se va a cerrar para proteger tus datos. \
                      Sigue en la ventana que ya tienes abierta.",
            button: "Cerrar",
        }
    }
}

impl App {
    /// [`App::open`] for a shell: refuses, without touching the database, while another process
    /// has it open. The lock lasts as long as the app returned.
    ///
    /// `open` itself takes no lock, because a restore reopens the live file with it while this
    /// process holds the lock.
    pub fn open_alone(db_path: &Path) -> Result<Self, OpenAloneError> {
        let one_copy = keep_others_out(db_path)?;
        let mut app = Self::open(db_path)?;
        app.one_copy = one_copy;
        Ok(app)
    }
}

/// The first half of [`App::open_alone`], for a lock that is needed before there is an app. It lasts
/// as long as the file returned; `None` if it can't be had.
pub(crate) fn keep_others_out(db_path: &Path) -> Result<Option<File>, OpenAloneError> {
    match lock_beside(db_path) {
        Ok(lock) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Err(OpenAloneError::AlreadyOpen),
        // Nobody is kept out of their data because the lock doesn't work (DEC-973).
        Err(TryLockError::Error(e)) => {
            tracing::warn!(kind = ?e.kind(), "no lock: a second copy would not be stopped");
            Ok(None)
        }
    }
}

/// Locks the empty file beside the database (`mrkrabs.sqlite` → `mrkrabs.lock`). The system
/// releases it when the process ends, however it ends. The file is never deleted: two copies could
/// then hold locks on two different files.
fn lock_beside(db_path: &Path) -> Result<File, TryLockError> {
    let file = lock_file(db_path).map_err(TryLockError::Error)?;
    file.try_lock()?;
    Ok(file)
}

fn lock_file(db_path: &Path) -> io::Result<File> {
    if let Some(folder) = db_path.parent() {
        std::fs::create_dir_all(folder)?;
    }
    OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .open(db_path.with_extension("lock"))
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::mpsc::{Sender, channel};

    use super::*;

    /// Tells, when it is dropped, whether the lock is held and whether SQLite's log file is there.
    struct Witness {
        db: PathBuf,
        tell: Sender<(bool, bool)>,
    }

    impl Drop for Witness {
        fn drop(&mut self) {
            let is_locked = matches!(lock_beside(&self.db), Err(TryLockError::WouldBlock));
            let _ = self.tell.send((is_locked, wal_of(&self.db).exists()));
        }
    }

    fn wal_of(db: &Path) -> PathBuf {
        db.with_extension("sqlite-wal")
    }

    /// Otherwise another copy could open the database while this one is still closing it. The
    /// witness goes with the app's imports, between its store and its lock.
    #[test]
    fn the_database_is_closed_before_the_lock_is_released() {
        let folder = std::env::temp_dir().join(format!("mrk-closing-{}", std::process::id()));
        let db = folder.join("mrkrabs.sqlite");
        let app = App::open_alone(&db).unwrap();
        assert!(wal_of(&db).exists());
        let (tell, told) = channel();
        let witness = Witness {
            db: db.clone(),
            tell,
        };
        app.imports.on_progress(move |_| {
            let _kept = &witness;
        });
        drop(app);
        assert_eq!(told.try_recv(), Ok((true, false)));
        let _ = std::fs::remove_dir_all(folder);
    }

    #[test]
    fn the_lock_lasts_as_long_as_the_app() {
        let folder = std::env::temp_dir().join(format!("mrk-one-copy-{}", std::process::id()));
        let db = folder.join("mrkrabs.sqlite");
        let first = App::open_alone(&db).unwrap();
        assert!(matches!(
            App::open_alone(&db),
            Err(OpenAloneError::AlreadyOpen)
        ));
        drop(first);
        assert!(App::open_alone(&db).is_ok());
        let _ = std::fs::remove_dir_all(folder);
    }
}
