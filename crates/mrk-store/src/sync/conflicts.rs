//! Entries changed on both Macs (docs/05, ADR-0024): their merge, the conflict that keeps the
//! version that lost, and its answer. Which version holds is [`mrk_sync::entry::merge`]'s to say.

use mrk_sync::entry::{
    Copy, EntryMerge, EntryVersion, Holder, Lost, VersionPart, last_change, merge,
};

use super::*;
use crate::{EntryShareRow, PostingRow};

const CONFLICT: &str = "sync_conflict";
const MONEY: &str = "entry_money";
const TO_DELETE: &str = "edit_vs_delete";

/// An open conflict of an entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EntryConflictRow {
    pub id: String,
    pub entry_id: String,
    /// One of the two versions is a deletion.
    pub is_to_delete: bool,
    pub lost: EntryVersion,
    pub lost_change: Stamp,
}

/// An entry of a batch beside this Mac's copy of it, as they were before the batch.
pub(super) struct Meeting<'p> {
    entry: &'p str,
    theirs: Vec<Row>,
    their_seen: &'p Position,
    mine: Vec<Row>,
    my_seen: Position,
    is_retyped: bool,
    /// The changes that answered a conflict of this entry, on either Mac.
    answers: Vec<Stamp>,
    was_open: Option<String>,
}

/// The fields a batch gives an entry's rows here, and the rows of this Mac that go.
pub(super) struct Taken {
    /// Each by its place in the group.
    pub won: Vec<(String, String, Vec<String>)>,
    pub removed: Vec<(String, String)>,
    holder: Holder,
    lost: Option<Lost>,
}

impl<'p> Meeting<'p> {
    pub(super) fn of(
        conn: &Connection,
        payload: &'p Payload,
        group: &'p Group,
    ) -> Result<Option<Self>> {
        let Some(entry) = group.rows.first().filter(|r| r.table == "journal_entry") else {
            return Ok(None);
        };
        let (their_conflicts, theirs) = split(group.rows.clone());
        let table = Table::named("journal_entry").ok_or(StoreError::NoLocalDevice)?;
        let mut mine = shared_rows(conn, table, &entry.id)?.unwrap_or_default();
        let my_seen = seen(conn, &mine)?;
        // A part that this Mac wouldn't send is still the same part.
        for row in &theirs {
            let is_here = mine.iter().any(|m| m.table == row.table && m.id == row.id);
            if let Some(table) = Table::named(&row.table).filter(|_| !is_here) {
                mine.extend(read(conn, table, &row.id)?);
            }
        }
        let (_, mine) = split(mine);
        let mut conflicts = conflicts_of(conn, &entry.id)?;
        let was_open = open_one(&conflicts, &mine).map(|c| c.id.clone());
        conflicts.extend(their_conflicts);
        Ok(Some(Self {
            entry: &entry.id,
            is_retyped: is_retyped(conn, payload, &mine, &theirs)?,
            theirs,
            their_seen: &group.seen,
            my_seen,
            mine,
            answers: conflicts
                .iter()
                .filter_map(|c| change(c, "answered"))
                .collect(),
            was_open,
        }))
    }

    pub(super) fn mine(&self, table: &str, id: &str) -> Option<&Row> {
        self.mine.iter().find(|m| m.table == table && m.id == id)
    }

    /// What this batch changes in the entry. A change of this Mac (`me`) that its log lacks means
    /// that its database was put back; one that it has may come from any copy, also after it lost
    /// here.
    pub(super) fn merge(&self, conn: &Connection, me: &str, now_ms: u64) -> SyncResult<Taken> {
        let mut logged = conn
            .prepare_cached(
                "SELECT EXISTS (SELECT 1 FROM change_log \
                 WHERE device_id = ?1 AND hlc = ?2 AND entity = ?3 AND entity_id = ?4)",
            )
            .map_err(StoreError::from)?;
        for row in &self.theirs {
            let mine = self.mine(&row.table, &row.id);
            for (name, field) in &row.fields {
                let Some(stamp) = &field.stamp else { continue };
                check_ahead(stamp, now_ms)?;
                let my = mine.and_then(|m| m.fields.get(name)?.stamp.as_ref());
                if stamp.device == me && my != Some(stamp) {
                    let change = params![me, column_hlc(stamp.hlc), row.table, row.id];
                    let is_logged: bool = logged
                        .query_row(change, |r| r.get(0))
                        .map_err(StoreError::from)?;
                    if !is_logged {
                        return Err(SyncError::IdentityReset);
                    }
                }
            }
        }
        let theirs = Copy {
            rows: &self.theirs,
            seen: self.their_seen,
        };
        let mine = Copy {
            rows: &self.mine,
            seen: &self.my_seen,
        };
        let EntryMerge {
            holder,
            won,
            removed,
            lost,
            // Only a copy with hidden parts is held.
            is_held: _,
        } = merge(mine, theirs, self.is_retyped, &self.answers);
        let name = |r: &Row| (r.table.clone(), r.id.clone());
        Ok(Taken {
            won: won
                .into_iter()
                .map(|(row, fields)| {
                    let (table, id) = name(row);
                    (table, id, fields.into_iter().map(str::to_owned).collect())
                })
                .collect(),
            removed: removed.into_iter().map(name).collect(),
            holder,
            lost,
        })
    }
}

impl Write<'_> {
    /// Once the entry is merged: notes what this Mac has now known of it, and raises the conflict
    /// of a version that the holder's Mac didn't know. Answers whether it left one open that
    /// wasn't.
    pub(super) fn settle(&self, met: &Meeting<'_>, taken: &Taken) -> SyncResult<bool> {
        let conn: &Connection = self.tx();
        self.note_seen(met)?;
        if taken.lost.is_none() && conflicts_of(conn, met.entry)?.is_empty() {
            return Ok(false);
        }

        let rows = entry_rows(conn, met.entry)?;
        let conflicts = conflicts_of(conn, met.entry)?;
        let (their, my) = (Holder::Theirs, Holder::Mine);
        if taken.holder != Holder::Both {
            let won_seen = if taken.holder == their {
                met.their_seen
            } else {
                &met.my_seen
            };
            let found = taken.lost.as_ref().map(|lost| {
                let of = if lost.holder == my {
                    &met.mine
                } else {
                    &met.theirs
                };
                (lost.change.clone(), EntryVersion::of(of))
            });
            // One found before, that the Mac of the version in force hadn't heard of either.
            let in_force = EntryVersion::of(&rows).ok_or(SyncError::Malformed)?;
            let unheard = conflicts.iter().filter_map(|c| {
                let change = change(c, "lost").filter(|s| !won_seen.holds(s))?;
                let lost = lost_version(c)?;
                (!lost.has_same_money(&in_force, false)).then_some((change, Some(lost)))
            });
            let last = found
                .into_iter()
                .chain(unheard)
                .max_by(|a, b| a.0.cmp(&b.0));
            if let Some((change, version)) = last {
                let version = version.ok_or(SyncError::Malformed)?;
                self.raise(met.entry, &rows, &conflicts, &change, version)?;
            }
        }
        let now_open = open_one(&conflicts_of(conn, met.entry)?, &rows).map(|c| c.id.clone());
        Ok(now_open.is_some() && now_open != met.was_open)
    }

    fn raise(
        &self,
        entry: &str,
        rows: &[Row],
        conflicts: &[Row],
        change: &Stamp,
        mut version: EntryVersion,
    ) -> SyncResult<()> {
        let id = conflict_id(entry, change).ok_or(SyncError::Malformed)?;
        let earlier = conflicts.iter().find(|c| c.id == id);
        if earlier.is_some_and(|c| is_open(c, rows)) {
            return Ok(());
        }
        let against = last_change(rows).ok_or(SyncError::Storage)?;
        let kind = if version.is_deleted || rows.first().is_some_and(is_dead) {
            TO_DELETE
        } else {
            MONEY
        };
        version.parts.sort();
        version.shares.sort();
        let lost = serde_json::to_string(&version).map_err(|_| SyncError::Storage)?;
        let (lost_hlc, against_hlc) = (column_hlc(change.hlc), column_hlc(against.hlc));
        if earlier.is_some() {
            self.update(
                CONFLICT,
                &id,
                Visibility::Household,
                &[
                    ("kind", &kind),
                    ("against_hlc", &against_hlc),
                    ("against_device", &against.device),
                ],
            )?;
        } else {
            self.insert(
                CONFLICT,
                &id,
                Visibility::Household,
                &[
                    ("id", &id),
                    ("kind", &kind),
                    ("entry_id", &entry),
                    ("lost_json", &lost),
                    ("lost_hlc", &lost_hlc),
                    ("lost_device", &change.device),
                    ("against_hlc", &against_hlc),
                    ("against_device", &against.device),
                ],
            )?;
        }
        tracing::info!(entry, kind, "an entry changed on both Macs has a conflict");
        Ok(())
    }

    /// What this Mac knew before, what the other one knew, and what came: what its log doesn't tell
    /// of the rows as they are now.
    fn note_seen(&self, met: &Meeting<'_>) -> Result<()> {
        let mut seen = Position::default();
        for stamp in met.theirs.iter().flat_map(Row::stamps) {
            seen.raise(&stamp.device, stamp.hlc);
        }
        if met.mine.is_empty() && seen.covers(met.their_seen) {
            // All of it is in the log from now on.
            return Ok(());
        }
        for (device, hlc) in met.their_seen.iter().chain(met.my_seen.iter()) {
            seen.raise(device, hlc);
        }
        let table = Table::named("journal_entry").ok_or(StoreError::NoLocalDevice)?;
        let rows = shared_rows(self.tx(), table, met.entry)?.unwrap_or_default();
        let told = super::seen(self.tx(), &rows)?;
        let mut stmt = self.tx().prepare_cached(
            "INSERT INTO entry_seen (entry_id, device_id, hlc) VALUES (?1, ?2, ?3) \
             ON CONFLICT (entry_id, device_id) DO UPDATE SET hlc = excluded.hlc \
             WHERE excluded.hlc > entry_seen.hlc",
        )?;
        for (device, hlc) in seen.iter() {
            let last = Stamp {
                hlc,
                device: device.to_owned(),
            };
            if !told.holds(&last) {
                stmt.execute(params![met.entry, device, column_hlc(hlc)])?;
            }
        }
        Ok(())
    }

    /// Removes a part of a version that lost, which the other Mac never had: with its clocks, so
    /// that both hold the same rows.
    pub(super) fn remove_part(&self, table: &str, id: &str) -> Result<()> {
        self.tx()
            .prepare_cached(&format!("DELETE FROM {table} WHERE id = ?1"))?
            .execute([id])?;
        self.tx()
            .prepare_cached("DELETE FROM field_clock WHERE entity = ?1 AND entity_id = ?2")?
            .execute([table, id])?;
        Ok(())
    }

    /// Answers a conflict with the version in force: the same values, as a new change.
    pub fn keep_version(&self, conflict: &EntryConflictRow) -> Result<()> {
        let entry = &conflict.entry_id;
        let rows = entry_rows(self.tx(), entry)?;
        let vis = Visibility::Household;
        let died = |r: &Row| r.fields.get("deleted").and_then(|f| f.stamp.clone());
        if rows.first().is_some_and(is_dead) {
            // The entry before its postings, as the app deletes one: `shared_rows` reads that order.
            // A posting that was gone before stays before.
            self.restamp("journal_entry", entry, vis, "deleted")?;
            for p in rows.iter().filter(|r| r.table == "posting" && is_dead(r)) {
                if died(p) > died(&rows[0]) {
                    self.restamp("posting", &p.id, vis, "deleted")?;
                }
            }
        } else {
            // Against a deletion it has to be a later restore, not only later money.
            let field = if conflict.lost.is_deleted {
                "deleted"
            } else {
                "kind"
            };
            self.restamp("journal_entry", entry, vis, field)?;
        }
        self.mark_answered(conflict)
    }

    /// Answers a conflict with the version that lost, unless that is a deletion: the app deletes the
    /// entry and then calls [`Self::mark_answered`]. The caller checks that the entry is still one
    /// that the app would write.
    pub fn use_version(&self, conflict: &EntryConflictRow) -> Result<()> {
        let conn: &Connection = self.tx();
        let (entry, lost) = (&conflict.entry_id, &conflict.lost);
        let rows = entry_rows(conn, entry)?;
        let vis = Visibility::Household;
        self.update(
            "journal_entry",
            entry,
            vis,
            &[
                ("kind", &lost.kind),
                ("payer_member_id", &lost.payer_member_id),
                ("attributed_member_id", &lost.attributed_member_id),
                ("deleted", &false),
            ],
        )?;
        let is_retyped = lost.parts.iter().try_fold(false, |found, p| {
            let here = rows.iter().find(|r| r.id == p.id);
            let category = here.and_then(|r| text(r, "category_id"));
            Ok::<_, StoreError>(
                found
                    || category_kind(conn, category)?
                        != category_kind(conn, p.category_id.as_deref())?,
            )
        })?;
        for p in &lost.parts {
            self.write_part(entry, p, rows.iter().find(|r| r.id == p.id), is_retyped)?;
        }
        let is_live = |r: &&Row| !is_dead(r);
        let is_of_lost = |r: &&Row| lost.parts.iter().any(|p| p.id == r.id);
        let postings = rows.iter().filter(|r| r.table == "posting");
        for p in postings.filter(is_live).filter(|r| !is_of_lost(r)) {
            self.update("posting", &p.id, vis, &[("deleted", &true)])?;
        }
        let mut missing = lost.shares.clone();
        for s in self.store().shares_of_entry(entry)? {
            let is_same = missing.iter().position(|m| {
                Some(&m.member_id) == s.member_id.as_ref()
                    && m.amount_minor == s.amount_minor
                    && m.currency_code == s.currency_code
            });
            match is_same {
                Some(at) => drop(missing.swap_remove(at)),
                None => self.delete_share(&s.id, vis)?,
            }
        }
        for m in missing {
            let share = EntryShareRow {
                id: uuid::Uuid::now_v7().to_string(),
                entry_id: entry.clone(),
                member_id: Some(m.member_id),
                participant_id: None,
                amount_minor: m.amount_minor,
                currency_code: m.currency_code,
                settled_entry_id: None,
            };
            self.insert_share(&share, vis)?;
        }
        self.mark_answered(conflict)
    }

    /// The category and the status of a part that is here are not of the money, unless the type
    /// changes.
    fn write_part(
        &self,
        entry: &str,
        p: &VersionPart,
        here: Option<&Row>,
        is_retyped: bool,
    ) -> Result<()> {
        let vis = Visibility::Household;
        let Some(here) = here else {
            let posting = PostingRow {
                id: p.id.clone(),
                entry_id: entry.to_owned(),
                leg: p.leg.clone(),
                account_id: p.account_id.clone(),
                category_id: p.category_id.clone(),
                amount_minor: p.amount_minor,
                currency_code: p.currency_code.clone(),
                status: p.status.clone(),
                deleted: false,
            };
            return self.insert_posting(&posting, vis);
        };
        let of = |mine: &str, lost: &Option<String>| {
            if is_retyped {
                lost.clone()
            } else {
                text(here, mine).map(str::to_owned)
            }
        };
        self.update(
            "posting",
            &p.id,
            vis,
            &[
                ("leg", &p.leg),
                ("account_id", &p.account_id),
                ("category_id", &of("category_id", &p.category_id)),
                ("amount_minor", &p.amount_minor),
                ("currency_code", &p.currency_code),
                ("status", &of("status", &p.status)),
                ("deleted", &false),
            ],
        )
    }

    /// Says which change answered it: when a later answer of the other Mac wins, this one is no
    /// new conflict.
    pub fn mark_answered(&self, conflict: &EntryConflictRow) -> Result<()> {
        let rows = entry_rows(self.tx(), &conflict.entry_id)?;
        let Some(last) = last_change(&rows) else {
            return Ok(());
        };
        self.update(
            CONFLICT,
            &conflict.id,
            Visibility::Household,
            &[
                ("answered_hlc", &column_hlc(last.hlc)),
                ("answered_device", &last.device),
            ],
        )
    }
}

impl Store {
    /// The open conflicts of entries, one per entry at most, oldest first.
    pub fn open_entry_conflicts(&self) -> Result<Vec<EntryConflictRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT DISTINCT entry_id FROM sync_conflict \
             WHERE entry_id IS NOT NULL AND deleted = 0 AND kind IN ('entry_money','edit_vs_delete')",
        )?;
        let entries: Vec<String> = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        let mut open = Vec::new();
        for entry in entries {
            let conflicts = conflicts_of(&self.conn, &entry)?;
            let rows = entry_rows(&self.conn, &entry)?;
            let Some(c) = open_one(&conflicts, &rows) else {
                continue;
            };
            if let (Some(lost), Some(lost_change)) = (lost_version(c), change(c, "lost")) {
                open.push(EntryConflictRow {
                    id: c.id.clone(),
                    entry_id: entry,
                    is_to_delete: text(c, "kind") == Some(TO_DELETE),
                    lost,
                    lost_change,
                });
            }
        }
        open.sort_by(|a, b| (&a.lost_change, &a.id).cmp(&(&b.lost_change, &b.id)));
        Ok(open)
    }
}

/// The conflicts in these rows, and the rest.
fn split(rows: Vec<Row>) -> (Vec<Row>, Vec<Row>) {
    rows.into_iter().partition(|r| r.table == CONFLICT)
}

fn conflicts_of(conn: &Connection, entry: &str) -> Result<Vec<Row>> {
    let table = Table::named(CONFLICT).ok_or(StoreError::NoLocalDevice)?;
    let mut stmt =
        conn.prepare_cached("SELECT id FROM sync_conflict WHERE entry_id = ?1 ORDER BY id")?;
    let ids: Vec<String> = stmt
        .query_map([entry], |r| r.get(0))?
        .collect::<std::result::Result<_, _>>()?;
    let mut rows = Vec::new();
    for id in ids {
        rows.extend(read(conn, table, &id)?);
    }
    Ok(rows)
}

/// The entry and its parts here, without its conflicts. A dead part that isn't sent is left out: the
/// other Mac doesn't know when it died.
fn entry_rows(conn: &Connection, entry: &str) -> Result<Vec<Row>> {
    let table = Table::named("journal_entry").ok_or(StoreError::NoLocalDevice)?;
    let mut rows: Vec<Row> = read(conn, table, entry)?.into_iter().collect();
    for part in split(parts(conn, entry)?).1 {
        if !is_dead(&part) || is_shared(conn, &part)? {
            rows.push(part);
        }
    }
    Ok(rows)
}

/// The change that a pair of columns names.
fn change(conflict: &Row, what: &str) -> Option<Stamp> {
    match &conflict.fields.get(&format!("{what}_hlc"))?.value {
        Value::Int(hlc) => Some(Stamp {
            hlc: stored_hlc(*hlc),
            device: text(conflict, &format!("{what}_device"))?.to_owned(),
        }),
        _ => None,
    }
}

fn lost_version(conflict: &Row) -> Option<EntryVersion> {
    serde_json::from_str(text(conflict, "lost_json")?).ok()
}

/// It was raised after the last change of the version in force, and that change isn't its answer.
fn is_open(conflict: &Row, rows: &[Row]) -> bool {
    let raised = conflict.fields.get("against_hlc");
    let raised = raised.and_then(|f| f.stamp.as_ref());
    let last = last_change(rows);
    !is_dead(conflict) && last < raised && last != change(conflict, "answered").as_ref()
}

/// The open conflict of an entry: of several, the one with the last version that lost.
fn open_one<'c>(conflicts: &'c [Row], rows: &[Row]) -> Option<&'c Row> {
    let open = conflicts.iter().filter(|c| is_open(c, rows));
    open.max_by_key(|c| (change(c, "lost"), &c.id))
}

/// The same on every Mac that finds it.
fn conflict_id(entry: &str, lost: &Stamp) -> Option<String> {
    let entry = uuid::Uuid::parse_str(entry).ok()?;
    let change = format!("{}:{}", lost.hlc.as_u64(), lost.device);
    Some(uuid::Uuid::new_v5(&entry, change.as_bytes()).to_string())
}

/// Whether the other Mac may have a conflict: it sees every account of the version that lost.
pub(super) fn is_conflict_shared(conn: &Connection, conflict: &Row) -> Result<bool> {
    let Some(lost) = lost_version(conflict) else {
        // A kind that keeps no version names no account.
        return Ok(text(conflict, "lost_json").is_none());
    };
    for account in lost.parts.iter().filter_map(|p| p.account_id.as_deref()) {
        if !is_account_shared(conn, account)? {
            return Ok(false);
        }
    }
    Ok(true)
}

/// A conflict that came is one that some Mac could have raised: its version can be read, adds up,
/// and names things that are here and parts of its own entry.
pub(super) fn check_conflict(conn: &Connection, conflict: &Row) -> SyncResult<()> {
    let entry = text(conflict, "entry_id").ok_or(SyncError::Malformed)?;
    let kind = text(conflict, "kind").ok_or(SyncError::Malformed)?;
    let lost = lost_version(conflict).ok_or(SyncError::Malformed)?;
    let id = change(conflict, "lost").and_then(|c| conflict_id(entry, &c));
    if ![MONEY, TO_DELETE].contains(&kind) || id.as_ref() != Some(&conflict.id) {
        return Err(SyncError::Malformed);
    }
    let mut sums: BTreeMap<&str, i128> = BTreeMap::new();
    for p in &lost.parts {
        *sums.entry(&p.currency_code).or_default() += i128::from(p.amount_minor);
    }
    let mut is_known =
        lost.parts.is_empty() == lost.is_deleted && sums.values().all(|sum| *sum == 0);
    let mut has = |table: &str, id: &Option<String>| -> Result<()> {
        if let Some(id) = id {
            let sql = format!("SELECT EXISTS (SELECT 1 FROM {table} WHERE id = ?1)");
            is_known &= conn
                .prepare_cached(&sql)?
                .query_row([id], |r| r.get::<_, bool>(0))?;
        }
        Ok(())
    };
    for p in &lost.parts {
        has("account", &p.account_id)?;
        has("category", &p.category_id)?;
    }
    has("member", &lost.payer_member_id)?;
    has("member", &lost.attributed_member_id)?;
    for s in &lost.shares {
        has("member", &Some(s.member_id.clone()))?;
    }
    for p in &lost.parts {
        let of: Option<String> = conn
            .prepare_cached("SELECT entry_id FROM posting WHERE id = ?1")
            .and_then(|mut s| s.query_row([&p.id], |r| r.get(0)).optional())
            .map_err(StoreError::from)?;
        is_known &= of.is_none_or(|of| of == entry);
    }
    if is_known {
        Ok(())
    } else {
        Err(SyncError::Malformed)
    }
}
