//! Installment plans and their installments (DEC-100 Q2, DEC-102 Q5), and the card legs a
//! card summary is computed from (in Rust, never in SQL: ADR-0002).

use rusqlite::OptionalExtension;

use crate::entries::{EntryRow, PostingRow};
use crate::{Result, Store, Visibility, Write};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallmentPlanRow {
    pub id: String,
    /// The card; `None` when it is an account of the other member this Mac doesn't have.
    pub account_id: Option<String>,
    pub purchase_date: String,
    /// installments × installment amount: what the card owes.
    pub total_minor: i64,
    pub currency_code: String,
    pub installments: i64,
    /// As typed (es-CL), display only; `'0'` when none was given.
    pub interest_rate: String,
    /// `YYYY-MM`.
    pub first_due_month: String,
    /// `at_purchase` or `per_installment`.
    pub budget_mode: String,
    pub deleted: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallmentRow {
    pub id: String,
    pub plan_id: String,
    pub number: i64,
    /// `YYYY-MM`.
    pub due_month: String,
    pub amount_minor: i64,
    pub deleted: bool,
}

/// One account leg on a card, with its entry's date and kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardLegRow {
    pub account_id: String,
    pub entry_date: String,
    pub entry_kind: String,
    pub amount_minor: i64,
    pub currency_code: String,
}

const PLAN_COLS: &str = "id, account_id, purchase_date, total_minor, currency_code, installments, \
                         interest_rate, first_due_month, budget_mode, deleted";

fn plan_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InstallmentPlanRow> {
    Ok(InstallmentPlanRow {
        id: r.get(0)?,
        account_id: r.get(1)?,
        purchase_date: r.get(2)?,
        total_minor: r.get(3)?,
        currency_code: r.get(4)?,
        installments: r.get(5)?,
        interest_rate: r.get(6)?,
        first_due_month: r.get(7)?,
        budget_mode: r.get(8)?,
        deleted: r.get(9)?,
    })
}

fn installment_row(r: &rusqlite::Row<'_>) -> rusqlite::Result<InstallmentRow> {
    Ok(InstallmentRow {
        id: r.get(0)?,
        plan_id: r.get(1)?,
        number: r.get(2)?,
        due_month: r.get(3)?,
        amount_minor: r.get(4)?,
        deleted: r.get(5)?,
    })
}

fn marks(n: usize) -> String {
    (1..=n)
        .map(|i| format!("?{i}"))
        .collect::<Vec<_>>()
        .join(", ")
}

impl Store {
    /// A plan by id, live or deleted.
    pub fn installment_plan(&self, id: &str) -> Result<Option<InstallmentPlanRow>> {
        Ok(self
            .conn
            .query_row(
                &format!("SELECT {PLAN_COLS} FROM installment_plan WHERE id = ?1"),
                [id],
                plan_row,
            )
            .optional()?)
    }

    /// The plan an entry records, if it is an installment purchase.
    pub fn plan_of_entry(&self, entry_id: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT installment_plan_id FROM journal_entry WHERE id = ?1",
                [entry_id],
                |r| r.get::<_, Option<String>>(0),
            )
            .optional()?
            .flatten())
    }

    /// Whether any plan, live or deleted, was ever recorded on the account.
    pub fn account_has_plans(&self, account_id: &str) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM installment_plan WHERE account_id = ?1)",
            [account_id],
            |r| r.get(0),
        )?)
    }

    /// Live plans on any of `account_ids`, with the id of their live purchase entry.
    pub fn plans_on(&self, account_ids: &[String]) -> Result<Vec<(InstallmentPlanRow, String)>> {
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {}, e.id FROM installment_plan p \
             JOIN journal_entry e ON e.installment_plan_id = p.id AND e.deleted = 0 \
             WHERE p.deleted = 0 AND p.account_id IN ({}) ORDER BY p.purchase_date, p.id",
            PLAN_COLS
                .split(", ")
                .map(|c| format!("p.{c}"))
                .collect::<Vec<_>>()
                .join(", "),
            marks(account_ids.len())
        ))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(account_ids), |r| {
                Ok((plan_row(r)?, r.get(10)?))
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// What a report over `from..=to` (civil dates; months `first..=last`, `YYYY-MM`) must
    /// place: live plans whose live purchase entry is dated in the range or that have a live
    /// installment due in its months, with that entry's id, by purchase date and id.
    pub fn plans_for_report(
        &self,
        from: &str,
        to: &str,
        first: &str,
        last: &str,
    ) -> Result<Vec<(InstallmentPlanRow, String)>> {
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {}, e.id FROM installment_plan p \
             JOIN journal_entry e ON e.installment_plan_id = p.id AND e.deleted = 0 \
             WHERE p.deleted = 0 AND ((e.entry_date >= ?1 AND e.entry_date <= ?2) \
                OR EXISTS (SELECT 1 FROM installment i WHERE i.plan_id = p.id \
                           AND i.deleted = 0 AND i.due_month >= ?3 AND i.due_month <= ?4)) \
             ORDER BY p.purchase_date, p.id",
            PLAN_COLS
                .split(", ")
                .map(|c| format!("p.{c}"))
                .collect::<Vec<_>>()
                .join(", "),
        ))?;
        let rows = stmt
            .query_map([from, to, first, last], |r| Ok((plan_row(r)?, r.get(10)?)))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Every installment (live or deleted) of the given plans, by plan then number.
    pub fn installments_of(&self, plan_ids: &[String]) -> Result<Vec<InstallmentRow>> {
        if plan_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(&format!(
            "SELECT id, plan_id, number, due_month, amount_minor, deleted FROM installment \
             WHERE plan_id IN ({}) ORDER BY plan_id, number, id",
            marks(plan_ids.len())
        ))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(plan_ids), installment_row)?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Live installment-purchase entries, newest first (`entry_date DESC, id DESC`).
    pub fn installment_entries(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn.prepare(
            "SELECT id FROM journal_entry WHERE kind = 'installment_purchase' AND deleted = 0 \
             ORDER BY entry_date DESC, id DESC",
        )?;
        let rows = stmt
            .query_map([], |r| r.get(0))?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }

    /// Live account legs on any of `account_ids`, with their entry's date and kind.
    pub fn card_legs(&self, account_ids: &[String]) -> Result<Vec<CardLegRow>> {
        if account_ids.is_empty() {
            return Ok(Vec::new());
        }
        let mut stmt = self.conn.prepare(&format!(
            "SELECT p.account_id, e.entry_date, e.kind, p.amount_minor, p.currency_code \
             FROM posting p JOIN journal_entry e ON e.id = p.entry_id \
             WHERE p.leg = 'account' AND p.deleted = 0 AND e.deleted = 0 \
               AND p.account_id IN ({})",
            marks(account_ids.len())
        ))?;
        let rows = stmt
            .query_map(rusqlite::params_from_iter(account_ids), |r| {
                Ok(CardLegRow {
                    account_id: r.get(0)?,
                    entry_date: r.get(1)?,
                    entry_kind: r.get(2)?,
                    amount_minor: r.get(3)?,
                    currency_code: r.get(4)?,
                })
            })?
            .collect::<std::result::Result<_, _>>()?;
        Ok(rows)
    }
}

impl Write<'_> {
    pub fn insert_installment_plan(&self, p: &InstallmentPlanRow, vis: Visibility) -> Result<()> {
        self.insert("installment_plan", &p.id, vis, &plan_cols(p))
    }

    pub fn update_installment_plan(&self, p: &InstallmentPlanRow, vis: Visibility) -> Result<()> {
        self.update("installment_plan", &p.id, vis, &plan_cols(p)[1..])
    }

    pub fn insert_installment(&self, i: &InstallmentRow, vis: Visibility) -> Result<()> {
        self.insert("installment", &i.id, vis, &installment_cols(i))
    }

    pub fn update_installment(&self, i: &InstallmentRow, vis: Visibility) -> Result<()> {
        self.update("installment", &i.id, vis, &installment_cols(i)[1..])
    }

    /// Inserts an `installment_purchase` entry recording `plan_id` (the schema ties the kind
    /// to the plan) and its postings.
    pub fn insert_installment_entry(
        &self,
        entry: &EntryRow,
        plan_id: &str,
        postings: &[PostingRow],
        vis: Visibility,
    ) -> Result<()> {
        let plan = plan_id.to_owned();
        let mut cols = crate::entries::entry_cols(entry).to_vec();
        cols.push(("installment_plan_id", &plan));
        self.insert("journal_entry", &entry.id, vis, &cols)?;
        for p in postings {
            self.insert("posting", &p.id, vis, &crate::entries::posting_cols(p))?;
        }
        Ok(())
    }
}

fn plan_cols(p: &InstallmentPlanRow) -> [crate::write::Col<'_>; 10] {
    [
        ("id", &p.id),
        ("account_id", &p.account_id),
        ("purchase_date", &p.purchase_date),
        ("total_minor", &p.total_minor),
        ("currency_code", &p.currency_code),
        ("installments", &p.installments),
        ("interest_rate", &p.interest_rate),
        ("first_due_month", &p.first_due_month),
        ("budget_mode", &p.budget_mode),
        ("deleted", &p.deleted),
    ]
}

fn installment_cols(i: &InstallmentRow) -> [crate::write::Col<'_>; 6] {
    [
        ("id", &i.id),
        ("plan_id", &i.plan_id),
        ("number", &i.number),
        ("due_month", &i.due_month),
        ("amount_minor", &i.amount_minor),
        ("deleted", &i.deleted),
    ]
}
