//! The sync engine over an open [`App`] (docs/05). The contract is [`mrk_sync::SyncEngine`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mrk_domain::{Leg, normalize_name, validate_balanced, validate_civil_date, validate_period};
use mrk_money::{Money, parse_rate_stored};
use mrk_store::Write;
use mrk_sync::wire::{FORMAT, Payload, Row, State, Value};
use mrk_sync::{Applied, Batch, MAX_BATCH_ROWS, PeerId, Position, SyncEngine, SyncError};

use crate::App;
use crate::members::MAX_MEMBERS;
use crate::support::{check_id, currency_code, sort_order, stored_leg};
use crate::transactions::has_known_shape;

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

    /// Runs `f` in one transaction, once `peer` is known to be paired. A panic in `f` rolls it back
    /// and leaves the app usable.
    fn call<T>(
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
            if !seen.chain([&payload.from, &payload.to]).all(names_devices) {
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
                let merged = w.merge(&payload)?;
                for entry in &merged.entries {
                    app.check_entry(entry)?;
                }
                if !merged.entries.is_empty() {
                    app.ensure_balances(false).map_err(malformed)?;
                }
                if app.store.household()?.is_none() || app.store.members()?.len() > MAX_MEMBERS {
                    return Err(SyncError::Malformed);
                }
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

    /// A live entry that came from another Mac is one the app could have made: its legs fit its kind
    /// and add up to zero, and its shares to what it spent.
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
        if !has_known_shape(&entry, &legs, !shares.is_empty()) {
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
        for p in postings
            .iter()
            .filter(|p| matches!(p.leg, Leg::Category(_)))
        {
            spent = spent.checked_add(p.amount).map_err(malformed)?;
        }
        if shared == spent {
            Ok(())
        } else {
            Err(SyncError::Malformed)
        }
    }
}

fn names_devices(position: &Position) -> bool {
    position.iter().all(|(device, _)| check_id(device).is_ok())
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
    check_id(&row.id).is_ok()
        && row.stamps().all(|s| check_id(&s.device).is_ok())
        && match row.table.as_str() {
            "account" => is_placed(),
            "category" => is_placed() && text("name_key") == normalize_name(text("name")),
            "journal_entry" => validate_civil_date(text("entry_date")).is_ok(),
            "budget_line" => validate_period(text("period")).is_ok(),
            "fx_rate" => {
                validate_civil_date(text("rate_date")).is_ok()
                    && parse_rate_stored(text("rate")).is_ok()
            }
            _ => true,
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
