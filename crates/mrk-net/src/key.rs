use std::fmt;

use zeroize::Zeroizing;

use crate::NetError;

/// Who a Mac is. Its `Debug` hides it: the key identifies the Mac wherever it goes.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

impl TryFrom<&[u8]> for PublicKey {
    type Error = NetError;

    /// Exactly 32 bytes; otherwise [`NetError::Malformed`].
    fn try_from(_bytes: &[u8]) -> Result<Self, NetError> {
        todo!()
    }
}

impl fmt::Debug for PublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PublicKey { .. }")
    }
}

/// This Mac's identity. Wiped from memory when dropped.
#[derive(Clone)]
pub struct StaticKey {
    private: Zeroizing<[u8; 32]>,
    public: PublicKey,
}

impl StaticKey {
    pub fn generate() -> Result<Self, NetError> {
        todo!()
    }

    pub fn from_bytes(_private: [u8; 32]) -> Result<Self, NetError> {
        todo!()
    }

    /// The private half, for the caller's key store.
    pub fn to_bytes(&self) -> Zeroizing<[u8; 32]> {
        self.private.clone()
    }

    pub fn public(&self) -> PublicKey {
        self.public
    }
}

impl fmt::Debug for StaticKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("StaticKey { .. }")
    }
}
