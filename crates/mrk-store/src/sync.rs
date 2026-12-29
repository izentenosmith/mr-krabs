//! What the sync engine reads from this database for another Mac, and writes into it (docs/05).
//!
//! A row travels as it is now. Whether it may is decided on the row as it is now (ADR-0012), by
//! the same rules on both sides: a row that this Mac would not send, it does not take either.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mrk_sync::fill::Filling;
use mrk_sync::merge::{check_ahead, winners};
use mrk_sync::wire::{FORMAT, Field, Group, Payload, Row, Value};
use mrk_sync::{Batch, Hlc, Position, Stamp, SyncError};
use rusqlite::types::Value as Sql;
use rusqlite::{Connection, ErrorCode, OptionalExtension, ffi, params, params_from_iter};
use serde_json::{Map, Value as Json, json};

use crate::change_log::{LoggedChange, NOT_FIELDS};
use crate::{Result, Store, StoreError, Visibility, Write};

mod conflicts;

pub use conflicts::EntryConflictRow;
use conflicts::{Meeting, check_conflict, is_conflict_shared};

type SyncResult<T> = std::result::Result<T, SyncError>;

/// How a table's rows travel.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Place {
    /// With every batch, while the other Mac lacks something of them.
    Catalogue,
    /// With its parts, or not at all.
    Entry,
    /// With the entry its `entry_id` names.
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
}

/// The tables that travel. One that is not here is never sent, and is refused when it comes.
/// The catalogue goes first: what the entries need is read before them.
static TABLES: [Table; 10] = [
    Table {
        fixed: &["base_currency_code"],
        ..table("household", Place::Catalogue)
    },
    table("member", Place::Catalogue),
    Table {
        fixed: &["kind"],
        ..table("category", Place::Catalogue)
    },
    Table {
        withheld: &["linked_account_id", "usual_split_json"],
        ..table("account", Place::Catalogue)
    },
    Table {
        withheld: &[
            "payee_id",
            "recurring_rule_id",
            "recurring_date",
            "import_batch_id",
            "installment_plan_id",
            "fingerprint",
        ],
        ..table("journal_entry", Place::Entry)
    },
    Table {
        withheld: &["reconciliation_id"],
        ..table("posting", Place::Part)
    },
    Table {
        withheld: &["settled_entry_id"],
        ..table("entry_share", Place::Part)
    },
    table("sync_conflict", Place::Part),
    table("budget_line", Place::Alone),
    table("fx_rate", Place::Alone),
];

const fn table(name: &'static str, place: Place) -> Table {
    Table {
        name,
        place,
        withheld: &[],
        fixed: &[],
    }
}

/// What a merge changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Merged {
    /// Rows that changed.
    pub changed: u64,
    /// Entries of which something changed, for the caller to check that they still add up.
    pub entries: Vec<String>,
    /// Conflicts that are open and weren't.
    pub conflicts: u64,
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
            let Some(rows) = shared_rows(conn, table, &id)? else {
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
        pending.sort_by(|a, b| (&a.lacks, &a.id).cmp(&(&b.lacks, &b.id)));

        fill(conn, Filling::new(payload, &lacks, max_rows)?, &pending)
    }
}

/// Adds the groups in order until one doesn't fit; the rest is only counted. Each is read again:
/// only the ones that go are held in memory.
fn fill(conn: &Connection, mut filling: Filling, pending: &[Pending]) -> SyncResult<Option<Batch>> {
    let mut is_open = true;
    for p in pending {
        if is_open {
            let rows = shared_rows(conn, p.table, &p.id)?.ok_or(SyncError::Storage)?;
            let seen = seen(conn, &rows)?;
            is_open = filling.add(&p.id, Group { seen, rows }, &p.lacks)?;
        }
        if !is_open {
            filling.leave(p.rows, &p.lacks);
        }
    }
    filling.finish()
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
            // A part of a version that lost is gone, and some conflicts are about no entry.
            let entry: Option<String> = conn
                .prepare_cached(&format!("SELECT entry_id FROM {entity} WHERE id = ?1"))?
                .query_row([&id], |r| r.get(0))
                .optional()?
                .flatten();
            let entries = TABLES.iter().position(|t| t.place == Place::Entry);
            changed.extend(entries.zip(entry));
        }
    }
    Ok(changed)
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

/// A row, or an entry with its parts, as the other Mac may see it; `None` when it may not.
///
/// A dead part that points at something the other Mac doesn't get is left out. When the entry is
/// deleted too, a posting like that may have died with it, and then the whole entry stays here. The
/// app deletes an entry before its postings, so one that died first was gone already. Where no
/// posting died after the entry the order says nothing, and it stays here too.
///
/// A conflict that the other Mac may not have is left out alone.
fn shared_rows(conn: &Connection, table: &Table, id: &str) -> Result<Option<Vec<Row>>> {
    let Some(row) = read(conn, table, id)? else {
        return Ok(None);
    };
    if table.place != Place::Entry {
        return Ok(is_shared(conn, &row)?.then(|| vec![row]));
    }
    if text(&row, "kind") == Some("installment_purchase") {
        return Ok(None);
    }
    let entry_died = is_dead(&row).then(|| row.fields["deleted"].stamp.clone());
    let died_with_it = |part: &Row| {
        let entry_died = entry_died.as_ref();
        part.table == "posting" && entry_died.is_some_and(|e| part.fields["deleted"].stamp > *e)
    };
    let mut rows = vec![row];
    let mut has_hidden_posting = false;
    for part in parts(conn, id)? {
        if is_shared(conn, &part)? {
            rows.push(part);
        } else if part.table == "sync_conflict" {
            // The entry goes without it, and nothing says that there is one.
        } else if !is_dead(&part) || died_with_it(&part) {
            return Ok(None);
        } else {
            has_hidden_posting |= part.table == "posting";
        }
    }
    let is_order_unknown = entry_died.is_some() && !rows.iter().any(died_with_it);
    Ok((!(has_hidden_posting && is_order_unknown)).then_some(rows))
}

/// Whether both members see this row, on its own terms: an entry also depends on its parts. An
/// account the app keeps for itself is never one of these, whatever its visibility, and nothing
/// deletes a household, a member or an account. A posting whose account this Mac doesn't have stays
/// here with its entry: whoever has the account would lose it (docs/05, slice 5).
fn is_shared(conn: &Connection, row: &Row) -> Result<bool> {
    Ok(match row.table.as_str() {
        "household" | "member" => !is_dead(row),
        "account" => {
            !is_dead(row)
                && text(row, "visibility") == Some("shared_full")
                && text(row, "system_role").is_none()
        }
        "budget_line" => text(row, "scope") == Some("household"),
        "entry_share" => text(row, "participant_id").is_none(),
        "posting" => {
            let is_on_shared_account = match text(row, "account_id") {
                Some(account) => is_account_shared(conn, account)?,
                None => true,
            };
            is_on_shared_account
                && text(row, "leg") != Some("hidden")
                && text(row, "status") != Some("reconciled")
        }
        "sync_conflict" => is_conflict_shared(conn, row)?,
        _ => true,
    })
}

fn is_account_shared(conn: &Connection, account: &str) -> Result<bool> {
    let shared = conn
        .prepare_cached(
            "SELECT visibility = 'shared_full' AND system_role IS NULL FROM account WHERE id = ?1",
        )?
        .query_row([account], |r| r.get(0))
        .optional()?;
    Ok(shared.unwrap_or(false))
}

/// The postings, the shares and then the conflicts of an entry, dead ones too.
fn parts(conn: &Connection, entry: &str) -> Result<Vec<Row>> {
    let mut rows = Vec::new();
    for table in TABLES.iter().filter(|t| t.place == Place::Part) {
        let mut stmt = conn.prepare_cached(&format!(
            "SELECT id FROM {} WHERE entry_id = ?1 ORDER BY id",
            table.name
        ))?;
        let ids: Vec<String> = stmt
            .query_map([entry], |r| r.get(0))?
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

/// The last change of an entry's `rows` that this Mac knows, per device: from its log, since a clock
/// keeps only the change that won, and from what was noted at each merge. A change of nothing but withheld columns is not mentioned.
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
            if fields.keys().any(|f| row.fields.contains_key(f)) {
                seen.raise(&device, stored_hlc(hlc));
            }
        }
    }
    let mut stmt =
        conn.prepare_cached("SELECT device_id, hlc FROM entry_seen WHERE entry_id = ?1")?;
    let noted = stmt.query_map([&rows[0].id], |r| Ok((r.get::<_, String>(0)?, r.get(1)?)))?;
    for change in noted {
        let (device, hlc) = change?;
        seen.raise(&device, stored_hlc(hlc));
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

        let hidden = hidden_roots(conn, payload)?;
        let catalogue = payload.catalogue.iter().map(std::slice::from_ref);
        let groups = payload.groups.iter().map(|g| g.rows.as_slice());
        let mut open_rows: Vec<&Row> = Vec::new();
        for rows in catalogue.chain(groups) {
            if !hidden.contains(&(rows[0].table.as_str(), rows[0].id.as_str())) {
                open_rows.extend(rows);
            } else if !self.is_old_news(rows, me)? {
                return Err(SyncError::Malformed);
            }
        }

        let mut changes = Vec::new();
        for theirs in open_rows {
            let table = Table::named(&theirs.table).ok_or(SyncError::Malformed)?;
            let mine = read(conn, table, &theirs.id)?;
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
            // What an entry takes is decided on the whole of it, below.
            if is_of_entry(theirs) {
                continue;
            }
            let won = winners(mine.as_ref(), theirs, me, self.store().now_ms())?;
            if !won.is_empty() {
                changes.push(Change {
                    table,
                    theirs,
                    mine,
                    won,
                });
            }
        }
        let mut met = Vec::new();
        for group in &payload.groups {
            if hidden.contains(&(group.rows[0].table.as_str(), group.rows[0].id.as_str())) {
                continue;
            }
            if let Some(meeting) = Meeting::of(conn, payload, group)? {
                let taken = meeting.merge(conn, me, self.store().now_ms())?;
                met.push((group, meeting, taken));
            }
        }
        for (group, meeting, taken) in &met {
            for (table, id, fields) in &taken.won {
                let mut rows = group.rows.iter();
                let theirs = rows.find(|r| r.table == *table && r.id == *id);
                changes.push(Change {
                    table: Table::named(table).ok_or(SyncError::Malformed)?,
                    theirs: theirs.ok_or(SyncError::Malformed)?,
                    mine: meeting.mine(table, id).cloned(),
                    won: fields.iter().map(String::as_str).collect(),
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
        // Two rows may swap a name: none of them holds one while the others are written.
        self.defer_foreign_keys()?;
        for c in changes.iter().filter(|c| c.mine.is_some()) {
            let sql = format!("UPDATE {} SET deleted = 1 WHERE id = ?1", c.table.name);
            conn.prepare_cached(&sql)
                .and_then(|mut s| s.execute([&c.theirs.id]))
                .map_err(StoreError::from)?;
        }
        for (_, _, taken) in &met {
            for (table, id) in &taken.removed {
                self.remove_part(table, id)?;
            }
        }
        for c in &changes {
            self.write_change(c)?;
        }

        check_result(conn, payload, &changed)?;
        for c in changes.iter().filter(|c| c.table.name == "sync_conflict") {
            check_conflict(conn, c.theirs)?;
        }
        for c in changes.iter().filter(|c| is_handed_over(c)) {
            if has_unknown_payment(conn, &c.theirs.id, peer, &payload.held)? {
                return Err(SyncError::Storage);
            }
        }
        self.hold(&payload.to, me)?;
        let mut conflicts = 0;
        for (_, meeting, taken) in &met {
            conflicts += u64::from(self.settle(meeting, taken)?);
        }
        Ok(Merged {
            conflicts,
            changed: changes.len() as u64,
            entries: payload
                .groups
                .iter()
                .filter(|g| g.rows[0].table == "journal_entry" && touches(g, &changed))
                .map(|g| g.rows[0].id.clone())
                .collect(),
        })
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
        if is_of_entry(c.theirs) {
            // The version that lost may have the later stamps: they go with it.
            let mut stmt = conn
                .prepare_cached(
                    "DELETE FROM field_clock WHERE entity = ?1 AND entity_id = ?2 AND field = ?3",
                )
                .map_err(StoreError::from)?;
            for name in &c.won {
                stmt.execute(params![c.table.name, id, name])
                    .map_err(StoreError::from)?;
            }
            self.log_change(c)?;
            return Ok(self.stamp_from_clocks(c.table.name, id)?);
        }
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

    /// A row carries the last stamp of its fields (docs/05), also when that is an earlier one than
    /// it had.
    fn stamp_from_clocks(&self, table: &str, id: &str) -> Result<()> {
        let conn: &Connection = self.tx();
        let last: Option<(i64, String)> = conn
            .prepare_cached(
                "SELECT hlc, device_id FROM field_clock WHERE entity = ?1 AND entity_id = ?2 \
                 ORDER BY hlc DESC, device_id DESC LIMIT 1",
            )?
            .query_row([table, id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?;
        if let Some((hlc, device)) = last {
            let sql = format!("UPDATE {table} SET hlc = ?1, hlc_device = ?2 WHERE id = ?3");
            conn.prepare_cached(&sql)?
                .execute(params![hlc, device, id])?;
        }
        Ok(())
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
        let holds = |(name, field): (&String, &Field)| {
            columns.get(name).is_some_and(|c| match field.value {
                Value::Null => !c.is_required,
                Value::Int(_) => !c.is_text,
                Value::Text(_) => c.is_text,
            })
        };
        let is_whole = row.fields.len() == columns.len() && row.fields.iter().all(holds);
        let is_other_household = table.name == "household" && row.id != payload.household;
        if !is_whole || is_other_household {
            return Err(SyncError::Malformed);
        }
    }
    let place = |r: &Row| Table::named(&r.table).map(|t| t.place);
    let is_group = |g: &Group| match g.rows.split_first() {
        Some((first, parts)) if place(first) == Some(Place::Entry) => parts.iter().all(|p| {
            place(p) == Some(Place::Part) && text(p, "entry_id") == Some(first.id.as_str())
        }),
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
) -> SyncResult<HashSet<(&'p str, &'p str)>> {
    let mut hidden = HashSet::new();
    let groups = payload.groups.iter().map(|g| &g.rows[0]);
    for root in payload.catalogue.iter().chain(groups) {
        let table = Table::named(&root.table).ok_or(SyncError::Malformed)?;
        if read(conn, table, &root.id)?.is_some() && shared_rows(conn, table, &root.id)?.is_none() {
            hidden.insert((table.name, root.id.as_str()));
        }
    }
    Ok(hidden)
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
    peer: &str,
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
        // One that is never sent waits for slice 5 (docs/05).
        if let Some(rows) = shared_rows(conn, entries, &id)?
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

/// The entry itself, a posting or a share: what [`mrk_sync::entry`] merges as a whole.
fn is_of_entry(row: &Row) -> bool {
    ["journal_entry", "posting", "entry_share"].contains(&row.table.as_str())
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
        category_kind(conn, Some(id))
    };
    // A deleted part that comes without its amount says nothing of its category either (N-718).
    let has_category = |t: &&Row| {
        let amount = t.fields.get("amount_minor");
        t.table == "posting" && amount.is_some_and(|f| f.value != Value::Null)
    };
    for t in theirs.iter().filter(has_category) {
        let Some(m) = mine.iter().find(|m| m.table == t.table && m.id == t.id) else {
            continue;
        };
        if text(m, "category_id") != text(t, "category_id") && kind(m)? != kind(t)? {
            return Ok(true);
        }
    }
    Ok(false)
}

fn category_kind(conn: &Connection, id: Option<&str>) -> Result<Option<String>> {
    let Some(id) = id else {
        return Ok(None);
    };
    Ok(conn
        .prepare_cached("SELECT kind FROM category WHERE id = ?1")?
        .query_row([id], |r| r.get(0))
        .optional()?)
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

/// What changed is something this Mac would send, the categories still form a tree and none was
/// merged into itself by way of others, and no account has two opening balances.
fn check_result(
    conn: &Connection,
    payload: &Payload,
    changed: &HashSet<(&str, &str)>,
) -> SyncResult<()> {
    for (table, id) in changed_roots(payload, changed)? {
        if shared_rows(conn, table, id)?.is_none() {
            return Err(SyncError::Malformed);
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

/// This Mac's row has a value in a column that is never sent.
fn holds_withheld(conn: &Connection, c: &Change<'_>) -> Result<bool> {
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
