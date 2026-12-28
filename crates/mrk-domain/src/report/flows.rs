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
//!
//! **Other currencies (DEC-100 Q3, ADR-0014).** Each category leg and saving leg not in the
//! base currency is converted once, with the latest rate on or before its entry's date, half
//! to even; a per-installment plan spreads the converted legs (Q-fx-reports-2, option A), so
//! both modes give the same total. A leg with no such rate is left out and counted, as in M2.

use std::collections::{BTreeMap, BTreeSet};

use mrk_money::{CurrencyCode, Money};

use crate::fx::Rates;

use super::period::{DateRange, Month, day_of};
use super::share::{AccountLeg, Portion};
use super::{
    BudgetMode, CategoryTree, ReportAccount, ReportData, ReportError, ReportPlan, ReportPosting,
    ReportShare, Scope, Viewer,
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

/// A leg in another currency than the base: converted, or left out for want of a rate.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Foreign<'a> {
    pub entry_id: &'a str,
    pub currency: CurrencyCode,
    pub counts: Counts,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Flows<'a> {
    pub categories: Vec<CategoryFlow<'a>>,
    pub saved: Vec<SavedFlow>,
    /// Legs with no rate on or before their date (`excluded`).
    pub left_out: Vec<Foreign<'a>>,
    /// Legs converted into the base currency (`converted`).
    pub converted: Vec<Foreign<'a>>,
}

impl Flows<'_> {
    /// Entries left out per currency, among the legs `relevant` keeps; each entry once.
    pub fn left_out_entries(
        &self,
        relevant: impl Fn(Counts) -> bool,
    ) -> BTreeMap<CurrencyCode, u32> {
        entries_per_currency(&self.left_out, relevant)
    }

    /// Entries converted per currency, among the legs `relevant` keeps; each entry once.
    pub fn converted_entries(
        &self,
        relevant: impl Fn(Counts) -> bool,
    ) -> BTreeMap<CurrencyCode, u32> {
        entries_per_currency(&self.converted, relevant)
    }
}

fn entries_per_currency(
    legs: &[Foreign<'_>],
    relevant: impl Fn(Counts) -> bool,
) -> BTreeMap<CurrencyCode, u32> {
    let mut entries: BTreeMap<CurrencyCode, BTreeSet<&str>> = BTreeMap::new();
    for l in legs.iter().filter(|l| relevant(l.counts)) {
        entries.entry(l.currency).or_default().insert(l.entry_id);
    }
    entries
        .into_iter()
        .map(|(c, ids)| (c, u32::try_from(ids.len()).unwrap_or(u32::MAX)))
        .collect()
}

/// Reads the postings of `data` that fall in `range` and in the viewer's view.
///
/// An entry's category legs count as [`Viewer::portion`] says: unshared, when one of its
/// account legs is in view, at full; shared, at full in Household and Combined and at my
/// piece in Personal (DEC-200 Q2). Each leg is converted, then placed by budget mode, then
/// scaled (DEC-202 Q7). A transfer (no category leg) is never income or expense and only
/// moves "saved", by its account legs alone. Opening-balance entries never count (M1/DEC-4,
/// ADR-0011).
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

    let mut shares: BTreeMap<&str, Vec<&ReportShare>> = BTreeMap::new();
    for s in &data.shares {
        shares.entry(s.entry_id.as_str()).or_default().push(s);
    }

    // An account leg's account, when it is known and in the viewer's view.
    let account_in_view = |id: &str| accounts.get(id).copied().filter(|a| viewer.sees(&a.scope));

    let mut out = Flows::default();
    for legs in entries.values() {
        let transfer = !legs.iter().any(|p| matches!(p.leg, Leg::Category(_)));
        if transfer {
            let entry_in_view = legs
                .iter()
                .any(|p| matches!(&p.leg, Leg::Account(id) if account_in_view(id).is_some()));
            if !entry_in_view {
                continue;
            }
            if !range.contains(&legs[0].entry_date) {
                continue;
            }
            // Saved = the net of the in-view saving-account legs of a transfer: into savings
            // is +, out is −, savings ↔ savings nets to 0, a card payment has none. A saving
            // leg in another currency is converted at the entry's date; a transfer with such a
            // leg, in any scope, that has no rate is left out of saved in every view (never
            // half-counted, so views still add up: F2, F20); a view that sees one of its
            // saving legs counts it once per foreign currency (F21).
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
            let date = &legs[0].entry_date;
            let (mut foreign, mut missing) = (BTreeSet::new(), BTreeSet::new());
            for p in legs
                .iter()
                .filter(|p| p.amount.currency != data.base && saving_leg(p, false))
            {
                // Any scope can leave the transfer out (A3); `converted` lists only what
                // this view counts.
                if saving_leg(p, true) {
                    foreign.insert(p.amount.currency);
                }
                if data.rates.convert(p.amount, data.base, date)?.is_none() {
                    missing.insert(p.amount.currency);
                }
            }
            let saving: Vec<&&ReportPosting> =
                legs.iter().filter(|p| saving_leg(p, true)).collect();
            let Some(first) = saving.first() else {
                continue;
            };
            let foreign_legs = |currencies: BTreeSet<CurrencyCode>| {
                currencies.into_iter().map(|currency| Foreign {
                    entry_id: &first.entry_id,
                    currency,
                    counts: Counts::Saved,
                })
            };
            if !missing.is_empty() {
                out.left_out.extend(foreign_legs(missing));
                continue;
            }
            for p in &saving {
                // Every foreign saving leg has a rate here.
                if let Some(amount) = data.rates.convert(p.amount, data.base, date)? {
                    out.saved.push(SavedFlow {
                        month: Month::of_date(date),
                        amount,
                    });
                }
            }
            out.converted.extend(foreign_legs(foreign));
            continue;
        }
        let known = account_legs(legs, &accounts, data.hidden_scope.as_ref());
        let entry_shares = shares
            .get(legs[0].entry_id.as_str())
            .map_or(&[][..], Vec::as_slice);
        let Some(portion) = viewer.portion(&known, entry_shares) else {
            continue;
        };
        let plan = spread_plans.get(legs[0].entry_id.as_str()).copied();
        let mut parts = placed(legs, plan, &data.rates, data.base)?;
        scale(&mut parts, &portion)?;
        for part in parts {
            if !range.contains(&format!("{}-{:02}", part.month, part.day)) {
                continue;
            }
            let Leg::Category(id) = &part.leg.leg else {
                continue;
            };
            let Some(row) = tree.get(id) else { continue };
            let foreign = Foreign {
                entry_id: &part.leg.entry_id,
                currency: part.leg.amount.currency,
                counts: Counts::Category(row.kind),
            };
            let Some(amount) = part.amount else {
                out.left_out.push(foreign);
                continue;
            };
            if foreign.currency != data.base {
                out.converted.push(foreign);
            }
            let actual = match row.kind {
                CategoryKind::Expense => amount,
                CategoryKind::Income => amount.checked_neg()?,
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

/// An entry's account legs on known accounts, in posting order; a hidden one is in
/// `hidden_scope`.
pub(crate) fn account_legs<'a>(
    legs: &[&ReportPosting],
    accounts: &BTreeMap<&str, &'a ReportAccount>,
    hidden_scope: Option<&'a Scope>,
) -> Vec<AccountLeg<'a>> {
    legs.iter()
        .filter_map(|p| {
            let scope = match &p.leg {
                Leg::Account(id) => &accounts.get(id.as_str())?.scope,
                Leg::Hidden => hidden_scope?,
                Leg::Category(_) | Leg::FxTrading => return None,
            };
            Some(AccountLeg {
                scope,
                outflow: p.amount.minor < 0,
            })
        })
        .collect()
}

/// Scales an entry's placed parts to the viewer's `portion`: the parts with a rate, all in
/// the base currency, together; a part with no rate stays `None`, left out in every view
/// that sees the entry.
fn scale(parts: &mut [Placed<'_>], portion: &Portion) -> Result<(), ReportError> {
    let mut converted: Vec<&mut Placed<'_>> =
        parts.iter_mut().filter(|p| p.amount.is_some()).collect();
    let amounts: Vec<Money> = converted.iter().filter_map(|p| p.amount).collect();
    for (part, amount) in converted.iter_mut().zip(portion.apply(&amounts)?) {
        part.amount = Some(amount);
    }
    Ok(())
}

/// A category leg, or the part of one, where a report places it, with its amount in the
/// base currency (`None`: no rate on or before the entry's date).
struct Placed<'a> {
    leg: &'a ReportPosting,
    month: Month,
    day: u32,
    amount: Option<Money>,
}

/// Where an entry's category legs count, every part wherever it is dated (the caller keeps
/// the parts in its range): spread over the plan's installments when `plan` is a
/// per-installment plan whose schedule fits the legs, else on the entry date. Each leg is
/// converted once into `base` at the entry date; a plan spreads the converted legs, its
/// installments' own amounts giving each part its weight.
fn placed<'a>(
    legs: &[&'a ReportPosting],
    plan: Option<&ReportPlan>,
    rates: &Rates,
    base: CurrencyCode,
) -> Result<Vec<Placed<'a>>, ReportError> {
    let category_legs: Vec<&ReportPosting> = legs
        .iter()
        .copied()
        .filter(|p| matches!(p.leg, Leg::Category(_)))
        .collect();
    let entry_date = &legs[0].entry_date;
    let converted = category_legs
        .iter()
        .map(|p| rates.convert(p.amount, base, entry_date))
        .collect::<Result<Vec<_>, _>>()?;
    let schedule = plan
        .filter(|plan| {
            let amounts: Vec<Money> = category_legs.iter().map(|p| p.amount).collect();
            let installments: Vec<Money> = plan.installments.iter().map(|i| i.amount).collect();
            spread(&amounts, &installments).is_some()
        })
        .and_then(|plan| Some((plan, spread_converted(&converted, plan)?)));
    let Some((plan, parts)) = schedule else {
        return Ok(category_legs
            .into_iter()
            .zip(converted)
            .map(|(leg, amount)| Placed {
                leg,
                month: Month::of_date(entry_date),
                day: day_of(entry_date),
                amount,
            })
            .collect());
    };
    let purchase_day = day_of(entry_date);
    let mut out = Vec::new();
    for (leg, leg_parts) in category_legs.into_iter().zip(parts) {
        for (installment, amount) in plan.installments.iter().zip(leg_parts) {
            let month = installment.due_month;
            out.push(Placed {
                leg,
                month,
                day: purchase_day.min(month.days()),
                amount,
            });
        }
    }
    Ok(out)
}

/// The converted legs of a plan that fits them, spread over its installments: their converted
/// total is split with the installments' own amounts as weights, then [`spread`] as in the
/// base currency (where the split gives the installments back unchanged). With a leg that has
/// no rate every part is `None`, still placed so that only parts in range count as left out.
/// `None` when the converted legs cannot be spread (never for legs that fit the plan).
fn spread_converted(
    converted: &[Option<Money>],
    plan: &ReportPlan,
) -> Option<Vec<Vec<Option<Money>>>> {
    let n = plan.installments.len();
    let Some(legs) = converted.iter().copied().collect::<Option<Vec<Money>>>() else {
        return Some(vec![vec![None; n]; converted.len()]);
    };
    let currency = legs.first()?.currency;
    let total = legs
        .iter()
        .try_fold(Money::zero(currency), |s, l| s.checked_add(*l).ok())?;
    let weights = plan
        .installments
        .iter()
        .map(|i| u64::try_from(i.amount.minor).ok())
        .collect::<Option<Vec<u64>>>()?;
    let installments = if total.minor == 0 {
        vec![Money::zero(currency); n]
    } else {
        total.allocate(&weights).ok()?
    };
    let parts = spread(&legs, &installments)?;
    Some(
        parts
            .into_iter()
            .map(|p| p.into_iter().map(Some).collect())
            .collect(),
    )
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
