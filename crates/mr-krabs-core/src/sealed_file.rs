//! One file with a sealed secret: whole or not at all, and in the system's backups or out of them.
//! It doesn't know who sealed it.

use std::fs::{self, DirBuilder, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};

use thiserror::Error;

use crate::chip::Sealed;

/// Many times what a sealed key takes. A longer file isn't one, and cut here it won't open.
const MOST: u64 = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Backups {
    Included,
    /// Then the file needs a folder of its own, which is kept out too: the mark that keeps a file
    /// out can be lost.
    Excluded,
}

/// It names no path: that would tell whose Mac it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
#[error("{step}: {kind}")]
pub struct FileError {
    step: &'static str,
    kind: ErrorKind,
}

/// What was being done when it failed.
fn at(step: &'static str) -> impl Fn(io::Error) -> FileError + Copy {
    move |error| FileError {
        step,
        kind: error.kind(),
    }
}

pub struct SealedFile {
    path: PathBuf,
    backups: Backups,
    exclude: fn(&Path) -> io::Result<()>,
}

impl SealedFile {
    pub fn new(path: PathBuf, backups: Backups) -> Self {
        Self {
            path,
            backups,
            exclude: exclude_from_backups,
        }
    }

    /// The place of the device's key inside the app's data folder.
    pub fn of_device_key(data: &Path) -> Self {
        let path = data.join("not-backed-up").join("device-key");
        Self::new(path, Backups::Excluded)
    }

    /// For the tests: to see each file before it takes its place, or to fail there.
    #[cfg(feature = "fake-chip")]
    pub fn excluding_with(self, exclude: fn(&Path) -> io::Result<()>) -> Self {
        Self { exclude, ..self }
    }

    /// `None` when there is no file, or an empty one.
    pub fn read(&self) -> Result<Option<Sealed>, FileError> {
        let bytes = bytes_of(&self.path).map_err(at("reading it"))?;
        Ok(bytes.and_then(Sealed::new))
    }

    /// Whole or not at all: after a power cut there is the old one or the new one.
    pub fn replace(&self, sealed: &Sealed) -> Result<(), FileError> {
        let folder = self.folder();
        let mut private = DirBuilder::new();
        let private = private.recursive(true).mode(0o700);
        private.create(folder).map_err(at("making its folder"))?;
        self.keep_out(folder)?;
        let new = self.new_path();
        let placed = self.write(&new, sealed).and_then(|()| {
            let renamed = fs::rename(&new, &self.path);
            renamed.map_err(at("putting it in its place"))
        });
        if placed.is_err() {
            let _ = fs::remove_file(&new);
        }
        placed?;
        // The folder itself may be new.
        let synced = sync_folder(folder).and_then(|()| folder.parent().map_or(Ok(()), sync_folder));
        synced.map_err(at("saving its place"))
    }

    fn write(&self, new: &Path, sealed: &Sealed) -> Result<(), FileError> {
        let writing = at("writing it");
        // Left by a write that was cut.
        remove(new).map_err(writing)?;
        let mut options = OpenOptions::new();
        let options = options.write(true).create_new(true).mode(0o600);
        let mut file = options.open(new).map_err(writing)?;
        self.keep_out(new)?;
        let written = file.write_all(sealed.as_bytes());
        written.and_then(|()| file.sync_all()).map_err(writing)
    }

    /// Unless it goes with the backups.
    fn keep_out(&self, path: &Path) -> Result<(), FileError> {
        match self.backups {
            Backups::Included => Ok(()),
            Backups::Excluded => (self.exclude)(path).map_err(at("keeping it out of the backups")),
        }
    }

    /// `Ok` once nothing is left to open, even after a power cut. A file that can't be removed is
    /// emptied.
    pub fn delete(&self) -> Result<(), FileError> {
        // One that was cut before taking its place may be whole.
        let removed = [&self.new_path(), &self.path]
            .map(|path| remove(path).or_else(|e| empty(path).map_err(|_| e)));
        for one in removed {
            one.map_err(at("deleting it"))?;
        }
        // Also when nothing was there: the try before may have failed here.
        match sync_folder(self.folder()) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            synced => synced.map_err(at("saving that it is gone")),
        }
    }

    fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }

    fn new_path(&self) -> PathBuf {
        self.path.with_extension("new")
    }
}

/// `None` when there is nothing there.
fn bytes_of(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::symlink_metadata(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
        // A pipe put there would never end.
        Ok(found) if !found.is_file() => return Err(ErrorKind::InvalidInput.into()),
        found => found?,
    };
    let mut bytes = Vec::new();
    File::open(path)?.take(MOST).read_to_end(&mut bytes)?;
    Ok(Some(bytes))
}

fn remove(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
        removed => removed,
    }
}

fn empty(path: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(ErrorKind::InvalidInput.into());
    }
    let file = OpenOptions::new().write(true).open(path)?;
    file.set_len(0)?;
    file.sync_all()
}

/// Puts on the disk which files are in it.
fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Leaves the mark that `tmutil addexclusion` leaves, which itself may take twelve seconds. It
/// belongs to the file: a rename keeps it, and a new file hasn't got it.
#[cfg(target_os = "macos")]
fn exclude_from_backups(path: &Path) -> io::Result<()> {
    use std::process::Command;
    use std::time::Duration;

    use crate::programs::run_within;

    /// It takes a moment. It is only for one that hangs.
    const LIMIT: Duration = Duration::from_secs(10);
    const MARK: &str = "com.apple.metadata:com_apple_backup_excludeItem";
    /// The text `com.apple.backupd`, as a binary property list.
    const VALUE: &str = "62706C69737430305F1011636F6D2E6170706C652E6261636B7570640800000000\
                         00000101000000000000000100000000000000000000000000000000001C";
    let mut command = Command::new("/usr/bin/xattr");
    command.args(["-wx", MARK, VALUE]).arg(path);
    if run_within(LIMIT, &mut command)?.status.success() {
        Ok(())
    } else {
        Err(io::Error::other("the mark was not written"))
    }
}

/// There is no Time Machine.
#[cfg(not(target_os = "macos"))]
fn exclude_from_backups(_: &Path) -> io::Result<()> {
    Ok(())
}
