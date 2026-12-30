//! What the sync engine reads from this database for another Mac, and writes into it (docs/05).
//!
//! A row travels as it is now. Whether it may is decided on the row as it is now (ADR-0012) and on
//! the member who gets it (ADR-0023): the sender asks what the other member may see, the receiver
//! what its own may. An account that they may not see goes as a hidden part of its entry.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mrk_sync::fill::Filling;
use mrk_sync::merge::{is_concurrent, winners};
use mrk_sync::wire::{FORMAT, Field, Group, Payload, Row, Value};
use mrk_sync::{Batch, Hlc, Position, Stamp, SyncError};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, ErrorCode, OptionalExtension, ffi, params, params_from_iter};
use serde_json::{Map, Value as Json, json};

use crate::change_log::{LoggedChange, NOT_FIELDS};
use crate::{Result, Store, StoreError, Visibility, Write};

type SyncResult<T> = std::result::Result<T, SyncError>;

/// How a table's rows travel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// With every batch, while the other Mac lacks something of them.
    Catalogue,
    /// With its parts, or not at all.
    Entry,
    /// With the entry it is of: see [`entry_of`].
    Part,
    /// By itself.
    Alone,
}

struct Table {
    name: &'static str,
    place: Place,
    /// Columns that are never sent, whatever they hold: a missing one tells nothing.
    withheld: &'static [&'static str],
    /// Columns that no command changes once the row is there.
    fixed: &'static [&'static str],
    /// Columns of an entry that merge one by one. The others are its money side, which changes as
    /// a whole.
    descriptive: &'static [&'static str],
}

/// The tables that travel. One that is not here is never sent, and is refused when it comes.
/// The catalogue goes first: what the entries need is read before them.
static TABLES: [Table; 12] = [
    Table {
        fixed: &["base_currency_code"],
        ..table("household", Place::Catalogue)
    },
    table("member", Place::Catalogue),
    Table {
        fixed: &["kind"],
        ..table("category", Place::Catalogue)
    },
    table("account", Place::Catalogue),
    table("external_participant", Place::Catalogue),
    Table {
        withheld: &[
            "payee_id",
            "recurring_rule_id",
            "recurring_date",
            "import_batch_id",
            "fingerprint",
        ],
        descriptive: &["entry_date", "description", "memo"],
        ..table("journal_entry", Place::Entry)
    },
    Table {
        withheld: &["reconciliation_id"],
        descriptive: &["category_id", "memo"],
        ..table("posting", Place::Part)
    },
    table("entry_share", Place::Part),
    table("installment_plan", Place::Part),
    Table {
        withheld: &["paid_entry_id"],
        ..table("installment", Place::Part)
    },
    table("budget_line", Place::Alone),
    table("fx_rate", Place::Alone),
];

const fn table(name: &'static str, place: Place) -> Table {
    Table {
        name,
        place,
        withheld: &[],
        fixed: &[],
        descriptive: &[],
    }
}

/// What only its owner decides about a personal account (DEC-739).
const OWNERS: [&str; 5] = [
    "scope",
    "owner_member_id",
    "visibility",
    "currency_code",
    "kind",
];

/// `local_setting` key of a device whose join is final.
const JOINED: &str = "sync.join_final.";

/// Who gets a row: the member a Mac belongs to, `None` while it has none. Always read from this
/// Mac's list of devices, never from what the other one sends.
type Viewer<'a> = Option<&'a str>;

/// What a merge changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// Rows that changed.
    pub changed: u64,
    /// Entries of which something changed, for the caller to check that they still add up.
    pub entries: Vec<String>,
}

impl From<StoreError> for SyncError {
    fn from(e: StoreError) -> Self {
        // Names of constraints and columns, never values.
        tracing::warn!(error = %e, "sync stopped by the database");
        Self::Storage
    }
}

impl Table {
    fn named(name: &str) -> Option<&'static Self> {
        TABLES.iter().find(|t| t.name == name)
    }

    fn sends(&self, column: &str) -> bool {
        !NOT_FIELDS.contains(&column) && !self.withheld.contains(&column)
    }

    /// `is_retyped`: an entry's category is part of its money side while its type changes.
    /// `is_gone`: deleted on both Macs, so its deletion is nothing they disagree on.
    fn money_stamps<'r>(
        &self,
        row: &'r Row,
        is_retyped: bool,
        is_gone: bool,
    ) -> impl Iterator<Item = &'r Stamp> {
        row.fields
            .iter()
            .filter(move |(name, _)| match name.as_str() {
                "deleted" => !is_gone,
                "category_id" if is_retyped => true,
                name => !self.descriptive.contains(&name),
            })
            .filter_map(|(_, f)| f.stamp.as_ref())
    }
}

// ── Reading ──

/// A group with something to claim that the other Mac lacks.
struct Pending {
    table: &'static Table,
    id: String,
    rows: usize,
    /// What the batch may claim of it, oldest first.
    lacks: Vec<Stamp>,
}

impl Store {
    /// What this Mac holds of every other device's changes.
    pub fn held(&self) -> Result<Position> {
        let mut stmt = self
            .conn
            .prepare("SELECT origin_device_id, max_hlc FROM peer_state")?;
        let mut held = Position::default();
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
        for row in rows {
            let (device, hlc) = row?;
            held.raise(&device, stored_hlc(hlc));
        }
        Ok(held)
    }

    /// Another device, paired and not revoked.
    pub fn is_paired(&self, device: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM device WHERE id = ?1 AND is_local = 0 \
             AND paired_at IS NOT NULL AND revoked_at IS NULL)",
            [device],
            |r| r.get(0),
        )?)
    }

    /// Notes that the first sync with `peer` is over and it can't cancel it. The value is this
    /// Mac's own device: one with a new id, put back from a copy, starts without the mark.
    pub fn mark_join_final(&self, w: &Write<'_>, peer: &str) -> Result<()> {
        let me = self.local_device_id().ok_or(StoreError::NoLocalDevice)?;
        let key = format!("{JOINED}{peer}");
        if self.local_setting(&key)?.as_deref() != Some(me) {
            w.set_local_setting(&key, me)?;
        }
        Ok(())
    }

    /// A Mac of this member is paired, or its join was final: then they decide about their own
    /// accounts for good, also once that Mac is gone (DEC-747).
    pub fn has_joined(&self, member: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM device d WHERE d.member_id = ?1 AND d.is_local = 0 \
             AND d.paired_at IS NOT NULL AND (d.revoked_at IS NULL OR EXISTS \
                 (SELECT 1 FROM local_setting s WHERE s.key = ?2 || d.id)))",
            [member, JOINED],
            |r| r.get(0),
        )?)
    }

    /// The member another device belongs to.
    fn member_of(&self, device: &str) -> Result<Option<String>> {
        let member = self
            .conn
            .query_row(
                "SELECT member_id FROM device WHERE id = ?1",
                [device],
                |r| r.get(0),
            )
            .optional()?;
        Ok(member.flatten())
    }

    /// `peer`, which holds `held` of the others' changes, knew every change of this row.
    pub fn is_known_to(&self, peer: &str, held: &Position, table: &str, id: &str) -> Result<bool> {
        let row = match Table::named(table) {
            Some(table) => read(&self.conn, table, id)?,
            None => None,
        };
        Ok(row.is_none_or(|r| knows(peer, held, &[r])))
    }

    /// `held`, of another Mac, names a change of this one that is not in its log: the database was
    /// put back.
    pub fn has_lost_changes(&self, held: &Position) -> Result<bool> {
        let me = self.local_device_id().ok_or(StoreError::NoLocalDevice)?;
        let Some(hlc) = held.get(me) else {
            return Ok(false);
        };
        let is_logged: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM change_log WHERE device_id = ?1 AND hlc = ?2)",
            params![me, column_hlc(hlc)],
            |r| r.get(0),
        )?;
        Ok(!is_logged)
    }

    /// The next batch for `peer`, which holds `from`. One that `is_joining` has no household yet and
    /// gets the whole catalogue with the first: nobody logged the defaults, so no change names them.
    pub fn next_batch(
        &self,
        peer: &str,
        household: &str,
        from: Position,
        is_joining: bool,
        max_rows: usize,
    ) -> SyncResult<Option<Batch>> {
        let conn = &self.conn;
        let mut payload = Payload {
            format: FORMAT,
            schema: self.schema_version()?,
            household: household.to_owned(),
            from,
            to: Position::default(),
            held: self.held()?,
            catalogue: Vec::new(),
            groups: Vec::new(),
        };
        // This Mac may have one of a third device's later changes and still lack an earlier one. A
        // batch claims no more than its sender holds, or the peer would never ask for that one.
        let me = self.local_device_id().ok_or(StoreError::NoLocalDevice)?;
        let member = self.member_of(peer)?;
        let viewer = member.as_deref();
        let held = payload.held.clone();
        let can_claim = |s: &Stamp| s.device == me || held.holds(s);
        let mut lacks = Vec::new();
        let mut pending = Vec::new();
        // Accounts whose currency the peer has to change.
        let mut converted = HashSet::new();
        let mut changed = changed_since(conn, peer, &payload.from)?;
        if is_joining {
            changed.extend(catalogue(conn)?);
        }
        for (index, id) in changed {
            let table = &TABLES[index];
            let Some(rows) = shared_rows(conn, table, &id, viewer)? else {
                continue;
            };
            let lacking = lacking(&rows, peer, &payload.from);
            if lacking.is_empty() && !(is_joining && table.place == Place::Catalogue) {
                continue;
            }
            let claimed: Vec<Stamp> = lacking.iter().filter(|s| can_claim(s)).cloned().collect();
            if table.place == Place::Catalogue {
                let currency = rows[0].fields.get("currency_code");
                if table.name == "account"
                    && currency
                        .and_then(|f| f.stamp.as_ref())
                        .is_some_and(|s| lacking.contains(s))
                {
                    converted.insert(id);
                }
                payload.catalogue.extend(rows);
                lacks.extend(claimed);
            } else if follows_a_currency(&rows, &converted) {
                payload.groups.push(Group {
                    seen: seen(conn, &rows)?,
                    rows,
                });
                lacks.extend(claimed);
            } else if !claimed.is_empty() {
                pending.push(Pending {
                    table,
                    id,
                    rows: rows.len(),
                    lacks: claimed,
                });
            }
        }
        if lacks.is_empty() && pending.is_empty() {
            return Ok(None);
        }
        let splits = payload.catalogue.iter();
        let splits: Vec<&str> = splits.filter_map(|r| text(r, "usual_split_json")).collect();
        let friends = named_in_splits(conn, &splits)?;
        for friend in friends {
            if !payload.catalogue.iter().any(|r| r.id == friend.id) {
                payload.catalogue.push(friend);
            }
        }
        pending.sort_by(|a, b| (&a.lacks, &a.id).cmp(&(&b.lacks, &b.id)));

        let from = payload.from.clone();
        let mut filling = Filling::new(payload, &lacks, max_rows)?;
        fill(conn, &mut filling, &pending, viewer, |s| {
            s.device == peer || from.holds(s)
        })?;
        filling.finish()
    }
}

/// Adds the groups in order until one doesn't fit; the rest is only counted. Each is read again:
/// only the ones that go are held in memory.
fn fill(
    conn: &Connection,
    filling: &mut Filling,
    pending: &[Pending],
    viewer: Viewer<'_>,
    has: impl Fn(&Stamp) -> bool,
) -> SyncResult<()> {
    let mut is_open = true;
    let mut added = HashSet::new();
    for p in pending {
        if is_open {
            let mut rows = shared_rows(conn, p.table, &p.id, viewer)?.ok_or(SyncError::Storage)?;
            let seen = seen(conn, &rows)?;
            let early = hold_back_settlements(conn, &mut rows, &added, &has)?;
            let lacks: Vec<Stamp> = p
                .lacks
                .iter()
                .filter(|s| !early.contains(s))
                .cloned()
                .collect();
            let names = named_participants(conn, &rows)?;
            is_open = filling.add(&p.id, Group { seen, rows }, names, &lacks)?;
            if is_open {
                filling.leave(0, &early);
                added.insert(p.id.as_str());
            }
        }
        if !is_open {
            filling.leave(p.rows, &p.lacks);
        }
    }
    Ok(())
}

/// A friend's share names the reimbursement that closed it, which must be there first. When it is
/// neither in this batch nor on the other Mac, the share goes as still open and the change that
/// closed it is answered: it is left for the next batch.
fn hold_back_settlements(
    conn: &Connection,
    rows: &mut [Row],
    added: &HashSet<&str>,
    has: impl Fn(&Stamp) -> bool,
) -> Result<Vec<Stamp>> {
    let mut early = Vec::new();
    for share in rows.iter_mut().filter(|r| r.table == "entry_share") {
        let Some(paid) = text(share, "settled_entry_id") else {
            continue;
        };
        // The change that made it: nothing changes an entry's kind.
        let made = conn
            .prepare_cached(
                "SELECT hlc, device_id FROM field_clock \
                 WHERE entity = 'journal_entry' AND entity_id = ?1 AND field = 'kind'",
            )?
            .query_row([paid], |r| {
                Ok(Stamp {
                    hlc: stored_hlc(r.get(0)?),
                    device: r.get(1)?,
                })
            })
            .optional()?;
        if added.contains(paid) || made.is_none_or(|s| has(&s)) {
            continue;
        }
        early.extend(share.fields["settled_entry_id"].stamp.clone());
        mask(share, &["settled_entry_id"]);
    }
    Ok(early)
}

/// The friends these rows name. They go with whatever names them: the position doesn't say whether
/// the other Mac has one that nothing sent had named.
fn named_participants(conn: &Connection, rows: &[Row]) -> Result<Vec<Row>> {
    let ids = rows.iter().filter_map(|r| text(r, "participant_id"));
    participants(conn, ids.map(str::to_owned).collect())
}

/// The friends these usual splits name, which hold ids inside their text.
fn named_in_splits(conn: &Connection, splits: &[&str]) -> Result<Vec<Row>> {
    let mut stmt =
        conn.prepare_cached("SELECT id FROM external_participant WHERE instr(?1, id) > 0")?;
    let mut ids = BTreeSet::new();
    for split in splits {
        for id in stmt.query_map([split], |r| r.get(0))? {
            ids.insert(id?);
        }
    }
    participants(conn, ids)
}

fn participants(conn: &Connection, ids: BTreeSet<String>) -> Result<Vec<Row>> {
    let Some(table) = Table::named("external_participant") else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    for id in ids {
        rows.extend(read(conn, table, &id)?);
    }
    Ok(rows)
}

/// The catalogue rows and groups with a change past `held`, of any device but `peer`: each with
/// its table's place in [`TABLES`], in that order. A part stands for its entry.
fn changed_since(
    conn: &Connection,
    peer: &str,
    held: &Position,
) -> Result<BTreeSet<(usize, String)>> {
    let mut changed = BTreeSet::new();
    let mut rows = conn.prepare(
        "SELECT DISTINCT entity, entity_id FROM change_log WHERE device_id = ?1 AND hlc > ?2",
    )?;
    let mut origin = String::new();
    // One step per device through `ix_change_log_origin`, not one per change.
    while let Some(next) = conn.query_row(
        "SELECT min(device_id) FROM change_log WHERE device_id > ?1",
        [&origin],
        |r| r.get::<_, Option<String>>(0),
    )? {
        origin = next;
        if origin == peer {
            continue;
        }
        let after = held.get(&origin).map_or(0, column_hlc);
        let found = rows.query_map(params![origin, after], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })?;
        for row in found {
            let (entity, id) = row?;
            let Some(index) = TABLES.iter().position(|t| t.name == entity) else {
                continue;
            };
            if TABLES[index].place != Place::Part {
                changed.insert((index, id));
                continue;
            }
            let entry: Option<String> = conn
                .prepare_cached(entry_of(TABLES[index].name))?
                .query_row([&id], |r| r.get(0))
                .optional()?;
            let entries = TABLES.iter().position(|t| t.place == Place::Entry);
            changed.extend(entries.zip(entry));
        }
    }
    Ok(changed)
}

/// The entry a part is of.
fn entry_of(table: &str) -> &'static str {
    match table {
        "posting" => "SELECT entry_id FROM posting WHERE id = ?1",
        "entry_share" => "SELECT entry_id FROM entry_share WHERE id = ?1",
        "installment_plan" => "SELECT id FROM journal_entry WHERE installment_plan_id = ?1",
        _ => {
            "SELECT e.id FROM installment i JOIN journal_entry e \
             ON e.installment_plan_id = i.plan_id WHERE i.id = ?1"
        }
    }
}

/// Every row of the catalogue, as in [`changed_since`].
fn catalogue(conn: &Connection) -> Result<Vec<(usize, String)>> {
    let mut all = Vec::new();
    let tables = TABLES.iter().enumerate();
    for (index, table) in tables.filter(|(_, t)| t.place == Place::Catalogue) {
        let mut stmt = conn.prepare(&format!("SELECT id FROM {}", table.name))?;
        for id in stmt.query_map([], |r| r.get(0))? {
            all.push((index, id?));
        }
    }
    Ok(all)
}

/// The changes in `rows` that `peer`, which holds `held`, lacks; oldest first.
fn lacking(rows: &[Row], peer: &str, held: &Position) -> Vec<Stamp> {
    let stamps: BTreeSet<&Stamp> = rows
        .iter()
        .flat_map(Row::stamps)
        .filter(|s| s.device != peer && !held.holds(s))
        .collect();
    stamps.into_iter().cloned().collect()
}

/// `peer`, which holds `held` of the others' changes, has every change in `rows`.
fn knows(peer: &str, held: &Position, rows: &[Row]) -> bool {
    let mut stamps = rows.iter().flat_map(Row::stamps);
    stamps.all(|s| s.device == peer || held.holds(s))
}

/// One of these postings took a new currency from an account in `converted`. The two must arrive
/// together: a posting's currency is its account's.
fn follows_a_currency(rows: &[Row], converted: &HashSet<String>) -> bool {
    rows.iter().any(|r| {
        text(r, "account_id").is_some_and(|a| converted.contains(a))
            // `entry_id` keeps the stamp the posting was made with.
            && r.fields.get("currency_code").map(|f| &f.stamp)
                != r.fields.get("entry_id").map(|f| &f.stamp)
    })
}

/// A row, or an entry with its parts, as `viewer` may see it; `None` when they may not.
///
/// A member sees an entry when they see one of its accounts whole, or when it is household data
/// (ADR-0016): it has shares, it is a payment between members, or a friend's reimbursement. An
/// account they don't see whole goes as a hidden part.
fn shared_rows(
    conn: &Connection,
    table: &Table,
    id: &str,
    viewer: Viewer<'_>,
) -> Result<Option<Vec<Row>>> {
    let Some(mut row) = read(conn, table, id)? else {
        return Ok(None);
    };
    if table.place != Place::Entry {
        if !is_shared(conn, &row, viewer)? {
            return Ok(None);
        }
        if let Some(link) = text(&row, "linked_account_id")
            && !account(conn, link)?.is_some_and(|a| a.is_whole_for(viewer))
        {
            mask(&mut row, &["linked_account_id"]);
        }
        return Ok(Some(vec![row]));
    }
    let mut parts = parts(conn, &row)?;
    if !is_entry_shared(conn, &row, &parts, viewer)? {
        return Ok(None);
    }
    for part in &mut parts {
        let is_seen = match text(part, "account_id") {
            Some(id) => account(conn, id)?.is_some_and(|a| a.is_whole_for(viewer)),
            None => !is_hidden(part),
        };
        if !is_seen {
            hide_account(part);
            if is_dead(part) && part.table == "posting" {
                leave_only_deletion(part);
            }
        }
    }
    let mut rows = vec![row];
    rows.append(&mut parts);
    Ok(Some(rows))
}

/// The accounts and shares of a deleted entry are those it was deleted with: an edit changes them
/// in place, but for the friends' part, which counts only beside no category.
fn is_entry_shared(
    conn: &Connection,
    entry: &Row,
    parts: &[Row],
    viewer: Viewer<'_>,
) -> Result<bool> {
    let legs = || {
        let postings = parts.iter().filter(|p| p.table == "posting");
        postings.filter(|p| is_dead(entry) || !is_dead(p))
    };
    // Reconciled entries wait for slice 6 of M7, whoever may see them.
    if legs().any(|p| text(p, "status") == Some("reconciled")) {
        return Ok(false);
    }
    let is_live_share = |p: &Row| p.table == "entry_share" && !is_dead(p);
    if text(entry, "kind") == Some("settlement") || parts.iter().any(is_live_share) {
        return Ok(true);
    }
    let has_category = legs().any(|p| text(p, "leg") == Some("category"));
    for leg in legs() {
        // It came from the member who has the account.
        if is_hidden(leg) {
            return Ok(true);
        }
        let Some(account) = text(leg, "account_id")
            .map(|id| account(conn, id))
            .transpose()?
            .flatten()
        else {
            continue;
        };
        let is_seen = if account.is_receivable {
            !has_category
        } else {
            account.is_whole_for(viewer)
        };
        if is_seen {
            return Ok(true);
        }
    }
    Ok(false)
}

/// What says who may see an account.
struct Account {
    is_household: bool,
    owner: Option<String>,
    is_open: bool,
    /// A "Por cobrar", which the app keeps for its owner.
    is_receivable: bool,
}

impl Account {
    /// The rule of who sees what (DEC-704), and the only place it is written: the household's
    /// accounts are both members' whole, a personal one its owner's, and the other member sees it
    /// whole only when it is "Completa". Never a "Por cobrar".
    fn is_whole_for(&self, viewer: Viewer<'_>) -> bool {
        let is_own = self.owner.is_some() && self.owner.as_deref() == viewer;
        is_own || (!self.is_receivable && (self.is_household || self.is_open))
    }

    fn belongs_to(&self, member: Viewer<'_>) -> bool {
        !self.is_household && self.owner.is_some() && self.owner.as_deref() == member
    }

    fn of_row(row: &Row) -> Self {
        Self {
            is_household: text(row, "scope") == Some("household"),
            owner: text(row, "owner_member_id").map(str::to_owned),
            is_open: text(row, "visibility") == Some("shared_full"),
            is_receivable: text(row, "system_role").is_some(),
        }
    }
}

fn account(conn: &Connection, id: &str) -> Result<Option<Account>> {
    Ok(conn
        .prepare_cached(
            "SELECT scope, owner_member_id, visibility, system_role FROM account WHERE id = ?1",
        )?
        .query_row([id], |r| {
            Ok(Account {
                is_household: r.get::<_, String>(0)? == "household",
                owner: r.get(1)?,
                is_open: r.get::<_, String>(2)? == "shared_full",
                is_receivable: r.get::<_, Option<String>>(3)?.is_some(),
            })
        })
        .optional()?)
}

/// Whether `viewer` sees this row, which is no entry nor part of one. Nothing deletes a household,
/// a member or an account.
fn is_shared(conn: &Connection, row: &Row, viewer: Viewer<'_>) -> Result<bool> {
    Ok(match row.table.as_str() {
        "household" | "member" => !is_dead(row),
        "account" => !is_dead(row) && Account::of_row(row).is_whole_for(viewer),
        "budget_line" => {
            text(row, "scope") == Some("household")
                || (viewer.is_some() && text(row, "member_id") == viewer)
        }
        "external_participant" => is_named(conn, &row.id, viewer)?,
        _ => true,
    })
}

/// Whether something `viewer` sees names this friend: an entry, or an account's usual split.
fn is_named(conn: &Connection, participant: &str, viewer: Viewer<'_>) -> Result<bool> {
    let ids = |sql: &str| -> Result<Vec<String>> {
        let mut stmt = conn.prepare_cached(sql)?;
        let ids = stmt.query_map([participant], |r| r.get(0))?;
        Ok(ids.collect::<std::result::Result<_, _>>()?)
    };
    if let Some(entries) = Table::named("journal_entry") {
        for id in ids("SELECT DISTINCT entry_id FROM entry_share WHERE participant_id = ?1")? {
            if shared_rows(conn, entries, &id, viewer)?.is_some() {
                return Ok(true);
            }
        }
    }
    for id in ids("SELECT id FROM account WHERE instr(usual_split_json, ?1) > 0")? {
        if account(conn, &id)?.is_some_and(|a| a.is_whole_for(viewer)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Leaves the account of a posting or a plan out: what is behind the amount, not that something is.
fn hide_account(part: &mut Row) {
    if part.table == "posting" {
        mask(part, &HIDDEN);
        if let Some(leg) = part.fields.get_mut("leg") {
            leg.value = Value::Text("hidden".to_owned());
        }
    } else {
        mask(part, &["account_id"]);
    }
}

/// A deleted hidden part says only that: the other Mac may never have had it, and this one can't
/// always tell (N-718). One that has it knows the rest.
fn leave_only_deletion(part: &mut Row) {
    for (name, field) in &mut part.fields {
        match name.as_str() {
            "deleted" => {}
            // Which entry it is of, and that it is hidden, without saying since when.
            "entry_id" | "leg" => field.stamp = None,
            _ => {
                *field = Field {
                    value: Value::Null,
                    stamp: None,
                }
            }
        }
    }
}

/// A posting whose account the Mac it is for doesn't have.
fn is_hidden(row: &Row) -> bool {
    text(row, "leg") == Some("hidden")
}

fn is_deleted_hidden(row: &Row) -> bool {
    is_hidden(row) && is_dead(row)
}

/// What a hidden part doesn't say. They carry no stamp, so they never win over the real ones, and
/// a change of nothing else is not mentioned.
const HIDDEN: [&str; 3] = ["leg", "account_id", "status"];

fn mask(row: &mut Row, columns: &[&str]) {
    for column in columns {
        if let Some(field) = row.fields.get_mut(*column) {
            *field = Field {
                value: Value::Null,
                stamp: None,
            };
        }
    }
}

/// The postings, the shares and the plan with its installments of an entry, dead ones too.
fn parts(conn: &Connection, entry: &Row) -> Result<Vec<Row>> {
    let plan = text(entry, "installment_plan_id");
    let mut rows = Vec::new();
    for table in TABLES.iter().filter(|t| t.place == Place::Part) {
        let (column, of) = match table.name {
            "installment_plan" => ("id", plan),
            "installment" => ("plan_id", plan),
            _ => ("entry_id", Some(entry.id.as_str())),
        };
        let Some(of) = of else { continue };
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT id FROM {} WHERE {column} = ?1 ORDER BY id",
            table.name
        ))?;
        let ids: Vec<String> = stmt
            .query_map([of], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        for id in ids {
            rows.extend(read(conn, table, &id)?);
        }
    }
    Ok(rows)
}

/// A row with the stamp of each field, without the columns that are never sent.
fn read(conn: &Connection, table: &Table, id: &str) -> Result<Option<Row>> {
    let mut stmt = conn.prepare_cached(&format!("SELECT * FROM {} WHERE id = ?1", table.name))?;
    let columns: Vec<(usize, String)> = stmt
        .column_names()
        .iter()
        .enumerate()
        .filter(|(_, name)| table.sends(name))
        .map(|(i, name)| (i, (*name).to_owned()))
        .collect();
    let values: Option<Vec<(String, Sql)>> = stmt
        .query_row([id], |r| {
            columns
                .iter()
                .map(|(i, name)| Ok((name.clone(), r.get(*i)?)))
                .collect()
        })
        .optional()?;
    let Some(values) = values else {
        return Ok(None);
    };
    let mut stmt = conn.prepare_cached(
        "SELECT field, hlc, device_id FROM field_clock WHERE entity = ?1 AND entity_id = ?2",
    )?;
    let mut stamps: HashMap<String, Stamp> = stmt
        .query_map([table.name, id], |r| {
            let stamp = Stamp {
                hlc: stored_hlc(r.get(1)?),
                device: r.get(2)?,
            };
            Ok((r.get(0)?, stamp))
        })?
        .collect::<std::result::Result<_, _>>()?;
    let mut fields = BTreeMap::new();
    for (name, value) in values {
        let value = match value {
            Sql::Null => Value::Null,
            Sql::Integer(i) => Value::Int(i),
            Sql::Text(t) => Value::Text(t),
            Sql::Real(_) | Sql::Blob(_) => {
                return Err(StoreError::UnloggableValue {
                    entity: table.name.into(),
                    field: name,
                });
            }
        };
        let stamp = stamps.remove(&name);
        fields.insert(name, Field { value, stamp });
    }
    Ok(Some(Row {
        table: table.name.to_owned(),
        id: id.to_owned(),
        fields,
    }))
}

/// The last change of an entry's `rows` that this Mac knows, per device, from its log: a clock
/// keeps only the change that won. A change of nothing but columns that don't go, or go masked, is
/// not mentioned: a masked one has no stamp, and one that ever changed has. Of a deleted hidden
/// part, what the other Mac was told while it was live counts too.
/// Empty for a row by itself, which has no money side.
fn seen(conn: &Connection, rows: &[Row]) -> Result<Position> {
    let mut seen = Position::default();
    if rows.first().is_none_or(|r| r.table != "journal_entry") {
        return Ok(seen);
    }
    let mut stmt = conn.prepare_cached(
        "SELECT device_id, hlc, fields_json FROM change_log WHERE entity = ?1 AND entity_id = ?2",
    )?;
    for row in rows {
        let found = stmt.query_map([&row.table, &row.id], |r| {
            Ok((r.get::<_, String>(0)?, r.get(1)?, r.get::<_, String>(2)?))
        })?;
        for change in found {
            let (device, hlc, fields) = change?;
            let fields: Map<String, Json> = serde_json::from_str(&fields).unwrap_or_default();
            let is_sent = |f: &String| {
                let was_told = is_deleted_hidden(row) && !HIDDEN.contains(&f.as_str());
                row.fields
                    .get(f)
                    .is_some_and(|f| f.stamp.is_some() || was_told)
            };
            if fields.keys().any(is_sent) {
                seen.raise(&device, stored_hlc(hlc));
            }
        }
    }
    Ok(seen)
}

fn text<'r>(row: &'r Row, field: &str) -> Option<&'r str> {
    match &row.fields.get(field)?.value {
        Value::Text(t) => Some(t),
        _ => None,
    }
}

fn is_dead(row: &Row) -> bool {
    row.fields
        .get("deleted")
        .is_some_and(|f| f.value == Value::Int(1))
}

/// Stamps are written from an `i64`, so they fit back.
fn stored_hlc(hlc: i64) -> Hlc {
    Hlc::from_u64(u64::try_from(hlc).unwrap_or(0))
}

/// One read from another Mac fits: `Hlc` refuses a larger one there.
fn column_hlc(hlc: Hlc) -> i64 {
    i64::try_from(hlc.as_u64()).unwrap_or(i64::MAX)
}

// ── Writing ──

/// What a batch does to one row.
struct Change<'p> {
    table: &'static Table,
    theirs: &'p Row,
    mine: Option<Row>,
    /// The fields taken from `theirs`.
    won: Vec<&'p str>,
}

impl Write<'_> {
    /// Merges a batch of `peer` that leaves no gap, and moves what this Mac holds. The caller checks
    /// who sent it and for which household.
    pub fn merge(&self, payload: &Payload, peer: &str) -> SyncResult<Merged> {
        let conn: &Connection = self.tx();
        let me = self
            .store()
            .local_device_id()
            .ok_or(StoreError::NoLocalDevice)?;
        check_shape(conn, payload)?;
        let (mine, theirs) = (
            self.store().local_member_id()?,
            self.store().member_of(peer)?,
        );
        let (member, viewer) = (mine.as_deref(), theirs.as_deref());

        let mut changes = Vec::new();
        // What the other member changed of this one's accounts and only its owner may.
        let mut kept: Vec<(&Row, Vec<&str>)> = Vec::new();
        for theirs in self.open_rows(payload, (peer, viewer), (me, member))? {
            let table = Table::named(&theirs.table).ok_or(SyncError::Malformed)?;
            let mine = read(conn, table, &theirs.id)?;
            // The deletion of a part this Mac never had.
            if mine.is_none() && is_deleted_hidden(theirs) {
                continue;
            }
            let is_moved = |m: &Row| text(m, "entry_id") != text(theirs, "entry_id");
            if table.place == Place::Part && mine.as_ref().is_some_and(is_moved) {
                return Err(SyncError::Malformed);
            }
            let is_refixed = |m: &Row| {
                table
                    .fixed
                    .iter()
                    .any(|f| m.fields[*f].value != theirs.fields[*f].value)
            };
            if mine.as_ref().is_some_and(is_refixed) {
                return Err(SyncError::Malformed);
            }
            let mut won = winners(mine.as_ref(), theirs, me, self.store().now_ms())?;
            if let Some(mine) = mine.as_ref().filter(|m| is_of(m, member, viewer))
                && !was_taken_here(conn, mine, theirs, me)?
            {
                let owners = owners_fields(mine, theirs, &won);
                if !owners.is_empty() {
                    won.retain(|f| !owners.contains(f));
                    kept.push((theirs, owners));
                }
            }
            if !won.is_empty() {
                changes.push(Change {
                    table,
                    theirs,
                    mine,
                    won,
                });
            }
        }
        let changed: HashSet<(&str, &str)> = changes
            .iter()
            .map(|c| (c.table.name, c.theirs.id.as_str()))
            .collect();
        if changes.iter().any(mixes_currencies) {
            return Err(SyncError::Storage);
        }
        for group in &payload.groups {
            if money_side_met(conn, payload, group, viewer)? {
                return Err(SyncError::Storage);
            }
        }

        // Two rows may swap a name: none of them holds one while the others are written.
        self.defer_foreign_keys()?;
        for c in changes.iter().filter(|c| c.mine.is_some()) {
            let sql = format!("UPDATE {} SET deleted = 1 WHERE id = ?1", c.table.name);
            conn.prepare_cached(&sql)
                .and_then(|mut s| s.execute([&c.theirs.id]))
                .map_err(StoreError::from)?;
        }
        for c in &changes {
            self.write_change(c)?;
        }

        // Stamped again, so that the other Mac takes them back.
        for (account, fields) in &kept {
            let after = account.stamps().map(|s| s.hlc).max().unwrap_or_default();
            self.store()
                .restamp(self.tx(), "account", &account.id, fields, after)?;
        }

        check_result(conn, payload, &changed, member)?;
        for c in changes.iter().filter(|c| is_handed_over(c)) {
            if has_unknown_payment(conn, &c.theirs.id, (peer, viewer), &payload.held)? {
                return Err(SyncError::Storage);
            }
        }
        self.hold(&payload.to, me)?;
        Ok(Merged {
            changed: changes.len() as u64,
            entries: payload
                .groups
                .iter()
                .filter(|g| g.rows[0].table == "journal_entry" && touches(g, &changed))
                .map(|g| g.rows[0].id.clone())
                .collect(),
        })
    }

    /// The rows of a batch to merge, without those this Mac leaves out. One it keeps to itself may
    /// only bring what it has had already.
    fn open_rows<'p>(
        &self,
        payload: &'p Payload,
        (peer, viewer): (&str, Viewer<'_>),
        (me, member): (&str, Viewer<'_>),
    ) -> SyncResult<Vec<&'p Row>> {
        let conn: &Connection = self.tx();
        let hidden = hidden_roots(conn, payload, viewer)?;
        let catalogue = payload.catalogue.iter().map(std::slice::from_ref);
        let groups = payload.groups.iter().map(|g| g.rows.as_slice());
        let mut open: Vec<&Row> = Vec::new();
        for rows in catalogue.chain(groups) {
            if is_unknown_deletion(conn, rows)? {
                continue;
            }
            if is_lost_here(conn, rows, member)? {
                // Slice 11 decides what the person sees of it.
                tracing::warn!(entry = %rows[0].id, "an account of this Mac's member is missing");
            } else if !hidden.contains(&(rows[0].table.as_str(), rows[0].id.as_str())) {
                open.extend(rows);
            } else if takes_over(conn, &rows[0], peer, member, viewer)? {
                tracing::warn!(account = %rows[0].id, "only its owner changes who sees an account");
            } else if !self.is_old_news(rows, me)? {
                return Err(SyncError::Malformed);
            }
        }
        Ok(open)
    }

    /// These rows hold no change this Mac hasn't had. It is told from what the sender knows already,
    /// never from the stamps here: about a row this Mac keeps to itself, the answer to one stamp
    /// after another would say when it changed.
    fn is_old_news(&self, rows: &[Row], me: &str) -> Result<bool> {
        let held = self.store().held()?;
        // One that came with a batch that could not claim it yet, and won.
        let mut logged = self.tx().prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM change_log WHERE device_id = ?1 AND hlc = ?2)",
        )?;
        for s in rows.iter().flat_map(Row::stamps) {
            if s.device != me
                && !held.holds(s)
                && !logged.query_row(params![s.device, column_hlc(s.hlc)], |r| {
                    r.get::<_, bool>(0)
                })?
            {
                return Ok(false);
            }
        }
        Ok(true)
    }

    fn write_change(&self, c: &Change<'_>) -> SyncResult<()> {
        let conn: &Connection = self.tx();
        let id = &c.theirs.id;
        let mut values: Vec<(&str, Sql)> = c
            .won
            .iter()
            .map(|name| (*name, column_value(&c.theirs.fields[*name].value)))
            .collect();
        let last = c
            .won
            .iter()
            .filter_map(|name| c.theirs.fields[*name].stamp.as_ref())
            .max();
        let sql = if let Some(mine) = &c.mine {
            if !c.won.contains(&"deleted") {
                values.push(("deleted", column_value(&mine.fields["deleted"].value)));
            }
            let sets: Vec<String> = values
                .iter()
                .enumerate()
                .map(|(i, (name, _))| format!("{name} = ?{}", i + 2))
                .collect();
            format!(
                "UPDATE {} SET {} WHERE id = ?1",
                c.table.name,
                sets.join(", ")
            )
        } else {
            // Until a change says more, the row is as old as a default.
            let seed = crate::Stamp::seed();
            let names: Vec<&str> = values.iter().map(|(name, _)| *name).collect();
            let marks: Vec<String> = (2..values.len() + 2).map(|i| format!("?{i}")).collect();
            format!(
                "INSERT INTO {} (id, {}, hlc, hlc_device) VALUES (?1, {}, {}, '{}')",
                c.table.name,
                names.join(", "),
                marks.join(", "),
                seed.hlc,
                seed.device
            )
        };
        let values = std::iter::once(Sql::Text(id.clone())).chain(values.into_iter().map(|v| v.1));
        conn.prepare_cached(&sql)
            .and_then(|mut s| s.execute(params_from_iter(values)))
            .map_err(|e| refusal(conn, e, c))?;
        if let Some(last) = last {
            // A row carries the last stamp of its fields (docs/05).
            let sql = format!(
                "UPDATE {} SET hlc = ?1, hlc_device = ?2 \
                 WHERE id = ?3 AND (hlc, hlc_device) < (?1, ?2)",
                c.table.name
            );
            conn.prepare_cached(&sql)
                .and_then(|mut s| s.execute(params![column_hlc(last.hlc), last.device, id]))
                .map_err(StoreError::from)?;
        }
        self.log_change(c)
    }

    /// One log row per change of its author, with the fields it gave their value, so that a third
    /// Mac can get them from here and this Mac's clock is past them.
    fn log_change(&self, c: &Change<'_>) -> SyncResult<()> {
        let mut by_stamp: BTreeMap<&Stamp, Map<String, Json>> = BTreeMap::new();
        for name in &c.won {
            let field = &c.theirs.fields[*name];
            // A field nobody ever changed has no change to log.
            let Some(stamp) = &field.stamp else { continue };
            let old = c
                .mine
                .as_ref()
                .and_then(|m| m.fields.get(*name))
                .map_or(&Value::Null, |f| &f.value);
            by_stamp.entry(stamp).or_default().insert(
                (*name).to_owned(),
                json!({ "old": old, "new": field.value }),
            );
        }
        let was_dead = c.mine.as_ref().is_some_and(is_dead);
        for (stamp, fields) in by_stamp {
            let change = LoggedChange {
                entity: c.table.name,
                id: &c.theirs.id,
                is_delete: !was_dead && is_dead(c.theirs) && fields.contains_key("deleted"),
                fields,
                visibility: Visibility::Household,
            };
            let stamp = crate::Stamp {
                hlc: column_hlc(stamp.hlc),
                device: stamp.device.clone(),
            };
            self.store().log(self.tx(), &stamp, change)?;
        }
        Ok(())
    }

    /// Moves what this Mac holds up to `to`; never back.
    fn hold(&self, to: &Position, me: &str) -> Result<()> {
        let mut stmt = self.tx().prepare_cached(
            "INSERT INTO peer_state (origin_device_id, max_hlc) VALUES (?1, ?2) \
             ON CONFLICT (origin_device_id) DO UPDATE SET max_hlc = excluded.max_hlc \
             WHERE excluded.max_hlc > peer_state.max_hlc",
        )?;
        for (device, hlc) in to.iter().filter(|(device, _)| *device != me) {
            stmt.execute(params![device, column_hlc(hlc)])?;
        }
        Ok(())
    }
}

/// Every row is of a table that travels and in its place, with exactly the columns that are sent
/// and values they can hold.
fn check_shape(conn: &Connection, payload: &Payload) -> SyncResult<()> {
    let mut columns: HashMap<&str, BTreeMap<String, Column>> = HashMap::new();
    for row in payload.rows() {
        let table = Table::named(&row.table).ok_or(SyncError::Malformed)?;
        if !columns.contains_key(table.name) {
            columns.insert(table.name, sent_columns(conn, table)?);
        }
        let columns = &columns[table.name];
        let is_deletion = is_deleted_hidden(row);
        let holds = |(name, field): (&String, &Field)| {
            columns.get(name).is_some_and(|c| match field.value {
                Value::Null => !c.is_required || is_deletion,
                Value::Int(_) => !c.is_text,
                Value::Text(_) => c.is_text,
            })
        };
        let is_whole = row.fields.len() == columns.len() && row.fields.iter().all(holds);
        let is_other_household = table.name == "household" && row.id != payload.household;
        // What a hidden part doesn't say, it doesn't claim to know either.
        let is_told = |f: &&str| row.fields.get(*f).is_some_and(|f| f.stamp.is_some());
        let is_bare = !is_hidden(row) || !HIDDEN.iter().any(is_told);
        let says_more = is_deletion && {
            let mut bare = row.clone();
            leave_only_deletion(&mut bare);
            bare != *row
        };
        if !is_whole || is_other_household || !is_bare || says_more {
            return Err(SyncError::Malformed);
        }
    }
    let place = |r: &Row| Table::named(&r.table).map(|t| t.place);
    let is_group = |g: &Group| match g.rows.split_first() {
        Some((first, parts)) if place(first) == Some(Place::Entry) => {
            let plan = text(first, "installment_plan_id");
            parts.iter().all(|p| match p.table.as_str() {
                "installment_plan" => plan == Some(p.id.as_str()),
                "installment" => plan.is_some() && text(p, "plan_id") == plan,
                _ => {
                    place(p) == Some(Place::Part) && text(p, "entry_id") == Some(first.id.as_str())
                }
            })
        }
        Some((first, rest)) => place(first) == Some(Place::Alone) && rest.is_empty(),
        None => false,
    };
    let is_catalogue = |r: &Row| place(r) == Some(Place::Catalogue);
    if payload.catalogue.iter().all(is_catalogue) && payload.groups.iter().all(is_group) {
        Ok(())
    } else {
        Err(SyncError::Malformed)
    }
}

struct Column {
    is_text: bool,
    is_required: bool,
}

fn sent_columns(conn: &Connection, table: &Table) -> Result<BTreeMap<String, Column>> {
    let mut stmt = conn.prepare("SELECT name, type, \"notnull\" FROM pragma_table_info(?1)")?;
    let columns = stmt
        .query_map([table.name], |r| {
            let column = Column {
                is_text: r.get::<_, String>(1)? == "TEXT",
                is_required: r.get(2)?,
            };
            Ok((r.get::<_, String>(0)?, column))
        })?
        .collect::<std::result::Result<BTreeMap<_, _>, _>>()?;
    Ok(columns
        .into_iter()
        .filter(|(name, _)| table.sends(name))
        .collect())
}

/// The rows of a batch, each standing for its group, that this Mac has and keeps to itself: the
/// other doesn't change them, not even to open them.
fn hidden_roots<'p>(
    conn: &Connection,
    payload: &'p Payload,
    viewer: Viewer<'_>,
) -> SyncResult<HashSet<(&'p str, &'p str)>> {
    let mut hidden = HashSet::new();
    let groups = payload.groups.iter().map(|g| &g.rows[0]);
    for root in payload.catalogue.iter().chain(groups) {
        let table = Table::named(&root.table).ok_or(SyncError::Malformed)?;
        if read(conn, table, &root.id)?.is_some()
            && shared_rows(conn, table, &root.id, viewer)?.is_none()
        {
            hidden.insert((table.name, root.id.as_str()));
        }
    }
    Ok(hidden)
}

/// An account of this Mac's `member`, seen from the Mac of another one.
fn is_of(row: &Row, member: Viewer<'_>, sender: Viewer<'_>) -> bool {
    row.table == "account" && member != sender && Account::of_row(row).belongs_to(member)
}

/// Of the fields that `won`, those that only its owner may change and would change.
fn owners_fields<'p>(mine: &Row, theirs: &Row, won: &[&'p str]) -> Vec<&'p str> {
    let is_owners =
        |f: &&str| OWNERS.contains(f) && mine.fields[*f].value != theirs.fields[*f].value;
    won.iter().copied().filter(is_owners).collect()
}

/// The other member's Mac says it changed who sees this one's private account, or whose it is. Told
/// from what came alone: an answer that depended on the values or stamps here would give them away.
fn takes_over(
    conn: &Connection,
    theirs: &Row,
    peer: &str,
    member: Viewer<'_>,
    sender: Viewer<'_>,
) -> Result<bool> {
    let Some(table) = Table::named(&theirs.table) else {
        return Ok(false);
    };
    let is_mine = read(conn, table, &theirs.id)?.is_some_and(|m| is_of(&m, member, sender));
    let is_theirs = |f: &&str| {
        let stamp = theirs.fields.get(*f).and_then(|f| f.stamp.as_ref());
        stamp.is_some_and(|s| s.device == peer)
    };
    Ok(is_mine && OWNERS.iter().any(is_theirs))
}

/// This Mac's own change made the account its member's, taking it from the member who claims it
/// back in `theirs`, when their Mac was already paired. Only bytes nobody's app writes do that, and
/// defending it would go back and forth forever.
fn was_taken_here(conn: &Connection, mine: &Row, theirs: &Row, me: &str) -> Result<bool> {
    let (Some(stamp), Some(claimant)) = (
        &mine.fields["owner_member_id"].stamp,
        text(theirs, "owner_member_id"),
    ) else {
        return Ok(false);
    };
    if stamp.device != me {
        return Ok(false);
    }
    let hlc = column_hlc(stamp.hlc);
    let log: Option<String> = conn
        .prepare_cached(
            "SELECT fields_json FROM change_log WHERE entity = 'account' AND entity_id = ?1 \
             AND device_id = ?2 AND hlc = ?3",
        )?
        .query_row(params![mine.id, me, hlc], |r| r.get(0))
        .optional()?;
    let log: Map<String, Json> = log
        .and_then(|l| serde_json::from_str(&l).ok())
        .unwrap_or_default();
    let had = log.get("owner_member_id").and_then(|c| c["old"].as_str());
    let millis = i64::try_from(stamp.hlc.millis()).unwrap_or(i64::MAX);
    let was_paired: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM device WHERE member_id = ?1 AND is_local = 0 \
         AND unixepoch(paired_at) * 1000 <= ?2)",
        params![claimant, millis],
        |r| r.get(0),
    )?;
    Ok(had == Some(claimant) && was_paired)
}

/// An entry this Mac never had comes deleted, with a hidden part that doesn't say its amount. There
/// is nothing to delete, and without that part it could not be restored. If it is, it comes whole.
fn is_unknown_deletion(conn: &Connection, rows: &[Row]) -> Result<bool> {
    let Some(table) = Table::named(&rows[0].table).filter(|t| t.place == Place::Entry) else {
        return Ok(false);
    };
    Ok(is_dead(&rows[0])
        && rows.iter().any(is_deleted_hidden)
        && read(conn, table, &rows[0].id)?.is_none())
}

/// An entry that comes with a hidden part for an account of this Mac's `member` which this Mac
/// doesn't have: only a lost or restored database gets one. Taking it would say that the account is
/// the other member's.
fn is_lost_here(conn: &Connection, rows: &[Row], member: Viewer<'_>) -> Result<bool> {
    let (entry, Some(member)) = (&rows[0], member) else {
        return Ok(false);
    };
    let Some(payer) = text(entry, "payer_member_id") else {
        return Ok(false);
    };
    let is_payment = text(entry, "kind") == Some("settlement");
    let table = Table::named("posting");
    let is_live_hidden = |r: &&Row| is_hidden(r) && !is_dead(r);
    for part in rows.iter().filter(is_live_hidden) {
        let is_paid_from = matches!(part.fields["amount_minor"].value, Value::Int(i) if i < 0);
        let is_own = if is_paid_from {
            payer == member
        } else {
            is_payment && payer != member
        };
        if is_own
            && let Some(table) = table
            && read(conn, table, &part.id)?.is_none()
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// An account that got another owner, or became the household's.
fn is_handed_over(c: &Change<'_>) -> bool {
    c.table.name == "account"
        && c.mine.as_ref().is_some_and(|mine| {
            ["scope", "owner_member_id"]
                .iter()
                .any(|f| c.won.contains(f) && mine.fields[*f].value != c.theirs.fields[*f].value)
        })
}

/// This account has a shared expense or a settlement that `peer`, which holds `held`, didn't know:
/// its payer is the owner the account had. One that `peer` knew was undone there before the account
/// was handed over, and that comes in this batch or a later one, unless it had moved to an account
/// that isn't shared (docs/05, slice 5). What `peer` holds includes what it was never told of, so
/// it doesn't prove that the entry reached it.
fn has_unknown_payment(
    conn: &Connection,
    account: &str,
    (peer, viewer): (&str, Viewer<'_>),
    held: &Position,
) -> SyncResult<bool> {
    let entries = Table::named("journal_entry").ok_or(SyncError::Storage)?;
    let mut stmt = conn
        .prepare_cached(
            "SELECT DISTINCT e.id FROM posting p JOIN journal_entry e ON e.id = p.entry_id \
             WHERE p.account_id = ?1 AND p.deleted = 0 AND e.deleted = 0 \
               AND (e.kind = 'settlement' OR EXISTS \
                    (SELECT 1 FROM entry_share s WHERE s.entry_id = e.id AND s.deleted = 0))",
        )
        .map_err(StoreError::from)?;
    let paid: Vec<String> = stmt
        .query_map([account], |r| r.get(0))
        .and_then(Iterator::collect)
        .map_err(StoreError::from)?;
    for id in paid {
        if let Some(rows) = shared_rows(conn, entries, &id, viewer)?
            && !knows(peer, held, &rows)
        {
            return Ok(true);
        }
    }
    Ok(false)
}

/// An account's currency from one Mac and its credit limit from the other: the limit would become
/// another amount.
fn mixes_currencies(c: &Change<'_>) -> bool {
    let Some(mine) = c.mine.as_ref().filter(|_| c.table.name == "account") else {
        return false;
    };
    // Whether the other Mac's value is taken, where the two differ.
    let taken = |name: &str| {
        let differs = mine.fields[name].value != c.theirs.fields[name].value;
        differs.then(|| c.won.contains(&name))
    };
    let both = taken("currency_code").zip(taken("credit_limit_minor"));
    both.is_some_and(|(currency, limit)| currency != limit)
}

/// The money side of this entry changed on both Macs, neither knowing the other's change. Its
/// deletion is part of it, unless both deleted it. Only what both Macs have counts: the other can't
/// know a change of a part that was never sent.
fn money_side_met(
    conn: &Connection,
    payload: &Payload,
    theirs: &Group,
    viewer: Viewer<'_>,
) -> Result<bool> {
    let (Some(entry), Some(table)) = (theirs.rows.first(), Table::named("journal_entry")) else {
        return Ok(false);
    };
    if entry.table != table.name {
        return Ok(false);
    }
    let Some(mine) = shared_rows(conn, table, &entry.id, viewer)? else {
        return Ok(false);
    };
    let is_retyped = is_retyped(conn, payload, &mine, &theirs.rows)?;
    let is_gone = is_dead(entry) && mine.first().is_some_and(is_dead);
    let money = |rows: &'_ [Row]| -> Vec<Stamp> {
        rows.iter()
            .filter_map(|r| Some((Table::named(&r.table)?, r)))
            .flat_map(|(t, r)| t.money_stamps(r, is_retyped, is_gone))
            .cloned()
            .collect()
    };
    let (my_money, their_money) = (money(&mine), money(&theirs.rows));
    Ok(is_concurrent(
        &my_money,
        &theirs.seen,
        &their_money,
        &seen(conn, &mine)?,
    ))
}

/// Whether the two copies of an entry are of different types. A posting changes in place from a
/// category to an account, or from an expense category to an income one.
fn is_retyped(conn: &Connection, payload: &Payload, mine: &[Row], theirs: &[Row]) -> Result<bool> {
    let kind = |posting: &Row| -> Result<Option<String>> {
        let Some(id) = text(posting, "category_id") else {
            return Ok(None);
        };
        let mut sent = payload.catalogue.iter();
        if let Some(c) = sent.find(|c| c.table == "category" && c.id == id) {
            return Ok(text(c, "kind").map(str::to_owned));
        }
        Ok(conn
            .prepare_cached("SELECT kind FROM category WHERE id = ?1")?
            .query_row([id], |r| r.get(0))
            .optional()?)
    };
    for t in theirs.iter().filter(|t| t.table == "posting") {
        let Some(m) = mine.iter().find(|m| m.table == t.table && m.id == t.id) else {
            continue;
        };
        if text(m, "category_id") != text(t, "category_id") && kind(m)? != kind(t)? {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The catalogue rows and the groups in which something changed, by the row that stands for each.
fn changed_roots<'p>(
    payload: &'p Payload,
    changed: &HashSet<(&str, &str)>,
) -> SyncResult<Vec<(&'static Table, &'p str)>> {
    let catalogue = payload.catalogue.iter();
    catalogue
        .filter(|r| changed.contains(&(r.table.as_str(), r.id.as_str())))
        .chain(
            payload
                .groups
                .iter()
                .filter(|g| touches(g, changed))
                .map(|g| &g.rows[0]),
        )
        .map(|r| {
            let table = Table::named(&r.table).ok_or(SyncError::Malformed)?;
            Ok((table, r.id.as_str()))
        })
        .collect()
}

fn touches(group: &Group, changed: &HashSet<(&str, &str)>) -> bool {
    let is_changed = |r: &Row| changed.contains(&(r.table.as_str(), r.id.as_str()));
    group.rows.iter().any(is_changed)
}

/// What changed is something this Mac's `member` may see, the categories still form a tree and none
/// was merged into itself by way of others, and no account has two opening balances.
fn check_result(
    conn: &Connection,
    payload: &Payload,
    changed: &HashSet<(&str, &str)>,
    member: Viewer<'_>,
) -> SyncResult<()> {
    for (table, id) in changed_roots(payload, changed)? {
        // What names a friend may come in a later batch.
        if table.name == "external_participant" {
            continue;
        }
        // A Mac that is joining doesn't know yet whose it is, but nothing deletes these.
        if matches!(table.name, "household" | "member" | "account")
            && read(conn, table, id)?.is_some_and(|r| is_dead(&r))
        {
            return Err(SyncError::Malformed);
        }
        if member.is_some() && shared_rows(conn, table, id, member)?.is_none() {
            return Err(SyncError::Malformed);
        }
    }
    // An account that isn't sent is never named.
    for group in payload.groups.iter().filter(|g| touches(g, changed)) {
        for named in group.rows.iter().filter_map(|r| text(r, "account_id")) {
            if account(conn, named)?.is_none() {
                return Err(SyncError::Malformed);
            }
        }
    }
    if changed.iter().any(|(table, _)| *table == "category")
        && (has_category_loop(conn, "parent_id")? || has_category_loop(conn, "merged_into_id")?)
    {
        return Err(SyncError::Storage);
    }
    let is_opening = |g: &Group| text(&g.rows[0], "kind") == Some("opening_balance");
    if payload
        .groups
        .iter()
        .any(|g| is_opening(g) && touches(g, changed))
        && has_two_openings(conn)?
    {
        return Err(SyncError::Storage);
    }
    Ok(())
}

/// Each Mac gives an opening balance an id of its own, so no key says that an account has two.
fn has_two_openings(conn: &Connection) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM journal_entry e JOIN posting p ON p.entry_id = e.id \
         WHERE e.kind = 'opening_balance' AND e.deleted = 0 AND p.deleted = 0 \
           AND p.leg = 'account' \
         GROUP BY p.account_id HAVING count(*) > 1)",
        [],
        |r| r.get(0),
    )?)
}

/// Going from category to category by `column` never ends.
fn has_category_loop(conn: &Connection, column: &str) -> Result<bool> {
    let mut stmt = conn.prepare(&format!(
        "SELECT id, {column} FROM category WHERE {column} IS NOT NULL"
    ))?;
    let next: HashMap<String, String> = stmt
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
        .collect::<std::result::Result<_, _>>()?;
    Ok(next.keys().any(|start| {
        let path = std::iter::successors(Some(start), |id| next.get(*id));
        path.take(next.len() + 2).count() > next.len() + 1
    }))
}

fn column_value(value: &Value) -> Sql {
    match value {
        Value::Null => Sql::Null,
        Value::Int(i) => Sql::Integer(*i),
        Value::Text(t) => Sql::Text(t.clone()),
    }
}

/// A rule of the schema that the row breaks as it was sent is the sender's fault. One that only the
/// two Macs' changes together break, or a name or key both use, is a case not merged yet. So is one
/// that a column of this Mac may break, which the sender can't know of.
fn refusal(conn: &Connection, e: rusqlite::Error, c: &Change<'_>) -> SyncError {
    let is_check = matches!(&e, rusqlite::Error::SqliteFailure(f, _)
        if f.code == ErrorCode::ConstraintViolation
            && f.extended_code == ffi::SQLITE_CONSTRAINT_CHECK);
    let is_as_sent = c.mine.as_ref().is_none_or(|mine| {
        c.theirs.fields.iter().all(|(name, theirs)| {
            c.won.contains(&name.as_str())
                || mine
                    .fields
                    .get(name)
                    .is_some_and(|m| m.value == theirs.value)
        })
    });
    if is_check && is_as_sent && !holds_withheld(conn, c).unwrap_or(true) {
        SyncError::Malformed
    } else {
        StoreError::from(e).into()
    }
}

/// This Mac's row has a value in a column that is never sent, or that came masked.
fn holds_withheld(conn: &Connection, c: &Change<'_>) -> Result<bool> {
    let is_masked = |(name, mine): (&String, &Field)| {
        let theirs = &c.theirs.fields[name];
        mine.stamp.is_some() && theirs.stamp.is_none() && mine.value != theirs.value
    };
    if c.mine
        .as_ref()
        .is_some_and(|m| m.fields.iter().any(is_masked))
    {
        return Ok(true);
    }
    if c.table.withheld.is_empty() {
        return Ok(false);
    }
    let sql = format!(
        "SELECT EXISTS (SELECT 1 FROM {} WHERE id = ?1 AND ({} IS NOT NULL))",
        c.table.name,
        c.table.withheld.join(" IS NOT NULL OR ")
    );
    Ok(conn.query_row(&sql, [&c.theirs.id], |r| r.get(0))?)
}
