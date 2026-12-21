//! Acceptance tests for F2 (M4 conversion in reports and net worth, REQ-48, REQ-49,
//! DEC-100 Q3, DEC-102 Q4, DEC-103 Q9, ADR-0014). Every test acts through
//! `commands::dispatch` on `App::open_in_memory` with "today" fixed; one test per criterion
//! of the F2 build plan (`.workflow/brief.md`), REQ-48's and REQ-49's steps named
//! `req48_step…` / `req49_step…`. Amounts are synthetic.

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{ApiError, App, ErrorCode};
use serde_json::{Value, json};

const TODAY: &str = "2026-12-10";

struct Env {
    app: App,
}

impl Env {
    fn bare() -> Self {
        Self::with(App::open_in_memory().unwrap())
    }

    fn with(mut app: App) -> Self {
        app.set_today(Some(TODAY)).unwrap();
        Self { app }
    }

    fn new() -> Self {
        Self::onboard(Self::bare())
    }

    fn onboard(mut env: Self) -> Self {
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env
    }

    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args.clone())
            .unwrap_or_else(|e| panic!("{name} {args} failed: {e} {:?}", e.fields))
    }
    fn err(&mut self, name: &str, args: Value) -> ApiError {
        match self.call(name, args.clone()) {
            Ok(v) => panic!("{name} {args} succeeded: {v}"),
            Err(e) => e,
        }
    }

    fn rate(&mut self, base: &str, quote: &str, date: &str, rate: &str) {
        self.ok(
            "fx_rate_upsert",
            json!({ "input": { "base": base, "quote": quote, "date": date, "rate": rate } }),
        );
    }

    fn account(&mut self, input: Value) -> String {
        self.ok("account_create", json!({ "input": input }))["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    fn plain(&mut self, name: &str, kind: &str, currency: &str) -> String {
        self.account(json!({ "name": name, "kind": kind, "currency": currency }))
    }

    fn with_opening(
        &mut self,
        name: &str,
        kind: &str,
        currency: &str,
        scope: &str,
        amount: &str,
        date: &str,
    ) -> String {
        self.account(json!({
            "name": name, "kind": kind, "currency": currency, "scope": scope,
            "openingBalance": { "amount": money(amount, currency), "date": date }
        }))
    }

    /// A card closing on the 20th, due on the 5th.
    fn card(&mut self, name: &str, currency: &str, extra: Value) -> String {
        let mut input = json!({
            "name": name, "kind": "credit_card", "currency": currency,
            "statementDay": 20, "dueDay": 5
        });
        for (k, v) in extra.as_object().unwrap() {
            input[k] = v.clone();
        }
        self.account(input)
    }

    fn expense(&mut self, account: &str, category: &str, amount: Value, date: &str) {
        self.ok(
            "tx_create",
            json!({ "input": { "type": "expense", "accountId": account, "categoryId": category,
                    "amount": amount, "date": date } }),
        );
    }

    fn transfer(&mut self, from: &str, to: &str, amount: Value, date: &str) {
        self.ok(
            "tx_create",
            json!({ "input": { "type": "transfer", "fromAccountId": from, "toAccountId": to,
                    "amount": amount, "date": date } }),
        );
    }

    /// A USD installment purchase of `price` in 3 × `cuota` on 2026-09-04 (due 2026-10 …
    /// 2026-12), interest in repairs.
    fn usd_purchase(&mut self, card: &str, price: &str, cuota: &str, mode: &str) {
        self.ok(
            "tx_create",
            json!({ "input": {
                "type": "installment_purchase", "accountId": card, "categoryId": household(),
                "price": money(price, "USD"), "installments": 3,
                "installmentAmount": money(cuota, "USD"), "interestCategoryId": repairs(),
                "budgetMode": mode, "date": "2026-09-04", "description": "Notebook"
            } }),
        );
    }

    fn matrix(&mut self, view: &str) -> Value {
        self.ok(
            "budget_matrix",
            json!({ "query": { "year": 2026, "view": view } }),
        )
    }
    fn calendar(&mut self, month: &str) -> Value {
        self.ok(
            "report_month_calendar",
            json!({ "query": { "month": month, "view": "combined" } }),
        )
    }
    fn cash_flow(&mut self, from: &str, to: &str) -> Value {
        self.ok(
            "report_cash_flow",
            json!({ "query": { "from": from, "to": to, "view": "combined" } }),
        )
    }
    fn spending(&mut self, from: &str, to: &str) -> Value {
        self.ok(
            "report_spending",
            json!({ "query": { "from": from, "to": to, "view": "combined" } }),
        )
    }
    fn net_worth(&mut self, from: &str, to: &str, view: &str) -> Value {
        self.ok(
            "report_net_worth",
            json!({ "query": { "from": from, "to": to, "view": view } }),
        )
    }
    fn card_summary(&mut self, id: &str) -> Value {
        self.ok("card_summary", json!({ "query": { "accountId": id } }))
    }
}

fn money(amount: &str, currency: &str) -> Value {
    json!({ "amount": amount, "currency": currency })
}
fn usd(amount: &str) -> Value {
    money(amount, "USD")
}
fn household() -> String {
    seed_id("expense.variable.household")
}
fn repairs() -> String {
    seed_id("expense.variable.repairs")
}
fn variable() -> String {
    seed_id("expense.variable")
}
fn minor(v: &Value) -> i64 {
    v["minor"]
        .as_str()
        .unwrap_or_else(|| panic!("not money: {v}"))
        .parse()
        .unwrap()
}
fn counts(list: &Value) -> Vec<(String, u64)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                c["currency"].as_str().unwrap().to_owned(),
                c["count"].as_u64().unwrap(),
            )
        })
        .collect()
}
fn usd1() -> Vec<(String, u64)> {
    vec![("USD".to_owned(), 1)]
}
fn none() -> Vec<(String, u64)> {
    Vec::new()
}

/// A matrix row's monthly actuals, January first.
fn row_actuals(m: &Value, category: &str) -> Vec<i64> {
    let row = m["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == category)
        .unwrap_or_else(|| panic!("no row {category}"));
    row["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| minor(&c["actual"]))
        .collect()
}
fn row_year(m: &Value, category: &str) -> i64 {
    row_actuals(m, category).iter().sum()
}
fn summary(m: &Value, line: &str) -> Vec<i64> {
    m["summary"][line]["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| minor(&c["actual"]))
        .collect()
}
fn calendar_total(c: &Value, category: &str) -> i64 {
    let row = c["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == category)
        .unwrap();
    minor(&row["total"])
}
fn spending_amount(s: &Value, category: &str) -> i64 {
    let row = s["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == category)
        .unwrap();
    minor(&row["amount"])
}

/// REQ-48 step 1: a USD expense with a rate three days earlier is converted (half-to-even)
/// into its category's matrix actual, and counted in `converted`.
#[test]
fn req48_step1_usd_expense_with_an_earlier_rate_is_converted_in_matrix_actual() {
    let mut env = Env::new();
    let wallet = env.plain("Cuenta USD", "checking", "USD");
    env.rate("USD", "CLP", "2026-09-01", "950");
    // 12,35 × 950 = 11.732,5 → 11.732 (half to even).
    env.expense(&wallet, &household(), usd("12,35"), "2026-09-04");
    let m = env.matrix("combined");
    assert_eq!(row_actuals(&m, &household())[8], 11_732);
    assert_eq!(summary(&m, "expense")[8], 11_732);
    assert_eq!(counts(&m["converted"]), usd1());
    assert_eq!(counts(&m["excluded"]), none());
}

/// REQ-48 step 2: a USD expense dated before any rate stays out and is counted in
/// `excluded`.
#[test]
fn req48_step2_usd_expense_before_any_rate_is_excluded() {
    let mut env = Env::new();
    let wallet = env.plain("Cuenta USD", "checking", "USD");
    env.rate("USD", "CLP", "2026-09-01", "950");
    env.expense(&wallet, &household(), usd("5,00"), "2026-08-20");
    let m = env.matrix("combined");
    assert_eq!(row_year(&m, &household()), 0);
    assert_eq!(counts(&m["excluded"]), usd1());
    assert_eq!(counts(&m["converted"]), none());
    let s = env.spending("2026-08", "2026-08");
    assert_eq!(minor(&s["total"]), 0);
    assert_eq!(counts(&s["excluded"]), usd1());
}

/// REQ-48 step 3: a parent is the sum of its children after conversion, each posting
/// rounded half-to-even on its own (USD 0,03 × 950 = 28,5 → 28 twice = 56; converting the
/// sum would give 57, rounding half up 58) — in the matrix, the calendar and spending.
#[test]
fn req48_step3_parent_is_the_sum_of_children_after_conversion() {
    let mut env = Env::new();
    let wallet = env.plain("Cuenta USD", "checking", "USD");
    env.rate("USD", "CLP", "2026-09-01", "950");
    env.expense(&wallet, &household(), usd("0,03"), "2026-09-04");
    env.expense(&wallet, &repairs(), usd("0,03"), "2026-09-05");
    let m = env.matrix("combined");
    assert_eq!(row_actuals(&m, &household())[8], 28);
    assert_eq!(row_actuals(&m, &repairs())[8], 28);
    assert_eq!(row_actuals(&m, &variable())[8], 56);
    assert_eq!(counts(&m["converted"]), vec![("USD".to_owned(), 2)]);
    let c = env.calendar("2026-09");
    assert_eq!(calendar_total(&c, &variable()), 56);
    assert_eq!(minor(&c["dayTotals"]["expense"][3]), 28);
    assert_eq!(counts(&c["converted"]), vec![("USD".to_owned(), 2)]);
    let s = env.spending("2026-09", "2026-09");
    assert_eq!(spending_amount(&s, &variable()), 56);
    assert_eq!(minor(&s["total"]), 56);
}

/// Criterion 4: with only the inverse pair stored (1 CLP = 0,001 USD), a USD amount is
/// converted by division.
#[test]
fn ac4_inverse_pair_converts_by_division() {
    let mut env = Env::new();
    let wallet = env.plain("Cuenta USD", "checking", "USD");
    env.rate("CLP", "USD", "2026-09-01", "0,001");
    env.expense(&wallet, &household(), usd("10,00"), "2026-09-04");
    let m = env.matrix("combined");
    assert_eq!(row_actuals(&m, &household())[8], 10_000);
    assert_eq!(counts(&m["converted"]), usd1());
}

/// Criterion 5: matrix, calendar, cash flow and spending agree after conversion with a USD
/// installment purchase in both budget modes, and both modes give the same year total.
#[test]
fn ac5_reports_agree_after_conversion_in_both_budget_modes() {
    let mut totals = Vec::new();
    for mode in ["at_purchase", "per_installment"] {
        let mut env = Env::new();
        env.rate("USD", "CLP", "2026-09-01", "950");
        let card = env.card("Visa USD", "USD", json!({}));
        // 290,00 + 10,00 interest in 3 × 100,00: legs 275.500 and 9.500 at 950.
        env.usd_purchase(&card, "290,00", "100,00", mode);
        let m = env.matrix("combined");
        assert_eq!(counts(&m["converted"]), usd1(), "{mode}");
        assert_eq!(counts(&m["excluded"]), none(), "{mode}");
        let expense = summary(&m, "expense");
        for month in 9..=12u32 {
            let key = format!("2026-{month:02}");
            let i = (month - 1) as usize;
            let c = env.calendar(&key);
            assert_eq!(
                minor(&c["dayTotals"]["expense"].as_array().unwrap().iter().fold(
                    json!({ "minor": "0" }),
                    |acc, d| json!({ "minor": (minor(&acc) + minor(d)).to_string() })
                )),
                expense[i],
                "{mode} calendar {key}"
            );
            for cat in [household(), repairs()] {
                assert_eq!(
                    calendar_total(&c, &cat),
                    row_actuals(&m, &cat)[i],
                    "{mode} {key}"
                );
            }
            let cf = env.cash_flow(&key, &key);
            assert_eq!(
                minor(&cf["months"][0]["expense"]),
                expense[i],
                "{mode} {key}"
            );
            let s = env.spending(&key, &key);
            assert_eq!(minor(&s["total"]), expense[i], "{mode} {key}");
        }
        assert_eq!(row_year(&m, &household()), 275_500, "{mode}");
        assert_eq!(row_year(&m, &repairs()), 9_500, "{mode}");
        totals.push((mode, expense));
    }
    assert_eq!(totals[0].1[8], 285_000, "at purchase: all in September");
    assert_eq!(
        &totals[1].1[9..12],
        &[95_000, 95_000, 95_000],
        "per installment: one third a month"
    );
    assert_eq!(
        totals[0].1.iter().sum::<i64>(),
        totals[1].1.iter().sum::<i64>()
    );
}

/// Criterion 6: a USD transfer into a USD savings account is converted into saved; with no
/// rate it is excluded; an FX exchange into USD savings still counts its CLP side (DEC-114).
#[test]
fn ac6_saved_converts_foreign_transfers_and_keeps_the_fx_exchange_rule() {
    let mut env = Env::new();
    let wallet = env.plain("Cuenta USD", "checking", "USD");
    let savings = env.plain("Ahorro USD", "savings", "USD");
    let checking = env.plain("Cuenta corriente", "checking", "CLP");
    env.rate("USD", "CLP", "2026-09-01", "950");
    env.transfer(&wallet, &savings, usd("100,00"), "2026-08-20");
    env.transfer(&wallet, &savings, usd("100,00"), "2026-09-04");
    env.ok(
        "tx_create",
        json!({ "input": { "type": "fx_exchange", "fromAccountId": checking,
                "fromAmount": money("100.000", "CLP"), "toAccountId": savings,
                "toAmount": usd("104,00"), "date": "2026-10-02" } }),
    );
    let cf = env.cash_flow("2026-08", "2026-10");
    let saved: Vec<i64> = cf["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| minor(&m["saved"]))
        .collect();
    assert_eq!(saved, [0, 95_000, 100_000]);
    assert_eq!(counts(&cf["excluded"]), usd1());
    assert_eq!(counts(&cf["converted"]), usd1());
}

/// Criterion 7: the card's available includes its USD section converted at the latest rate
/// on or before today; with no such rate it is listed apart and not subtracted.
#[test]
fn ac7_card_available_includes_the_usd_section_converted_at_todays_rate() {
    // A rate of 950 on 2026-12-05 is the latest on or before today; one on 2026-12-11 is
    // after today, so November's 900 converts.
    for (rate_date, used) in [("2026-12-05", 145_000), ("2026-12-11", 140_000)] {
        let mut env = Env::new();
        let section = env.card("Visa USD", "USD", json!({}));
        let card = env.card(
            "Visa",
            "CLP",
            json!({ "creditLimit": money("1.000.000", "CLP"), "linkedAccountId": section }),
        );
        env.rate("USD", "CLP", "2026-11-01", "900");
        env.rate("USD", "CLP", rate_date, "950");
        env.expense(&card, &household(), money("50.000", "CLP"), "2026-12-01");
        env.expense(&section, &household(), usd("100,00"), "2026-12-02");
        let s = env.card_summary(&card);
        assert_eq!(s["linked"]["state"], "included", "{rate_date}");
        assert_eq!(minor(&s["linked"]["used"]), 10_000, "in its own currency");
        assert_eq!(minor(&s["used"]), used, "{rate_date}");
        assert_eq!(minor(&s["available"]), 1_000_000 - used, "{rate_date}");
        assert_eq!(counts(&s["converted"]), usd1());
        assert_eq!(counts(&s["excluded"]), none());
    }
    // No rate at all on or before today: not added.
    let mut env = Env::new();
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "creditLimit": money("1.000.000", "CLP"), "linkedAccountId": section }),
    );
    env.rate("USD", "CLP", "2026-12-11", "950");
    env.expense(&card, &household(), money("50.000", "CLP"), "2026-12-01");
    env.expense(&section, &household(), usd("100,00"), "2026-12-02");
    let s = env.card_summary(&card);
    assert_eq!(s["linked"]["state"], "noRate");
    assert_eq!(minor(&s["used"]), 50_000);
    assert_eq!(minor(&s["available"]), 950_000);
    assert_eq!(counts(&s["excluded"]), usd1());
    assert_eq!(counts(&s["converted"]), none());
}

/// The REQ-49 household: checking (CLP), USD savings with rates from October, a CLP card
/// with cuotas (300.000 in 3, one paid), a UF mortgage of 1.000 UF.
fn req49_household(env: &mut Env) -> String {
    let checking = env.with_opening(
        "Cuenta corriente",
        "checking",
        "CLP",
        "household",
        "1.000.000",
        "2026-09-01",
    );
    env.with_opening(
        "Ahorro USD",
        "savings",
        "USD",
        "household",
        "1.000,00",
        "2026-09-01",
    );
    env.with_opening(
        "Hipotecario",
        "mortgage",
        "CLF",
        "household",
        "-1.000,0000",
        "2026-09-01",
    );
    let card = env.card("Visa", "CLP", json!({}));
    env.ok(
        "tx_create",
        json!({ "input": {
            "type": "installment_purchase", "accountId": card, "categoryId": household(),
            "price": money("300.000", "CLP"), "installments": 3,
            "installmentAmount": money("100.000", "CLP"), "date": "2026-10-10"
        } }),
    );
    env.transfer(&checking, &card, money("100.000", "CLP"), "2026-11-05");
    env.rate("USD", "CLP", "2026-10-15", "950");
    env.rate("USD", "CLP", "2026-11-30", "960");
    env.rate("USD", "CLP", "2026-12-05", "970,5");
    env.rate("CLF", "CLP", "2026-09-30", "39.000");
    env.rate("CLF", "CLP", "2026-10-31", "39.100,5");
    env.rate("CLF", "CLP", "2026-11-30", "39.200");
    env.rate("CLF", "CLP", "2026-12-10", "39.250,25");
    checking
}

fn point(p: &Value) -> (String, String, i64, i64, i64) {
    (
        p["month"].as_str().unwrap().to_owned(),
        p["date"].as_str().unwrap().to_owned(),
        minor(&p["assets"]),
        minor(&p["liabilities"]),
        minor(&p["netWorth"]),
    )
}

/// REQ-49 step 1: checking + USD savings + a card with cuotas + a UF mortgage over four
/// months: month-end points (today for the current month), each balance converted at the
/// point's date; the card owes its future installments; USD before its first rate is
/// excluded (criterion 10).
#[test]
fn req49_step1_net_worth_over_four_months_converts_each_balance_at_its_point() {
    let mut env = Env::new();
    req49_household(&mut env);
    let nw = env.net_worth("2026-09", "2026-12", "household");
    let points: Vec<_> = nw["points"].as_array().unwrap().iter().map(point).collect();
    let p = |m: &str, d: &str, a: i64, l: i64, n: i64| (m.to_owned(), d.to_owned(), a, l, n);
    assert_eq!(
        points,
        [
            // USD savings has no rate yet: left out.
            p("2026-09", "2026-09-30", 1_000_000, 39_000_000, -38_000_000),
            p("2026-10", "2026-10-31", 1_950_000, 39_400_500, -37_450_500),
            p("2026-11", "2026-11-30", 1_860_000, 39_400_000, -37_540_000),
            p("2026-12", "2026-12-10", 1_870_500, 39_450_250, -37_579_750),
        ]
    );
    let last = &nw["points"][3];
    assert_eq!(minor(&last["plot"]["assets"]), 1_870_500);
    assert_eq!(minor(&last["plot"]["liabilities"]), -39_450_250);
    assert_eq!(minor(&last["plot"]["netWorth"]), -37_579_750);
    assert_eq!(last["netWorth"]["currency"], "CLP");
    assert_eq!(nw["baseCurrency"], "CLP");
    assert_eq!(nw["isEmpty"], false);
    assert_eq!(counts(&nw["excluded"]), usd1());
    assert_eq!(
        counts(&nw["converted"]),
        vec![("CLF".to_owned(), 1), ("USD".to_owned(), 1)]
    );
}

/// REQ-49 step 2: the household view sees household accounts, the personal view only mine,
/// combined both.
#[test]
fn req49_step2_view_household_vs_personal() {
    let mut env = Env::new();
    req49_household(&mut env);
    env.with_opening(
        "Mi cuenta",
        "checking",
        "CLP",
        "personal",
        "50.000",
        "2026-09-01",
    );
    let at = |nw: &Value, i: usize| point(&nw["points"][i]);
    let household = env.net_worth("2026-12", "2026-12", "household");
    assert_eq!(at(&household, 0).2, 1_870_500);
    let personal = env.net_worth("2026-12", "2026-12", "personal");
    assert_eq!(
        at(&personal, 0),
        ("2026-12".into(), TODAY.into(), 50_000, 0, 50_000)
    );
    assert_eq!(counts(&personal["converted"]), none());
    let combined = env.net_worth("2026-12", "2026-12", "combined");
    assert_eq!(at(&combined, 0).2, 1_920_500);
    assert_eq!(at(&combined, 0).3, 39_450_250);
}

/// Criterion 10: a balance with no rate on or before a point is left out of that point only.
#[test]
fn ac10_a_balance_with_no_rate_is_excluded_from_that_point_only() {
    let mut env = Env::new();
    env.with_opening(
        "Ahorro USD",
        "savings",
        "USD",
        "household",
        "10,00",
        "2026-09-01",
    );
    env.rate("USD", "CLP", "2026-10-31", "900");
    let nw = env.net_worth("2026-09", "2026-10", "combined");
    assert_eq!(minor(&nw["points"][0]["assets"]), 0);
    assert_eq!(minor(&nw["points"][1]["assets"]), 9_000);
    assert_eq!(counts(&nw["excluded"]), usd1());
    assert_eq!(counts(&nw["converted"]), usd1());
    assert_eq!(nw["isEmpty"], false);
}

/// Criterion 11: `isEmpty` is true with no balance in the window (and in a view with none);
/// a bad or reversed range answers VALIDATION naming its field.
#[test]
fn ac11_is_empty_and_range_validation() {
    let mut env = Env::new();
    let nw = env.net_worth("2026-01", "2026-12", "combined");
    assert_eq!(nw["isEmpty"], true);
    assert_eq!(nw["points"].as_array().unwrap().len(), 12);
    assert_eq!(minor(&nw["points"][11]["netWorth"]), 0);
    assert_eq!(nw["points"][11]["date"], TODAY);
    assert_eq!(nw["points"][0]["date"], "2026-01-31");
    // An account with no opening balance has no balance.
    env.plain("Cuenta", "checking", "CLP");
    assert_eq!(
        env.net_worth("2026-01", "2026-12", "combined")["isEmpty"],
        true
    );
    // A household balance: not empty there, still empty in the personal view.
    env.with_opening(
        "Cuenta 2",
        "checking",
        "CLP",
        "household",
        "1.000",
        "2026-06-01",
    );
    assert_eq!(
        env.net_worth("2026-01", "2026-12", "combined")["isEmpty"],
        false
    );
    assert_eq!(
        env.net_worth("2026-01", "2026-12", "personal")["isEmpty"],
        true
    );
    // Before its opening date the window has no balance.
    assert_eq!(
        env.net_worth("2026-01", "2026-05", "combined")["isEmpty"],
        true
    );
    for (from, to, field, code) in [
        ("2026-13", "2026-12", "from", "errors.field.invalid"),
        ("2026-01", "26-12", "to", "errors.field.invalid"),
        ("2026-12", "2026-01", "to", "errors.field.outOfRange"),
    ] {
        let e = env.err(
            "report_net_worth",
            json!({ "query": { "from": from, "to": to, "view": "combined" } }),
        );
        assert_eq!(e.code, ErrorCode::Validation, "{from} {to}");
        let fields = e.fields.unwrap_or_default();
        assert_eq!(
            fields.get(field).map(String::as_str),
            Some(code),
            "{from} {to}"
        );
    }
    // Before onboarding there is no household.
    let e = Env::bare().err(
        "report_net_worth",
        json!({ "query": { "from": "2026-01", "to": "2026-12", "view": "combined" } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
}

/// Ledger F1 (Q-fx-reports-2 A): per_installment legs are converted once, at the purchase
/// date, then spread — a rate that changes before the later installments does not apply.
#[test]
fn f1_per_installment_legs_convert_at_the_purchase_date() {
    let mut env = Env::new();
    env.rate("USD", "CLP", "2026-09-01", "950");
    env.rate("USD", "CLP", "2026-10-15", "1.000");
    let card = env.card("Visa USD", "USD", json!({}));
    env.usd_purchase(&card, "290,00", "100,00", "per_installment");
    let m = env.matrix("combined");
    assert_eq!(&summary(&m, "expense")[9..12], &[95_000, 95_000, 95_000]);
    assert_eq!(counts(&m["converted"]), usd1());
}

/// Ledger F2: spending lists the expenses it converted, and not converted income.
#[test]
fn f2_spending_lists_converted_expenses_only() {
    let mut env = Env::new();
    let wallet = env.plain("Cuenta USD", "checking", "USD");
    env.rate("USD", "CLP", "2026-09-01", "950");
    env.expense(&wallet, &household(), usd("10,00"), "2026-09-04");
    env.ok(
        "tx_create",
        json!({ "input": { "type": "income", "accountId": wallet,
                "categoryId": seed_id("income.salary"), "amount": usd("20,00"),
                "date": "2026-09-05" } }),
    );
    let s = env.spending("2026-09", "2026-09");
    assert_eq!(minor(&s["total"]), 9_500);
    assert_eq!(counts(&s["converted"]), usd1());
    assert_eq!(counts(&s["excluded"]), none());
    assert_eq!(
        counts(&env.matrix("combined")["converted"]),
        vec![("USD".to_owned(), 2)]
    );
}

/// Ledger F3 (DEC-103 Q9): an archived account keeps its balance in every point.
#[test]
fn f3_an_archived_account_keeps_its_history_in_net_worth() {
    let mut env = Env::new();
    let id = env.with_opening(
        "Cuenta antigua",
        "checking",
        "CLP",
        "household",
        "1.000.000",
        "2026-09-01",
    );
    env.ok("account_archive", json!({ "id": id }));
    let nw = env.net_worth("2026-09", "2026-12", "household");
    let assets: Vec<i64> = nw["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| minor(&p["assets"]))
        .collect();
    assert_eq!(assets, [1_000_000; 4]);
}

/// Ledger F17: the personal view leaves out another member's personal account (as sync
/// could bring in); combined sees it.
#[test]
fn f17_personal_net_worth_leaves_out_another_members_account() {
    let dir = std::env::temp_dir().join(format!("mrk-f2-f17-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let path = dir.join("mrkrabs.sqlite");
    let mut env = Env::onboard(Env::with(App::open(&path).unwrap()));
    env.with_opening("Mía", "checking", "CLP", "personal", "50.000", "2026-09-01");
    let theirs = env.with_opening(
        "Suya",
        "checking",
        "CLP",
        "personal",
        "70.000",
        "2026-09-01",
    );
    let other = "0190a5f4-0000-7000-8000-0000000000c2";
    mrk_store::Store::open(&path)
        .unwrap()
        .connection()
        .execute_batch(&format!(
            "INSERT INTO member (id, household_id, display_name, hlc, hlc_device)
               SELECT '{other}', id, 'Otra', 1, 'x' FROM household;
             UPDATE account SET owner_member_id = '{other}' WHERE id = '{theirs}';"
        ))
        .unwrap();
    let personal = env.net_worth("2026-12", "2026-12", "personal");
    assert_eq!(minor(&personal["points"][0]["assets"]), 50_000);
    let combined = env.net_worth("2026-12", "2026-12", "combined");
    assert_eq!(minor(&combined["points"][0]["assets"]), 120_000);
    drop(env);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Ledger F5: a linked section with nothing in it is included at zero, with no rate needed.
#[test]
fn f5_an_empty_linked_section_is_included_at_zero() {
    let mut env = Env::new();
    let section = env.card("Visa USD", "USD", json!({}));
    let card = env.card(
        "Visa",
        "CLP",
        json!({ "creditLimit": money("1.000.000", "CLP"), "linkedAccountId": section }),
    );
    env.expense(&card, &household(), money("50.000", "CLP"), "2026-12-01");
    let s = env.card_summary(&card);
    assert_eq!(s["linked"]["state"], "included");
    assert_eq!(minor(&s["linked"]["used"]), 0);
    assert_eq!(minor(&s["available"]), 950_000);
    assert_eq!(counts(&s["excluded"]), none());
    assert_eq!(counts(&s["converted"]), none());
}

/// A USD → EUR exchange from household USD savings into my personal EUR savings.
fn usd_to_personal_eur(env: &mut Env) {
    let usd_savings = env.plain("Ahorro USD", "savings", "USD");
    let eur_savings = env.account(json!({
        "name": "Ahorro EUR", "kind": "savings", "currency": "EUR", "scope": "personal"
    }));
    env.ok(
        "tx_create",
        json!({ "input": { "type": "fx_exchange", "fromAccountId": usd_savings,
                "fromAmount": usd("100,00"), "toAccountId": eur_savings,
                "toAmount": money("90,00", "EUR"), "date": "2026-09-04" } }),
    );
}

fn household_cash_flow(env: &mut Env) -> Value {
    env.ok(
        "report_cash_flow",
        json!({ "query": { "from": "2026-09", "to": "2026-09", "view": "household" } }),
    )
}

/// Ledger F8: a view lists converted only the currencies of saving legs it counts.
#[test]
fn f8_saved_lists_converted_only_for_legs_in_view() {
    let mut env = Env::new();
    env.rate("USD", "CLP", "2026-09-01", "950");
    env.rate("EUR", "CLP", "2026-09-01", "1.000");
    usd_to_personal_eur(&mut env);
    let cf = household_cash_flow(&mut env);
    assert_eq!(minor(&cf["months"][0]["saved"]), -95_000);
    assert_eq!(counts(&cf["converted"]), usd1());
    assert_eq!(counts(&cf["excluded"]), none());
}

/// Ledger F26 (A3): a view leaves out a transfer whose out-of-view foreign saving leg has
/// no rate, even when its own leg has one — never half-counted.
#[test]
fn f26_a_transfer_with_an_unrated_leg_out_of_view_is_left_out() {
    let mut env = Env::new();
    env.rate("USD", "CLP", "2026-09-01", "950");
    usd_to_personal_eur(&mut env);
    let cf = household_cash_flow(&mut env);
    assert_eq!(minor(&cf["months"][0]["saved"]), 0);
    assert_eq!(counts(&cf["excluded"]), vec![("EUR".to_owned(), 1)]);
    assert_eq!(counts(&cf["converted"]), none());
}

/// Ledger F16: legs that net to zero are no balance — nothing to convert or leave out.
#[test]
fn f16_a_foreign_account_netting_to_zero_has_no_balance() {
    let mut env = Env::new();
    let wallet = env.with_opening(
        "Cuenta USD",
        "checking",
        "USD",
        "household",
        "10,00",
        "2026-09-01",
    );
    env.expense(&wallet, &household(), usd("10,00"), "2026-09-04");
    let nw = env.net_worth("2026-09", "2026-12", "combined");
    assert_eq!(nw["isEmpty"], true);
    assert_eq!(counts(&nw["excluded"]), none());
    assert_eq!(counts(&nw["converted"]), none());
}
