//! B1 (REQ-39, DEC-100 Q2, DEC-102 Q5, ADR-0013): budget mode in the month reports, through
//! the public report functions. Unit cases for the split and the fallbacks, then the design's
//! invariants as proptests: the same purchase gives the same total in both modes, the calendar
//! month total equals the matrix actual in both modes, every installment month adds up to the
//! installment, and a parent rolls up both legs.

use mrk_domain::category::CategoryKind;
use mrk_domain::report::Month;
use mrk_domain::{
    AccountKind, BudgetMode, Leg, ReportAccount, ReportCategory, ReportData, ReportInstallment,
    ReportPlan, ReportPosting, Scope, View, Viewer, budget_matrix, cash_flow, month_calendar,
    spending,
};
use mrk_money::{Currency, CurrencyCode, Money};
use proptest::prelude::*;

const CLP: CurrencyCode = Currency::CLP.code;
const USD: CurrencyCode = Currency::USD.code;

fn clp(v: i64) -> Money {
    Money::new(v, CLP)
}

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

fn data() -> ReportData {
    ReportData {
        base: CLP,
        categories: vec![
            cat("variable", None, 0),
            cat("home", Some("variable"), 0),
            cat("interest", Some("variable"), 1),
            cat("other", None, 1),
        ],
        accounts: vec![
            ReportAccount {
                id: "card".into(),
                kind: AccountKind::CreditCard,
                scope: Scope::Household,
            },
            ReportAccount {
                id: "chk".into(),
                kind: AccountKind::Checking,
                scope: Scope::Household,
            },
        ],
        postings: Vec::new(),
        budget_lines: Vec::new(),
        plans: Vec::new(),
        shares: Vec::new(),
        rates: Default::default(),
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
        hidden_scope: None,
        amount,
    }
}

/// An installment purchase entry (card −total, home +price, interest +interest when > 0) and
/// its plan with the given installments `(YYYY-MM, amount)`.
fn purchase(
    d: &mut ReportData,
    entry: &str,
    date: &str,
    price: Money,
    interest: Money,
    schedule: &[(&str, Money)],
    mode: BudgetMode,
) {
    let total = Money::new(price.minor + interest.minor, price.currency);
    d.postings.push(posting(
        entry,
        date,
        Leg::Account("card".into()),
        Money::new(-total.minor, total.currency),
    ));
    d.postings
        .push(posting(entry, date, Leg::Category("home".into()), price));
    if interest.minor != 0 {
        d.postings.push(posting(
            entry,
            date,
            Leg::Category("interest".into()),
            interest,
        ));
    }
    d.plans.push(ReportPlan {
        entry_id: entry.into(),
        budget_mode: mode,
        installments: schedule
            .iter()
            .map(|(m, a)| ReportInstallment {
                due_month: Month::parse(m).unwrap(),
                amount: *a,
            })
            .collect(),
    });
}

fn expense(d: &mut ReportData, entry: &str, date: &str, category: &str, v: i64) {
    d.postings
        .push(posting(entry, date, Leg::Account("chk".into()), clp(-v)));
    d.postings
        .push(posting(entry, date, Leg::Category(category.into()), clp(v)));
}

/// Matrix actuals of a row, January first.
fn row(d: &ReportData, year: i32, id: &str) -> Vec<i64> {
    budget_matrix(d, &viewer(), year)
        .unwrap()
        .rows
        .iter()
        .find(|r| r.category.id == id)
        .unwrap()
        .months
        .iter()
        .map(|c| c.actual.minor)
        .collect()
}

fn fridge(mode: BudgetMode) -> ReportData {
    let mut d = data();
    let c = clp(104_500);
    purchase(
        &mut d,
        "p",
        "2026-11-02",
        clp(600_000),
        clp(27_000),
        &[
            ("2026-12", c),
            ("2027-01", c),
            ("2027-02", c),
            ("2027-03", c),
            ("2027-04", c),
            ("2027-05", c),
        ],
        mode,
    );
    d
}

// ───────────────────────────── unit cases ─────────────────────────────

#[test]
fn per_installment_spreads_price_and_interest_over_the_installment_months() {
    let d = fridge(BudgetMode::PerInstallment);
    assert_eq!(row(&d, 2026, "home")[10..], [0, 100_000]);
    assert_eq!(row(&d, 2026, "interest")[10..], [0, 4_500]);
    assert_eq!(
        row(&d, 2027, "home")[..6],
        [100_000, 100_000, 100_000, 100_000, 100_000, 0]
    );
    assert_eq!(
        row(&d, 2027, "variable")[..6],
        [104_500, 104_500, 104_500, 104_500, 104_500, 0]
    );

    let at = fridge(BudgetMode::AtPurchase);
    assert_eq!(row(&at, 2026, "variable")[10..], [627_000, 0]);
    assert_eq!(row(&at, 2027, "variable"), [0; 12]);
}

#[test]
fn unequal_installments_follow_their_own_amounts() {
    let mut d = data();
    purchase(
        &mut d,
        "p",
        "2026-03-15",
        clp(200_000),
        clp(1),
        &[("2026-04", clp(100_001)), ("2026-05", clp(100_000))],
        BudgetMode::PerInstallment,
    );
    let (home, interest) = (row(&d, 2026, "home"), row(&d, 2026, "interest"));
    assert_eq!(home[3] + interest[3], 100_001);
    assert_eq!(home[4] + interest[4], 100_000);
    assert_eq!(home[3] + home[4], 200_000);
    assert_eq!(interest[3] + interest[4], 1);
}

/// F8: the legs split largest first: the larger leg takes its largest-remainder parts of each
/// installment, the smaller one what is left.
#[test]
fn the_larger_leg_takes_its_parts_first() {
    let c = clp(33_500);
    let schedule = [("2026-02", c), ("2026-03", c), ("2026-04", c)];
    let mut d = data();
    let mode = BudgetMode::PerInstallment;
    purchase(
        &mut d,
        "p",
        "2026-01-05",
        clp(100_000),
        clp(500),
        &schedule,
        mode,
    );
    assert_eq!(row(&d, 2026, "home")[1..4], [33_334, 33_333, 33_333]);
    assert_eq!(row(&d, 2026, "interest")[1..4], [166, 167, 167]);

    // The interest leg larger than the price: it goes first.
    let mut d = data();
    purchase(
        &mut d,
        "p",
        "2026-01-05",
        clp(500),
        clp(100_000),
        &schedule,
        mode,
    );
    assert_eq!(row(&d, 2026, "interest")[1..4], [33_334, 33_333, 33_333]);
    assert_eq!(row(&d, 2026, "home")[1..4], [166, 167, 167]);
}

#[test]
fn a_part_sits_on_the_purchase_day_clamped_to_its_month() {
    let mut d = data();
    purchase(
        &mut d,
        "p",
        "2028-01-31",
        clp(300),
        clp(0),
        &[
            ("2028-02", clp(100)),
            ("2028-04", clp(100)),
            ("2028-05", clp(100)),
        ],
        BudgetMode::PerInstallment,
    );
    let day = |m: &str, day: usize| {
        let c = month_calendar(&d, &viewer(), m).unwrap();
        c.expense_by_day[day - 1].minor
    };
    assert_eq!(day("2028-02", 29), 100);
    assert_eq!(day("2028-04", 30), 100);
    assert_eq!(day("2028-05", 31), 100);
    assert_eq!(
        month_calendar(&d, &viewer(), "2028-01")
            .unwrap()
            .expense_total,
        clp(0)
    );
}

#[test]
fn a_range_counts_only_the_installments_dated_in_it() {
    let d = fridge(BudgetMode::PerInstallment);
    assert_eq!(
        spending(&d, &viewer(), "2027-02-01", "2027-03-31")
            .unwrap()
            .total,
        clp(209_000)
    );
    assert_eq!(
        spending(&d, &viewer(), "2026-11-01", "2026-11-30")
            .unwrap()
            .total,
        clp(0)
    );
    // The day matters: parts sit on the 2nd.
    assert_eq!(
        spending(&d, &viewer(), "2027-01-03", "2027-01-31")
            .unwrap()
            .total,
        clp(0)
    );
    assert_eq!(
        spending(&d, &viewer(), "2027-01-02", "2027-01-02")
            .unwrap()
            .total,
        clp(104_500)
    );
}

#[test]
fn a_schedule_that_does_not_fit_its_entry_is_placed_on_the_entry_date() {
    let c = clp(104_500);
    let cases: Vec<(&str, Vec<(&str, Money)>)> = vec![
        ("no installment", vec![]),
        ("short schedule", vec![("2026-12", c)]),
        (
            "other currency",
            vec![("2026-12", Money::new(627_000, USD))],
        ),
        (
            "negative",
            vec![("2026-12", clp(727_000)), ("2027-01", clp(-100_000))],
        ),
        // F1: a schedule adding up to more than the legs.
        (
            "long schedule",
            vec![("2026-12", clp(400_000)), ("2027-01", clp(400_000))],
        ),
    ];
    for (name, schedule) in cases {
        let mut d = data();
        purchase(
            &mut d,
            "p",
            "2026-11-02",
            clp(600_000),
            clp(27_000),
            &schedule,
            BudgetMode::PerInstallment,
        );
        assert_eq!(row(&d, 2026, "variable")[10..], [627_000, 0], "{name}");
        // F2: the fallback counts in no range without the purchase date.
        assert_eq!(row(&d, 2027, "variable"), [0; 12], "{name} in 2027");
        let cf = cash_flow(&d, &viewer(), "2026-12-01", "2027-12-31").unwrap();
        assert_eq!(cf.total.expense, clp(0), "{name} after the purchase");
    }
}

#[test]
fn a_foreign_plan_is_left_out_where_its_parts_fall() {
    let mut d = data();
    let u = |v| Money::new(v, USD);
    purchase(
        &mut d,
        "p",
        "2026-11-02",
        u(30_000),
        u(0),
        &[
            ("2026-12", u(10_000)),
            ("2027-01", u(10_000)),
            ("2027-02", u(10_000)),
        ],
        BudgetMode::PerInstallment,
    );
    let ex = |from: &str, to: &str| spending(&d, &viewer(), from, to).unwrap().excluded;
    assert!(ex("2026-11-01", "2026-11-30").is_empty());
    let jan_feb = ex("2027-01-01", "2027-02-28");
    assert_eq!(
        (jan_feb.len(), jan_feb[0].currency, jan_feb[0].count),
        (1, USD, 1)
    );
}

#[test]
fn an_at_purchase_plan_dated_outside_the_range_is_not_counted() {
    let mut d = fridge(BudgetMode::AtPurchase);
    expense(&mut d, "x", "2027-01-10", "other", 5);
    let cf = cash_flow(&d, &viewer(), "2027-01-01", "2027-01-31").unwrap();
    assert_eq!(cf.total.expense, clp(5));
}

// ───────────────────────────── invariants ─────────────────────────────

/// A random plan: purchase date, first due offset, price, interest and installment weights.
#[derive(Clone, Debug)]
struct Plan {
    year: i32,
    month: u32,
    day: u32,
    first_offset: u32,
    price: i64,
    interest: i64,
    weights: Vec<u64>,
}

fn plan() -> impl Strategy<Value = Plan> {
    (
        2025i32..=2027,
        1u32..=12,
        1u32..=31,
        0u32..=2,
        1i64..10_000_000_000,
        0i64..100_000_000,
        prop::collection::vec(1u64..=3, 1..=72),
    )
        .prop_map(
            |(year, month, day, first_offset, price, interest, weights)| Plan {
                year,
                month,
                day,
                first_offset,
                price,
                interest,
                weights,
            },
        )
}

fn add_months(year: i32, month: u32, n: u32) -> (i32, u32) {
    let k = (month - 1 + n) as i32;
    (year + k / 12, (k % 12) as u32 + 1)
}

fn days_in(year: i32, month: u32) -> u32 {
    Month::parse(&format!("{year:04}-{month:02}"))
        .unwrap()
        .days()
}

/// The plan's data in `mode`, plus a plain expense in the purchase month; and its schedule.
fn plan_data(p: &Plan, mode: BudgetMode) -> (ReportData, Vec<(String, Money)>) {
    let total = clp(p.price + p.interest);
    let amounts = total.allocate(&p.weights).unwrap();
    let schedule: Vec<(String, Money)> = amounts
        .iter()
        .enumerate()
        .map(|(i, a)| {
            let (y, m) = add_months(p.year, p.month, p.first_offset + i as u32);
            (format!("{y:04}-{m:02}"), *a)
        })
        .collect();
    let day = p.day.min(days_in(p.year, p.month));
    let date = format!("{:04}-{:02}-{day:02}", p.year, p.month);
    let mut d = data();
    let s: Vec<(&str, Money)> = schedule.iter().map(|(m, a)| (m.as_str(), *a)).collect();
    purchase(&mut d, "p", &date, clp(p.price), clp(p.interest), &s, mode);
    expense(&mut d, "x", &date, "other", 7);
    (d, schedule)
}

const MODES: [BudgetMode; 2] = [BudgetMode::AtPurchase, BudgetMode::PerInstallment];

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Same purchase, both modes: the same total over a range holding every installment.
    #[test]
    fn both_modes_give_the_same_total(p in plan()) {
        let total = |mode| {
            let (d, _) = plan_data(&p, mode);
            cash_flow(&d, &viewer(), "2025-01-01", "2034-12-31").unwrap().total.expense
        };
        prop_assert_eq!(total(BudgetMode::AtPurchase), total(BudgetMode::PerInstallment));
        prop_assert_eq!(total(BudgetMode::AtPurchase), clp(p.price + p.interest + 7));
    }

    /// The calendar month total equals the matrix actual, every month, both modes; and a
    /// parent rolls up both legs.
    #[test]
    fn calendar_month_total_equals_matrix_actual(p in plan()) {
        for mode in MODES {
            let (d, schedule) = plan_data(&p, mode);
            let last_year: i32 = schedule.last().unwrap().0[..4].parse().unwrap();
            for year in p.year..=last_year {
                let m = budget_matrix(&d, &viewer(), year).unwrap();
                for (i, month) in m.months.iter().enumerate() {
                    let c = month_calendar(&d, &viewer(), &month.month).unwrap();
                    prop_assert_eq!(c.expense_total, month.expense.actual, "{:?} {}", mode, i);
                }
                let r = |id: &str| m.rows.iter().find(|r| r.category.id == id).unwrap().months.clone();
                let (parent, home, interest) = (r("variable"), r("home"), r("interest"));
                for i in 0..12 {
                    prop_assert_eq!(
                        parent[i].actual.minor,
                        home[i].actual.minor + interest[i].actual.minor
                    );
                }
            }
        }
    }

    /// Per installment: each due month holds exactly its installment (price + interest).
    #[test]
    fn every_installment_month_adds_up_to_the_installment(p in plan()) {
        let (d, schedule) = plan_data(&p, BudgetMode::PerInstallment);
        let purchase_month = format!("{:04}-{:02}", p.year, p.month);
        for (month, amount) in &schedule {
            let m = Month::parse(month).unwrap();
            let s = spending(&d, &viewer(), &m.first_day(), &m.last_day()).unwrap();
            let other = if *month == purchase_month { 7 } else { 0 };
            prop_assert_eq!(s.total.minor, amount.minor + other, "{}", month);
        }
    }
}
