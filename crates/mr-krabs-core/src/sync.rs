//! The sync engine over an open [`App`] (docs/05). The contract is [`mrk_sync::SyncEngine`].

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use mrk_domain::{
    Leg, StoredLeg, normalize_name, roles, validate_balanced, validate_civil_date, validate_period,
};
use mrk_money::{is_within_limit, parse_rate_stored};
use mrk_store::{EntryRow, EntryShareRow, Write, broken, stopped};
use mrk_sync::wire::{FORMAT, Payload, Row, State, Value};
use mrk_sync::{Applied, Batch, MAX_BATCH_ROWS, PeerId, Position, SyncEngine, SyncError};

use crate::accounts::{INSTITUTION_MAX, NUMBER_MASK_MAX, OPENING_BALANCE, is_full_number};
use crate::cards::INSTALLMENT_PURCHASE;
use crate::categories::{CATEGORY_NAME_MAX, ICON_MAX};
use crate::household::NAME_MAX;
use crate::members::MAX_MEMBERS;
use crate::seed::{is_seed_account, is_seed_category};
use crate::shares::{add_up, is_category};
use crate::support::{sort_order, stored_leg};
use crate::transactions::{
    DESCRIPTION_MAX, FX_EXCHANGE, MEMO_MAX, REGULAR, SETTLEMENT, has_known_shape,
};
use crate::{ApiError, App, ErrorCode};

/// Longest text of a column that holds a word or a number the app writes, in characters.
const WORD_MAX: usize = 100;
/// Longest usual split, in characters: over a hundred people.
const USUAL_SPLIT_MAX: usize = 10_000;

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
    /// `Ok` only once the mark is on the disk. A new device id starts without it.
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
    ///
    /// What `f` wrote is on the disk before this returns: the other Mac acts on every answer, and a
    /// power cut must not take back what it was told (DEC-772, N-728).
    fn call<T>(
        &self,
        peer: &PeerId,
        f: impl FnOnce(&App, &Write<'_>) -> Result<T, SyncError>,
    ) -> Result<T, SyncError> {
        let out = self.locked(peer, f);
        if let Err(e) = &out {
            // The text of `TooLarge` begins with an id, and none is logged (X-772).
            match e {
                SyncError::TooLarge { bytes, .. } => {
                    tracing::warn!(bytes, "sync call refused: too large to send");
                }
                _ => tracing::warn!(error = %e, "sync call refused"),
            }
        }
        out
    }

    fn locked<T>(
        &self,
        peer: &PeerId,
        f: impl FnOnce(&App, &Write<'_>) -> Result<T, SyncError>,
    ) -> Result<T, SyncError> {
        let app = self
            .app
            .lock()
            .map_err(|_| stopped("a call panicked before"))?;
        let run = || {
            app.store.write_to_disk(|w| {
                if !app.store.is_paired(peer.as_str())? {
                    return Err(SyncError::UnknownPeer);
                }
                f(&app, w)
            })
        };
        catch_unwind(AssertUnwindSafe(run)).unwrap_or_else(|_| Err(stopped("the call panicked")))
    }
}

impl SyncEngine for SyncHandle {
    fn hello(&self, peer: &PeerId) -> Result<Vec<u8>, SyncError> {
        self.call(peer, |app, _| app.sync_state()?.encode())
    }

    fn next_batch(&self, peer: &PeerId, peer_state: &[u8]) -> Result<Option<Batch>, SyncError> {
        self.call(peer, |app, w| {
            let theirs = State::decode(peer_state, app.store.schema_version()?)?;
            if !names_devices(&theirs.position) {
                return Err(broken("a device id that is none"));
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
                w,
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
                return Err(broken("a device id that is none"));
            }
            let mine = app.store.household()?;
            if mine.as_ref().is_some_and(|h| h.id != payload.household) {
                return Err(SyncError::OtherHousehold);
            }
            let mut changed = 0;
            // A batch made for a Mac that holds more than this one would leave a gap.
            if app.store.held()?.covers(&payload.from) {
                if !payload.rows().all(is_valid) {
                    return Err(broken("a value that no command writes"));
                }
                let merged = w.merge(&payload, peer.as_str())?;
                for entry in &merged.entries {
                    app.check_entry(entry)?;
                }
                if !merged.entries.is_empty() {
                    app.ensure_balances(false).map_err(refused)?;
                }
                if app.store.household()?.is_none() {
                    return Err(broken("no household"));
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
                return Err(stopped("three members"));
            }
        }
        Err(broken("three members"))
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
        let (from, to) = roles(legs).map_err(not_an_entry)?;
        let is_paid_by_owner = is_unknown(from) || is_payers(from)? == Some(true);
        let is_paid_to_other =
            entry.kind != SETTLEMENT || is_unknown(to) || is_payers(to)? == Some(false);
        if is_paid_by_owner && is_paid_to_other {
            Ok(())
        } else {
            Err(stopped("a payer who no longer owns the account"))
        }
    }

    /// A live entry that came from another Mac is one the app could have made: its legs fit its kind
    /// and add up to zero, and its shares, none below zero, to what it spent.
    fn check_entry(&self, id: &str) -> Result<(), SyncError> {
        let entry = self
            .store
            .entry(id)?
            .ok_or_else(|| broken("an entry that is not here"))?;
        if entry.deleted {
            return Ok(());
        }
        let mut legs = Vec::new();
        for row in self.store.entry_postings(id)? {
            if !row.deleted {
                legs.push(stored_leg(&row).map_err(not_an_entry)?);
            }
        }
        let postings: Vec<_> = legs.iter().map(|l| l.posting.clone()).collect();
        validate_balanced(&postings).map_err(not_an_entry)?;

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
            return Err(broken("the shape of an entry"));
        }
        if entry.kind == SETTLEMENT || !shares.is_empty() {
            self.check_payer(&entry, &with_one_category(&legs))?;
        }
        // Of these, whoever gets one sees an account. A friend's reimbursement may hide both.
        let has_account = legs
            .iter()
            .any(|l| matches!(l.posting.leg, Leg::Account(_)));
        let is_seen = has_account || ![FX_EXCHANGE, OPENING_BALANCE].contains(&entry.kind.as_str());
        if !is_seen
            || !is_owed_by_friends(&shares, receivable.as_ref())
            || !self.are_reimbursed(id, &shares)?
        {
            return Err(broken("what friends owe or paid back"));
        }
        if add_up(&shares, &legs).map_err(refused)? {
            Ok(())
        } else {
            Err(broken("shares that don't add up"))
        }
    }

    /// What closed each of these shares is a friend's reimbursement: a live entry between two
    /// accounts, one of them the "Por cobrar", for that friend and no other.
    fn are_reimbursed(&self, entry: &str, shares: &[EntryShareRow]) -> Result<bool, SyncError> {
        for share in shares {
            let Some(paid) = &share.settled_entry_id else {
                continue;
            };
            let Some(row) = self.store.entry(paid)?.filter(|e| !e.deleted) else {
                return Ok(false);
            };
            let mut legs = Vec::new();
            for p in self
                .store
                .entry_postings(paid)?
                .iter()
                .filter(|p| !p.deleted)
            {
                legs.push(stored_leg(p).map_err(not_an_entry)?);
            }
            let hidden = legs.iter().filter(|l| l.posting.leg == Leg::Hidden).count();
            let is_between_accounts = legs.len() == 2
                && row.kind == REGULAR
                && legs
                    .iter()
                    .all(|l| matches!(l.posting.leg, Leg::Account(_) | Leg::Hidden));
            // Behind a hidden part there may be a "Por cobrar": this Mac can't tell.
            let is_reimbursement =
                hidden > 0 || self.is_reimbursement(&row, &legs).map_err(refused)?;
            let others = self.store.shares_settled_by(std::slice::from_ref(paid))?;
            let is_one_friends = others
                .iter()
                .all(|s| s.participant_id == share.participant_id);
            if paid == entry || !is_between_accounts || !is_reimbursement || !is_one_friends {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// The legs as [`roles`] takes them: the two category legs of a purchase with interest have no role
/// of their own.
fn with_one_category(legs: &[StoredLeg]) -> Vec<StoredLeg> {
    let others = legs.iter().filter(|l| !is_category(l));
    let category = legs.iter().find(|l| is_category(l));
    others.chain(category).cloned().collect()
}

/// The friends' shares add up to what the entry says they owe, which it says whenever there are
/// any, and only theirs are settled by
/// another entry.
fn is_owed_by_friends(shares: &[EntryShareRow], receivable: Option<&StoredLeg>) -> bool {
    let (friends, members): (Vec<_>, Vec<_>) =
        shares.iter().partition(|s| s.participant_id.is_some());
    let owed: i128 = friends.iter().map(|s| i128::from(s.amount_minor)).sum();
    friends.is_empty() == receivable.is_none()
        && owed == receivable.map_or(0, |l| i128::from(l.posting.amount.minor))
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
    // An honest Mac sends no other: its own schema says so. Here it would say no only when the card
    // has a link that its sender isn't told of (DEC-742).
    let is_card_or_plain = || {
        let of_cards = [
            "credit_limit_minor",
            "statement_day",
            "due_day",
            "linked_account_id",
        ];
        let is_empty = |name: &&str| value(name) == Some(&Value::Null);
        text("kind") == "credit_card" || of_cards.iter().all(is_empty)
    };
    let is_limited = |name: &str| match value(name) {
        Some(Value::Int(minor)) => is_within_limit(*minor),
        _ => true,
    };
    let is_short = |name: &str, most: usize| text(name).chars().count() <= most;
    let is_name = |name: &str, most: usize| !text(name).trim().is_empty() && is_short(name, most);
    // Nobody logged the default rows (ADR-0008). Any other row was made by someone.
    let is_default = || match row.table.as_str() {
        "category" => is_seed_category(text("seed_key"), &row.id),
        "account" => is_seed_account(&row.id),
        _ => false,
    };
    is_id(&row.id)
        && row.stamps().all(|s| is_id(&s.device))
        && (row.stamps().next().is_some() || is_default())
        && match row.table.as_str() {
            "household" => is_name("name", NAME_MAX),
            "member" => is_name("display_name", NAME_MAX) && is_short("color", WORD_MAX),
            "external_participant" => is_name("name", NAME_MAX),
            "account" => {
                is_placed()
                    && is_name("name", NAME_MAX)
                    && is_short("institution", INSTITUTION_MAX)
                    && is_short("number_mask", NUMBER_MASK_MAX)
                    && !is_full_number(text("number_mask"))
                    && is_short("usual_split_json", USUAL_SPLIT_MAX)
                    && is_card_or_plain()
                    && is_limited("credit_limit_minor")
            }
            "category" => {
                is_placed()
                    && is_name("name", CATEGORY_NAME_MAX)
                    && is_short("icon", ICON_MAX)
                    && is_short("seed_key", WORD_MAX)
                    && text("name_key") == normalize_name(text("name"))
            }
            "journal_entry" => {
                validate_civil_date(text("entry_date")).is_ok()
                    && is_short("description", DESCRIPTION_MAX)
                    && is_short("memo", MEMO_MAX)
            }
            "posting" => is_short("memo", MEMO_MAX),
            "installment_plan" => is_short("interest_rate", WORD_MAX),
            "budget_line" => validate_period(text("period")).is_ok(),
            "fx_rate" => {
                validate_civil_date(text("rate_date")).is_ok()
                    && parse_rate_stored(text("rate")).is_ok()
            }
            _ => true,
        }
}

/// What came breaks one of the app's rules, unless it is this Mac's data that can't be read. The
/// text of the error may have an id.
fn refused(e: ApiError) -> SyncError {
    if e.code == ErrorCode::Internal {
        stopped("data of this Mac that can't be read")
    } else {
        broken("a rule of the app's commands")
    }
}

fn not_an_entry<E>(_: E) -> SyncError {
    broken("legs that make no entry")
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    /// An app paired with another Mac, whose id is this.
    fn paired(app: App) -> (SyncHandle, PeerId) {
        app.store
            .connection()
            .execute_batch(
                "INSERT INTO device (id, name, is_local, paired_at) \
                 VALUES ('peer', 'otro Mac', 0, '2026-11-01T00:00:00Z')",
            )
            .unwrap();
        let engine = SyncHandle::new(Arc::new(Mutex::new(app)));
        (engine, PeerId::from_device_id("peer"))
    }

    fn pragma(app: &App, name: &str) -> bool {
        let read = format!("PRAGMA {name}");
        let connection = app.store.connection();
        connection.query_row(&read, [], |r| r.get(0)).unwrap()
    }

    /// DEC-772, N-728: every answer waits for the disk. The app's own commands commit as they always
    /// did, however the call ended.
    /// Only the settings: that they make a commit wait was read in the source of SQLite 3.50.2 and
    /// 3.55.0, and has to be read again when it is updated.
    #[test]
    fn a_sync_call_waits_for_the_disk_and_nothing_after_it_does() {
        let dir = std::env::temp_dir().join(format!("mrk-to-disk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut app = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
        app.household_create(crate::api::HouseholdInput {
            name: "Casa".into(),
            my_name: "Ana".into(),
            base_currency: "CLP".into(),
            locale: None,
        })
        .unwrap();
        let joining = State {
            format: FORMAT,
            schema: app.store.schema_version().unwrap(),
            household: None,
            position: Position::default(),
        };
        let (engine, peer) = paired(app);
        let is_on = |name: &str| pragma(&engine.app.lock().unwrap(), name);
        assert!(is_on("checkpoint_fullfsync"));
        assert!(!is_on("fullfsync"));
        // FULL or more: below it a commit doesn't wait for the disk, whatever the other two say.
        let level: i64 = {
            let app = engine.app.lock().unwrap();
            let connection = app.store.connection();
            connection
                .query_row("PRAGMA synchronous", [], |r| r.get(0))
                .unwrap()
        };
        assert!(level >= 2, "{level}");

        let during = engine.call(&peer, |app, _| Ok(pragma(app, "fullfsync")));
        assert_eq!(during, Ok(true));
        assert!(!is_on("fullfsync"));
        let batch = engine.next_batch(&peer, &joining.encode().unwrap());
        assert!(matches!(batch, Ok(Some(_))), "{batch:?}");
        assert!(!is_on("fullfsync"), "after a batch");
        let refused = engine.next_batch(&peer, b"nothing that can be read");
        assert_eq!(refused, Err(SyncError::Malformed));
        assert!(!is_on("fullfsync"), "after a refusal");
        let out: Result<(), SyncError> = engine.call(&peer, |_, _| panic!("on purpose"));
        assert_eq!(out, Err(SyncError::Storage));
        assert!(!is_on("fullfsync"), "after a panic");
        assert!(is_on("checkpoint_fullfsync"));
        drop(engine);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_panic_inside_a_call_is_storage_and_the_app_still_works() {
        let (engine, peer) = paired(App::open_in_memory().unwrap());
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
