//! Journal entries and their postings: the one insert path every ledger write uses
//! (opening balances and transactions), and the reads the transaction commands page through. What to write is decided in `mrk-domain`;
//! this module stores it and logs every row (ADR-0010).

use rusqlite::OptionalExtension;

use crate::{Result, Store, Visibility, Write};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryRow {
    pub id: String,
    pub entry_date: String,
    /// `entry_kind` code: `regular`, `opening_balance`, …
    pub kind: String,
    pub description: String,
    pub memo: String,
    /// The recurring rule this entry pays (DEC-103 Q7).
    pub recurring_rule_id: Option<String>,
    /// The rule's date this entry paid (DEC-525). `None` with a link: not recorded.
    pub recurring_date: Option<String>,
    /// Who paid a shared expense: the paying account's owner (DEC-200 Q3).
    pub payer_member_id: Option<String>,
    /// Whose expense an unshared expense is (DEC-201 Q6).
    pub attributed_member_id: Option<String>,
    /// The import that created it (REQ-512).
    pub import_batch_id: Option<String>,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PostingRow {
    pub id: String,
    pub entry_id: String,
    /// `account`, `category` or `fx` (ADR-0009).
    pub leg: String,
    pub account_id: Option<String>,
    pub category_id: Option<String>,
    pub amount_minor: i64,
    pub currency_code: String,
    /// Account legs only: `pending`, `cleared` or `reconciled`.
    pub status: Option<String>,
    pub deleted: bool,
}

/// Which live entries a page holds, newest first on `(entry_date DESC, id DESC)` (design Q8).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryFilter {
    /// Only entries with a live account leg on this account.
    pub account_id: Option<String>,
    /// Inclusive civil dates.
    pub from: Option<String>,
    pub to: Option<String>,
    /// Only entries with a live account leg on an account of this scope (and owner).
    pub scope: Option<ScopeFilter>,
    /// Only entries with a live category leg on one of these categories.
    pub category_ids: Option<Vec<String>>,
    /// Only entries attributed to this member (DEC-201 Q6).
    pub attributed_member_id: Option<String>,
    /// With `scope`: also the entries this member holds a live share of (DEC-207, DEC-233: Mío).
    pub share_member_id: Option<String>,
    /// With `scope`: also every entry with a live share (DEC-207: Household counts a shared
    /// entry whatever account paid it, F7).
    pub shared_any: bool,
    /// Keyset: only entries strictly after `(entry_date, id)` in page order.
    pub after: Option<(String, String)>,
    pub limit: u32,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScopeFilter {
    /// `household` or `personal`.
    pub scope: String,
    pub owner_member_id: Option<String>,
}

pub(crate) const ENTRY_COLS: &str = "e.id, e.entry_date, e.kind, e.description, e.memo, e.deleted, \
                          e.recurring_rule_id, e.payer_member_id, e.attributed_member_id, \
                          e.recurring_date, e.import_batch_id";

pub(crate) fn entry_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<EntryRow> {
    Ok(EntryRow {
        id: r.get(0)?,
        entry_date: r.get(1)?,
        kind: r.get(2)?,
        description: r.get(3)?,
        memo: r.get(4)?,
        deleted: r.get(5)?,
        recurring_rule_id: r.get(6)?,
        payer_member_id: r.get(7)?,
        attributed_member_id: r.get(8)?,
        recurring_date: r.get(9)?,
        import_batch_id: r.get(10)?,
    })
}

/// Live entries linked to `rule_id`, newest first (`ix_entry_recurring`).
pub(crate) fn entries_paying(conn: &rusqlite::Connection, rule_id: &str) -> Result<Vec<EntryRow>> {
    let mut stmt = conn.prepare(&format!(
        "SELECT {ENTRY_COLS} FROM journal_entry e \
         WHERE e.recurring_rule_id = ?1 AND e.deleted = 0 \
         ORDER BY e.entry_date DESC, e.id DESC"
    ))?;
    let rows = stmt
        .query_map([rule_id], entry_row)?
        .collect::<std::result::Result<_, _>>()?;
    Ok(rows)
}

pub(crate) const POSTING_COLS: &str = "id, entry_id, leg, account_id, category_id, amount_minor, \
                            currency_code, status, deleted";

pub(crate) fn posting_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<PostingRow> {
    Ok(PostingRow {
        id: r.get(0)?,
        entry_id: r.get(1)?,
        leg: r.get(2)?,
        account_id: r.get(3)?,
        category_id: r.get(4)?,
        amount_minor: r.get(5)?,
        currency_code: r.get(6)?,
        status: r.get(7)?,
        deleted: r.get(8)?,
    })
}

impl Store {
    /// An entry by id, live or deleted.
    pub fn entry(&self, id: &str) -> Result<Option<EntryRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {ENTRY_COLS} FROM journal_entry e WHERE e.id = ?1"),
                [id],
                entry_row,
            )
            .optional()?)
    }

    /// The given entries (live or deleted), by id. The ids go in sorted chunks under SQLite's
    /// bound-parameter limit, like `postings_of`.
    pub fn entries_of(&self, entry_ids: &[String]) -> Result<Vec<EntryRow>> {
        self.rows_by_ids(
            &format!(
                "SELECT {ENTRY_COLS} FROM journal_entry e WHERE e.id IN ({{ids}}) ORDER BY e.id"
            ),
            entry_ids,
            entry_row,
        )
    }

    /// Every live entry of one `entry_kind` (e.g. the `settlement`s settle-up reads), by date
    /// and id.
    pub fn live_entries_of_kind(&self, kind: &str) -> Result<Vec<EntryRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {ENTRY_COLS} FROM journal_entry e WHERE e.kind = ?1 AND e.deleted = 0 \
             ORDER BY e.entry_date, e.id"
        ))?;
        let rows = stmt
            .query_map([kind], entry_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// One page of live entries under `f`, at most `f.limit` rows.
    pub fn entry_page(&self, f: &EntryFilter) -> Result<Vec<EntryRow>> {
        let (after_date, after_id) = f.after.clone().unzip();
        let (scope, owner) = f
            .scope
            .clone()
            .map(|s| (s.scope, s.owner_member_id))
            .unzip();
        let categories = f.category_ids.as_deref();
        let mut stmt = self.conn.prepare(&page_sql(
            f.account_id.is_some(),
            categories.map(<[String]>::len),
        ))?;
        let fixed: [&dyn rusqlite::ToSql; 11] = [
            &f.from,
            &f.to,
            &after_date,
            &after_id,
            &f.account_id,
            &scope,
            &owner.flatten(),
            &f.limit,
            &f.attributed_member_id,
            &f.share_member_id,
            &f.shared_any,
        ];
        let params = fixed.into_iter().chain(
            categories
                .unwrap_or_default()
                .iter()
                .map(|c| c as &dyn rusqlite::ToSql),
        );
        let rows = stmt
            .query_map(rusqlite::params_from_iter(params), entry_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Every posting (live or deleted) of the given entries, by entry then id.
    pub fn postings_of(&self, entry_ids: &[String]) -> Result<Vec<PostingRow>> {
        self.rows_by_ids(
            &format!(
                "SELECT {POSTING_COLS} FROM posting WHERE entry_id IN ({{ids}}) \
                 ORDER BY entry_id, id"
            ),
            entry_ids,
            posting_row,
        )
    }

    /// The rows `sql` reads for every id in `ids`, `sql` holding one `{ids}` where the bound
    /// list goes. SQLite binds at most 32 766 parameters a statement: the ids go deduplicated
    /// in sorted chunks, so when `sql` orders by the id it filters on, the rows still come in
    /// that order however many there are (F24).
    pub(crate) fn rows_by_ids<T>(
        &self,
        sql: &str,
        ids: &[String],
        row: impl Fn(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
    ) -> Result<Vec<T>> {
        let mut ids: Vec<&String> = ids.iter().collect();
        ids.sort();
        ids.dedup();
        let mut rows = Vec::new();
        for chunk in ids.chunks(IDS_PER_STATEMENT) {
            let marks: Vec<String> = (1..=chunk.len()).map(|i| format!("?{i}")).collect();
            let mut stmt = self
                .conn
                .prepare(&sql.replace("{ids}", &marks.join(", ")))?;
            for r in stmt.query_map(rusqlite::params_from_iter(chunk), &row)? {
                rows.push(r?);
            }
        }
        Ok(rows)
    }

    /// The opening-balance entry of an account, live or deleted (one per account; the live
    /// one first if sync ever delivered two).
    pub fn opening_balance_entry(&self, account_id: &str) -> Result<Option<EntryRow>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {ENTRY_COLS} FROM journal_entry e \
                     WHERE kind = 'opening_balance' AND EXISTS (SELECT 1 FROM posting p \
                         WHERE p.entry_id = e.id AND p.leg = 'account' AND p.account_id = ?1) \
                     ORDER BY deleted, id LIMIT 1"
                ),
                [account_id],
                entry_row,
            )
            .optional()?)
    }

    /// Every posting of an entry, live or deleted, by id.
    pub fn entry_postings(&self, entry_id: &str) -> Result<Vec<PostingRow>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {POSTING_COLS} FROM posting WHERE entry_id = ?1 ORDER BY id"
        ))?;
        let rows = stmt
            .query_map([entry_id], posting_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }
}

/// Ids per statement in the readers that take a list of ids (`Store::rows_by_ids`), well under
/// SQLite's 32 766 bound parameters.
pub(crate) const IDS_PER_STATEMENT: usize = 500;

/// The page query. With an account, the candidates come from that account's live legs
/// (`ix_posting_account`), so a rarely used account doesn't scan every entry (F6); with
/// categories, from those categories' live legs (`ix_posting_category`), bound as `?12…`.
/// `?9` is the attributed member; `?10` widens the scope to the entries that member holds a
/// share of; `?11` (`shared_any`) widens it to every entry with a live share (the Household
/// view, DEC-207). Both share clauses are one uncorrelated `IN` list, read once a page: a
/// correlated `EXISTS` was answered through `ix_entry_share_member`, scanning every share of
/// the member for each candidate entry (F25, DEC-236).
fn page_sql(by_account: bool, categories: Option<usize>) -> String {
    let account = if by_account {
        "e.id IN (SELECT p.entry_id FROM posting p \
             WHERE p.account_id = ?5 AND p.deleted = 0 AND p.leg = 'account')"
    } else {
        "?5 IS NULL"
    };
    let category = if let Some(n) = categories {
        let marks: Vec<String> = (12..12 + n).map(|i| format!("?{i}")).collect();
        format!(
            "e.id IN (SELECT p.entry_id FROM posting p \
                 WHERE p.category_id IN ({}) AND p.deleted = 0 AND p.leg = 'category')",
            marks.join(", ")
        )
    } else {
        "1 = 1".to_owned()
    };
    format!(
        "SELECT {ENTRY_COLS} FROM journal_entry e \
         WHERE e.deleted = 0 AND {account} AND {category} \
           AND (?1 IS NULL OR e.entry_date >= ?1) \
           AND (?2 IS NULL OR e.entry_date <= ?2) \
           AND (?9 IS NULL OR e.attributed_member_id = ?9) \
           AND (?3 IS NULL OR (e.entry_date, e.id) < (?3, ?4)) \
           AND (?6 IS NULL OR EXISTS (SELECT 1 FROM posting p \
                 JOIN account a ON a.id = p.account_id \
                 WHERE p.entry_id = e.id AND p.deleted = 0 AND p.leg = 'account' \
                   AND a.scope = ?6 AND a.owner_member_id IS ?7) \
                 OR (?10 IS NOT NULL AND e.id IN (SELECT s.entry_id FROM entry_share s \
                     WHERE s.member_id = ?10 AND s.deleted = 0)) \
                 OR (?11 AND e.id IN (SELECT s.entry_id FROM entry_share s \
                     WHERE s.deleted = 0))) \
         ORDER BY e.entry_date DESC, e.id DESC LIMIT ?8"
    )
}

impl Write<'_> {
    /// Inserts an entry and its postings, each logged as created.
    pub fn insert_entry(
        &self,
        entry: &EntryRow,
        postings: &[PostingRow],
        visibility: Visibility,
    ) -> Result<()> {
        self.insert("journal_entry", &entry.id, visibility, &entry_cols(entry))?;
        for p in postings {
            self.insert("posting", &p.id, visibility, &posting_cols(p))?;
        }
        Ok(())
    }

    /// Adds one posting to an existing entry (a shared expense's receivable leg), logged as
    /// created.
    pub fn insert_posting(&self, p: &PostingRow, visibility: Visibility) -> Result<()> {
        self.insert("posting", &p.id, visibility, &posting_cols(p))
    }

    /// Writes an existing entry's columns; only changed fields are logged.
    pub fn update_entry(&self, entry: &EntryRow, visibility: Visibility) -> Result<()> {
        self.update(
            "journal_entry",
            &entry.id,
            visibility,
            &entry_cols(entry)[1..],
        )
    }

    /// Writes an existing posting's columns in place (its id is kept); only changed fields
    /// are logged.
    pub fn update_posting(&self, p: &PostingRow, visibility: Visibility) -> Result<()> {
        self.update("posting", &p.id, visibility, &posting_cols(p)[1..])
    }
}

pub(crate) fn entry_cols(e: &EntryRow) -> [crate::write::Col<'_>; 11] {
    [
        ("id", &e.id),
        ("entry_date", &e.entry_date),
        ("kind", &e.kind),
        ("description", &e.description),
        ("memo", &e.memo),
        ("deleted", &e.deleted),
        ("recurring_rule_id", &e.recurring_rule_id),
        ("payer_member_id", &e.payer_member_id),
        ("attributed_member_id", &e.attributed_member_id),
        ("recurring_date", &e.recurring_date),
        ("import_batch_id", &e.import_batch_id),
    ]
}

pub(crate) fn posting_cols(p: &PostingRow) -> [crate::write::Col<'_>; 9] {
    [
        ("id", &p.id),
        ("entry_id", &p.entry_id),
        ("leg", &p.leg),
        ("account_id", &p.account_id),
        ("category_id", &p.category_id),
        ("amount_minor", &p.amount_minor),
        ("currency_code", &p.currency_code),
        ("status", &p.status),
        ("deleted", &p.deleted),
    ]
}

#[cfg(test)]
mod tests {
    use super::page_sql;
    use crate::Store;

    fn plan(sql: &str, categories: &[&str]) -> String {
        let mut s = Store::open_in_memory().unwrap();
        s.migrate().unwrap();
        let mut stmt = s
            .connection()
            .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
            .unwrap();
        let rows: Vec<String> = stmt
            .query_map(
                rusqlite::params_from_iter(
                    [
                        &None::<String> as &dyn rusqlite::ToSql,
                        &None::<String>,
                        &None::<String>,
                        &None::<String>,
                        &"acc",
                        &None::<String>,
                        &None::<String>,
                        &101,
                        &None::<String>,
                        &None::<String>,
                        &false,
                    ]
                    .into_iter()
                    .chain(categories.iter().map(|c| c as &dyn rusqlite::ToSql)),
                ),
                |r| r.get::<_, String>(3),
            )
            .unwrap()
            .map(Result::unwrap)
            .collect();
        rows.join("\n")
    }

    #[test]
    fn an_account_page_reads_that_accounts_legs_through_its_index_instead_of_scanning_entries() {
        let p = plan(&page_sql(true, None), &[]);
        // Candidates come from the account's legs; no walk over every entry by date.
        assert!(!p.contains("SCAN e"), "{p}");
        assert!(p.contains("ix_posting_account"), "{p}");
    }

    /// F24: more entry ids than SQLite binds in one statement still answer, in order.
    #[test]
    fn postings_of_answers_past_sqlites_parameter_bound() {
        let mut s = Store::open_in_memory().unwrap();
        s.migrate().unwrap();
        let ids: Vec<String> = (0..33_000).map(|i| format!("e{i:05}")).collect();
        assert!(s.postings_of(&ids).unwrap().is_empty());
    }

    #[test]
    fn a_category_page_reads_those_categories_legs_through_their_index() {
        let p = plan(&page_sql(false, Some(2)), &["c1", "c2"]);
        assert!(p.contains("ix_posting_category"), "{p}");
    }
}
