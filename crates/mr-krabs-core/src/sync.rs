//! The sync engine over an open [`App`] (docs/05). The contract is [`mrk_sync::SyncEngine`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mrk_domain::{
    Leg, StoredLeg, normalize_name, roles, validate_balanced, validate_civil_date, validate_period,
};
use mrk_money::{Money, parse_rate_stored};
use mrk_store::{EntryRow, EntryShareRow, Write};
use mrk_sync::wire::{FORMAT, Payload, Row, State, Value};
use mrk_sync::{Applied, Batch, MAX_BATCH_ROWS, PeerId, Position, SyncEngine, SyncError};

use crate::accounts::{INSTITUTION_MAX, NUMBER_MASK_MAX, is_full_number};
use crate::cards::INSTALLMENT_PURCHASE;
use crate::categories::{CATEGORY_NAME_MAX, ICON_MAX};
use crate::household::NAME_MAX;
use crate::members::MAX_MEMBERS;
use crate::seed::{is_seed_account, seed_id};
use crate::support::{currency_code, sort_order, stored_leg};
use crate::transactions::{DESCRIPTION_MAX, MEMO_MAX, SETTLEMENT, has_known_shape};
use crate::{ApiError, App, ErrorCode};

/// One Mac's side of a sync. Locks the app for one call at a time, never while waiting.
pub struct SyncHandle {
    app: Arc<Mutex<App>>,
    position: Arc<AtomicU64>,
    max_rows: usize,
}

impl SyncHandle {
    pub fn new(app: Arc<Mutex<App>>) -> Self {
        Self::with_batch_rows(app, MAX_BATCH_ROWS)
    }

    /// Like [`SyncHandle::new`], with at most `rows` rows in a batch besides the household,
    /// members, accounts and categories, so that a test cuts a small ledger into many batches.
    /// One entry always fits. It only lowers the cap: more than [`mrk_sync::MAX_BATCH_ROWS`]
    /// counts as that many.
    pub fn with_batch_rows(app: Arc<Mutex<App>>, rows: usize) -> Self {
        let position = app
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .store
            .position_counter();
        Self {
            app,
            position,
            max_rows: rows,
        }
    }

    /// Records that `peer` has finished its first sync and can no longer cancel it. From then on
    /// this Mac may remove what its member may not see of the accounts of `peer`'s member, one by
    /// one, each once `peer` holds all of it. Before, nothing is removed.
    ///
    /// Works on either Mac. Safe to repeat: the second call changes nothing and is `Ok` too.
    /// `Ok` only once the mark is stored. A new device id starts without it.
    ///
    /// `UnknownPeer`: never paired, or revoked. `Storage`: not stored; call again.
    pub fn mark_join_final(&self, peer: &PeerId) -> Result<(), SyncError> {
        self.call(peer, |app, w| {
            app.store.mark_join_final(w, peer.as_str())?;
            Ok(())
        })
    }

    /// Runs `f` in one transaction, once `peer` is known to be paired. A panic in `f` rolls it back
    /// and leaves the app usable. What stops a sync is always in the log.
    fn call<T>(
        &self,
        peer: &PeerId,
        f: impl FnOnce(&App, &Write<'_>) -> Result<T, SyncError>,
    ) -> Result<T, SyncError> {
        let out = self.locked(peer, f);
        if let Err(e) = &out {
            // Ids and sizes, never values.
            tracing::warn!(error = %e, "sync call refused");
        }
        out
    }

    fn locked<T>(
        &self,
        peer: &PeerId,
        f: impl FnOnce(&App, &Write<'_>) -> Result<T, SyncError>,
    ) -> Result<T, SyncError> {
        let app = self.app.lock().map_err(|_| SyncError::Storage)?;
        let run = || {
            app.store.write(|w| {
                if !app.store.is_paired(peer.as_str())? {
                    return Err(SyncError::UnknownPeer);
                }
                f(&app, w)
            })
        };
        catch_unwind(AssertUnwindSafe(run)).unwrap_or(Err(SyncError::Storage))
    }
}

impl SyncEngine for SyncHandle {
    fn hello(&self, peer: &PeerId) -> Result<Vec<u8>, SyncError> {
        self.call(peer, |app, _| app.sync_state()?.encode())
    }

    fn next_batch(&self, peer: &PeerId, peer_state: &[u8]) -> Result<Option<Batch>, SyncError> {
        self.call(peer, |app, _| {
            let theirs = State::decode(peer_state, app.store.schema_version()?)?;
            if !names_devices(&theirs.position) {
                return Err(SyncError::Malformed);
            }
            let mine = app.store.household()?.map(|h| h.id);
            if let (Some(mine), Some(theirs)) = (&mine, &theirs.household)
                && mine != theirs
            {
                return Err(SyncError::OtherHousehold);
            }
            if app.store.has_lost_changes(&theirs.position)? {
                return Err(SyncError::IdentityReset);
            }
            let Some(household) = mine else {
                return Ok(None);
            };
            let is_joining = theirs.household.is_none();
            app.store.next_batch(
                peer.as_str(),
                &household,
                theirs.position,
                is_joining,
                self.max_rows,
            )
        })
    }

    fn apply(&self, peer: &PeerId, batch: &[u8]) -> Result<Applied, SyncError> {
        self.call(peer, |app, w| {
            let payload = Payload::decode(batch, app.store.schema_version()?)?;
            let seen = payload.groups.iter().map(|g| &g.seen);
            if !seen
                .chain([&payload.from, &payload.to, &payload.held])
                .all(names_devices)
            {
                return Err(SyncError::Malformed);
            }
            let mine = app.store.household()?;
            if mine.as_ref().is_some_and(|h| h.id != payload.household) {
                return Err(SyncError::OtherHousehold);
            }
            let mut changed = 0;
            // A batch made for a Mac that holds more than this one would leave a gap.
            if app.store.held()?.covers(&payload.from) {
                if !payload.rows().all(is_valid) {
                    return Err(SyncError::Malformed);
                }
                let merged = w.merge(&payload, peer.as_str())?;
                for entry in &merged.entries {
                    app.check_entry(entry)?;
                }
                if !merged.entries.is_empty() {
                    app.ensure_balances(false).map_err(refused)?;
                }
                if app.store.household()?.is_none() {
                    return Err(SyncError::Malformed);
                }
                app.check_members(peer, &payload.held)?;
                changed = merged.changed;
            }
            Ok(Applied {
                receipt: app.sync_state()?.encode()?,
                changed,
                conflicts: 0,
            })
        })
    }

    fn position(&self) -> u64 {
        self.position.load(Ordering::SeqCst)
    }
}

impl App {
    fn sync_state(&self) -> Result<State, SyncError> {
        Ok(State {
            format: FORMAT,
            schema: self.store.schema_version()?,
            household: self.store.household()?.map(|h| h.id),
            position: self.store.held()?,
        })
    }

    /// A household has two members. When each Mac added one that the other didn't know, neither did
    /// anything wrong.
    fn check_members(&self, peer: &PeerId, held: &Position) -> Result<(), SyncError> {
        let members = self.store.members()?;
        if members.len() <= MAX_MEMBERS {
            return Ok(());
        }
        for m in &members {
            if !self
                .store
                .is_known_to(peer.as_str(), held, "member", &m.id)?
            {
                return Err(SyncError::Storage);
            }
        }
        Err(SyncError::Malformed)
    }

    /// Who paid a shared expense or a settlement owns the account it was paid from (DEC-203), and a
    /// settlement goes to an account of the other member. The other Mac may have handed the account
    /// over meanwhile, so breaking this is nobody's fault.
    fn check_payer(&self, entry: &EntryRow, legs: &[StoredLeg]) -> Result<(), SyncError> {
        // A hidden account is the other member's; a Mac that is joining doesn't know yet which.
        let me = self.store.local_member_id()?;
        let payer = &entry.payer_member_id;
        let is_payers = |leg: &StoredLeg| match &leg.posting.leg {
            Leg::Account(id) => {
                let owner = self.payer_of_account(id).map_err(refused)?;
                Ok(owner.map(|o| Some(&o) == payer.as_ref()))
            }
            Leg::Hidden => Ok::<_, SyncError>(me.as_ref().map(|me| Some(me) != payer.as_ref())),
            _ => Ok(None),
        };
        let is_unknown = |leg: &StoredLeg| me.is_none() && leg.posting.leg == Leg::Hidden;
        let (from, to) = roles(legs).map_err(malformed)?;
        let is_paid_by_owner = is_unknown(from) || is_payers(from)? == Some(true);
        let is_paid_to_other =
            entry.kind != SETTLEMENT || is_unknown(to) || is_payers(to)? == Some(false);
        if is_paid_by_owner && is_paid_to_other {
            Ok(())
        } else {
            Err(SyncError::Storage)
        }
    }

    /// A live entry that came from another Mac is one the app could have made: its legs fit its kind
    /// and add up to zero, and its shares, none below zero, to what it spent.
    fn check_entry(&self, id: &str) -> Result<(), SyncError> {
        let entry = self.store.entry(id)?.ok_or(SyncError::Malformed)?;
        if entry.deleted {
            return Ok(());
        }
        let mut legs = Vec::new();
        for row in self.store.entry_postings(id)? {
            if !row.deleted {
                legs.push(stored_leg(&row).map_err(malformed)?);
            }
        }
        let postings: Vec<_> = legs.iter().map(|l| l.posting.clone()).collect();
        validate_balanced(&postings).map_err(malformed)?;

        let shares = self.store.shares_of_entry(id)?;
        let is_purchase = entry.kind == INSTALLMENT_PURCHASE;
        // The friends' part goes back into the category's: a purchase in cuotas has none.
        let (legs, receivable) = if is_purchase {
            (legs, None)
        } else {
            self.fold(&legs).map_err(refused)?
        };
        let has_plan = self.store.plan_of_entry(id)?.is_some();
        if !has_known_shape(&entry, &legs, !shares.is_empty())
            || has_plan != is_purchase
            || (is_purchase && !self.is_whole_purchase(id).map_err(refused)?)
        {
            return Err(SyncError::Malformed);
        }
        if entry.kind == SETTLEMENT || !shares.is_empty() {
            self.check_payer(&entry, &with_one_category(&legs))?;
        }
        if !is_owed_by_friends(&shares, receivable.as_ref()) {
            return Err(SyncError::Malformed);
        }
        let Some(first) = shares.first() else {
            return Ok(());
        };
        let currency = currency_code(&first.currency_code).map_err(malformed)?;
        let mut shared = Money::zero(currency);
        for s in &shares {
            let part = Money::new(
                s.amount_minor,
                currency_code(&s.currency_code).map_err(malformed)?,
            );
            shared = shared.checked_add(part).map_err(malformed)?;
        }
        let mut spent = Money::zero(currency);
        for l in legs.iter().filter(|l| is_category(l)) {
            spent = spent.checked_add(l.posting.amount).map_err(malformed)?;
        }
        if shared == spent && spent.minor > 0 && shares.iter().all(|s| s.amount_minor >= 0) {
            Ok(())
        } else {
            Err(SyncError::Malformed)
        }
    }
}

fn is_category(leg: &StoredLeg) -> bool {
    matches!(leg.posting.leg, Leg::Category(_))
}

/// The legs as [`roles`] takes them: the two category legs of a purchase with interest have no role
/// of their own.
fn with_one_category(legs: &[StoredLeg]) -> Vec<StoredLeg> {
    let others = legs.iter().filter(|l| !is_category(l));
    let category = legs.iter().find(|l| is_category(l));
    others.chain(category).cloned().collect()
}

/// The friends' shares add up to what the entry says they owe, and only theirs are settled by
/// another entry.
fn is_owed_by_friends(shares: &[EntryShareRow], receivable: Option<&StoredLeg>) -> bool {
    let (friends, members): (Vec<_>, Vec<_>) =
        shares.iter().partition(|s| s.participant_id.is_some());
    let owed: i128 = friends.iter().map(|s| i128::from(s.amount_minor)).sum();
    owed == receivable.map_or(0, |l| i128::from(l.posting.amount.minor))
        && members.iter().all(|s| s.settled_entry_id.is_none())
}

fn names_devices(position: &Position) -> bool {
    position.iter().all(|(device, _)| is_id(device))
}

/// A UUID as this app writes it. Ids are compared as text, so one written another way would be
/// another id.
fn is_id(id: &str) -> bool {
    uuid::Uuid::parse_str(id).is_ok_and(|u| u.to_string() == id)
}

/// The rules of a row that the schema doesn't have and a command or a screen relies on. A missing
/// or mistyped column is for the store to refuse.
fn is_valid(row: &Row) -> bool {
    let value = |name: &str| row.fields.get(name).map(|f| &f.value);
    let text = |name: &str| match value(name) {
        Some(Value::Text(t)) => t.as_str(),
        _ => "",
    };
    let is_placed = || match value("sort_order") {
        Some(Value::Int(i)) => sort_order(*i).is_ok(),
        _ => false,
    };
    let is_short = |name: &str, most: usize| text(name).chars().count() <= most;
    let is_name = |name: &str, most: usize| !text(name).trim().is_empty() && is_short(name, most);
    // Nobody logged the default rows (ADR-0008). Any other row was made by someone.
    let is_default = || match row.table.as_str() {
        "category" => !text("seed_key").is_empty() && seed_id(text("seed_key")) == row.id,
        "account" => is_seed_account(&row.id),
        _ => false,
    };
    is_id(&row.id)
        && row.stamps().all(|s| is_id(&s.device))
        && (row.stamps().next().is_some() || is_default())
        && match row.table.as_str() {
            "household" => is_name("name", NAME_MAX),
            "member" => is_name("display_name", NAME_MAX),
            "external_participant" => is_name("name", NAME_MAX),
            "account" => {
                is_placed()
                    && is_name("name", NAME_MAX)
                    && is_short("institution", INSTITUTION_MAX)
                    && is_short("number_mask", NUMBER_MASK_MAX)
                    && !is_full_number(text("number_mask"))
            }
            "category" => {
                is_placed()
                    && is_name("name", CATEGORY_NAME_MAX)
                    && is_short("icon", ICON_MAX)
                    && text("name_key") == normalize_name(text("name"))
            }
            "journal_entry" => {
                validate_civil_date(text("entry_date")).is_ok()
                    && is_short("description", DESCRIPTION_MAX)
                    && is_short("memo", MEMO_MAX)
            }
            "posting" => is_short("memo", MEMO_MAX),
            "budget_line" => validate_period(text("period")).is_ok(),
            "fx_rate" => {
                validate_civil_date(text("rate_date")).is_ok()
                    && parse_rate_stored(text("rate")).is_ok()
            }
            _ => true,
        }
}

/// What came breaks one of the app's rules, unless it is this Mac's data that can't be read.
fn refused(e: ApiError) -> SyncError {
    if e.code == ErrorCode::Internal {
        SyncError::Storage
    } else {
        SyncError::Malformed
    }
}

/// What came breaks one of the app's rules.
fn malformed<E>(_: E) -> SyncError {
    SyncError::Malformed
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_panic_inside_a_call_is_storage_and_the_app_still_works() {
        let app = App::open_in_memory().unwrap();
        app.store
            .connection()
            .execute_batch(
                "INSERT INTO device (id, name, is_local, paired_at) \
                 VALUES ('peer', 'otro Mac', 0, '2026-11-01T00:00:00Z')",
            )
            .unwrap();
        let engine = SyncHandle::new(Arc::new(Mutex::new(app)));
        let peer = PeerId::from_device_id("peer");
        let out: Result<(), SyncError> = engine.call(&peer, |app, _| {
            app.store
                .connection()
                .execute_batch("UPDATE device SET name = 'x'")
                .unwrap();
            panic!("on purpose")
        });
        assert_eq!(out, Err(SyncError::Storage));
        let name: String = engine
            .call(&peer, |app, _| {
                let read = "SELECT name FROM device WHERE id = 'peer'";
                let name = app.store.connection().query_row(read, [], |r| r.get(0));
                Ok(name.unwrap())
            })
            .unwrap();
        assert_eq!(name, "otro Mac");
    }
}
