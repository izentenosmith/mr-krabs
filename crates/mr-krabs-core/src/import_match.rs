//! Compares the open import reviews with the ledger, with each other and with earlier imports
//! (docs/06 "Matching"). It reads and answers; the review and Commit store what they take from
//! it. The rules are in `mrk_domain::import_match`.
//!
//! Call it inside the `write` that uses its answer. What it needs from that caller:
//! - A row's category from the file, a rule or the user is set before.
//! - Commit sets `matched_entry_id` on every row that wrote or joined a transaction and
//!   `installment_id` on a recognised cuota, and keeps `account_id`, `decision` and `txn_date`;
//!   without them a line is not recognised the next time (X-518), or the other side of its
//!   transfer always waits (N-539).

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

use mrk_domain::card::INSTALLMENTS;
use mrk_domain::import_match::{
    AccountFacts, EarlierLine, EarlierUse, EntryType, FileKind, Held, Line, MatchInput,
    RecordedCategory, RecordedCuota, RecordedEntry, RecordedSide, Seen, SheetLabel, card_cuota,
    line_identities, match_lines, seen_before,
};
use mrk_domain::normalize_name;
use mrk_domain::recurring::{Date, window_end};
use mrk_money::Money;
use mrk_store::{DatedPosting, EarlierLineRow, LabelRow, StagedLineRow, UsedSideRow};
use uuid::Uuid;

use crate::api::ImportSeenBefore;
use crate::cards::{card_owner, days_of};
use crate::categories::domain_kind;
use crate::recurring::Payment;
use crate::shares::RECEIVABLE;
use crate::support::currency_code;
use crate::{ApiError, App};

pub use mrk_domain::import_match::{
    MatchCandidate, MatchTarget, NotConvertible, Pending, Proposal, TakenBy,
};

/// The namespace of `import_row.line_key`. Never change it: stored keys would stop matching.
const LINE_NAMESPACE: Uuid = Uuid::from_u128(0x3b0c_9d52_61fe_4c07_9a1e_54d8_72c6_0be3);

/// How far around the lines' dates a recorded transaction can matter.
const DAYS_AROUND: i64 = 2;

/// What a row under review may already be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportMatch {
    pub batch_id: String,
    pub row_id: String,
    /// For `import_row.line_key`.
    pub line_key: String,
    pub seen_before: Option<ImportSeenBefore>,
    /// Best first.
    pub candidates: Vec<MatchCandidate>,
    /// `None` when the user already decided the row.
    pub proposal: Option<Proposal>,
}

impl App {
    /// Every readable row of every open review, by batch and row number. Rows of other reviews
    /// are there because a transfer changes both of its sides. A row without a date that can be
    /// read, an amount or a live account is left out.
    pub fn import_match(&self) -> Result<Vec<ImportMatch>, ApiError> {
        let accounts = self.match_accounts()?;
        let mut lines = self.lines_under_review(&accounts)?;
        let keys: Vec<String> = line_identities(&lines)
            .iter()
            .map(|identity| line_key(identity))
            .collect();
        let earlier = self.earlier_results(&keys)?;
        for (line, key) in lines.iter_mut().zip(&keys) {
            let results: Vec<EarlierLine> = earlier
                .get(key)
                .into_iter()
                .flatten()
                .map(earlier_result)
                .collect();
            line.seen = seen_before(&results);
        }
        let of_row: HashMap<String, (String, Option<Seen>)> = lines
            .iter()
            .zip(keys)
            .map(|(l, key)| (l.row_id.clone(), (key, l.seen)))
            .collect();
        let input = MatchInput {
            entries: self.entries_around(&lines, &accounts)?,
            cuotas: self.cuotas_on_cards_of(&lines)?,
            items: self.unpaid_items()?,
            accounts,
            lines,
        };
        match_lines(&input)
            .into_iter()
            .map(|m| {
                let (line_key, seen) = of_row
                    .get(&m.row_id)
                    .cloned()
                    .ok_or_else(|| ApiError::internal("a match for a row that was not asked"))?;
                Ok(ImportMatch {
                    batch_id: m.batch_id,
                    row_id: m.row_id,
                    line_key,
                    seen_before: seen.map(|s| match s {
                        Seen::Imported => ImportSeenBefore::Imported,
                        Seen::Skipped => ImportSeenBefore::Skipped,
                    }),
                    candidates: m.candidates,
                    proposal: m.proposal,
                })
            })
            .collect()
    }

    fn match_accounts(&self) -> Result<BTreeMap<String, AccountFacts>, ApiError> {
        let accounts = self.store.accounts()?;
        let facts = accounts.iter().map(|a| {
            let is_card = a.kind == "credit_card";
            let facts = AccountFacts {
                is_card,
                card_days: if is_card {
                    days_of(card_owner(a, &accounts))?
                } else {
                    None
                },
                is_app_owned: a.system_role.as_deref() == Some(RECEIVABLE),
            };
            Ok((a.id.clone(), facts))
        });
        facts.collect()
    }

    /// The live cuotas of every live purchase on the accounts that have a line with one.
    fn cuotas_on_cards_of(&self, lines: &[Line]) -> Result<Vec<RecordedCuota>, ApiError> {
        let accounts: BTreeSet<String> = lines
            .iter()
            .filter(|l| l.installment.is_some())
            .map(|l| l.account_id.clone())
            .collect();
        let plans = self.store.plans_on(&Vec::from_iter(accounts))?;
        let (plan_ids, entry_ids): (Vec<String>, Vec<String>) =
            plans.iter().map(|(p, e)| (p.id.clone(), e.clone())).unzip();
        let mut texts: HashMap<String, String> = self
            .store
            .entries_of(&entry_ids)?
            .into_iter()
            .map(|e| (e.id, e.description))
            .collect();
        let plans: HashMap<String, _> = plans
            .into_iter()
            .map(|(p, entry)| (p.id.clone(), (p, texts.remove(&entry).unwrap_or_default())))
            .collect();
        let mut installments = self.store.installments_of(&plan_ids)?;
        installments.retain(|i| !i.deleted);
        let ids: Vec<String> = installments.iter().map(|i| i.id.clone()).collect();
        let used: HashSet<String> = self.store.used_installments(&ids)?.into_iter().collect();
        installments
            .into_iter()
            .map(|i| {
                let (plan, text) = plans
                    .get(&i.plan_id)
                    .ok_or_else(|| ApiError::internal("a cuota with no purchase"))?;
                Ok(RecordedCuota {
                    is_used: used.contains(&i.id),
                    installment_id: i.id,
                    account_id: plan
                        .account_id
                        .clone()
                        .ok_or_else(|| ApiError::internal("a card's plan with no card"))?,
                    amount: Money::new(i.amount_minor, currency_code(&plan.currency_code)?),
                    number: u8::try_from(i.number).map_err(ApiError::internal)?,
                    total: u8::try_from(plan.installments).map_err(ApiError::internal)?,
                    due_month: i.due_month,
                    text: text.clone(),
                })
            })
            .collect()
    }

    fn lines_under_review(
        &self,
        accounts: &BTreeMap<String, AccountFacts>,
    ) -> Result<Vec<Line>, ApiError> {
        let labels: HashMap<(String, String, String), LabelRow> = self
            .store
            .staged_labels()?
            .into_iter()
            .map(|l| {
                let key = (l.batch_id.clone(), l.sheet_part.clone(), l.name_key.clone());
                (key, l)
            })
            .collect();
        let categories = self.categories()?;
        let mut lines = Vec::new();
        for mut row in self.store.staged_lines()? {
            // One archived meanwhile is missing.
            row.category_id = row
                .category_id
                .filter(|id| categories.refusal(id).is_none());
            // Of a workbook, whose lines always have a part, empty when it depends on the row.
            let label = match (&row.sheet_part, &row.source_category) {
                (Some(part), Some(name)) => {
                    labels.get(&(row.batch_id.clone(), part.clone(), normalize_name(name)))
                }
                _ => None,
            };
            // A label of the workbook that is not imported, or not said yet.
            if label.is_some_and(|l| l.kind.as_deref().is_none_or(|k| k == "skip")) {
                continue;
            }
            let account = row
                .account_id
                .clone()
                .or_else(|| label.and_then(|l| l.account_id.clone()))
                .or_else(|| row.batch_account_id.clone());
            let Some(account) = account.filter(|a| accounts.contains_key(a)) else {
                continue;
            };
            let is_savings = label.is_some_and(|l| l.kind.as_deref() == Some("savings"));
            // One date that can't be read doesn't stop the other rows. It is not repeated: it may
            // come from the file.
            if let Ok(date) = row.txn_date.parse() {
                lines.push(Line {
                    is_savings,
                    ..line(row, account, date)?
                });
            }
        }
        Ok(lines)
    }

    fn earlier_results(
        &self,
        keys: &[String],
    ) -> Result<HashMap<String, Vec<EarlierLineRow>>, ApiError> {
        let mut out: HashMap<String, Vec<EarlierLineRow>> = HashMap::new();
        for row in self.store.earlier_lines(keys)? {
            out.entry(row.line_key.clone()).or_default().push(row);
        }
        Ok(out)
    }

    /// The entries before `end` that may be the whole purchase of which a line is a later cuota
    /// (DEC-550): it can be years older than the file.
    fn whole_purchases_before(
        &self,
        lines: &[Line],
        end: Date,
    ) -> Result<BTreeSet<String>, ApiError> {
        let mut from = end;
        let mut wanted = BTreeSet::new();
        for l in lines {
            let cuota = card_cuota(true, l.amount, l.installment);
            let Some(purchase) = cuota.and_then(|c| l.whole_expense(c)) else {
                continue;
            };
            if purchase.from < end {
                from = from.min(purchase.from);
                let (least, most) = purchase.amounts.into_inner();
                wanted.insert((l.account_id.as_str(), least, most));
            }
        }
        if wanted.is_empty() {
            return Ok(BTreeSet::new());
        }
        // The widest range of amounts: one peso each way per cuota.
        let widest = 2 * i64::from(*INSTALLMENTS.end());
        let is_wanted = |p: &DatedPosting| {
            let minor = p.posting.amount_minor;
            let account = p.posting.account_id.as_deref();
            account.is_some_and(|a| {
                let near = (a, minor.saturating_sub(widest), i64::MIN)..=(a, minor, i64::MAX);
                wanted.range(near).any(|(_, _, most)| minor <= *most)
            })
        };
        let end = end.to_string();
        let postings = self.store.postings_between(&from.to_string(), &end)?;
        Ok(postings
            .into_iter()
            .filter(|p| p.entry_date < end && is_wanted(p))
            .map(|p| p.posting.entry_id)
            .collect())
    }

    /// The live entries dated around the lines, and the earlier ones that still matter: those
    /// that paid a recurring item whose window was still open around them (DEC-525), and those
    /// that may be the whole purchase of a later cuota.
    fn entries_around(
        &self,
        lines: &[Line],
        accounts: &BTreeMap<String, AccountFacts>,
    ) -> Result<Vec<RecordedEntry>, ApiError> {
        let dates = lines.iter().map(|l| l.date);
        let (Some(first), Some(last)) = (dates.clone().min(), dates.max()) else {
            return Ok(Vec::new());
        };
        let from_date = first.add_days(-DAYS_AROUND).unwrap_or(first);
        let from = from_date.to_string();
        // Up to the day before this one, also a day that its month doesn't have.
        let end_date = last.add_days(DAYS_AROUND + 1);
        // After the last day there is, this sorts after all of them.
        let end = end_date.map_or_else(|| "9999-12-32".to_owned(), |end| end.to_string());
        let mut paid = self.paid_items()?;
        let is_still_open = |p: &Payment| {
            let end = window_end(p.item.occurrence_date, p.item.window_days);
            end.is_none_or(|end| end >= from_date)
        };
        // Without its date, the line of a payment that may matter would be counted twice.
        let is_unknown = |p: &Payment| {
            let (first, last) = p.dates;
            let is_open = is_still_open(p);
            let may_matter =
                end_date.is_none_or(|end| first < end) && (last >= from_date || is_open);
            may_matter && (first != last || is_open && !p.is_item_readable)
        };
        if paid.values().any(is_unknown) {
            return Err(unreadable_date());
        }
        let mut earlier = self.whole_purchases_before(lines, from_date)?;
        let still_open = paid
            .iter()
            .filter(|(_, p)| p.dates.1 < from_date && is_still_open(p));
        earlier.extend(still_open.map(|(id, _)| id.clone()));
        let earlier: Vec<String> = earlier.into_iter().collect();
        let mut postings = self.store.postings_between(&from, &end)?;
        postings.retain(|p| p.entry_date < end);
        postings.extend(self.store.postings_of_entries(&earlier)?);
        let mut legs: BTreeMap<String, Vec<DatedPosting>> = BTreeMap::new();
        for p in postings {
            legs.entry(p.posting.entry_id.clone()).or_default().push(p);
        }
        let ids: Vec<String> = legs.keys().cloned().collect();
        let shared: HashSet<String> = self
            .store
            .entry_shares_of(&ids)?
            .into_iter()
            .map(|s| s.entry_id)
            .collect();
        let mut used: HashMap<String, Vec<UsedSideRow>> = HashMap::new();
        for side in self.store.used_sides(&ids)? {
            used.entry(side.entry_id.clone()).or_default().push(side);
        }
        let kinds: HashMap<String, mrk_domain::CategoryKind> = self
            .store
            .category_rows()?
            .into_iter()
            .map(|c| Ok((c.id, domain_kind(&c.kind)?)))
            .collect::<Result<_, ApiError>>()?;
        // "Por cobrar" is the app's: an entry with it is not a transfer between two accounts.
        let is_app_owned = |id: &str| accounts.get(id).is_some_and(|a| a.is_app_owned);
        let mut out = Vec::with_capacity(ids.len());
        for e in self.store.entries_of(&ids)? {
            let legs = legs.remove(&e.id).unwrap_or_default();
            let payment = paid.remove(&e.id);
            let mut entry = RecordedEntry {
                // Without it, its bank line would be counted twice.
                date: stored_date(&e.entry_date)?,
                entry_type: entry_type(&e.kind)?,
                sides: Vec::new(),
                categories: Vec::new(),
                is_shared: shared.contains(&e.id),
                is_reconciled: false,
                paid: payment.map(|p| p.item),
                text: e.description,
                id: e.id,
            };
            for DatedPosting { posting: p, .. } in legs {
                let amount = Money::new(p.amount_minor, currency_code(&p.currency_code)?);
                entry.is_reconciled |= p.status.as_deref() == Some("reconciled");
                if let Some(account_id) = p.account_id.filter(|a| !is_app_owned(a)) {
                    // A row that doesn't say its account may stand for any side.
                    let uses = used.get(&entry.id).into_iter().flatten();
                    let uses =
                        uses.filter(|u| u.account_id.as_ref().is_none_or(|a| *a == account_id));
                    entry.sides.push(RecordedSide {
                        used_by: uses
                            .map(|u| EarlierUse {
                                kind: if u.is_workbook {
                                    FileKind::Workbook
                                } else {
                                    FileKind::Statement
                                },
                                date: u.txn_date.as_ref().and_then(|d| d.parse().ok()),
                            })
                            .collect(),
                        account_id,
                        amount,
                    });
                } else if let Some(category) = p.category_id {
                    let kind = kinds.get(&category).copied();
                    entry.categories.push(RecordedCategory {
                        kind: kind.ok_or_else(|| ApiError::internal("a leg with no category"))?,
                        amount,
                    });
                }
            }
            out.push(entry);
        }
        Ok(out)
    }
}

fn line_key(identity: &str) -> String {
    Uuid::new_v5(&LINE_NAMESPACE, identity.as_bytes()).to_string()
}

fn line(row: StagedLineRow, account_id: String, date: Date) -> Result<Line, ApiError> {
    let is_decided = row.decided_by.as_deref() == Some("user");
    let held = is_decided.then(|| match row.decision.as_str() {
        "merge" | "convert" => row.matched_entry_id.map_or(Held::Nothing, Held::Entry),
        "transfer" => row.paired_row_id.map_or(Held::Nothing, Held::Row),
        "installment_known" => row.installment_id.map_or(Held::Nothing, Held::Installment),
        "create" => row.recurring_rule_id.map_or(Held::Nothing, Held::Recurring),
        "skip" => Held::Omitted,
        "pending" => Held::Undecided,
        _ => Held::Nothing,
    });
    let small = |n: i64| u8::try_from(n).ok();
    Ok(Line {
        date,
        amount: Money::new(row.amount_minor, currency_code(&row.currency_code)?),
        installment: row
            .installment_no
            .and_then(small)
            .zip(row.installment_total.and_then(small)),
        // The file's name may still have to be matched, but it is there. A suggestion is a guess.
        has_category: row
            .source_category
            .as_ref()
            .is_some_and(|c| !c.trim().is_empty())
            || (row.category_id.is_some() && row.category_source.as_deref() != Some("suggested")),
        row_id: row.id,
        batch_id: row.batch_id,
        row_no: row.row_no,
        account_id,
        text: row.description,
        label: row.sheet_part.map(|part| SheetLabel {
            part,
            name: row.source_category.unwrap_or_default(),
        }),
        is_savings: false,
        is_flipped: row.is_flipped,
        seen: None,
        held,
    })
}

fn earlier_result(row: &EarlierLineRow) -> EarlierLine {
    let is_live = match row.decision.as_str() {
        "skip" if row.decided_by.as_deref() == Some("user") => return EarlierLine::SkippedByUser,
        "skip" | "pending" => return EarlierLine::SkippedByApp,
        // The user said it was already counted; nothing was written that could go.
        "in_opening_balance" => true,
        "installment_known" => row.has_live_installment,
        _ => row.live_entry_id.is_some(),
    };
    if is_live {
        EarlierLine::Kept
    } else {
        EarlierLine::Gone
    }
}

fn entry_type(kind: &str) -> Result<EntryType, ApiError> {
    Ok(match kind {
        "regular" => EntryType::Regular,
        "opening_balance" => EntryType::OpeningBalance,
        "adjustment" => EntryType::Adjustment,
        "settlement" => EntryType::Settlement,
        "installment_purchase" => EntryType::InstallmentPurchase,
        "fx_exchange" => EntryType::FxExchange,
        _ => return Err(ApiError::internal("an entry of an unknown kind")),
    })
}

/// A stored date. The error doesn't repeat it.
pub(crate) fn stored_date(text: &str) -> Result<Date, ApiError> {
    text.parse().map_err(|_| unreadable_date())
}

pub(crate) fn unreadable_date() -> ApiError {
    ApiError::internal("a stored date is not a civil date")
}

#[cfg(test)]
mod tests {
    use super::line_key;

    /// F56: keys are stored, so a change here would make every imported line look new. What goes
    /// into them is fixed in `mrk-domain`'s `f56_…`.
    #[test]
    fn a_line_always_has_the_same_key() {
        let bank = line_key("1|checking|2026-11-10|-800|CLP|0/0||bus ficticio");
        assert_eq!(bank, "ce1ca27d-6161-5d13-ad04-b6b0751274f5");
        let workbook = line_key("2|checking|2026-11-10|-800|CLP|0/0|expense 3:luz|nota");
        assert_eq!(workbook, "b92cd309-e574-55a1-8f27-5f5b0c81a66c");
    }
}
