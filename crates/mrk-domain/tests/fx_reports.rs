//! F2 (REQ-48, DEC-100 Q3, ADR-0014): conversion in the month reports, through the public
//! report functions. The design's invariants as proptests: each posting is converted on its
//! own, half to even; a parent is the sum of its children after conversion; the calendar
//! equals the matrix after conversion and both budget modes give the same total.

use mrk_domain::category::CategoryKind;
use mrk_domain::fx::Rates;
use mrk_domain::report::Month;
use mrk_domain::{
    AccountKind, BudgetMode, Leg, ReportAccount, ReportCategory, ReportData, ReportInstallment,
    ReportPlan, ReportPosting, Scope, View, Viewer, budget_matrix, cash_flow, month_calendar,
    spending,
};
use mrk_money::{Currency, CurrencyCode, Decimal, FxRate, Money};
use proptest::prelude::*;

const CLP: CurrencyCode = Currency::CLP.code;
const USD: CurrencyCode = Currency::USD.code;
const MODES: [BudgetMode; 2] = [BudgetMode::AtPurchase, BudgetMode::PerInstallment];

fn cat(id: &str, parent: Option<&str>, sort: i64) -> ReportCategory {
    ReportCategory {
        id: id.into(),
        parent_id: parent.map(Into::into),
        kind: CategoryKind::Expense,
        archived: false,
        sort_order: sort,
        name: id.into(),
    }
}

/// USD/CLP at `rate_cents` / 100 from 2026-01-01.
fn data(rate_cents: u32) -> ReportData {
    let rate = FxRate::new(
        Currency::USD,
        Currency::CLP,
        Decimal::new(i64::from(rate_cents), 2),
    )
    .unwrap();
    ReportData {
        base: CLP,
        categories: vec![
            cat("variable", None, 0),
            cat("home", Some("variable"), 0),
            cat("interest", Some("variable"), 1),
        ],
        accounts: vec![
            ReportAccount {
                id: "card".into(),
                kind: AccountKind::CreditCard,
                scope: Scope::Household,
            },
            ReportAccount {
                id: "usd".into(),
                kind: AccountKind::Checking,
                scope: Scope::Household,
            },
        ],
        postings: Vec::new(),
        hidden_scope: None,
        budget_lines: Vec::new(),
        plans: Vec::new(),
        shares: Vec::new(),
        rates: Rates::new([("2026-01-01".to_owned(), rate)]),
    }
}

fn viewer() -> Viewer {
    Viewer {
        view: View::Combined,
        me: "me".into(),
    }
}

fn posting(entry: &str, date: &str, leg: Leg, amount: Money) -> ReportPosting {
    ReportPosting {
        entry_id: entry.into(),
        entry_date: date.into(),
        opening_balance: false,
        leg,
        amount,
    }
}

fn usd_expense(d: &mut ReportData, entry: &str, date: &str, category: &str, cents: i64) {
    d.postings.push(posting(
        entry,
        date,
        Leg::Account("usd".into()),
        Money::new(-cents, USD),
    ));
    d.postings.push(posting(
        entry,
        date,
        Leg::Category(category.into()),
        Money::new(cents, USD),
    ));
}

fn to_clp(d: &ReportData, cents: i64, date: &str) -> i64 {
    d.rates
        .convert(Money::new(cents, USD), CLP, date)
        .unwrap()
        .unwrap()
        .minor
}

fn expenses() -> impl Strategy<Value = Vec<(bool, u32, u32, i64)>> {
    proptest::collection::vec(
        (any::<bool>(), 1u32..=12, 1u32..=28, 0i64..10_000_000),
        1..25,
    )
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Each posting is converted on its own, half to even, and the parent is the sum of its
    /// children after conversion, every month, in the matrix, the calendar and spending.
    #[test]
    fn each_posting_converts_alone_and_parents_sum_their_children(
        list in expenses(),
        rate_cents in 1u32..2_000_000,
    ) {
        let mut d = data(rate_cents);
        let mut expected = [[0i64; 12]; 2];
        for (i, &(interest, month, day, cents)) in list.iter().enumerate() {
            let date = format!("2026-{month:02}-{day:02}");
            let category = if interest { "interest" } else { "home" };
            usd_expense(&mut d, &format!("e{i}"), &date, category, cents);
            expected[usize::from(interest)][(month - 1) as usize] += to_clp(&d, cents, &date);
        }
        let m = budget_matrix(&d, &viewer(), 2026).unwrap();
        let row = |id: &str| -> Vec<i64> {
            m.rows.iter().find(|r| r.category.id == id).unwrap().months.iter().map(|c| c.actual.minor).collect()
        };
        prop_assert_eq!(row("home"), expected[0].to_vec());
        prop_assert_eq!(row("interest"), expected[1].to_vec());
        let parent: Vec<i64> = (0..12).map(|i| expected[0][i] + expected[1][i]).collect();
        prop_assert_eq!(row("variable"), parent.clone());
        prop_assert_eq!(m.converted.iter().map(|c| c.count).sum::<u32>() as usize, list.len());
        prop_assert!(m.excluded.is_empty());
        for (i, month) in m.months.iter().enumerate() {
            let c = month_calendar(&d, &viewer(), &month.month).unwrap();
            let variable = c.rows.iter().find(|r| r.category.id == "variable").unwrap();
            prop_assert_eq!(variable.total.minor, parent[i]);
            prop_assert_eq!(c.expense_total.minor, parent[i]);
        }
        let s = spending(&d, &viewer(), "2026-01-01", "2026-12-31").unwrap();
        prop_assert_eq!(s.total.minor, parent.iter().sum::<i64>());
    }

    /// A USD installment purchase: the calendar month total equals the matrix actual every
    /// month in both modes, and both modes give the same total — each leg converted once at
    /// the purchase date (Q-fx-reports-2, option A).
    #[test]
    fn usd_installments_agree_in_both_modes(
        price in 1i64..5_000_000,
        interest in 0i64..500_000,
        n in 1usize..=12,
        rate_cents in 1u32..2_000_000,
    ) {
        let total = price + interest;
        let cuota = Money::new(total, USD).allocate(&vec![1; n]).unwrap();
        let mut sums = Vec::new();
        for mode in MODES {
            let mut d = data(rate_cents);
            let date = "2026-01-15";
            d.postings.push(posting("p", date, Leg::Account("card".into()), Money::new(-total, USD)));
            d.postings.push(posting("p", date, Leg::Category("home".into()), Money::new(price, USD)));
            if interest > 0 {
                d.postings.push(posting("p", date, Leg::Category("interest".into()), Money::new(interest, USD)));
            }
            d.plans.push(ReportPlan {
                entry_id: "p".into(),
                budget_mode: mode,
                installments: cuota
                    .iter()
                    .enumerate()
                    .map(|(i, a)| ReportInstallment {
                        due_month: Month::parse(&format!("2026-{:02}", i + 1)).unwrap(),
                        amount: *a,
                    })
                    .collect(),
            });
            let m = budget_matrix(&d, &viewer(), 2026).unwrap();
            for month in &m.months {
                let c = month_calendar(&d, &viewer(), &month.month).unwrap();
                prop_assert_eq!(c.expense_total, month.expense.actual, "{:?}", mode);
            }
            let want = to_clp(&d, price, date) + if interest > 0 { to_clp(&d, interest, date) } else { 0 };
            prop_assert_eq!(m.year_total.expense.actual.minor, want, "{:?}", mode);
            let cf = cash_flow(&d, &viewer(), "2026-01-01", "2026-12-31").unwrap();
            prop_assert_eq!(cf.total.expense, m.year_total.expense.actual);
            sums.push(m.year_total.expense.actual);
        }
        prop_assert_eq!(sums[0], sums[1]);
    }
}

/// Without a rate on or before its date a posting is left out and counted, as in M2; one
/// with a rate in the same report is converted.
#[test]
fn no_rate_is_excluded_and_a_rate_converts() {
    let mut d = data(95_000);
    usd_expense(&mut d, "before", "2025-12-31", "home", 100);
    usd_expense(&mut d, "after", "2026-01-01", "home", 100);
    let cf = cash_flow(&d, &viewer(), "2025-12-01", "2026-01-31").unwrap();
    let expense: Vec<i64> = cf.months.iter().map(|m| m.flow.expense.minor).collect();
    assert_eq!(expense, [0, 950]);
    let one =
        |l: &[mrk_domain::Excluded]| l.iter().map(|e| (e.currency, e.count)).collect::<Vec<_>>();
    assert_eq!(one(&cf.excluded), [(USD, 1)]);
    assert_eq!(one(&cf.converted), [(USD, 1)]);
}
