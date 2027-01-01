//! Entries changed on both Macs (docs/05, ADR-0024): their merge, the conflict that keeps the
//! version that lost, and its answer. Which version holds is [`mrk_sync::entry::merge`]'s to say.

use mrk_sync::entry::{
    Copy, EntryMerge, EntryVersion, Filled, Holder, Lost, Owner, VersionPart, fill, is_apart,
    last_change, merge_filled, money_changes,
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
    /// Who made the version in force, and when.
    pub in_force_change: Stamp,
}

/// An entry of a batch beside this Mac's copy of it, as they were before the batch.
pub(super) struct Meeting<'p> {
    entry: &'p str,
    /// `None` when a hidden part is in another currency than here, or the money has a change that
    /// this Mac never made: nothing of it is taken.
    theirs: Option<Filled>,
    their_seen: &'p Position,
    mine: Vec<Row>,
    /// `mine` as the other Mac's member may see it.
    told: Vec<Row>,
    my_seen: Position,
    owner: Owner,
    viewer: Option<String>,
    is_retyped: bool,
    /// The changes that answered a conflict of this entry, on either Mac.
    answers: Vec<Stamp>,
    /// The conflicts that this Mac had.
    had: Vec<Row>,
}

/// The fields a batch gives an entry's rows here, and the rows of this Mac that go.
pub(super) struct Taken {
    /// Each by its table and id.
    pub won: Vec<((String, String), Vec<String>)>,
    pub removed: Vec<(String, String)>,
    /// This Mac's money holds although theirs is later.
    pub is_held: bool,
    holder: Holder,
    lost: Option<Lost>,
}

impl<'p> Meeting<'p> {
    pub(super) fn of(
        conn: &Connection,
        payload: &'p Payload,
        group: &'p Group,
        me: &str,
        (member, viewer): (Viewer<'_>, Viewer<'_>),
    ) -> Result<Option<Self>> {
        let Some(entry) = group.rows.first().filter(|r| r.table == "journal_entry") else {
            return Ok(None);
        };
        let table = Table::named("journal_entry").ok_or(StoreError::NoLocalDevice)?;
        let (their_conflicts, theirs) = split(group.rows.clone());
        let mut mine: Vec<Row> = read(conn, table, &entry.id)?.into_iter().collect();
        if let Some(here) = mine.first() {
            let parts = parts(conn, here)?;
            mine.extend(parts);
        }
        let (had, mine) = split(mine);
        let told = shared_rows(conn, table, &entry.id, viewer)?.unwrap_or_default();
        let my_seen = seen(conn, &told)?;
        let (_, told) = split(told);

        let mut own = Vec::new();
        let mut owner = Owner::default();
        if let Some((here, parts)) = mine.split_first() {
            for part in parts.iter().filter(|p| is_leg_of(here, p)) {
                let account = text(part, "account_id").map(|id| account(conn, id));
                let Some(account) = account.transpose()?.flatten() else {
                    continue;
                };
                owner.is_hidden |= !account.is_whole_for(viewer);
                if account.belongs_to(member) {
                    own.push(part.id.as_str());
                }
            }
            owner.is_eithers = text(here, "kind") == Some("settlement")
                || is_between_private(conn, here, parts, (member, viewer))?;
        }
        let is_retyped = is_retyped(conn, payload, &mine, &theirs)?;
        // Who pays owns the account (DEC-203): what is hidden in an expense that the other member
        // paid is theirs, and not the account of this one that it was moved to here.
        let paid = theirs
            .first()
            .filter(|e| text(e, "kind") != Some("settlement"));
        let is_theirs = viewer.is_some() && paid.and_then(|e| text(e, "payer_member_id")) == viewer;
        let theirs = if is_theirs && !own.is_empty() {
            let mut others = mine.clone();
            others.retain(|r| !own.contains(&r.id.as_str()));
            fill(&theirs, &others, &[])
        } else {
            fill(&theirs, &mine, &own)
        };
        let theirs = match theirs {
            Some(theirs) => without_made_up(conn, me, theirs, &mine, is_retyped)?,
            None => {
                tracing::warn!("a hidden part in another currency");
                None
            }
        };
        let answers = had.iter().chain(&their_conflicts);
        let answers = answers.filter_map(|c| change(c, "answered")).collect();
        Ok(Some(Self {
            entry: &entry.id,
            theirs,
            their_seen: &group.seen,
            mine,
            told,
            my_seen,
            owner,
            viewer: viewer.map(str::to_owned),
            is_retyped,
            answers,
            had,
        }))
    }

    /// The row of the other Mac, with what was filled in.
    pub(super) fn their_row(&self, (table, id): &(String, String)) -> Option<&Row> {
        let mut rows = self.theirs.iter().flat_map(|t| &t.rows);
        rows.find(|r| r.table == *table && r.id == *id)
    }

    pub(super) fn mine(&self, row: &Row) -> Option<&Row> {
        self.mine
            .iter()
            .find(|m| m.table == row.table && m.id == row.id)
    }

    /// They bring a deleted entry back with another amount under the very change that gave it the
    /// one it has here. A change has one value, so one of the two was made up (F109). Told from what
    /// the other member may see.
    fn restores_another_amount(&self, theirs: &[Row]) -> bool {
        let is_back =
            self.told.first().is_some_and(is_dead) && !theirs.first().is_some_and(is_dead);
        let amount = |r: &Row| r.fields.get("amount_minor").cloned();
        is_back
            && theirs.iter().any(|row| {
                let mut told = self.told.iter();
                let told = told.find(|t| t.table == row.table && t.id == row.id);
                let amounts = told.and_then(amount).zip(amount(row));
                amounts.is_some_and(|(told, their)| {
                    told.stamp.is_some() && told.stamp == their.stamp && told.value != their.value
                })
            })
    }

    /// What this batch changes in the entry; `None` when it is left out, with no word to the other
    /// Mac.
    pub(super) fn merge(&self) -> SyncResult<Option<Taken>> {
        let Some(theirs) = &self.theirs else {
            return Ok(None);
        };
        if self.restores_another_amount(&theirs.rows) {
            return Err(SyncError::Malformed);
        }
        let mine = Copy {
            rows: &self.mine,
            seen: &self.my_seen,
        };
        let EntryMerge {
            holder,
            won,
            removed,
            lost,
            is_held,
        } = merge_filled(
            mine,
            &self.told,
            theirs,
            self.their_seen,
            self.owner,
            self.is_retyped,
            &self.answers,
        );
        let name = |r: &Row| (r.table.clone(), r.id.clone());
        // They may have ignored the deletion of a hidden part they never had: it stays.
        let is_only_here = |r: &&Row| {
            let mut told = self.told.iter();
            told.any(|t| t.id == r.id && is_deleted_hidden(t))
        };
        Ok(Some(Taken {
            won: won
                .into_iter()
                .map(|(row, fields)| (name(row), fields.into_iter().map(str::to_owned).collect()))
                .collect(),
            removed: removed
                .into_iter()
                .filter(|r| !is_only_here(r))
                .map(name)
                .collect(),
            is_held,
            holder,
            lost,
        }))
    }
}

/// `theirs` without what it says that this Mac (`me`) changed and its log lacks: that was made up. A
/// change that is there may come from any copy, also after it lost here. A field that merges by
/// itself stays as it is here; the money is taken whole or not at all, and then `None`.
fn without_made_up(
    conn: &Connection,
    me: &str,
    mut theirs: Filled,
    mine: &[Row],
    is_retyped: bool,
) -> Result<Option<Filled>> {
    let mut logged = conn.prepare_cached(
        "SELECT EXISTS (SELECT 1 FROM change_log \
         WHERE device_id = ?1 AND hlc = ?2 AND entity = ?3 AND entity_id = ?4)",
    )?;
    for row in &mut theirs.rows {
        let here = mine.iter().find(|m| m.table == row.table && m.id == row.id);
        let mut kept = Vec::new();
        for (name, field) in &row.fields {
            let Some(stamp) = field.stamp.as_ref().filter(|s| s.device == me) else {
                continue;
            };
            let change = params![me, column_hlc(stamp.hlc), row.table, row.id];
            if logged.query_row(change, |r| r.get(0))? {
                continue;
            }
            tracing::warn!("a change that this Mac never made");
            let here = here.and_then(|m| m.fields.get(name));
            match here.filter(|_| is_apart(row, name, is_retyped)) {
                Some(here) => kept.push((name.clone(), here.clone())),
                None => return Ok(None),
            }
        }
        row.fields.extend(kept);
    }
    Ok(Some(theirs))
}

/// Leaves out of a conflict the accounts that `viewer` may not see; whether they get it at all: they
/// see one of its accounts, or the entry or the version that lost is household data (`is_shared`).
pub(super) fn tell_conflict(
    conn: &Connection,
    conflict: &mut Row,
    is_shared: bool,
    viewer: Viewer<'_>,
) -> Result<bool> {
    let Some(mut lost) = lost_version(conflict) else {
        // A kind that keeps no version names no account.
        return Ok(text(conflict, "lost_json").is_none());
    };
    // One of here from before the limit: the other Mac takes none (DEC-771).
    if !is_all_within_limit(&lost) {
        return Ok(false);
    }
    let mut is_seen = is_shared || lost.is_deleted;
    is_seen |= !lost.shares.is_empty() || lost.kind == "settlement";
    let mut is_masked = false;
    for part in &mut lost.parts {
        let Some(id) = &part.account_id else {
            continue;
        };
        if account(conn, id)?.is_some_and(|a| a.is_whole_for(viewer)) {
            is_seen = true;
        } else {
            part.leg = "hidden".to_owned();
            part.account_id = None;
            part.status = None;
            is_masked = true;
        }
    }
    if is_masked && let Some(field) = conflict.fields.get_mut("lost_json") {
        lost.parts.sort();
        let json = version_json(&lost)?;
        field.value = Value::Text(json);
    }
    Ok(is_seen)
}

impl Write<'_> {
    /// Once the entry is merged: notes what this Mac has now known of it, and raises the conflict
    /// of a version that the holder's Mac didn't know. Answers how many it left open that weren't.
    pub(super) fn settle(&self, met: &Meeting<'_>, taken: &Taken) -> SyncResult<u64> {
        let conn: &Connection = self.tx();
        self.note_seen(met)?;
        self.keep_accounts(met)?;
        if taken.lost.is_none() && conflicts_of(conn, met.entry)?.is_empty() {
            return Ok(0);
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
                    Some(&met.mine)
                } else {
                    met.theirs.as_ref().map(|t| &t.rows)
                };
                (
                    lost.change.clone(),
                    of.and_then(|rows| EntryVersion::of(rows)),
                )
            });
            // One found before, when the Mac of the version in force hadn't heard of it, or of its
            // answer: unless that version is an answer too, and then the later one holds.
            let in_force = EntryVersion::of(&rows).ok_or(SyncError::Malformed)?;
            let is_answer = last_change(&rows).is_some_and(|s| met.answers.contains(s));
            let again = last_of_each(&conflicts).into_iter().filter_map(|c| {
                let is_unheard = |s: &Stamp| !won_seen.holds(s);
                let lost_change = change(c, "lost")?;
                let answer = change(c, "answered").filter(|_| !is_answer);
                let lost = lost_version(c)?;
                let is_again = is_unheard(&lost_change) || answer.as_ref().is_some_and(is_unheard);
                (is_again && !lost.has_same_money(&in_force, false))
                    .then_some((lost_change, Some(lost)))
            });
            // The last one of each Mac.
            let mut last = BTreeMap::new();
            for (change, version) in found.into_iter().chain(again) {
                let of_its_mac = last
                    .entry(change.device.clone())
                    .or_insert_with(|| (change.clone(), version.clone()));
                if change > of_its_mac.0 {
                    *of_its_mac = (change, version);
                }
            }
            for (change, version) in last.into_values() {
                let version = version.ok_or(SyncError::Malformed)?;
                // No app sends a live one, and the other Mac would refuse the conflict for good.
                if taken.lost.as_ref().is_some_and(|l| l.holder == their)
                    && !is_all_within_limit(&version)
                {
                    return Err(SyncError::Malformed);
                }
                self.raise(met.entry, &rows, &conflicts, &change, version)?;
            }
        }
        self.close_own(met.entry, &rows)?;
        let now = conflicts_of(conn, met.entry)?;
        let were_open = open_of(&met.had, &met.mine);
        let is_new = |c: &&Row| !were_open.iter().any(|w| w.id == c.id);
        Ok(open_of(&now, &rows).into_iter().filter(is_new).count() as u64)
    }

    /// A version of this Mac that the other one took for lost, and that is in force after all, leaves
    /// nothing to decide: without an answer, the next change would open its conflict again. Only the
    /// Mac that made it says so, for both.
    fn close_own(&self, entry: &str, rows: &[Row]) -> SyncResult<()> {
        let me = self.store().local_device_id();
        let in_force = EntryVersion::of(rows).ok_or(SyncError::Malformed)?;
        let Some(last) = last_change(rows) else {
            return Ok(());
        };
        for c in conflicts_of(self.tx(), entry)? {
            // The ids that a restore retired count here too, once the database says them (slice 11).
            let is_own = text(&c, "lost_device") == me;
            let is_unanswered = change(&c, "answered").is_none();
            let lost = lost_version(&c);
            if is_own && is_unanswered && lost.is_some_and(|l| l.has_same_money(&in_force, false)) {
                self.answered(&c.id, last)?;
            }
        }
        Ok(())
    }

    fn answered(&self, conflict: &str, by: &Stamp) -> Result<()> {
        self.update(
            CONFLICT,
            conflict,
            Visibility::Household,
            &[
                ("answered_hlc", &column_hlc(by.hlc)),
                ("answered_device", &by.device),
            ],
        )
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
        if earlier.is_some_and(|c| self::change(c, "answered").is_none()) {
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
                    // The answer was about another version than the one in force.
                    ("answered_hlc", &None::<i64>),
                    ("answered_device", &None::<String>),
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
        tracing::info!(kind, "an entry changed on both Macs has a conflict");
        Ok(())
    }

    /// What this Mac knew before, what the other one knew, and what came: what its log doesn't tell
    /// of the rows as they are now.
    fn note_seen(&self, met: &Meeting<'_>) -> Result<()> {
        let mut seen = Position::default();
        for stamp in met
            .theirs
            .iter()
            .flat_map(|t| &t.rows)
            .flat_map(Row::stamps)
        {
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
        let rows =
            shared_rows(self.tx(), table, met.entry, met.viewer.as_deref())?.unwrap_or_default();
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

    /// A conflict comes without the accounts that its sender doesn't see. This Mac keeps the ones it
    /// had for them, or those it has in the entry.
    fn keep_accounts(&self, met: &Meeting<'_>) -> Result<()> {
        for conflict in conflicts_of(self.tx(), met.entry)? {
            let Some(mut lost) = lost_version(&conflict) else {
                continue;
            };
            let had = met.had.iter().find(|h| h.id == conflict.id);
            let had = had.and_then(lost_version);
            let mut is_filled = false;
            for part in lost.parts.iter_mut().filter(|p| p.leg == "hidden") {
                let mut earlier = had.iter().flat_map(|h| &h.parts);
                let earlier = earlier.find(|p| p.id == part.id && p.account_id.is_some());
                let here = met.mine.iter().find(|r| r.id == part.id);
                let (account_id, status) = match (earlier, here) {
                    (Some(p), _) => (p.account_id.clone(), p.status.clone()),
                    (None, Some(r)) => {
                        let of = |name| text(r, name).map(str::to_owned);
                        (of("account_id"), of("status"))
                    }
                    (None, None) => (None, None),
                };
                if account_id.is_some() {
                    part.leg = "account".to_owned();
                    part.account_id = account_id;
                    part.status = status;
                    is_filled = true;
                }
            }
            if is_filled {
                lost.parts.sort();
                let json = version_json(&lost)?;
                // The same change as the other Mac's, told whole: nothing to log.
                self.tx()
                    .prepare_cached("UPDATE sync_conflict SET lost_json = ?1 WHERE id = ?2")?
                    .execute(params![json, conflict.id])?;
            }
        }
        Ok(())
    }

    /// Stamps the money that is here again, later than `after`, so that both end with it.
    pub(super) fn hold_money(&self, met: &Meeting<'_>, after: Hlc) -> Result<()> {
        // Against a deletion it has to be a later restore, not only later money; and so against one
        // of theirs, which keeping a version over a deletion is.
        let when = |r: &Row| r.fields.get("deleted").and_then(|f| f.stamp.clone());
        let theirs = met.theirs.as_ref().and_then(|t| t.rows.first());
        let is_restored = theirs.and_then(when) > met.mine.first().and_then(when);
        if is_restored && met.mine.first().is_some_and(is_dead) {
            return self.stamp_deletion(met.entry, &met.mine, after);
        }
        let field = if is_restored { "deleted" } else { "kind" };
        let fields = [field];
        self.store()
            .restamp(self.tx(), "journal_entry", met.entry, &fields, after)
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

    fn stamp_again(&self, table: &'static str, id: &str, field: &str) -> Result<()> {
        self.store()
            .restamp(self.tx(), table, id, &[field], Hlc::new(0, 0))
    }

    /// The deletion of an entry once more, later than `after`: the entry before its postings, as the
    /// app deletes one, since `shared_rows` reads that order. A posting that was gone before stays
    /// before.
    fn stamp_deletion(&self, entry: &str, rows: &[Row], after: Hlc) -> Result<()> {
        let died = |r: &Row| r.fields.get("deleted").and_then(|f| f.stamp.clone());
        self.store()
            .restamp(self.tx(), "journal_entry", entry, &["deleted"], after)?;
        for p in rows.iter().filter(|r| r.table == "posting" && is_dead(r)) {
            if died(p) > died(&rows[0]) {
                self.stamp_again("posting", &p.id, "deleted")?;
            }
        }
        Ok(())
    }

    /// Answers a conflict with the version in force: the same values, as a new change.
    pub fn keep_version(&self, conflict: &EntryConflictRow) -> Result<()> {
        let entry = &conflict.entry_id;
        let rows = entry_rows(self.tx(), entry)?;
        if rows.first().is_some_and(is_dead) {
            self.stamp_deletion(entry, &rows, Hlc::new(0, 0))?;
        } else {
            // Against a deletion it has to be a later restore, not only later money.
            let field = if conflict.lost.is_deleted {
                "deleted"
            } else {
                "kind"
            };
            self.stamp_again("journal_entry", entry, field)?;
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
                (&m.member_id, &m.participant_id) == (&s.member_id, &s.participant_id)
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
                member_id: m.member_id,
                participant_id: m.participant_id,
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
        self.answered(&conflict.id, last)
    }
}

impl Store {
    /// The open conflicts of entries, oldest first: of each entry, one per Mac whose version lost.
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
            let made = made(&self.conn, &rows)?;
            for c in open_of(&conflicts, &rows) {
                if let (Some(lost), Some(lost_change), Some(in_force_change)) =
                    (lost_version(c), change(c, "lost"), made.clone())
                {
                    open.push(EntryConflictRow {
                        id: c.id.clone(),
                        entry_id: entry.clone(),
                        // As it is now: the entry may have been deleted or restored since.
                        is_to_delete: lost.is_deleted || rows.first().is_some_and(is_dead),
                        lost,
                        lost_change,
                        in_force_change,
                    });
                }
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

/// The entry and its parts here, without its conflicts.
fn entry_rows(conn: &Connection, entry: &str) -> Result<Vec<Row>> {
    let table = Table::named("journal_entry").ok_or(StoreError::NoLocalDevice)?;
    let mut rows: Vec<Row> = read(conn, table, entry)?.into_iter().collect();
    if let Some(here) = rows.first() {
        let parts = split(parts(conn, here)?).1;
        rows.extend(parts);
    }
    Ok(rows)
}

/// The change that made this version of an entry: the last one that gave its money another value.
/// Keeping it against the other Mac only stamps it again, and there, over a deletion, that looks like
/// a restore: a real one is told by the postings, which come back with their entry. A deletion that
/// is kept against a restore looks there like a new one, so both say when it was last stamped.
fn made(conn: &Connection, rows: &[Row]) -> Result<Option<Stamp>> {
    if rows.first().is_some_and(is_dead) {
        return Ok(last_change(rows).cloned());
    }
    let mut stmt = conn.prepare_cached(
        "SELECT fields_json FROM change_log \
         WHERE entity = ?1 AND entity_id = ?2 AND hlc = ?3 AND device_id = ?4",
    )?;
    for (row, field, stamp) in money_changes(rows) {
        if row.table == "journal_entry" && field == "deleted" && !is_dead(row) {
            continue;
        }
        let of = params![row.table, row.id, column_hlc(stamp.hlc), stamp.device];
        let fields: Option<String> = stmt.query_row(of, |r| r.get(0)).optional()?;
        let fields: Map<String, Json> = fields
            .and_then(|f| serde_json::from_str(&f).ok())
            .unwrap_or_default();
        if fields.get(field).is_none_or(|c| c["old"] != c["new"]) {
            return Ok(Some(stamp.clone()));
        }
    }
    Ok(last_change(rows).cloned())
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

fn version_json(version: &EntryVersion) -> Result<String> {
    serde_json::to_string(version).map_err(|_| StoreError::UnloggableValue {
        entity: CONFLICT.into(),
        field: "lost_json".into(),
    })
}

fn lost_version(conflict: &Row) -> Option<EntryVersion> {
    serde_json::from_str(text(conflict, "lost_json")?).ok()
}

/// Nobody has answered it, and what it keeps isn't what is in force. Only an answer closes one: an
/// edit, a deletion or a restore changes what it is against (DEC-776).
fn is_open(conflict: &Row, in_force: &EntryVersion) -> bool {
    let lost = lost_version(conflict);
    change(conflict, "answered").is_none()
        && lost.is_some_and(|lost| !lost.has_same_money(in_force, false))
}

/// Of the versions that each Mac lost, its last one: who made it had the earlier ones before them.
fn last_of_each(conflicts: &[Row]) -> Vec<&Row> {
    let key = |c: &Row| (change(c, "lost"), c.id.clone());
    let is_same_mac = |a: &Row, b: &Row| text(a, "lost_device") == text(b, "lost_device");
    let live = || conflicts.iter().filter(|c| !is_dead(c));
    live()
        .filter(|c| !live().any(|other| is_same_mac(c, other) && key(other) > key(c)))
        .collect()
}

/// The open conflicts of an entry. Each Mac's lost version has its own, so that answering about one
/// never hides the other from who hasn't seen it.
fn open_of<'c>(conflicts: &'c [Row], rows: &[Row]) -> Vec<&'c Row> {
    let Some(in_force) = EntryVersion::of(rows) else {
        return Vec::new();
    };
    let mut open = last_of_each(conflicts);
    open.retain(|c| is_open(c, &in_force));
    open
}

/// The same on every Mac that finds it.
fn conflict_id(entry: &str, lost: &Stamp) -> Option<String> {
    let entry = uuid::Uuid::parse_str(entry).ok()?;
    let change = format!("{}:{}", lost.hlc.as_u64(), lost.device);
    Some(uuid::Uuid::new_v5(&entry, change.as_bytes()).to_string())
}

/// The limit of DEC-771 for a version that is kept, which nothing merges into afterwards. Said of the
/// bytes alone, so the answer tells nothing of what is here.
fn is_all_within_limit(version: &EntryVersion) -> bool {
    let amounts = version.parts.iter().map(|p| p.amount_minor);
    let mut amounts = amounts.chain(version.shares.iter().map(|s| s.amount_minor));
    amounts.all(is_within_limit)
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
    let mut is_known = lost.parts.is_empty() == lost.is_deleted
        && sums.values().all(|sum| *sum == 0)
        && is_all_within_limit(&lost)
        && lost
            .parts
            .iter()
            .all(|p| p.leg != "hidden" || p.account_id.is_none());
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
        has("member", &s.member_id)?;
        has("external_participant", &s.participant_id)?;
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
