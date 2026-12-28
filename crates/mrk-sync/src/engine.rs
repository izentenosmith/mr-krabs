//! The boundary between the sync engine and the network that carries its bytes. Declared only.

use std::fmt;

pub const MAX_BATCH_ROWS: usize = 1_000;
pub const MAX_BATCH_BYTES: usize = 4 * 1024 * 1024;
pub const MAX_HELLO_BYTES: usize = 64 * 1024;
pub const MAX_RECEIPT_BYTES: usize = 64 * 1024;

/// ```compile_fail
/// let member_id = "0193a000-0000-7000-8000-000000000001";
/// let peer: mrk_sync::PeerId = member_id.into();
/// ```
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PeerId(String);

impl PeerId {
    pub fn from_device_id(id: impl Into<String>) -> Self {
        Self(id.into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, PartialEq, Eq)]
pub struct Batch {
    pub bytes: Vec<u8>,
    pub remaining: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct Applied {
    pub receipt: Vec<u8>,
    pub changed: u64,
    pub conflicts: u64,
}

impl fmt::Debug for Batch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Batch")
            .field("bytes", &self.bytes.len())
            .field("remaining", &self.remaining)
            .finish()
    }
}

impl fmt::Debug for Applied {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Applied")
            .field("receipt", &self.receipt.len())
            .field("changed", &self.changed)
            .field("conflicts", &self.conflicts)
            .finish()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum SyncError {
    #[error("{} needs an update before it can sync", if *this_mac { "this Mac" } else { "the other Mac" })]
    UpdateNeeded { this_mac: bool },
    #[error("the other Mac is in another household")]
    OtherHousehold,
    #[error("this Mac lacks changes of its own and must pair again")]
    IdentityReset,
    #[error("the other Mac is not paired with this one")]
    UnknownPeer,
    #[error("the other Mac's clock is over 24 hours ahead")]
    ClockAhead,
    #[error("{id} is too large to send: {bytes} bytes")]
    TooLarge { id: String, bytes: u64 },
    #[error("the bytes received can't be read")]
    Malformed,
    #[error("the database failed")]
    Storage,
}

pub trait SyncEngine: Send + Sync {
    fn hello(&self, peer: &PeerId) -> Result<Vec<u8>, SyncError>;
    fn next_batch(&self, peer: &PeerId, peer_state: &[u8]) -> Result<Option<Batch>, SyncError>;
    fn apply(&self, peer: &PeerId, batch: &[u8]) -> Result<Applied, SyncError>;
    fn position(&self) -> u64;
}
