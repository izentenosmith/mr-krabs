//! LAN sync engine (see `docs/05-sync.md`).
//!
//! M0 ships the Hybrid Logical Clock; change log, protocol and transport arrive in M7/M8.

pub mod engine;
pub mod hlc;

pub use engine::{
    Applied, Batch, MAX_BATCH_BYTES, MAX_BATCH_ROWS, MAX_HELLO_BYTES, MAX_RECEIPT_BYTES, PeerId,
    SyncEngine, SyncError,
};
pub use hlc::{Hlc, HlcClock, HlcError};
