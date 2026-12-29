//! The conflicts left by a sync (docs/05): an entry changed on both Macs, and what the user keeps.

use mrk_sync::entry::EntryVersion;

use crate::{ApiError, App};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    /// Both changed its money.
    EntryMoney,
    /// One deleted it and the other changed it.
    EditVsDelete,
}

/// An entry of which a version lost, and nobody has chosen since.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryConflict {
    pub id: String,
    pub kind: ConflictKind,
    pub entry_id: String,
    /// The version that isn't in force.
    pub lost: EntryVersion,
    /// When that version was made, in milliseconds since 1970, and on which device.
    pub lost_at_ms: u64,
    pub lost_device: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictAnswer {
    /// What is in force stays.
    Keep,
    /// The version that lost takes its place. A deleted entry comes back.
    UseOther,
}

impl App {
    /// The open conflicts of entries.
    pub fn open_conflicts(&self) -> Result<Vec<EntryConflict>, ApiError> {
        Err(ApiError::not_implemented("open_conflicts"))
    }

    /// Answers an open conflict. `CONFLICT`, writing nothing, when it is no longer open or when the
    /// version that lost can't be written today.
    pub fn answer_conflict(&mut self, _id: &str, _answer: ConflictAnswer) -> Result<(), ApiError> {
        Err(ApiError::not_implemented("answer_conflict"))
    }
}
