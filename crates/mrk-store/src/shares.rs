//! Shared expenses (M3): the shares of an entry and the friends outside the household who
//! carry some of them (DEC-200 Q3, DEC-201 Q5). Rows only; the split rules live in
//! `mrk-domain::share` and every write is logged (ADR-0010).

use crate::{EntryShareRow, Result, Store, Visibility, Write};

/// A friend outside the household (`external_participant`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParticipantRow {
    pub id: String,
    pub name: String,
}

impl Store {
    /// Ids of the live entries attributed to `member_id` (DEC-201 Q6, `ix_entry_attributed`).
    pub fn entries_attributed_to(&self, member_id: &str) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM journal_entry WHERE attributed_member_id = ?1 AND deleted = 0",
        )?;
        let rows = stmt
            .query_map([member_id], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The live shares of `entry_id`, whether or not the entry itself is deleted: a delete
    /// leaves an entry's shares as they were (F1, F3).
    pub fn shares_of_entry(&self, entry_id: &str) -> Result<Vec<EntryShareRow>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, entry_id, member_id, participant_id, amount_minor, currency_code, \
                    settled_entry_id \
             FROM entry_share WHERE entry_id = ?1 AND deleted = 0 ORDER BY id",
        )?;
        let rows = stmt
            .query_map([entry_id], |r| {
                Ok(EntryShareRow {
                    id: r.get(0)?,
                    entry_id: r.get(1)?,
                    member_id: r.get(2)?,
                    participant_id: r.get(3)?,
                    amount_minor: r.get(4)?,
                    currency_code: r.get(5)?,
                    settled_entry_id: r.get(6)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// The live shares a reimbursement closed: those whose `settled_entry_id` is one of
    /// `entry_ids` (DEC-201 Q5), by settling entry and share id. Chunked like `postings_of`.
    pub fn shares_settled_by(&self, entry_ids: &[String]) -> Result<Vec<EntryShareRow>> {
        let mut ids: Vec<&String> = entry_ids.iter().collect();
        ids.sort();
        ids.dedup();
        let mut rows = Vec::new();
        for chunk in ids.chunks(crate::entries::IDS_PER_STATEMENT) {
            let marks: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
            let mut stmt = self.conn.prepare(&format!(
                "SELECT id, entry_id, member_id, participant_id, amount_minor, currency_code, \
                        settled_entry_id \
                 FROM entry_share WHERE settled_entry_id IN ({}) AND deleted = 0 \
                 ORDER BY settled_entry_id, id",
                marks.join(", ")
            ))?;
            let found = stmt.query_map(rusqlite::params_from_iter(chunk), |r| {
                Ok(EntryShareRow {
                    id: r.get(0)?,
                    entry_id: r.get(1)?,
                    member_id: r.get(2)?,
                    participant_id: r.get(3)?,
                    amount_minor: r.get(4)?,
                    currency_code: r.get(5)?,
                    settled_entry_id: r.get(6)?,
                })
            })?;
            for row in found {
                rows.push(row?);
            }
        }
        Ok(rows)
    }

    /// Live participants, by id.
    pub fn participants(&self) -> Result<Vec<ParticipantRow>> {
        let mut stmt = self
            .conn
            .prepare("SELECT id, name FROM external_participant WHERE deleted = 0 ORDER BY id")?;
        let rows = stmt
            .query_map([], |r| {
                Ok(ParticipantRow {
                    id: r.get(0)?,
                    name: r.get(1)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }
}

impl Write<'_> {
    pub fn insert_share(&self, s: &EntryShareRow, visibility: Visibility) -> Result<()> {
        self.insert(
            "entry_share",
            &s.id,
            visibility,
            &[
                ("id", &s.id),
                ("entry_id", &s.entry_id),
                ("member_id", &s.member_id),
                ("participant_id", &s.participant_id),
                ("amount_minor", &s.amount_minor),
                ("currency_code", &s.currency_code),
                ("settled_entry_id", &s.settled_entry_id),
            ],
        )
    }

    /// Soft-deletes a share (an edit replaces the split, DEC-203 Q11 (2)).
    pub fn delete_share(&self, id: &str, visibility: Visibility) -> Result<()> {
        self.update("entry_share", id, visibility, &[("deleted", &true)])
    }

    /// Closes a friend's share with the reimbursement `settled_by`, or reopens it with `None`
    /// (DEC-201 Q5, DEC-244); logged as a change of that field.
    pub fn set_share_settled(
        &self,
        id: &str,
        settled_by: Option<&str>,
        visibility: Visibility,
    ) -> Result<()> {
        let settled: Option<String> = settled_by.map(str::to_owned);
        self.update(
            "entry_share",
            id,
            visibility,
            &[("settled_entry_id", &settled)],
        )
    }

    pub fn insert_participant(&self, p: &ParticipantRow) -> Result<()> {
        self.insert(
            "external_participant",
            &p.id,
            Visibility::Household,
            &[("id", &p.id), ("name", &p.name)],
        )
    }

    pub fn update_participant(&self, p: &ParticipantRow) -> Result<()> {
        self.update(
            "external_participant",
            &p.id,
            Visibility::Household,
            &[("name", &p.name)],
        )
    }
}
