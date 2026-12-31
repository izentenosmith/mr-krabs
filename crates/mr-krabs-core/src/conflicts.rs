//! The conflicts left by a sync (docs/05): an entry changed on both Macs, and what the user keeps.

use mrk_domain::ensure_unlocked;
use mrk_store::{EntryConflictRow, StoreError, Visibility};
use mrk_sync::entry::EntryVersion;

use crate::cards::INSTALLMENT_PURCHASE;
use crate::support::{check_sum, command, domain_error};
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
    /// The same of the version in force.
    pub in_force_at_ms: u64,
    pub in_force_device: String,
    /// Why this Mac can't use the version that lost, as things are now; `None` when it can.
    pub cannot_use: Option<CannotUse>,
}

/// Why the version that lost can't take its place.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CannotUse {
    /// One of the two has an account whose entries only the other person's Mac changes.
    OtherMac,
    /// A friend has paid their share back: that payment is deleted first.
    Reimbursed,
    /// The app wouldn't write it today: its account or category is gone, archived, or somebody
    /// else's.
    Changed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConflictAnswer {
    /// What is in force stays.
    Keep,
    /// The version that lost takes its place: a deleted entry comes back, or, when what lost is the
    /// deletion, the entry is deleted.
    UseOther,
}

/// What ends a transaction that writes nothing.
enum Stop {
    /// It went well, and was only a trial.
    Trial,
    Refused(ApiError),
}

impl From<StoreError> for Stop {
    fn from(e: StoreError) -> Self {
        Self::Refused(e.into())
    }
}

impl App {
    /// The open conflicts of entries.
    pub fn open_conflicts(&self) -> Result<Vec<EntryConflict>, ApiError> {
        let rows = self.store.open_entry_conflicts()?;
        let with_reason = |row: EntryConflictRow| {
            let cannot_use = self.use_other(&row, true)?;
            Ok(EntryConflict::of(row, cannot_use))
        };
        rows.into_iter().map(with_reason).collect()
    }

    /// Answers an open conflict. `CONFLICT`, writing nothing, when it is no longer open or when the
    /// version that lost can't be used: see [`EntryConflict::cannot_use`].
    pub fn answer_conflict(&mut self, id: &str, answer: ConflictAnswer) -> Result<(), ApiError> {
        command("answer_conflict", || {
            let refused = |why: &str| Err(ApiError::new(ErrorCode::Conflict, why));
            let open = self.store.open_entry_conflicts()?;
            let Some(conflict) = open.into_iter().find(|c| c.id == id) else {
                return refused("the conflict is not open");
            };
            match answer {
                ConflictAnswer::Keep => self.store.write(|w| Ok(w.keep_version(&conflict)?)),
                ConflictAnswer::UseOther => match self.use_other(&conflict, false)? {
                    None => Ok(()),
                    Some(CannotUse::OtherMac) => {
                        refused("only the other person's Mac can choose it")
                    }
                    Some(CannotUse::Reimbursed) => refused("a friend has already paid their share"),
                    Some(CannotUse::Changed) => {
                        refused("the app wouldn't write that version today")
                    }
                },
            }
        })
    }

    /// Puts the version that lost in force; or, when `is_trial`, does the same and takes it all
    /// back, so that what the list says is what answering would do.
    fn use_other(
        &self,
        conflict: &EntryConflictRow,
        is_trial: bool,
    ) -> Result<Option<CannotUse>, ApiError> {
        let (entry_id, lost) = (&conflict.entry_id, &conflict.lost);
        // Some may be deleted from either Mac: a payment between the two people (DEC-712).
        let is_deletable = lost.is_deleted && self.ensure_deletable(entry_id).is_ok();
        if !is_deletable && self.is_the_other_macs(conflict)? {
            return Ok(Some(CannotUse::OtherMac));
        }
        let shares = self.store.shares_of_entry(entry_id)?;
        if shares.iter().any(|s| s.settled_entry_id.is_some()) {
            return Ok(Some(CannotUse::Reimbursed));
        }
        let done = if lost.is_deleted && is_trial {
            self.ensure_deletable(entry_id).map(drop)
        } else if lost.is_deleted {
            self.delete_entry(entry_id, Some(conflict))
        } else {
            let written = self.store.write(|w| {
                self.write_version(w, conflict).map_err(Stop::Refused)?;
                if is_trial { Err(Stop::Trial) } else { Ok(()) }
            });
            match written {
                Ok(()) | Err(Stop::Trial) => Ok(()),
                Err(Stop::Refused(e)) => Err(e),
            }
        };
        match done {
            Ok(()) => Ok(None),
            Err(e) if e.code == ErrorCode::Internal => Err(e),
            Err(_) => Ok(Some(CannotUse::Changed)),
        }
    }

    /// Only the Mac with the account chooses, also when it is the version in force that has one that
    /// isn't here (DEC-706).
    fn is_the_other_macs(&self, conflict: &EntryConflictRow) -> Result<bool, ApiError> {
        let is_gone = self
            .store
            .entry(&conflict.entry_id)?
            .is_some_and(|e| e.deleted);
        let here = self.store.entry_postings(&conflict.entry_id)?;
        let mut in_force = here.iter().filter(|p| !p.deleted || is_gone);
        let mut lost = conflict.lost.parts.iter();
        if lost.any(|p| p.leg == "hidden") || in_force.any(|p| p.leg == "hidden") {
            return Ok(true);
        }
        // Nor on an account of the other person's that this Mac still has a copy of (DEC-759).
        let lost = conflict
            .lost
            .parts
            .iter()
            .filter_map(|p| p.account_id.as_deref());
        let in_force = here.iter().filter(|p| !p.deleted || is_gone);
        let in_force = in_force.filter_map(|p| p.account_id.as_deref());
        match self.ensure_open_to_me(lost.chain(in_force)) {
            Ok(()) => Ok(false),
            Err(e) if e.code == ErrorCode::Conflict => Ok(true),
            Err(e) => Err(e),
        }
    }

    fn write_version(
        &self,
        w: &mrk_store::Write<'_>,
        conflict: &EntryConflictRow,
    ) -> Result<(), ApiError> {
        let id = &conflict.entry_id;
        let changed = |why: &str| ApiError::new(ErrorCode::Conflict, why);
        // What a statement confirmed stays, as in an edit.
        ensure_unlocked(&self.stored_entry(id)?.1).map_err(domain_error)?;
        for part in &conflict.lost.parts {
            if let Some(account) = &part.account_id
                && !self
                    .store
                    .account(account)?
                    .is_some_and(|a| a.currency_code == part.currency_code)
            {
                return Err(changed("its account is gone or has another currency"));
            }
        }
        w.use_version(conflict)?;
        let is_purchase = conflict.lost.kind == INSTALLMENT_PURCHASE;
        if is_purchase {
            self.set_plan_deleted(w, id, false, Visibility::Household)?;
        }
        self.check_entry(id)
            .map_err(|_| changed("its parts no longer fit"))?;
        if is_purchase {
            self.check_installment_restorable(id)?;
        } else {
            let (entry, legs) = self.stored_entry(id)?;
            // One of this Mac from before the limit (F137).
            for leg in &legs {
                check_sum("amount", leg.posting.amount)?;
            }
            self.ensure_writable(&entry, &legs)?;
        }
        self.ensure_balances(false)
    }
}

impl EntryConflict {
    fn of(c: EntryConflictRow, cannot_use: Option<CannotUse>) -> Self {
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
            in_force_at_ms: c.in_force_change.hlc.millis(),
            in_force_device: c.in_force_change.device,
            cannot_use,
        }
    }
}
