//! Where a shell keeps the key that proves which Mac this is (REQ-804): the macOS Keychain in the
//! app, the memory in the devserver. The core ships none, so there is nothing to fall back to.

use std::fmt;

use thiserror::Error;
use zeroize::Zeroizing;

/// The one entry of this Mac. Its calls may wait for a person, who may refuse: they are never made
/// while holding the app.
pub trait KeyStore: Send + Sync {
    /// `None` when there is no entry.
    fn load(&self) -> Result<Option<StoredKey>, KeyStoreError>;
    /// In the place of any other.
    fn save(&self, key: &StoredKey) -> Result<(), KeyStoreError>;
    /// Deleting what isn't there is no error.
    fn delete(&self) -> Result<(), KeyStoreError>;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Error)]
pub enum KeyStoreError {
    #[error("the key store was not allowed to answer")]
    Refused,
    #[error("the key store is not available")]
    Unavailable,
}

/// An entry's bytes, format 1: a 1, the 32 of the private key and the 16 of the id of the device it
/// belongs to.
#[derive(Clone)]
pub struct StoredKey(Zeroizing<[u8; Self::LEN]>);

impl StoredKey {
    pub const LEN: usize = 49;
    const FORMAT: u8 = 1;

    /// Any other length or format is [`KeyStoreError::Unavailable`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, KeyStoreError> {
        let bytes: [u8; Self::LEN] = bytes.try_into().map_err(|_| KeyStoreError::Unavailable)?;
        if bytes[0] != Self::FORMAT {
            return Err(KeyStoreError::Unavailable);
        }
        Ok(Self(Zeroizing::new(bytes)))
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
