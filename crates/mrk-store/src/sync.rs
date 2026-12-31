//! What the sync engine reads from this database for another Mac, and writes into it (docs/05).
//!
//! A row travels as it is now. Whether it may is decided on the row as it is now (ADR-0012) and on
//! the member who gets it (ADR-0023): the sender asks what the other member may see, the receiver
//! what its own may. An account that they may not see goes as a hidden part of its entry.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mrk_money::is_within_limit;
use mrk_sync::fill::Filling;
use mrk_sync::merge::{is_clock_ahead, is_concurrent, winners};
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
    Table {
        fixed: &["household_id"],
        ..table("member", Place::Catalogue)
    },
    Table {
        fixed: &["kind", "seed_key"],
        ..table("category", Place::Catalogue)
    },
    Table {
        // Only the app makes a "Por cobrar", and only as a new account (N-721). Who created an
        // account decides whose it becomes (DEC-766).
        fixed: &["system_role", "created_by_member_id"],
        ..table("account", Place::Catalogue)
    },
    table("external_participant", Place::Catalogue),
    Table {
        withheld: &[
            "payee_id",
            "recurring_rule_id",
            "recurring_date",
            "import_batch_id",
            "fingerprint",
        ],
        // Nothing changes them. Other rules read the kind from the bytes, so one that lost to the
        // one here would get past them.
        fixed: &["kind", "installment_plan_id"],
        descriptive: &["entry_date", "description", "memo"],
        ..table("journal_entry", Place::Entry)
    },
    Table {
        withheld: &["reconciliation_id"],
        descriptive: &["category_id", "memo"],
        ..table("posting", Place::Part)
    },
    Table {
        // An edit of a split deletes the share and makes another.
        fixed: &[
            "member_id",
            "participant_id",
            "amount_minor",
            "currency_code",
        ],
        ..table("entry_share", Place::Part)
    },
    table("installment_plan", Place::Part),
    Table {
        withheld: &["paid_entry_id"],
        ..table("installment", Place::Part)
    },
    Table {
        // Not its category: merging two categories moves it. Its currency is the household's, which
        // never changes.
        fixed: &["period", "scope", "member_id", "currency_code"],
        ..table("budget_line", Place::Alone)
    },
    Table {
        fixed: &["base_code", "quote_code", "rate_date"],
        ..table("fx_rate", Place::Alone)
    },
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

/// What only its owner decides about a personal account (DEC-739). Once both Macs are paired not
/// even they change its currency (DEC-767): one that comes changed was forged.
const OWNERS: [&str; 5] = [
    "scope",
    "owner_member_id",
    "visibility",
    "currency_code",
    "kind",
];

/// What makes an account of the household somebody's: for who created it only (DEC-766).
const CLAIM: [&str; 3] = ["scope", "owner_member_id", "visibility"];

/// Most devices whose changes this Mac follows. A batch may name any, and each stays for good in
/// what this Mac says it holds, which has to fit in a hello.
const MAX_DEVICES: usize = 200;

/// `local_setting` key of a device whose join is final.
const JOINED: &str = "sync.join_final.";

/// `local_setting` key of the latest change of a device of this Mac's that it ever sent, by that
/// device's id: a Mac with a new id has sent nothing yet.
const SENT: &str = "sync.sent.";
/// `local_setting` key of a device that had nothing when this Mac first sent to it: whatever
/// `sync_sent` doesn't have was never sent there.
const FROM_NOTHING: &str = "sync.from_nothing.";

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
        tracing::warn!(cause = %e.cause(), "sync stopped by the database");
        Self::Storage
    }
}

/// What came breaks `rule`. The log says which one and never of what: no id leaves it (X-772).
pub fn broken(rule: &'static str) -> SyncError {
    tracing::warn!(rule, "sync refused what came");
    SyncError::Malformed
}

/// This Mac can't go on, though nobody may have done wrong: what came can't be merged yet, or what is
/// here can't be used. Logged as in [`broken`].
pub fn stopped(rule: &'static str) -> SyncError {
    tracing::warn!(rule, "sync stopped");
    SyncError::Storage
}

impl Table {
    fn named(name: &str) -> Option<&'static Self> {
        TABLES.iter().find(|t| t.name == name)
    }

    /// The table of a row that came.
    fn of(row: &Row) -> SyncResult<&'static Self> {
        Self::named(&row.table).ok_or_else(|| broken("a table that doesn't travel"))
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
        had_joined(&self.conn, member, i64::MAX)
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

    /// `held`, of another Mac, names a change of this one later than any it sent: the database was
    /// put back. It is told only from what the other one knows already, so no answer says when
    /// something private changed (DEC-772).
    pub fn has_lost_changes(&self, held: &Position) -> Result<bool> {
        let me = self.local_device_id().ok_or(StoreError::NoLocalDevice)?;
        Ok(held.get(me) > self.last_sent(me)?)
    }

    /// `peer` may have this row, whole: it was sent, `peer` made a change of it, or this Mac can't
    /// tell. It can only of a Mac that joined with nothing: after a restore or a new pairing no
    /// record doesn't mean that it was never sent (N-724).
    pub fn may_have(&self, peer: &str, entity: &str, id: &str) -> Result<bool> {
        let key = format!("{FROM_NOTHING}{peer}");
        let Some(table) = Table::named(entity) else {
            return Ok(true);
        };
        if self.local_setting(&key)?.is_none() {
            return Ok(true);
        }
        let row = read(&self.conn, table, id)?;
        if row.is_some_and(|r| r.stamps().any(|s| s.device == peer)) {
            return Ok(true);
        }
        let mut stmt = self.conn.prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM sync_sent \
             WHERE device_id = ?1 AND entity = ?2 AND entity_id = ?3)",
        )?;
        Ok(stmt.query_row([peer, entity, id], |r| r.get(0))?)
    }

    /// The latest change of `me`, this Mac, that ever went in a row. `None` before the first.
    fn last_sent(&self, me: &str) -> Result<Option<Hlc>> {
        let sent = self.local_setting(&format!("{SENT}{me}"))?;
        Ok(sent.and_then(|s| s.parse().ok()).map(Hlc::from_u64))
    }

    /// The next batch for `peer`, which holds `from`. One that `is_joining` has no household yet and
    /// gets the whole catalogue with the first: nobody logged the defaults, so no change names them.
    ///
    /// Notes in `w` the latest change of this Mac in it. The caller sends nothing before that is on
    /// the disk: see [`Store::write_to_disk`].
    pub fn next_batch(
        &self,
        w: &Write<'_>,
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
        let mut openings = Vec::new();
        let mut changed = changed_since(conn, peer, &payload.from)?;
        if is_joining {
            changed.extend(catalogue(conn)?);
        }
        for (index, id) in changed {
            let table = &TABLES[index];
            let Some(rows) = shared_rows(conn, table, &id, viewer)? else {
                continue;
            };
            if is_over_limit(&rows) {
                tracing::warn!("over the limit of an amount: it stays on this Mac");
                continue;
            }
            let lacking = lacking(&rows, peer, &payload.from);
            if lacking.is_empty() && !(is_joining && table.place == Place::Catalogue) {
                continue;
            }
            let claimed: Vec<Stamp> = lacking.iter().filter(|s| can_claim(s)).cloned().collect();
            if table.place == Place::Catalogue {
                payload.catalogue.extend(rows);
                lacks.extend(claimed);
            } else if !claimed.is_empty() {
                let one = Pending {
                    table,
                    id,
                    rows: rows.len(),
                    lacks: claimed,
                };
                if text(&rows[0], "kind") == Some("opening_balance") {
                    openings.push((one, rows));
                } else {
                    pending.push(one);
                }
            }
        }
        // An account entered for the other member and its opening balance are never cut apart: once
        // their Mac has the account, and it is theirs alone, it takes no opening balance for it. One
        // removed before their Mac took any batch isn't sent: it would take the room of one that
        // counts. Later the position doesn't say: a batch that was cut brought more than it claims.
        let mine = self.local_member_id()?;
        for (one, rows) in openings {
            let id = rows.iter().find_map(|r| text(r, "account_id"));
            let of = id.map(|id| account(conn, id)).transpose()?.flatten();
            let is_anothers = of.is_some_and(|a| !a.is_household && !a.belongs_to(mine.as_deref()));
            if is_joining && is_anothers && is_dead(&rows[0]) {
                continue;
            }
            let mut sent = payload.catalogue.iter().filter(|r| r.table == "account");
            if is_anothers && sent.any(|r| Some(r.id.as_str()) == id) {
                let seen = seen(conn, &rows)?;
                payload.groups.push(Group { seen, rows });
                lacks.extend(one.lacks);
            } else {
                pending.push(one);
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
        fill(
            conn,
            &mut filling,
            &pending,
            (mine.as_deref(), viewer),
            |s| s.device == peer || from.holds(s),
        )?;
        let last = filling.last_of(me);
        if last > self.last_sent(me)?
            && let Some(last) = last
        {
            w.set_local_setting(&format!("{SENT}{me}"), &last.as_u64().to_string())?;
        }
        w.note_sent(peer, filling.rows(), is_joining)?;
        filling.finish()
    }
}

/// Adds the groups in order until one doesn't fit; the rest is only counted. Each is read again:
/// only the ones that go are held in memory. An expense takes with it the reimbursements that closed
/// its shares: a share that went first, as still open, would stay so on an account of the other
/// Mac's member, whose entries only that Mac changes.
fn fill(
    conn: &Connection,
    filling: &mut Filling,
    pending: &[Pending],
    (mine, viewer): (Viewer<'_>, Viewer<'_>),
    has: impl Fn(&Stamp) -> bool,
) -> SyncResult<()> {
    let by_id: HashMap<&str, &Pending> = pending.iter().map(|p| (p.id.as_str(), p)).collect();
    let mut is_open = true;
    let mut added = HashSet::new();
    for p in pending {
        if added.contains(p.id.as_str()) {
            continue;
        }
        if is_open {
            let ids = payments_of(conn, &p.id)?;
            let of = ids.iter().filter_map(|id| by_id.get(id.as_str()).copied());
            let mut together: Vec<&Pending> =
                of.filter(|o| !added.contains(o.id.as_str())).collect();
            together.push(p);
            let mut fitted = add_groups(conn, filling, &together, viewer, &mut added, &has);
            // Too much for a batch of their own. On an account whose money this Mac may change, the
            // share goes as open and the next batch closes it.
            if together.len() > 1
                && matches!(fitted, Err(SyncError::TooLarge { .. }))
                && !is_on_anothers(conn, &p.id, mine)?
            {
                fitted = add_groups(conn, filling, &[p], viewer, &mut added, &has);
            }
            is_open = fitted?;
        }
        if !is_open {
            filling.leave(p.rows, &p.lacks);
        }
    }
    Ok(())
}

/// Adds an entry after the reimbursements that go with it. Whether they fitted.
fn add_groups<'p>(
    conn: &Connection,
    filling: &mut Filling,
    together: &[&'p Pending],
    viewer: Viewer<'_>,
    added: &mut HashSet<&'p str>,
    has: impl Fn(&Stamp) -> bool,
) -> SyncResult<bool> {
    let (mut groups, mut lacks, mut early) = (Vec::new(), Vec::new(), Vec::new());
    let is_here = |id: &str| added.contains(id) || together.iter().any(|p| p.id == id);
    for p in together {
        let mut rows = shared_rows(conn, p.table, &p.id, viewer)?
            .ok_or_else(|| stopped("what was to be sent is no longer shared"))?;
        let seen = seen(conn, &rows)?;
        let held_back = hold_back_settlements(conn, &mut rows, viewer, is_here, &has)?;
        lacks.extend(p.lacks.iter().filter(|s| !held_back.contains(s)).cloned());
        early.extend(held_back);
        groups.push(Group { seen, rows });
    }
    let named = groups.iter().flat_map(|g| &g.rows);
    let named = named.filter_map(|r| text(r, "participant_id"));
    // They go with whatever names them: the position doesn't say whether the other Mac has one that
    // nothing sent had named.
    let names = participants(conn, named.map(str::to_owned).collect())?;
    let id = together.last().map_or("", |p| p.id.as_str());
    let fits = filling.add(id, groups, names, &lacks)?;
    if fits {
        filling.leave(early.len(), &early);
        added.extend(together.iter().map(|p| p.id.as_str()));
    }
    Ok(fits)
}

/// Some money of this entry is on an account that `mine` doesn't see whole, so that only the other
/// Mac changes it: what arrives there later is left out (see `keep_money`).
fn is_on_anothers(conn: &Connection, entry: &str, mine: Viewer<'_>) -> Result<bool> {
    let mut stmt = conn.prepare_cached(
        "SELECT account_id FROM posting \
         WHERE entry_id = ?1 AND account_id IS NOT NULL AND deleted = 0",
    )?;
    let ids: Vec<String> = stmt
        .query_map([entry], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    for id in ids {
        if account(conn, &id)?.is_some_and(|a| !a.is_whole_for(mine)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// The reimbursements that closed the shares of an entry.
fn payments_of(conn: &Connection, entry: &str) -> Result<Vec<String>> {
    let mut stmt = conn.prepare_cached(
        "SELECT DISTINCT settled_entry_id FROM entry_share \
         WHERE entry_id = ?1 AND settled_entry_id IS NOT NULL ORDER BY settled_entry_id",
    )?;
    let ids = stmt.query_map([entry], |r| r.get(0))?;
    Ok(ids.collect::<std::result::Result<_, _>>()?)
}

/// A friend's share names the reimbursement that closed it, which must be there first. When it is
/// neither in this batch nor on the other Mac, the share goes as still open and the change that
/// closed it is answered: it is left for the next batch. When that reimbursement can't go at all,
/// no batch would ever bring it: the change counts as sent, or the same batch would go for ever
/// (DEC-1712). Deleting the reimbursement, the only way to correct one, is a new change of the share.
fn hold_back_settlements(
    conn: &Connection,
    rows: &mut [Row],
    viewer: Viewer<'_>,
    is_here: impl Fn(&str) -> bool,
    has: impl Fn(&Stamp) -> bool,
) -> Result<Vec<Stamp>> {
    let mut early = Vec::new();
    for share in rows.iter_mut().filter(|r| r.table == "entry_share") {
        let Some(paid) = text(share, "settled_entry_id") else {
            continue;
        };
        if is_here(paid) {
            continue;
        }
        // Asked first: the other Mac's position may have passed the change that made it.
        if !can_go(conn, paid, viewer)? {
            mask(share, &["settled_entry_id"]);
            continue;
        }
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
        if made.is_none_or(|s| has(&s)) {
            continue;
        }
        early.extend(share.fields["settled_entry_id"].stamp.clone());
        mask(share, &["settled_entry_id"]);
    }
    Ok(early)
}

/// `viewer` may see this entry, and nothing in it keeps it on this Mac.
fn can_go(conn: &Connection, entry: &str, viewer: Viewer<'_>) -> Result<bool> {
    let Some(table) = Table::named("journal_entry") else {
        return Ok(false);
    };
    let rows = shared_rows(conn, table, entry, viewer)?;
    Ok(rows.is_some_and(|rows| !is_over_limit(&rows)))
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

/// What `viewer` may see of a row, or of an entry with its parts, and is told; `None` for nothing.
/// An entry that is reconciled on an account they see waits for slice 6 of M7. One that is on an
/// account they don't see goes as any other: waiting would tell them (F140).
fn shared_rows(
    conn: &Connection,
    table: &Table,
    id: &str,
    viewer: Viewer<'_>,
) -> Result<Option<Vec<Row>>> {
    let is_reconciled = |r: &Row| text(r, "status") == Some("reconciled");
    let rows = visible_rows(conn, table, id, viewer)?;
    Ok(rows.filter(|rows| !rows.iter().any(is_reconciled)))
}

/// A row, or an entry with its parts, as `viewer` may see it; `None` when they may not.
///
/// A member sees an entry when they see one of its accounts whole, or when it is household data
/// (ADR-0016): it has shares, it is a payment between members, or a friend's reimbursement. An
/// account they don't see whole goes as a hidden part.
fn visible_rows(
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
        mask_for(conn, &mut row, viewer)?;
        return Ok(Some(vec![row]));
    }
    let mut parts = parts(conn, &row)?;
    if !is_entry_shared(conn, &row, &parts, viewer)? {
        return Ok(None);
    }
    for part in &mut parts {
        if is_hidden(part) {
            // This Mac was never told since when: what it has is from before the money moved there.
            for column in ["leg", "status"] {
                if let Some(field) = part.fields.get_mut(column) {
                    field.stamp = None;
                }
            }
        }
        mask_for(conn, part, viewer)?;
        if is_deleted_hidden(part) {
            leave_only_deletion(part);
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

/// Leaves out of a row the accounts that `viewer` may not see.
fn mask_for(conn: &Connection, row: &mut Row, viewer: Viewer<'_>) -> Result<()> {
    let is_seen = |id: &str| -> Result<bool> {
        Ok(account(conn, id)?.is_some_and(|a| a.is_whole_for(viewer)))
    };
    let link = text(row, "linked_account_id");
    let is_link_seen = link.map(is_seen).transpose()?.unwrap_or(false);
    if row.table == "account" && !is_link_seen {
        // One that ended is told as one that is there: neither shows more than a card without any.
        let stamp = left_what_they_see(conn, row, viewer)?;
        if let Some(field) = row.fields.get_mut("linked_account_id") {
            *field = Field {
                value: Value::Null,
                stamp,
            };
        }
    }
    if let Some(id) = text(row, "account_id")
        && !is_seen(id)?
    {
        hide_account(row);
        if row.table == "posting"
            && let Some(left) = left_what_they_see(conn, row, viewer)?
            && let Some(field) = row.fields.get_mut("account_id")
        {
            field.stamp = Some(left);
        }
    }
    Ok(())
}

/// When this posting last left what `viewer` sees, an account or a category, for an account they
/// may not see: the one thing they are told of it (DEC-758). `None` for one that was never there. A
/// later move between two hidden accounts changes nothing. The same for a card and its link, which
/// has no category to go to.
fn left_what_they_see(conn: &Connection, row: &Row, viewer: Viewer<'_>) -> Result<Option<Stamp>> {
    let is_posting = row.table == "posting";
    let column = if is_posting {
        "account_id"
    } else {
        "linked_account_id"
    };
    let (mut leg, mut account_id): (Option<String>, Option<String>) = (None, None);
    let (mut was_seen, mut left) = (false, None);
    // A link may have replaced one of a later date: see `only_told`.
    let order = if is_posting { BY_DATE } else { "seq" };
    for (stamp, fields) in logged_changes(conn, &row.table, &row.id, order)? {
        let new = |f: &str| fields.get(f).map(|c| c["new"].as_str().map(str::to_owned));
        let (new_leg, new_account) = (new("leg"), new(column));
        if new_leg.is_none() && new_account.is_none() {
            continue;
        }
        leg = new_leg.unwrap_or(leg);
        account_id = new_account.unwrap_or(account_id);
        let is_seen = match &account_id {
            Some(a) => account(conn, a)?.is_some_and(|a| a.is_whole_for(viewer)),
            None => is_posting && leg.as_deref() != Some("hidden"),
        };
        if is_seen {
            left = None;
        } else if was_seen {
            left = Some(stamp);
        }
        was_seen = is_seen;
    }
    Ok(left)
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
/// a change of nothing else is not mentioned. Only the account does when the money left one
/// that the other member sees: see [`left_what_they_see`].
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

/// A row and, of an entry, its parts, as they are here.
fn whole(conn: &Connection, table: &Table, id: &str) -> Result<Vec<Row>> {
    let Some(root) = read(conn, table, id)? else {
        return Ok(Vec::new());
    };
    let mut rows = Vec::new();
    if table.place == Place::Entry {
        rows = parts(conn, &root)?;
    }
    rows.insert(0, root);
    Ok(rows)
}

/// A row with the stamp of each field, without the columns that are never sent.
fn read(conn: &Connection, table: &Table, id: &str) -> Result<Option<Row>> {
    let mut stmt = conn.prepare_cached(&format!("SELECT * FROM {} WHERE id = ?1", table.name))?;
    let columns: Vec<(usize, String)> = stmt
        .column_names()
        .enumerate()
        .filter(|(_, name)| table.sends(name))
        .map(|(i, name)| (i, name.to_owned()))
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
/// not mentioned: a masked one has no stamp, and one that ever changed has. One told as it was
/// earlier has the stamp of then, and nothing after it is mentioned. Of a deleted hidden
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
            let change = Stamp {
                hlc: stored_hlc(hlc),
                device,
            };
            let is_sent = |f: &String| {
                let was_told = is_deleted_hidden(row) && !HIDDEN.contains(&f.as_str());
                let field = row.fields.get(f);
                let told = field.and_then(|f| f.stamp.as_ref());
                told.is_some_and(|told| change <= *told) || (was_told && field.is_some())
            };
            if fields.keys().any(is_sent) {
                seen.raise(&change.device, change.hlc);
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

/// A live entry or budget line with an amount over the limit (DEC-771): one from before there was a
/// limit. It isn't sent, and the other Mac takes none. A deleted one adds nothing, so it goes.
///
/// Asked of rows as a database has them. Bytes may bring an amount, or say that it is deleted, with
/// a stamp that loses to the one here.
fn is_over_limit(rows: &[Row]) -> bool {
    let is_large = |r: &Row| {
        let amount = r.fields.get("amount_minor").map(|f| &f.value);
        matches!(amount, Some(Value::Int(minor)) if !is_within_limit(*minor))
    };
    rows.first().is_some_and(|entry| !is_dead(entry))
        && rows.iter().any(|r| {
            ["posting", "budget_line"].contains(&r.table.as_str()) && !is_dead(r) && is_large(r)
        })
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
    /// `mine` as the other Mac's member may see it. An answer that compared with more would tell it.
    shown: Option<Row>,
    /// The fields taken from `theirs`.
    won: Vec<&'p str>,
    /// Its account is hidden with this, or comes back: see [`take_move_whole`].
    is_moved: bool,
}

impl Change<'_> {
    /// A posting of this Mac on an account that the other Mac's member may not see.
    fn is_hidden_there(&self) -> bool {
        let is_there = self.shown.as_ref().is_some_and(is_hidden);
        is_there && !self.mine.as_ref().is_some_and(is_hidden)
    }
}

/// Fields of a row that stay as they are here, stamped again so that the other Mac takes them back.
struct Kept<'p> {
    entity: &'static str,
    theirs: &'p Row,
    fields: Vec<&'p str>,
}

impl Write<'_> {
    /// Notes the rows that go whole to `peer`. The bytes may arrive though nothing says so, so it is
    /// noted when they leave. A hidden part that goes as a deletion only isn't whole.
    fn note_sent<'r>(
        &self,
        peer: &str,
        rows: impl Iterator<Item = &'r Row>,
        is_joining: bool,
    ) -> Result<()> {
        if is_joining {
            self.set_local_setting(&format!("{FROM_NOTHING}{peer}"), "1")?;
        }
        let mut stmt = self.tx().prepare_cached(
            "INSERT OR IGNORE INTO sync_sent (device_id, entity, entity_id) VALUES (?1, ?2, ?3)",
        )?;
        for row in rows.filter(|r| !is_deleted_hidden(r)) {
            stmt.execute([peer, &row.table, &row.id])?;
        }
        Ok(())
    }

    /// Forgets what was sent to `peer`. What this Mac holds of the others stays.
    pub(crate) fn forget_sent(&self, peer: &str) -> Result<()> {
        let tx = self.tx();
        tx.execute("DELETE FROM sync_sent WHERE device_id = ?1", [peer])?;
        let key = format!("{FROM_NOTHING}{peer}");
        tx.execute("DELETE FROM local_setting WHERE key = ?1", [key])?;
        Ok(())
    }

    /// [`Self::forget_sent`] of every Mac: also when this one takes a new identity.
    pub fn forget_all_sent(&self) -> Result<()> {
        let tx = self.tx();
        tx.execute("DELETE FROM sync_sent", [])?;
        tx.execute(
            "DELETE FROM local_setting WHERE substr(key, 1, length(?1)) = ?1",
            [FROM_NOTHING],
        )?;
        Ok(())
    }

    /// Merges a batch of `peer` that leaves no gap, and moves what this Mac holds. The caller checks
    /// who sent it and for which household.
    pub fn merge(&self, payload: &Payload, peer: &str) -> SyncResult<Merged> {
        let conn: &Connection = self.tx();
        let me = self
            .store()
            .local_device_id()
            .ok_or(StoreError::NoLocalDevice)?;
        check_shape(conn, payload)?;
        if payload.catalogue.iter().any(links_itself) {
            return Err(broken("a card linked to itself"));
        }
        // Asked of every row before this Mac looks at its own: see `has_lost_changes`.
        let sent = self.store().last_sent(me)?;
        let mut stamps = payload.rows().flat_map(Row::stamps);
        if stamps.any(|s| s.device == me && Some(s.hlc) > sent) {
            return Err(SyncError::IdentityReset);
        }
        let (mine, theirs) = (
            self.store().local_member_id()?,
            self.store().member_of(peer)?,
        );
        let (member, viewer) = (mine.as_deref(), theirs.as_deref());
        let mut devices = self.store().held()?;
        for (device, hlc) in payload.to.iter() {
            devices.raise(device, hlc);
        }
        if devices.iter().count() > MAX_DEVICES {
            return Err(broken("too many devices"));
        }
        // Also of the rows that are left out: the batch's position counts them.
        if is_clock_ahead(payload.rows().flat_map(Row::stamps), self.store().now_ms()) {
            return Err(SyncError::ClockAhead);
        }

        let mut changes = Vec::new();
        // What the other member changed of this one's accounts and only its owner may.
        let mut kept: Vec<Kept<'_>> = Vec::new();
        // Entries whose money is this Mac's alone to change.
        let mut held_here: HashSet<&str> = HashSet::new();
        for rows in self.open_rows(payload, (peer, viewer), (me, member))? {
            let mut group = Vec::new();
            for theirs in rows {
                let table = Table::of(theirs)?;
                let mine = read(conn, table, &theirs.id)?;
                // The deletion of a part this Mac never had.
                if mine.is_none() && is_deleted_hidden(theirs) {
                    continue;
                }
                let is_moved = |m: &Row| {
                    ["entry_id", "plan_id"]
                        .iter()
                        .any(|of| text(m, of) != text(theirs, of))
                };
                if table.place == Place::Part && mine.as_ref().is_some_and(is_moved) {
                    return Err(broken("a part moved to another entry"));
                }
                let is_refixed = |m: &Row| {
                    table
                        .fixed
                        .iter()
                        .any(|f| m.fields[*f].value != theirs.fields[*f].value)
                };
                // Of a personal one, its owner's Mac gives it back: see `not_theirs`.
                let is_recoined = |m: &Row| {
                    m.table == "account"
                        && text(m, "scope") == Some("household")
                        && text(m, "currency_code") != text(theirs, "currency_code")
                };
                if mine
                    .as_ref()
                    .is_some_and(|m| is_refixed(m) || is_recoined(m))
                {
                    return Err(broken("a field that no command changes"));
                }
                let mut shown = mine.clone();
                if let Some(row) = &mut shown {
                    mask_for(conn, row, viewer)?;
                }
                let told = mine.as_ref().zip(shown.as_ref());
                let told = told.map(|(mine, shown)| only_told(mine, shown, theirs, me));
                let mut won = winners(told.as_ref(), theirs, me, self.store().now_ms())?;
                if (mine.is_some() && has_had_link(conn, theirs)?)
                    || !may_link(conn, payload, theirs, viewer)?
                {
                    won.retain(|f| *f != "linked_account_id");
                }
                let is_moved = mine
                    .as_ref()
                    .is_some_and(|mine| take_move_whole(mine, theirs, &mut won));
                if let Some(mine) = &mine {
                    let fields = not_theirs(conn, mine, theirs, &won, (me, member, viewer))?;
                    if !fields.is_empty() {
                        won.retain(|f| !fields.contains(f));
                        kept.push(Kept {
                            entity: table.name,
                            theirs,
                            fields,
                        });
                    }
                }
                let both = mine.as_ref().zip(shown.as_ref());
                if both.is_some_and(|(mine, shown)| ends_hidden_link(mine, shown, theirs, &won)) {
                    won.push("linked_account_id");
                    // The end is this Mac's own change: the bytes don't say it.
                    kept.push(Kept {
                        entity: table.name,
                        theirs,
                        fields: vec!["linked_account_id"],
                    });
                }
                group.push(Change {
                    table,
                    theirs,
                    mine,
                    shown,
                    won,
                    is_moved,
                });
            }
            if keep_money(conn, payload, rows, &mut group, (member, viewer))? {
                held_here.insert(rows[0].id.as_str());
            }
            changes.append(&mut group);
        }
        changes.retain(|c| !c.won.is_empty());
        let changed: HashSet<(&str, &str)> = changes
            .iter()
            .map(|c| (c.table.name, c.theirs.id.as_str()))
            .collect();
        let is_open = |g: &&Group| !held_here.contains(g.rows[0].id.as_str());
        for group in payload.groups.iter().filter(is_open) {
            if money_side_met(conn, payload, group, viewer)? {
                return Err(stopped("the money changed on both Macs"));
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
        for k in &kept {
            let after = k.theirs.stamps().map(|s| s.hlc).max().unwrap_or_default();
            self.store()
                .restamp(self.tx(), k.entity, &k.theirs.id, &k.fields, after)?;
        }

        check_result(conn, payload, (&changes, &changed), member)?;
        let handed_over = changes.iter().filter(|c| is_handed_over(c));
        for account in handed_over.map(|c| c.theirs) {
            if has_unknown_payment(conn, &account.id, (peer, viewer), &payload.held)? {
                return Err(stopped(
                    "an account handed over with a payment not known there",
                ));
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

    /// The rows of a batch to merge, each with its group, without those this Mac leaves out. One it
    /// keeps to itself may only bring what it has had already.
    fn open_rows<'p>(
        &self,
        payload: &'p Payload,
        (peer, viewer): (&str, Viewer<'_>),
        (me, member): (&str, Viewer<'_>),
    ) -> SyncResult<Vec<&'p [Row]>> {
        let conn: &Connection = self.tx();
        let hidden = hidden_roots(conn, payload, viewer)?;
        let catalogue = payload.catalogue.iter().map(std::slice::from_ref);
        let groups = payload.groups.iter().map(|g| g.rows.as_slice());
        let mut open: Vec<&[Row]> = Vec::new();
        for rows in catalogue.chain(groups) {
            if names_anothers_plan(conn, &rows[0])? {
                return Err(broken("another purchase's plan"));
            }
            if is_unknown_deletion(conn, rows)? || self.is_late(payload, rows)? {
                continue;
            }
            if is_my_budget(&rows[0], member, viewer) {
                tracing::warn!("only its member's own Mac changes a budget");
                continue;
            }
            if opens_hidden_account(conn, rows, viewer)? {
                tracing::warn!("an opening balance of an account not shared");
                continue;
            }
            if is_lost_here(conn, rows, member)? {
                // Slice 11 decides what the person sees of it.
                tracing::warn!("an account of this Mac's member is missing");
            } else if !hidden.contains(&(rows[0].table.as_str(), rows[0].id.as_str())) {
                open.push(rows);
            } else if self.takes_over(&rows[0], peer, (member, viewer))? {
                tracing::warn!("only its owner changes who sees an account");
            } else if !self.is_old_news(rows, me)? {
                return Err(broken("a change of something kept to this Mac"));
            }
        }
        Ok(open)
    }

    /// An entry of an older batch that comes late: all of it is known. What was deleted before this
    /// Mac had it, a part or the entry, left nothing here, and would come back to life.
    fn is_late(&self, payload: &Payload, rows: &[Row]) -> Result<bool> {
        let Some(table) = Table::named(&rows[0].table).filter(|t| t.place == Place::Entry) else {
            return Ok(false);
        };
        if !self.are_known(rows.iter().flat_map(Row::stamps))? {
            return Ok(false);
        }
        let brings_nothing = self.store().held()?.covers(&payload.to);
        Ok(brings_nothing || read(self.tx(), table, &rows[0].id)?.is_some())
    }

    /// The other member's Mac says it changed who sees this one's private account, or whose it is.
    /// Told from what came alone: an answer that depended on the values or stamps here would give
    /// them away. A stamp this Mac has had says nothing new: who made the account for its owner has
    /// some for good, and they may have come in a batch that couldn't claim them.
    fn takes_over(
        &self,
        theirs: &Row,
        peer: &str,
        (member, sender): (Viewer<'_>, Viewer<'_>),
    ) -> Result<bool> {
        let Some(table) = Table::named(&theirs.table) else {
            return Ok(false);
        };
        let mine = read(self.tx(), table, &theirs.id)?;
        if !mine.is_some_and(|m| is_of(&m, member, sender)) {
            return Ok(false);
        }
        for field in OWNERS {
            let stamp = theirs.fields.get(field).and_then(|f| f.stamp.as_ref());
            if let Some(stamp) = stamp.filter(|s| s.device == peer)
                && !self.are_known(std::iter::once(stamp))?
            {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// These rows hold no change this Mac hasn't had. It is told from what the sender knows already,
    /// never from the stamps here: about a row this Mac keeps to itself, the answer to one stamp
    /// after another would say when it changed.
    fn is_old_news(&self, rows: &[Row], me: &str) -> Result<bool> {
        let stamps = rows.iter().flat_map(Row::stamps);
        self.are_known(stamps.filter(|s| s.device != me))
    }

    /// This Mac has had all of these changes: it holds them, or one came with a batch that could not
    /// claim it yet, and won. Its own it always has: the log is not asked for one, or the answer to
    /// a made-up group would say when something private changed.
    fn are_known<'s>(&self, stamps: impl Iterator<Item = &'s Stamp>) -> Result<bool> {
        let held = self.store().held()?;
        let me = self.store().local_device_id();
        let mut logged = self.tx().prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM change_log WHERE device_id = ?1 AND hlc = ?2)",
        )?;
        for s in stamps.filter(|s| Some(s.device.as_str()) != me && !held.holds(s)) {
            if !logged.query_row(params![s.device, column_hlc(s.hlc)], |r| r.get(0))? {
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
            if c.is_moved && c.won.contains(&"account_id") {
                for along in ["leg", "status"].into_iter().filter(|f| !c.won.contains(f)) {
                    values.push((along, column_value(&c.theirs.fields[along].value)));
                }
            }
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
            .map_err(|e| refusal(e, c))?;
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
        // The link may have replaced a later one that the other Mac isn't told of, and a clock never
        // goes back by itself: the date of that one would go with theirs.
        let link = c.theirs.fields.get("linked_account_id");
        if c.won.contains(&"linked_account_id")
            && let Some(stamp) = link.and_then(|f| f.stamp.as_ref())
        {
            self.tx()
                .prepare_cached(
                    "UPDATE field_clock SET hlc = ?1, device_id = ?2 \
                     WHERE entity = ?3 AND entity_id = ?4 AND field = 'linked_account_id'",
                )
                .and_then(|mut s| {
                    let (hlc, device) = (column_hlc(stamp.hlc), &stamp.device);
                    s.execute(params![hlc, device, c.table.name, c.theirs.id])
                })
                .map_err(StoreError::from)?;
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
        let table = Table::of(row)?;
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
        // A hidden part says of its account only when it was hidden, if anything.
        let told = |f: &str| row.fields.get(f).and_then(|f| f.stamp.as_ref());
        let is_bare = !is_hidden(row) || (told("leg").is_none() && told("status").is_none());
        let says_more = is_deletion && {
            let mut bare = row.clone();
            leave_only_deletion(&mut bare);
            bare != *row
        };
        if !is_whole || is_other_household || !is_bare || says_more {
            return Err(broken("columns or values that are not sent"));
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
    // Each purchase has its own plan: `names_anothers_plan` asks it of those already here.
    let mut plans = HashSet::new();
    let mut named = payload.groups.iter().filter_map(|g| g.rows.first());
    if !named.all(|r| text(r, "installment_plan_id").is_none_or(|plan| plans.insert(plan))) {
        return Err(broken("two purchases with one plan"));
    }
    let is_catalogue = |r: &Row| place(r) == Some(Place::Catalogue);
    if payload.catalogue.iter().all(is_catalogue) && payload.groups.iter().all(is_group) {
        Ok(())
    } else {
        Err(broken("rows out of their place"))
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
    // A friend is seen through what names them, which may be in this batch or gone from here since.
    // Who has their id was sent it (N-723).
    let catalogue = payload.catalogue.iter();
    let catalogue = catalogue.filter(|r| r.table != "external_participant");
    for root in catalogue.chain(groups) {
        let table = Table::of(root)?;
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

/// [`logged_changes`] in the order they were made.
const BY_DATE: &str = "hlc, device_id";

/// The logged changes of a row in `order`: [`BY_DATE`], or "seq", as this Mac took them.
fn logged_changes(
    conn: &Connection,
    entity: &str,
    id: &str,
    order: &'static str,
) -> Result<Vec<(Stamp, Map<String, Json>)>> {
    let mut stmt = conn.prepare_cached(&format!(
        "SELECT hlc, device_id, fields_json FROM change_log \
         WHERE entity = ?1 AND entity_id = ?2 ORDER BY {order}"
    ))?;
    let found = stmt.query_map([entity, id], |r| {
        let stamp = Stamp {
            hlc: stored_hlc(r.get(0)?),
            device: r.get(1)?,
        };
        Ok((stamp, r.get::<_, String>(2)?))
    })?;
    let mut changes = Vec::new();
    for change in found {
        let (stamp, fields) = change?;
        changes.push((stamp, serde_json::from_str(&fields).unwrap_or_default()));
    }
    Ok(changes)
}

/// The account of a posting says when the money moved, to a hidden account or back from one. Its leg
/// and status go along whatever their stamps: by parts it would be on no account and still
/// confirmed. Whether they do.
///
/// A hidden part may have the stamp of the change that the real account has: the account was opened
/// since, and it is taken.
fn take_move_whole<'p>(mine: &Row, theirs: &'p Row, won: &mut Vec<&'p str>) -> bool {
    if !is_hidden(theirs) && !is_hidden(mine) {
        return false;
    }
    let moved = |r: &Row| r.fields.get("account_id").and_then(|f| f.stamp.clone());
    let is_opened = is_hidden(mine) && !is_hidden(theirs) && moved(theirs).is_some();
    if is_opened && moved(theirs) == moved(mine) {
        won.push("account_id");
    }
    let is_moved = won.contains(&"account_id");
    // Nor when an older batch comes late: a hidden part has no stamp of its own there to lose to.
    if !is_moved || is_hidden(theirs) {
        won.retain(|f| !["leg", "status"].contains(f));
    }
    is_moved
}

/// A personal budget of this Mac's `member` that comes from the Mac of another one. Nothing writes
/// one for somebody else, so it is never taken (DEC-762), and the answer is the same whether this
/// Mac has one there or not.
fn is_my_budget(row: &Row, member: Viewer<'_>, sender: Viewer<'_>) -> bool {
    row.table == "budget_line"
        && member.is_some()
        && member != sender
        && text(row, "scope") == Some("personal")
        && text(row, "member_id") == member
}

/// An opening balance for an account here that its sender may not see, new or moved there. It is
/// always left out: an answer that depended on whether there is one already would tell (DEC-772),
/// and an honest Mac sends one when it hasn't heard yet that the account was hidden. That of an
/// account this Mac doesn't have comes with it, and is taken: see [`Store::next_batch`].
fn opens_hidden_account(conn: &Connection, rows: &[Row], sender: Viewer<'_>) -> Result<bool> {
    if text(&rows[0], "kind") != Some("opening_balance") {
        return Ok(false);
    }
    for id in rows.iter().filter_map(|r| text(r, "account_id")) {
        if account(conn, id)?.is_some_and(|a| !a.is_whole_for(sender)) {
            return Ok(true);
        }
    }
    Ok(false)
}

/// This Mac's row as it is compared with `theirs`. What the other Mac isn't told never loses to it,
/// and never answers for the date it came with: two answers would tell when it changed. A value
/// they were told, such as no link, loses as they were told it. So does a card's link that they
/// aren't told of, to one they give it: it is replaced, as if there had been none (DEC-793,
/// DEC-1700).
fn only_told(mine: &Row, shown: &Row, theirs: &Row, me: &str) -> Row {
    let mut told = mine.clone();
    for (name, field) in &mut told.fields {
        let Some(shown) = shown.fields.get(name).filter(|s| *s != field) else {
            continue;
        };
        let their = theirs.fields.get(name).and_then(|f| f.stamp.clone());
        let is_from_here = their.as_ref().is_some_and(|s| s.device == me);
        let is_as_told = shown.value == field.value
            || (name == "linked_account_id" && text(theirs, name).is_some());
        field.stamp = if is_as_told && !is_from_here {
            shown.stamp.clone()
        } else {
            their
        };
    }
    told
}

/// This Mac took the link that an account comes with before. A row goes whole, so the other Mac
/// repeats it with any other change, also once it was replaced here by one they aren't told of.
fn has_had_link(conn: &Connection, theirs: &Row) -> Result<bool> {
    let link = theirs.fields.get("linked_account_id");
    let Some(stamp) = link.and_then(|f| f.stamp.as_ref()) else {
        return Ok(false);
    };
    let changes = logged_changes(conn, &theirs.table, &theirs.id, "seq")?;
    let is_this = |(s, fields): &(Stamp, Map<String, Json>)| {
        s == stamp && fields.contains_key("linked_account_id")
    };
    Ok(changes.iter().any(is_this))
}

/// An account that stops being a card with `won`, while it has a link here that the other Mac isn't
/// told of: its member couldn't end it, and a refusal would say that it is there.
fn ends_hidden_link(mine: &Row, shown: &Row, theirs: &Row, won: &[&str]) -> bool {
    let has_link = |r: &Row| text(r, "linked_account_id").is_some();
    won.contains(&"kind")
        && text(theirs, "kind") != Some("credit_card")
        && has_link(mine)
        && !has_link(shown)
        && !has_link(theirs)
}

/// Of the fields of an account that `won`, those that the member who sends them may not change: what
/// its owner decides (DEC-739), and whose an account of the household becomes, for who created it
/// (DEC-766).
fn not_theirs<'p>(
    conn: &Connection,
    mine: &Row,
    theirs: &Row,
    won: &[&'p str],
    (me, member, viewer): (&str, Viewer<'_>, Viewer<'_>),
) -> Result<Vec<&'p str>> {
    let is_claim = mine.table == "account"
        && text(mine, "scope") == Some("household")
        && text(theirs, "scope") == Some("personal");
    let fields: &[&str] = if is_claim && text(mine, "created_by_member_id") != viewer {
        &CLAIM
    } else if is_of(mine, member, viewer)
        && !was_taken_here(conn, mine, theirs, me)?
        && !was_claimed_here(conn, mine, me)?
    {
        &OWNERS
    } else {
        &[]
    };
    let is_kept = |f: &&str| fields.contains(f) && mine.fields[*f].value != theirs.fields[*f].value;
    Ok(won.iter().copied().filter(is_kept).collect())
}

/// This Mac made an account of the household its member's, who had not created it (DEC-766). Only
/// bytes nobody's app writes do that, and defending it would go back and forth forever.
fn was_claimed_here(conn: &Connection, mine: &Row, me: &str) -> Result<bool> {
    if text(mine, "created_by_member_id") == text(mine, "owner_member_id") {
        return Ok(false);
    }
    let changes = logged_changes(conn, "account", &mine.id, BY_DATE)?;
    let claim = changes.iter().rev().find(|(_, fields)| {
        let scope = fields.get("scope");
        scope.is_some_and(|c| c["old"] == "household" && c["new"] == "personal")
    });
    Ok(claim.is_some_and(|(stamp, _)| stamp.device == me))
}

/// The Mac that has an account the other may not see is the one that changes the money of its
/// entries: the amount, the account, the split and their deletion (DEC-706 Q8), also when the other
/// changed it before the account was hidden: that date could be made up (DEC-765, DEC-770). A payment
/// between the two, or a transfer between their private accounts, can be deleted from either
/// (DEC-768). The rest is left out: the sender gets the same answer.
///
/// Whether something was left out.
fn keep_money(
    conn: &Connection,
    payload: &Payload,
    rows: &[Row],
    group: &mut [Change<'_>],
    (member, viewer): (Viewer<'_>, Viewer<'_>),
) -> Result<bool> {
    let Some(table) = Table::named(&rows[0].table).filter(|t| t.place == Place::Entry) else {
        return Ok(false);
    };
    let Some(entry) = read(conn, table, &rows[0].id)? else {
        return Ok(false);
    };
    let parts = parts(conn, &entry)?;
    let mut is_hidden_there = false;
    for part in parts.iter().filter(|p| is_leg_of(&entry, p)) {
        if let Some(id) = text(part, "account_id") {
            is_hidden_there |= account(conn, id)?.is_some_and(|a| !a.is_whole_for(viewer));
        }
    }
    // Money leaves an account for a hidden one of the other member's, never one of this member's.
    let mut takes_mine = false;
    for c in group.iter() {
        let from = c.mine.as_ref().and_then(|m| text(m, "account_id"));
        if let Some(id) = from.filter(|_| is_hidden(c.theirs) && c.won.contains(&"account_id")) {
            takes_mine |= account(conn, id)?.is_some_and(|a| a.belongs_to(member));
        }
    }
    if !is_hidden_there && !takes_mine {
        return Ok(false);
    }
    let is_eithers = text(&entry, "kind") == Some("settlement")
        || is_between_private(conn, &entry, &parts, (member, viewer))?;
    let is_free = |c: &Change<'_>, field: &str| {
        let is_words = c.table.descriptive.contains(&field);
        let is_confirmed = c.table.name == "posting" && field == "status";
        let is_open = c.mine.is_some() && !c.is_hidden_there() && (is_words || is_confirmed);
        is_open || (is_eithers && c.mine.is_some() && field == "deleted" && is_dead(c.theirs))
    };
    let is_taken = |c: &Change<'_>| c.won.iter().all(|f| is_free(c, f));
    if !takes_mine && group.iter().all(is_taken) {
        return Ok(false);
    }
    let is_retyped = is_retyped(conn, payload, &parts, rows)?;
    for c in group {
        let is_moved = ["leg", "account_id"].iter().any(|f| c.won.contains(f));
        let won = std::mem::take(&mut c.won);
        // A posting changes its leg, account and category together, and its sign with its type. One
        // that stays where it is takes its words though its amount is left out, now or before.
        if c.table.name != "posting" || !(is_moved || is_retyped) {
            c.won = won.into_iter().filter(|f| is_free(c, f)).collect();
        }
    }
    tracing::warn!("only the Mac with the account changes its money");
    Ok(true)
}

/// A posting that counts: of a deleted entry, those it was deleted with.
fn is_leg_of(entry: &Row, part: &Row) -> bool {
    part.table == "posting" && (is_dead(entry) || !is_dead(part))
}

/// A transfer from the private account of one member to the other's (DEC-768). Until part 2 this Mac
/// may still have the other's as it was before it was hidden, so it doesn't ask. A friend's reimbursement looks the same on the Mac that has only its hidden part, but
/// closes a share.
fn is_between_private(
    conn: &Connection,
    entry: &Row,
    parts: &[Row],
    (member, viewer): (Viewer<'_>, Viewer<'_>),
) -> Result<bool> {
    let (mut has_mine, mut has_theirs) = (false, false);
    for leg in parts.iter().filter(|p| is_leg_of(entry, p)) {
        match (text(leg, "leg"), text(leg, "account_id")) {
            (Some("category"), _) => return Ok(false),
            (Some("hidden"), _) => has_theirs = true,
            (_, Some(id)) => {
                let Some(a) = account(conn, id)?.filter(|a| !a.is_receivable) else {
                    continue;
                };
                has_mine |= a.belongs_to(member) && !a.is_whole_for(viewer);
                has_theirs |= a.belongs_to(viewer);
            }
            _ => {}
        }
    }
    let closes_a_share = || -> Result<bool> {
        Ok(conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM entry_share WHERE settled_entry_id = ?1)",
            )?
            .query_row([&entry.id], |r| r.get(0))?)
    };
    Ok(has_mine && has_theirs && !closes_a_share()?)
}

/// An entry that names the plan of another one of this Mac. Each purchase has its own, and with it
/// would come its installments.
fn names_anothers_plan(conn: &Connection, root: &Row) -> Result<bool> {
    let Some(plan) = text(root, "installment_plan_id") else {
        return Ok(false);
    };
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM journal_entry \
             WHERE installment_plan_id = ?1 AND id <> ?2)",
        )?
        .query_row([plan, &root.id], |r| r.get(0))?)
}

/// Whether [`Store::has_joined`] was so at `millis`. A Mac whose join was cancelled by then is none.
fn had_joined(conn: &Connection, member: &str, millis: i64) -> Result<bool> {
    Ok(conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM device d WHERE d.member_id = ?1 AND d.is_local = 0 \
         AND unixepoch(d.paired_at) * 1000 <= ?3 \
         AND (d.revoked_at IS NULL OR unixepoch(d.revoked_at) * 1000 > ?3 OR EXISTS \
             (SELECT 1 FROM local_setting s WHERE s.key = ?2 || d.id)))",
        params![member, JOINED, millis],
        |r| r.get(0),
    )?)
}

/// This Mac's own change made the account its member's, taking it from the member who claims it
/// back in `theirs`, when their Mac had already joined. Only bytes nobody's app writes do that, and
/// defending it would go back and forth forever.
fn was_taken_here(conn: &Connection, mine: &Row, theirs: &Row, me: &str) -> Result<bool> {
    let Some(claimant) = text(theirs, "owner_member_id") else {
        return Ok(false);
    };
    let member = text(mine, "owner_member_id");
    // The last owner before this one, perhaps by way of the household.
    let mut last = None;
    for (stamp, fields) in logged_changes(conn, "account", &mine.id, BY_DATE)?
        .into_iter()
        .rev()
    {
        let Some(change) = fields.get("owner_member_id") else {
            continue;
        };
        let (old, new) = (change["old"].as_str(), change["new"].as_str());
        if old == new {
            continue;
        }
        if stamp.device != me {
            return Ok(false);
        }
        if old.is_some() && old != member {
            last = Some((stamp, old == Some(claimant)));
            break;
        }
    }
    let Some((stamp, true)) = last else {
        return Ok(false);
    };
    let millis = i64::try_from(stamp.hlc.millis()).unwrap_or(i64::MAX);
    had_joined(conn, claimant, millis)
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
    let entries = Table::named("journal_entry").ok_or_else(|| stopped("no table of entries"))?;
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
            let table = Table::of(r)?;
            Ok((table, r.id.as_str()))
        })
        .collect()
}

fn touches(group: &Group, changed: &HashSet<(&str, &str)>) -> bool {
    let is_changed = |r: &Row| changed.contains(&(r.table.as_str(), r.id.as_str()));
    group.rows.iter().any(is_changed)
}

/// What changed is something this Mac's `member` may see and brings no amount over the limit, the
/// categories still form a tree and none was merged into itself by way of others, and no account has
/// two opening balances.
///
/// The limit is judged here and nowhere else, before any balance is looked at: near the edge of one,
/// the answer would tell how much a hidden account has.
fn check_result(
    conn: &Connection,
    payload: &Payload,
    (changes, changed): (&[Change<'_>], &HashSet<(&str, &str)>),
    member: Viewer<'_>,
) -> SyncResult<()> {
    for (table, id) in changed_roots(payload, changed)? {
        // A Mac that is joining doesn't know yet whose it is, but nothing deletes these.
        if matches!(
            table.name,
            "household" | "member" | "account" | "external_participant"
        ) && read(conn, table, id)?.is_some_and(|r| is_dead(&r))
        {
            return Err(broken("a deletion of what nothing deletes"));
        }
        // What names a friend may come in a later batch.
        if table.name == "external_participant" {
            continue;
        }
        let rows = if member.is_some() {
            visible_rows(conn, table, id, member)?
                .ok_or_else(|| broken("something this member may not see"))?
        } else {
            whole(conn, table, id)?
        };
        if is_over_limit(&rows) && brings_amount(changes, &rows) {
            return Err(broken("an amount over the limit"));
        }
    }
    // An account that isn't sent is never named, and the rest goes before what names it.
    let is_changed = |r: &&Row| changed.contains(&(r.table.as_str(), r.id.as_str()));
    for group in &payload.groups {
        for row in group.rows.iter().filter(is_changed) {
            for (column, table) in NAMED {
                if let Some(id) = text(row, column)
                    && !exists(conn, table, id)?
                {
                    return Err(broken("a row that names another that is nowhere"));
                }
            }
        }
    }
    if changed.iter().any(|(table, _)| *table == "category")
        && (has_category_loop(conn, "parent_id")? || has_category_loop(conn, "merged_into_id")?)
    {
        return Err(stopped("a loop of categories"));
    }
    let is_opening = |g: &Group| text(&g.rows[0], "kind") == Some("opening_balance");
    if payload
        .groups
        .iter()
        .any(|g| is_opening(g) && touches(g, changed))
        && has_two_openings(conn)?
    {
        return Err(stopped("two opening balances of an account"));
    }
    Ok(())
}

/// Of an entry or a budget line, the merge changed an amount, where it is or whether it counts. One
/// from before the limit that was here as it is stays: the other Mac was never told of it, and may
/// change its words or its category.
fn brings_amount(changes: &[Change<'_>], rows: &[Row]) -> bool {
    let counts = ["amount_minor", "account_id", "deleted"];
    changes.iter().any(|c| {
        let is_of_these = rows
            .iter()
            .any(|r| r.table == c.table.name && r.id == c.theirs.id);
        is_of_these && (c.mine.is_none() || counts.iter().any(|f| c.won.contains(f)))
    })
}

/// Asked of every card before the one here is read: it says nothing of what this Mac has.
fn links_itself(row: &Row) -> bool {
    row.table == "account" && text(row, "linked_account_id") == Some(row.id.as_str())
}

/// The account that a card comes linked to is one its sender may see, or comes with it. Any other
/// link is left out and the rest of the card is taken, whether the account is here or not: two
/// answers would tell (F136).
fn may_link(conn: &Connection, payload: &Payload, card: &Row, sender: Viewer<'_>) -> Result<bool> {
    let Some(link) = text(card, "linked_account_id") else {
        return Ok(true);
    };
    if let Some(account) = account(conn, link)? {
        return Ok(account.is_whole_for(sender));
    }
    let mut coming = payload.catalogue.iter();
    Ok(coming.any(|r| r.table == "account" && r.id == link))
}

/// Columns of a group that name a row of another table.
const NAMED: [(&str, &str); 5] = [
    ("account_id", "account"),
    ("category_id", "category"),
    ("member_id", "member"),
    ("payer_member_id", "member"),
    ("participant_id", "external_participant"),
];

fn exists(conn: &Connection, table: &str, id: &str) -> Result<bool> {
    let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)");
    Ok(conn.prepare_cached(&sql)?.query_row([id], |r| r.get(0))?)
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
/// two Macs' changes together break, or a name or key both use, is a case not merged yet. It is told
/// from what the sender may see of this Mac's row: two answers would tell the rest.
fn refusal(e: rusqlite::Error, c: &Change<'_>) -> SyncError {
    let is_check = matches!(&e, rusqlite::Error::SqliteFailure(f, _)
        if f.code == ErrorCode::ConstraintViolation
            && f.extended_code.get() == ffi::SQLITE_CONSTRAINT_CHECK);
    let is_as_sent = c.shown.as_ref().is_none_or(|shown| {
        c.theirs.fields.iter().all(|(name, theirs)| {
            c.won.contains(&name.as_str())
                || shown
                    .fields
                    .get(name)
                    .is_some_and(|s| s.value == theirs.value)
        })
    });
    if is_check && is_as_sent {
        broken("a check of the schema")
    } else {
        StoreError::from(e).into()
    }
}
