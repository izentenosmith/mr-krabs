//! Where a shell keeps the key that proves which Mac this is (REQ-804): in a file that only this
//! Mac's chip opens. With no chip there is no other place to fall back to.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use mrk_net::StaticKey;
use thiserror::Error;
use zeroize::Zeroizing;

use crate::chip::{Chip, ChipError, Purpose, Secret};
use crate::sealed_file::{FileError, SealedFile};

/// The one entry of this Mac. Its calls may wait for a person, who may refuse: they are never made
/// while holding the app.
pub trait KeyStore: Send + Sync {
    /// `None` when there is no entry, or none that [`StoredKey::from_bytes`] reads.
    fn load(&self) -> Result<Option<StoredKey>, KeyStoreError>;
    /// In the place of any other.
    fn save(&self, key: &StoredKey) -> Result<(), KeyStoreError>;
    /// Deleting what isn't there is no error. A key left behind can make this Mac trust one that was
    /// unpaired, so a store that lasts must do more (X-832):
    /// - It works with a full disk, and never asks the person: it is tried again until it works.
    /// - The key is in no backup of the system. Put back together with an older database, it would
    ///   match again a Mac that has been unpaired since.
    /// - What it deleted stays deleted after a power cut, and what failed is always an error.
    /// - A key that can't be removed is made unreadable.
    fn delete(&self) -> Result<(), KeyStoreError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum KeyStoreError {
    #[error("the key store was not allowed to answer")]
    Refused,
    #[error("the key store is not available")]
    Unavailable,
    /// It will never keep one here.
    #[error("this Mac has no chip to keep the key")]
    NoChip,
}

/// Sealed by the chip, in a file of its own. Nobody is asked, neither the first time nor after an
/// update.
pub struct ChipKeyStore {
    chip: Arc<dyn Chip>,
    file: SealedFile,
}

impl ChipKeyStore {
    /// For the chip to answer. Nobody is asked, so it is only for one that hangs.
    const LIMIT: Duration = Duration::from_secs(10);

    pub fn new(chip: Arc<dyn Chip>, file: SealedFile) -> Self {
        Self { chip, file }
    }
}

impl KeyStore for ChipKeyStore {
    /// It never changes the file: whatever is wrong with it, only its person decides to unpair.
    fn load(&self) -> Result<Option<StoredKey>, KeyStoreError> {
        let Some(sealed) = self.file.read()? else {
            return Ok(None);
        };
        match self.chip.open(Purpose::DeviceKey, &sealed, Self::LIMIT) {
            Ok(secret) => Ok(StoredKey::from_bytes(secret.as_bytes())),
            Err(e @ (ChipError::CannotOpen | ChipError::UnknownFormat)) => {
                tracing::warn!(reason = %e, "the key's file holds no key for this app");
                Ok(None)
            }
            Err(e) => Err(e.into()),
        }
    }

    fn save(&self, key: &StoredKey) -> Result<(), KeyStoreError> {
        let secret = Secret::new(key.as_bytes().to_vec());
        let sealed = self.chip.seal(Purpose::DeviceKey, &secret, Self::LIMIT)?;
        Ok(self.file.replace(&sealed)?)
    }

    /// It doesn't need the chip.
    fn delete(&self) -> Result<(), KeyStoreError> {
        Ok(self.file.delete()?)
    }
}

impl From<ChipError> for KeyStoreError {
    fn from(error: ChipError) -> Self {
        match error {
            ChipError::NoChip => Self::NoChip,
            ChipError::NotNow | ChipError::CannotOpen | ChipError::UnknownFormat => Self::Refused,
        }
    }
}

impl From<FileError> for KeyStoreError {
    fn from(error: FileError) -> Self {
        tracing::warn!(reason = %error, "the key's file could not be used");
        Self::Unavailable
    }
}

/// An entry's bytes, format 1: a 1, the 32 of the private key and the 16 of the id of the device it
/// belongs to.
#[derive(Clone)]
pub struct StoredKey(Zeroizing<[u8; Self::LEN]>);

impl StoredKey {
    pub const LEN: usize = 49;
    const FORMAT: u8 = 1;

    /// `None` for any other length or format: only pairing again mends it.
    pub fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let bytes: [u8; Self::LEN] = bytes.try_into().ok()?;
        (bytes[0] == Self::FORMAT).then(|| Self(Zeroizing::new(bytes)))
    }

    pub(crate) fn new(key: &StaticKey, device: [u8; 16]) -> Self {
        let mut bytes = Zeroizing::new([0; Self::LEN]);
        bytes[0] = Self::FORMAT;
        bytes[1..33].copy_from_slice(&key.to_bytes()[..]);
        bytes[33..].copy_from_slice(&device);
        Self(bytes)
    }

    pub(crate) fn key(&self) -> Option<StaticKey> {
        let mut private = Zeroizing::new([0; 32]);
        private.copy_from_slice(&self.0[1..33]);
        StaticKey::from_bytes(*private).ok()
    }

    pub(crate) fn device(&self) -> &[u8] {
        &self.0[33..]
    }

    /// For the store only.
    pub fn as_bytes(&self) -> &[u8] {
        &self.0[..]
    }
}

impl fmt::Debug for StoredKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StoredKey { .. }")
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn an_entry_gives_back_its_key_and_device_and_nothing_else_is_one() {
        let key = StaticKey::from_bytes([7; 32]).unwrap();
        let entry = StoredKey::new(&key, [9; 16]);
        let mut bytes = entry.as_bytes().to_vec();
        assert_eq!(bytes.len(), 49);
        let read = StoredKey::from_bytes(&bytes).unwrap();
        assert_eq!(read.key().unwrap().to_bytes(), key.to_bytes());
        assert_eq!(read.device(), [9; 16]);
        assert_eq!(format!("{read:?}"), "StoredKey { .. }");

        for len in [0, 1, 48] {
            assert!(StoredKey::from_bytes(&bytes[..len]).is_none());
        }
        bytes.push(0);
        assert!(StoredKey::from_bytes(&bytes).is_none());
        bytes.pop();
        for format in [0, 2, 255] {
            bytes[0] = format;
            assert!(StoredKey::from_bytes(&bytes).is_none());
        }
    }
}
