//! What the sync engine reads from this database for another Mac, and writes into it.

use mrk_sync::wire::Payload;
use mrk_sync::{Batch, Position, SyncError};

use crate::{Result, Store, StoreError, Write};

/// What a merge changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// Rows that changed.
    pub changed: u64,
    /// Entries of which something changed, for the caller to check that they still add up.
    pub entries: Vec<String>,
}

impl From<StoreError> for SyncError {
    fn from(_: StoreError) -> Self {
        Self::Storage
    }
}

impl Store {
    /// What this Mac holds of every other device's changes.
    pub fn held(&self) -> Result<Position> {
        Ok(Position::default())
    }

    /// The next batch for `peer`, which holds `from`.
    pub fn next_batch(
        &self,
        _peer: &str,
        _household: &str,
        _from: Position,
        _max_rows: usize,
    ) -> std::result::Result<Option<Batch>, SyncError> {
        Ok(None)
    }
}

impl Write<'_> {
    /// Merges a batch that leaves no gap. The caller checks who sent it and for which household.
    pub fn merge(&self, _payload: &Payload) -> std::result::Result<Merged, SyncError> {
        Ok(Merged::default())
    }
}
