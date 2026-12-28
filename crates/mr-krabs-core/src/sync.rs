//! The sync engine over an open [`App`] (docs/05). The contract is [`mrk_sync::SyncEngine`].

use std::sync::{Arc, Mutex};

use mrk_sync::{Applied, Batch, PeerId, SyncEngine, SyncError};

use crate::App;

/// One Mac's side of a sync. Locks the app for one call at a time, never while waiting.
pub struct SyncHandle {
    app: Arc<Mutex<App>>,
}

impl SyncHandle {
    pub fn new(app: Arc<Mutex<App>>) -> Self {
        Self { app }
    }

    /// Like [`SyncHandle::new`], with at most `rows` rows in a batch besides the household,
    /// members, accounts and categories, so that a test cuts a small ledger into many batches.
    /// One entry always fits. It only lowers the cap: more than [`mrk_sync::MAX_BATCH_ROWS`]
    /// counts as that many.
    pub fn with_batch_rows(app: Arc<Mutex<App>>, _rows: usize) -> Self {
        Self { app }
    }
}

/// Declared for the acceptance tests; nothing is built yet.
impl SyncEngine for SyncHandle {
    fn hello(&self, _peer: &PeerId) -> Result<Vec<u8>, SyncError> {
        let _app = self.app.lock().map_err(|_| SyncError::Storage)?;
        Err(SyncError::Storage)
    }
    fn next_batch(&self, _peer: &PeerId, _peer_state: &[u8]) -> Result<Option<Batch>, SyncError> {
        Err(SyncError::Storage)
    }
    fn apply(&self, _peer: &PeerId, _batch: &[u8]) -> Result<Applied, SyncError> {
        Err(SyncError::Storage)
    }
    fn position(&self) -> u64 {
        0
    }
}
