//! Net worth over time (FR-RP-01, DEC-103 Q9): assets, liabilities and net worth at each
//! month's end, each balance converted at the point's date (ADR-0014).

use std::collections::{BTreeMap, BTreeSet};

use mrk_money::{CurrencyCode, Money};

use super::period::{DateRange, Month};
use super::{Excluded, ReportAccount, ReportError, Viewer, excluded_list};
use crate::balance::BalanceRow;
use crate::date::validate_civil_date;
use crate::fx::Rates;
use crate::ledger::Leg;

/// What net worth reads: the accounts (archived ones included: history keeps them), every
/// account leg with its entry's date, and the rates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetWorthData<'a> {
    pub base: CurrencyCode,
    pub accounts: &'a [ReportAccount],
    pub legs: &'a [BalanceRow],
    pub rates: &'a Rates,
}

/// Balances at `date`, in the base currency: `liabilities` positive (what is owed),
/// `net_worth` = assets − liabilities.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetWorthPoint {
    pub month: Month,
    pub date: String,
    pub assets: Money,
    pub liabilities: Money,
    pub net_worth: Money,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NetWorth {
    pub points: Vec<NetWorthPoint>,
    /// Accounts whose balance had no rate on or before some point's date, per currency.
    pub excluded: Vec<Excluded>,
    /// Accounts whose balance was converted at some point, per currency.
    pub converted: Vec<Excluded>,
    /// No account in view has a non-zero balance at any point (X-103).
    pub is_empty: bool,
}

/// Net worth for `viewer`, one point per month `from..=to` (`InvalidRange` when `to` is
/// before `from`), dated at the month's last day, or at `today` for `today`'s month
/// (`InvalidDate` unless a civil date).
///
/// Each account in view counts its live legs dated on or before the point (opening balances
/// included), converted into the base currency with the latest rate on or before the point's
/// date, half to even; a balance with no such rate is left out of that point and its account
/// counted in `excluded`. Cards, loans, mortgages and other liabilities are liabilities
/// (cards owe their future installments: a purchase owes its total), every other kind an
/// asset. The legs are swept once in date order, not summed again per point.
pub fn net_worth(
    data: &NetWorthData<'_>,
    viewer: &Viewer,
    from: Month,
    to: Month,
    today: &str,
) -> Result<NetWorth, ReportError> {
    validate_civil_date(today).map_err(|_| ReportError::InvalidDate(today.to_owned()))?;
    if to < from {
        return Err(ReportError::InvalidRange {
            from: from.to_string(),
            to: to.to_string(),
        });
    }
    let base = data.base;
    let current = Month::of_date(today);
    let in_view: Vec<&ReportAccount> = data
        .accounts
        .iter()
        .filter(|a| viewer.sees(&a.scope))
        .collect();
    let mut legs: Vec<(&str, &str, Money)> = data
        .legs
        .iter()
        .filter(|r| r.live && validate_civil_date(&r.entry_date).is_ok())
        .filter_map(|r| match &r.posting.leg {
            Leg::Account(id) => Some((r.entry_date.as_str(), id.as_str(), r.posting.amount)),
            _ => None,
        })
        .collect();
    legs.sort_by(|a, b| a.0.cmp(b.0));

    let mut balances: BTreeMap<&str, Money> = BTreeMap::new();
    let mut next = 0;
    let mut excluded: BTreeMap<CurrencyCode, BTreeSet<&str>> = BTreeMap::new();
    let mut converted: BTreeMap<CurrencyCode, BTreeSet<&str>> = BTreeMap::new();
    let mut is_empty = true;
    let mut points = Vec::new();
    for month in DateRange::of_months(from, to).months() {
        let date = if month == current {
            today.to_owned()
        } else {
            month.last_day()
        };
        while let Some(&(leg_date, account, amount)) = legs.get(next) {
            if leg_date > date.as_str() {
                break;
            }
            match balances.get_mut(account) {
                Some(sum) => *sum = sum.checked_add(amount)?,
                None => {
                    balances.insert(account, amount);
                }
            }
            next += 1;
        }
        let (mut assets, mut liabilities) = (Money::zero(base), Money::zero(base));
        for account in &in_view {
            let Some(&balance) = balances.get(account.id.as_str()) else {
                continue;
            };
            if balance.minor == 0 {
                continue;
            }
            is_empty = false;
            let Some(amount) = data.rates.convert(balance, base, &date)? else {
                excluded
                    .entry(balance.currency)
                    .or_default()
                    .insert(&account.id);
                continue;
            };
            if balance.currency != base {
                converted
                    .entry(balance.currency)
                    .or_default()
                    .insert(&account.id);
            }
            if account.kind.is_liability() {
                liabilities = liabilities.checked_sub(amount)?;
            } else {
                assets = assets.checked_add(amount)?;
            }
        }
        points.push(NetWorthPoint {
            month,
            net_worth: assets.checked_sub(liabilities)?,
            date,
            assets,
            liabilities,
        });
    }
    let counted = |m: BTreeMap<CurrencyCode, BTreeSet<&str>>| {
        excluded_list(
            m.into_iter()
                .map(|(c, ids)| (c, u32::try_from(ids.len()).unwrap_or(u32::MAX)))
                .collect(),
        )
    };
    Ok(NetWorth {
        points,
        excluded: counted(excluded),
        converted: counted(converted),
        is_empty,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ledger::Posting;
    use crate::report::{AccountKind, Scope, View};
    use mrk_money::{Currency, Decimal, FxRate};
    use proptest::prelude::*;

    const CLP: CurrencyCode = Currency::CLP.code;
    const USD: CurrencyCode = Currency::USD.code;

    fn account(id: &str, kind: AccountKind) -> ReportAccount {
        ReportAccount {
            id: id.into(),
            kind,
            scope: Scope::Household,
        }
    }

    fn leg(account: &str, date: &str, minor: i64, currency: CurrencyCode) -> BalanceRow {
        BalanceRow {
            posting: Posting::account(account, Money::new(minor, currency)),
            entry_date: date.into(),
            live: true,
        }
    }

    fn viewer() -> Viewer {
        Viewer {
            view: View::Combined,
            me: "m".into(),
        }
    }

    fn usd_rate(date: &str, value: &str) -> (String, FxRate) {
        (
            date.into(),
            FxRate::new(
                Currency::USD,
                Currency::CLP,
                value.parse::<Decimal>().unwrap(),
            )
            .unwrap(),
        )
    }

    fn m(s: &str) -> Month {
        Month::parse(s).unwrap()
    }

    #[test]
    fn points_are_month_ends_and_today_for_the_current_month() {
        let accounts = [account("a", AccountKind::Checking)];
        let legs = [
            leg("a", "2026-10-31", 5, CLP),
            leg("a", "2026-11-15", 7, CLP),
        ];
        let rates = Rates::default();
        let data = NetWorthData {
            base: CLP,
            accounts: &accounts,
            legs: &legs,
            rates: &rates,
        };
        let nw = net_worth(&data, &viewer(), m("2026-10"), m("2027-01"), "2026-11-10").unwrap();
        let dates: Vec<(&str, i64)> = nw
            .points
            .iter()
            .map(|p| (p.date.as_str(), p.assets.minor))
            .collect();
        assert_eq!(
            dates,
            [
                ("2026-10-31", 5),
                ("2026-11-10", 5),
                ("2026-12-31", 12),
                ("2027-01-31", 12)
            ]
        );
        assert!(!nw.is_empty);
    }

    #[test]
    fn deleted_legs_unknown_accounts_and_bad_dates_do_not_count() {
        let accounts = [account("a", AccountKind::Checking)];
        let mut dead = leg("a", "2026-10-01", 100, CLP);
        dead.live = false;
        let legs = [
            dead,
            leg("ghost", "2026-10-01", 100, CLP),
            leg("a", "2026-02-30", 100, CLP),
        ];
        let rates = Rates::default();
        let data = NetWorthData {
            base: CLP,
            accounts: &accounts,
            legs: &legs,
            rates: &rates,
        };
        let nw = net_worth(&data, &viewer(), m("2026-10"), m("2026-10"), "2026-12-01").unwrap();
        assert_eq!(nw.points[0].assets.minor, 0);
        assert!(nw.is_empty);
    }

    #[test]
    fn refuses_a_reversed_range_and_a_bad_today() {
        let rates = Rates::default();
        let data = NetWorthData {
            base: CLP,
            accounts: &[],
            legs: &[],
            rates: &rates,
        };
        assert!(matches!(
            net_worth(&data, &viewer(), m("2026-10"), m("2026-09"), "2026-12-01"),
            Err(ReportError::InvalidRange { .. })
        ));
        assert!(matches!(
            net_worth(&data, &viewer(), m("2026-10"), m("2026-10"), "2026-13-01"),
            Err(ReportError::InvalidDate(_))
        ));
    }

    proptest! {
        /// Every point: net = assets − liabilities, and each total is the sum of its
        /// accounts' balances converted one by one at the point's date (half to even each).
        #[test]
        fn each_point_is_the_sum_of_its_converted_balances(
            amounts in proptest::collection::vec((0usize..4, 1u32..=28, -1_000_000i64..1_000_000), 0..30),
            rate_cents in 1u32..200_000,
        ) {
            let kinds = [
                ("clp", AccountKind::Checking, CLP),
                ("usd", AccountKind::Savings, USD),
                ("card", AccountKind::CreditCard, CLP),
                ("usd-card", AccountKind::CreditCard, USD),
            ];
            let accounts: Vec<_> = kinds.iter().map(|(id, k, _)| account(id, *k)).collect();
            let legs: Vec<_> = amounts
                .iter()
                .map(|&(a, day, minor)| leg(kinds[a].0, &format!("2026-0{}-{day:02}", 1 + day % 3), minor, kinds[a].2))
                .collect();
            let value = Decimal::new(i64::from(rate_cents), 2).to_string();
            let rates = Rates::new([usd_rate("2026-02-01", &value)]);
            let data = NetWorthData { base: CLP, accounts: &accounts, legs: &legs, rates: &rates };
            let nw = net_worth(&data, &viewer(), m("2026-01"), m("2026-03"), "2026-12-01").unwrap();
            for p in &nw.points {
                prop_assert_eq!(p.net_worth.minor, p.assets.minor - p.liabilities.minor);
                let (mut assets, mut liabilities) = (0i64, 0i64);
                for (id, kind, currency) in kinds {
                    let balance: i64 = legs
                        .iter()
                        .filter(|l| l.entry_date <= p.date && l.posting.leg == Leg::Account(id.into()))
                        .map(|l| l.posting.amount.minor)
                        .sum();
                    let Some(c) = rates.convert(Money::new(balance, currency), CLP, &p.date).unwrap() else {
                        continue;
                    };
                    if kind.is_liability() { liabilities -= c.minor } else { assets += c.minor }
                }
                prop_assert_eq!((p.assets.minor, p.liabilities.minor), (assets, liabilities));
            }
        }
    }
}
