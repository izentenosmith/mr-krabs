//! From posting rows to what reports add up (DEC-29 Q7/Q8): category actuals and saved
//! amounts in the base currency, for one viewer and one date range.
//!
//! **Budget mode (DEC-100 Q2, DEC-102 Q5, ADR-0013).** An installment purchase is one entry;
//! its plan's own mode decides where its category legs count. `at_purchase`: on the entry
//! date, like any entry. `per_installment`: in each installment's due month, on the entry's
//! day of month clamped to that month, both legs (price and interest) spread so that each
//! leg's parts add up to the leg and each installment's parts add up to the installment
//! ([`spread`]). Only the parts dated in the range count. A plan whose schedule does not add
//! up to its entry's category legs (which no command writes) is placed on the entry date.

use std::collections::{BTreeMap, BTreeSet};

use mrk_money::{CurrencyCode, Money};

use super::period::{DateRange, Month, day_of};
use super::{
    BudgetMode, CategoryTree, ReportAccount, ReportData, ReportError, ReportPlan, ReportPosting,
    Viewer,
};
use crate::category::CategoryKind;
use crate::date::validate_civil_date;
use crate::ledger::Leg;

/// What one category leg adds to its category's actual: expense legs as they are (a refund
/// is negative), income legs negated so income reads positive.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct CategoryFlow<'a> {
    pub month: Month,
    pub day: u32,
    pub category: &'a str,
    pub kind: CategoryKind,
    pub actual: Money,
}

/// Money moved by a transfer into (+) or out of (−) a savings or investment account.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedFlow {
    pub month: Month,
    pub amount: Money,
}

/// What a left-out leg would have added to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Counts {
    Category(CategoryKind),
    Saved,
}

/// A leg that would count but is not in the base currency (DEC-29 Q8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LeftOut<'a> {
    pub entry_id: &'a str,
    pub currency: CurrencyCode,
    pub counts: Counts,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flows<'a> {
    pub categories: Vec<CategoryFlow<'a>>,
    pub saved: Vec<SavedFlow>,
    pub left_out: Vec<LeftOut<'a>>,
}

impl Flows<'_> {
    /// Entries left out per currency, among the legs `relevant` keeps; each entry once.
    pub fn left_out_entries(
        &self,
        relevant: impl Fn(Counts) -> bool,
    ) -> BTreeMap<CurrencyCode, u32> {
        let mut entries: BTreeMap<CurrencyCode, BTreeSet<&str>> = BTreeMap::new();
        for l in self.left_out.iter().filter(|l| relevant(l.counts)) {
            entries.entry(l.currency).or_default().insert(l.entry_id);
        }
        entries
            .into_iter()
            .map(|(c, ids)| (c, u32::try_from(ids.len()).unwrap_or(u32::MAX)))
            .collect()
    }
}

/// Reads the postings of `data` that fall in `range` and in the viewer's view.
///
/// An entry's category legs count when one of its account legs is in view; a transfer (no
/// category leg) is never income or expense and only moves "saved". Opening-balance entries
/// never count (M1/DEC-4, ADR-0011).
pub(crate) fn flows<'a>(
    data: &'a ReportData,
    tree: &CategoryTree,
    viewer: &Viewer,
    range: &DateRange,
) -> Result<Flows<'a>, ReportError> {
    let accounts: BTreeMap<&str, &ReportAccount> =
        data.accounts.iter().map(|a| (a.id.as_str(), a)).collect();
    let spread_plans: BTreeMap<&str, &ReportPlan> = data
        .plans
        .iter()
        .filter(|p| p.budget_mode == BudgetMode::PerInstallment)
        .map(|p| (p.entry_id.as_str(), p))
        .collect();
    let mut entries: BTreeMap<&str, Vec<&ReportPosting>> = BTreeMap::new();
    for p in &data.postings {
        if !p.opening_balance
            && validate_civil_date(&p.entry_date).is_ok()
            && (range.contains(&p.entry_date) || spread_plans.contains_key(p.entry_id.as_str()))
        {
            entries.entry(p.entry_id.as_str()).or_default().push(p);
        }
    }

    // An account leg's account, when it is known and in the viewer's view.
    let account_in_view = |id: &str| accounts.get(id).copied().filter(|a| viewer.sees(&a.scope));

    let mut out = Flows::default();
    for legs in entries.values() {
        let entry_in_view = legs
            .iter()
            .any(|p| matches!(&p.leg, Leg::Account(id) if account_in_view(id).is_some()));
        if !entry_in_view {
            continue;
        }
        let transfer = !legs.iter().any(|p| matches!(p.leg, Leg::Category(_)));
        if transfer {
            if !range.contains(&legs[0].entry_date) {
                continue;
            }
            // Saved = the net of the in-view saving-account legs of a transfer: into savings
            // is +, out is −, savings ↔ savings nets to 0, a card payment has none. A transfer
            // with a saving leg in another currency, in any scope, is left out of saved in
            // every view (never half-counted, so views still add up: F2, F20); a view that
            // sees one of its saving legs counts it once per foreign currency (F21).
            let saving_leg = |p: &ReportPosting, in_view: bool| match &p.leg {
                Leg::Account(id) if in_view => {
                    account_in_view(id).is_some_and(|a| a.kind.is_saving())
                }
                Leg::Account(id) => accounts
                    .get(id.as_str())
                    .is_some_and(|a| a.kind.is_saving()),
                _ => false,
            };
            // An FX exchange with one side in the base currency (DEC-114): each in-view
            // saving leg counts in base — a base leg as it is, a foreign one as the base FX
            // leg's size with the saving leg's sign (into savings +, out −).
            if let Some(fx) = legs
                .iter()
                .find(|p| p.leg == Leg::FxTrading && p.amount.currency == data.base)
            {
                for p in legs.iter().filter(|p| saving_leg(p, true)) {
                    let amount = if p.amount.currency == data.base {
                        p.amount
                    } else if (p.amount.minor > 0) == (fx.amount.minor > 0) {
                        fx.amount
                    } else {
                        fx.amount.checked_neg()?
                    };
                    out.saved.push(SavedFlow {
                        month: Month::of_date(&p.entry_date),
                        amount,
                    });
                }
                continue;
            }
            let foreign: BTreeSet<CurrencyCode> = legs
                .iter()
                .filter(|p| p.amount.currency != data.base && saving_leg(p, false))
                .map(|p| p.amount.currency)
                .collect();
            let saving: Vec<&&ReportPosting> =
                legs.iter().filter(|p| saving_leg(p, true)).collect();
            if foreign.is_empty() {
                out.saved.extend(saving.iter().map(|p| SavedFlow {
                    month: Month::of_date(&p.entry_date),
                    amount: p.amount,
                }));
            } else if let Some(p) = saving.first() {
                out.left_out
                    .extend(foreign.into_iter().map(|currency| LeftOut {
                        entry_id: &p.entry_id,
                        currency,
                        counts: Counts::Saved,
                    }));
            }
            continue;
        }
        let plan = spread_plans.get(legs[0].entry_id.as_str()).copied();
        for part in placed(legs, plan, range) {
            let Leg::Category(id) = &part.leg.leg else {
                continue;
            };
            let Some(row) = tree.get(id) else { continue };
            if part.amount.currency != data.base {
                out.left_out.push(LeftOut {
                    entry_id: &part.leg.entry_id,
                    currency: part.amount.currency,
                    counts: Counts::Category(row.kind),
                });
                continue;
            }
            let actual = match row.kind {
                CategoryKind::Expense => part.amount,
                CategoryKind::Income => part.amount.checked_neg()?,
            };
            out.categories.push(CategoryFlow {
                month: part.month,
                day: part.day,
                category: id,
                kind: row.kind,
                actual,
            });
        }
    }
    Ok(out)
}

/// A category leg, or the part of one, where a report places it.
struct Placed<'a> {
    leg: &'a ReportPosting,
    month: Month,
    day: u32,
    amount: Money,
}

/// Where an entry's category legs count, keeping the parts dated in `range`: spread over the
/// plan's installments when `plan` is a per-installment plan whose schedule fits the legs,
/// else on the entry date.
fn placed<'a>(
    legs: &[&'a ReportPosting],
    plan: Option<&ReportPlan>,
    range: &DateRange,
) -> Vec<Placed<'a>> {
    let category_legs: Vec<&ReportPosting> = legs
        .iter()
        .copied()
        .filter(|p| matches!(p.leg, Leg::Category(_)))
        .collect();
    let entry_date = &legs[0].entry_date;
    let schedule = plan.and_then(|plan| {
        let amounts: Vec<Money> = category_legs.iter().map(|p| p.amount).collect();
        let installments: Vec<Money> = plan.installments.iter().map(|i| i.amount).collect();
        spread(&amounts, &installments).map(|parts| (plan, parts))
    });
    let Some((plan, parts)) = schedule else {
        if !range.contains(entry_date) {
            return Vec::new();
        }
        return category_legs
            .into_iter()
            .map(|leg| Placed {
                leg,
                month: Month::of_date(entry_date),
                day: day_of(entry_date),
                amount: leg.amount,
            })
            .collect();
    };
    let purchase_day = day_of(entry_date);
    let mut out = Vec::new();
    for (leg, leg_parts) in category_legs.into_iter().zip(parts) {
        for (installment, amount) in plan.installments.iter().zip(leg_parts) {
            let month = installment.due_month;
            let day = purchase_day.min(month.days());
            if range.contains(&format!("{month}-{day:02}")) {
                out.push(Placed {
                    leg,
                    month,
                    day,
                    amount,
                });
            }
        }
    }
    out
}

/// Splits each of an entry's category `legs` over the `installments`: `parts[leg][i]`.
///
/// The legs, largest first (ties in their given order), each take their share of what is
/// left of every installment, by `Money::allocate` (largest remainder) with those remainders
/// as weights. So every leg's parts add up to the leg, and — the legs adding up to the
/// schedule — every installment's parts add up to the installment (the last leg takes exactly
/// what is left), none negative. `None` when the schedule does not fit: no installment, mixed
/// currencies, a negative amount, or legs that do not add up to the installments.
pub(crate) fn spread(legs: &[Money], installments: &[Money]) -> Option<Vec<Vec<Money>>> {
    let currency = installments.first()?.currency;
    let mut left = installments
        .iter()
        .map(|a| (a.currency == currency).then(|| u64::try_from(a.minor).ok())?)
        .collect::<Option<Vec<u64>>>()?;
    let mut legs_total: u64 = 0;
    for leg in legs {
        if leg.currency != currency {
            return None;
        }
        legs_total = legs_total.checked_add(u64::try_from(leg.minor).ok()?)?;
    }
    if legs_total != left.iter().try_fold(0u64, |s, a| s.checked_add(*a))? {
        return None;
    }
    let mut order: Vec<usize> = (0..legs.len()).collect();
    order.sort_by_key(|&j| std::cmp::Reverse(legs[j].minor));
    let mut parts = vec![Vec::new(); legs.len()];
    for j in order {
        let split = if legs[j].minor == 0 {
            vec![Money::zero(currency); left.len()]
        } else {
            legs[j].allocate(&left).ok()?
        };
        for (l, part) in left.iter_mut().zip(&split) {
            *l = l.checked_sub(u64::try_from(part.minor).ok()?)?;
        }
        parts[j] = split;
    }
    Some(parts)
}
