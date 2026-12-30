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
#[error("the sealed file: {0}")]
pub struct FileError(ErrorKind);

impl From<io::Error> for FileError {
    fn from(error: io::Error) -> Self {
        Self(error.kind())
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
        let mut bytes = Vec::new();
        match fs::symlink_metadata(&self.path) {
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            // A pipe put there would never end.
            Ok(found) if !found.is_file() => return Err(FileError(ErrorKind::InvalidInput)),
            found => found?,
        };
        let file = File::open(&self.path)?;
        file.take(MOST).read_to_end(&mut bytes)?;
        Ok(Sealed::new(bytes))
    }

    /// Whole or not at all: after a power cut there is the old one or the new one.
    pub fn replace(&self, sealed: &Sealed) -> Result<(), FileError> {
        let folder = self.folder();
        let mut private = DirBuilder::new();
        private.recursive(true).mode(0o700).create(folder)?;
        if self.backups == Backups::Excluded {
            (self.exclude)(folder)?;
        }
        let new = self.new_path();
        let placed = self
            .write(&new, sealed)
            .and_then(|()| fs::rename(&new, &self.path));
        if placed.is_err() {
            let _ = fs::remove_file(&new);
        }
        placed?;
        sync_folder(folder)?;
        // The folder itself may be new.
        folder.parent().map_or(Ok(()), sync_folder)?;
        Ok(())
    }

    fn write(&self, new: &Path, sealed: &Sealed) -> io::Result<()> {
        // Left by a write that was cut.
        remove(new)?;
        let mut options = OpenOptions::new();
        let mut file = options.write(true).create_new(true).mode(0o600).open(new)?;
        if self.backups == Backups::Excluded {
            (self.exclude)(new)?;
        }
        file.write_all(sealed.as_bytes())?;
        file.sync_all()
    }

    /// `Ok` once nothing is left to open, even after a power cut. A file that can't be removed is
    /// emptied.
    pub fn delete(&self) -> Result<(), FileError> {
        // One that was cut before taking its place may be whole.
        let removed = [&self.new_path(), &self.path]
            .map(|path| remove(path).or_else(|e| empty(path).map_err(|_| e)));
        for one in removed {
            one?;
        }
        // Also when nothing was there: the try before may have failed here.
        match sync_folder(self.folder()) {
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(()),
            synced => Ok(synced?),
        }
    }

    fn folder(&self) -> &Path {
        self.path.parent().unwrap_or(&self.path)
    }

    fn new_path(&self) -> PathBuf {
        self.path.with_extension("new")
    }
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
    use std::process::{Command, Stdio};

    const MARK: &str = "com.apple.metadata:com_apple_backup_excludeItem";
    /// The text `com.apple.backupd`, as a binary property list.
    const VALUE: &str = "62706C69737430305F1011636F6D2E6170706C652E6261636B7570640800000000\
                         00000101000000000000000100000000000000000000000000000000001C";
    let mut command = Command::new("/usr/bin/xattr");
    command.args(["-wx", MARK, VALUE]).arg(path);
    let silent = command.stdin(Stdio::null()).stdout(Stdio::null());
    if silent.stderr(Stdio::null()).status()?.success() {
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
