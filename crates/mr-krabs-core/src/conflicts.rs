//! The conflicts left by a sync (docs/05): an entry changed on both Macs, and what the user keeps.

use mrk_store::EntryConflictRow;
use mrk_sync::entry::EntryVersion;

use crate::support::command;
use crate::{ApiError, App, ErrorCode};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictKind {
    /// Both changed its money.
    EntryMoney,
    /// One deleted it, and the other changed it or brought it back.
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
    /// The version that lost takes its place: a deleted entry comes back, or, when what lost is the
    /// deletion, the entry is deleted.
    UseOther,
}

impl App {
    /// The open conflicts of entries.
    pub fn open_conflicts(&self) -> Result<Vec<EntryConflict>, ApiError> {
        let rows = self.store.open_entry_conflicts()?;
        Ok(rows.into_iter().map(EntryConflict::from).collect())
    }

    /// Answers an open conflict. `CONFLICT`, writing nothing, when it is no longer open or when the
    /// version that lost can't be written today.
    pub fn answer_conflict(&mut self, id: &str, answer: ConflictAnswer) -> Result<(), ApiError> {
        command("answer_conflict", || {
            let open = self.store.open_entry_conflicts()?;
            let conflict = open
                .into_iter()
                .find(|c| c.id == id)
                .ok_or_else(|| ApiError::new(ErrorCode::Conflict, "the conflict is not open"))?;
            match answer {
                ConflictAnswer::Keep => self.store.write(|w| Ok(w.keep_version(&conflict)?)),
                ConflictAnswer::UseOther => self.use_other(&conflict),
            }
        })
    }

    fn use_other(&self, conflict: &EntryConflictRow) -> Result<(), ApiError> {
        // What the app wouldn't write today is refused, whatever the reason.
        let refused = |e: ApiError| match e.code {
            ErrorCode::Internal => e,
            _ => not_writable(&e.message),
        };
        if conflict.lost.is_deleted {
            let deleted = self.delete_entry(&conflict.entry_id, Some(conflict));
            return deleted.map_err(refused);
        }
        for part in &conflict.lost.parts {
            if let Some(id) = &part.account_id
                && !self
                    .store
                    .account(id)?
                    .is_some_and(|a| a.currency_code == part.currency_code)
            {
                return Err(not_writable("its account is gone or has another currency"));
            }
        }
        self.store.write(|w| {
            w.use_version(conflict)?;
            let (entry, legs) = self.stored_entry(&conflict.entry_id)?;
            let is_whole = self.check_entry(&conflict.entry_id);
            is_whole.map_err(|_| not_writable("its parts no longer fit"))?;
            self.ensure_writable(&entry, &legs)
                .and_then(|()| self.ensure_balances(false))
                .map_err(refused)
        })
    }
}

fn not_writable(why: &str) -> ApiError {
    ApiError::new(
        ErrorCode::Conflict,
        format!("the other version can't be written today: {why}"),
    )
}

impl From<EntryConflictRow> for EntryConflict {
    fn from(c: EntryConflictRow) -> Self {
        Self {
            id: c.id,
            kind: if c.is_to_delete {
                ConflictKind::EditVsDelete
            } else {
                ConflictKind::EntryMoney
            },
            entry_id: c.entry_id,
            lost: c.lost,
            lost_at_ms: c.lost_change.hlc.millis(),
            lost_device: c.lost_change.device,
        }
    }
}
