//! LAN sync engine (see `docs/05-sync.md`).
//!
//! The Hybrid Logical Clock, and the contract between the sync engine and the network.

pub mod engine;
pub mod entry;
pub mod fill;
pub mod hlc;
pub mod merge;
pub mod position;
pub mod wire;

pub use engine::{
    Applied, Batch, MAX_BATCH_BYTES, MAX_BATCH_ROWS, MAX_HELLO_BYTES, MAX_RECEIPT_BYTES, PeerId,
    SyncEngine, SyncError,
};
pub use hlc::{Hlc, HlcClock, HlcError};
pub use position::{Position, Stamp};
