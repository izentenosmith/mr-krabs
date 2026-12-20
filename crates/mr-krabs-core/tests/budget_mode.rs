//! Acceptance tests for B1 (M4 budget mode, REQ-39, DEC-100 Q2, DEC-102 Q5, ADR-0013).
//! Every test acts through `commands::dispatch` on `App::open_in_memory`; one test per
//! criterion of the B1 brief (`.workflow/brief.md`), REQ-39's three steps named `req39_step…`.

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::seed::seed_id;
use std::path::PathBuf;

use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_store::Store;
use serde_json::{Value, json};

struct Env {
    app: App,
    /// The database file, for tests that read or write rows no command can (`Env::on_disk`).
    path: Option<PathBuf>,
}

impl Env {
    fn bare() -> Self {
        Self {
            app: App::open_in_memory().unwrap(),
            path: None,
        }
    }

    fn onboard(mut self) -> Self {
        self.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        self
    }

    fn new() -> Self {
        Self::bare().onboard()
    }

    /// An onboarded app on a fresh temp file, so a second connection can reach its rows.
    fn on_disk(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-b1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mrkrabs.sqlite");
        Self {
            app: App::open(&path).unwrap(),
            path: Some(path),
        }
        .onboard()
    }

    fn raw(&self) -> Store {
        Store::open(self.path.as_ref().unwrap()).unwrap()
    }

    fn count(&self, sql: &str) -> i64 {
        self.raw()
            .connection()
            .query_row(sql, [], |r| r.get(0))
            .unwrap()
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

    /// A CLP card closing on the 20th, due on the 5th (a purchase on 2026-11-02 is first due
    /// in 2026-12).
    fn card(&mut self, currency: &str, scope: &str) -> String {
        self.ok(
            "account_create",
            json!({ "input": { "name": format!("Visa {currency} {scope}"), "kind": "credit_card",
                    "currency": currency, "scope": scope, "statementDay": 20, "dueDay": 5 } }),
        )["id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    /// An installment purchase in the household category, interest in repairs.
    fn purchase(&mut self, p: Purchase) -> Value {
        let money = |a: &str| json!({ "amount": a, "currency": p.currency });
        let mut input = json!({
            "type": "installment_purchase", "accountId": p.card, "categoryId": household(),
            "price": money(p.price), "installments": p.n, "installmentAmount": money(p.cuota),
            "interestCategoryId": repairs(), "date": p.date, "description": "Refrigerador"
        });
        if let Some(mode) = p.mode {
            input["budgetMode"] = json!(mode);
        }
        if let Some(first) = p.first_due {
            input["firstDueMonth"] = json!(first);
        }
        self.ok("tx_create", json!({ "input": input }))
    }

    fn matrix(&mut self, year: u16, view: &str) -> Value {
        self.ok(
            "budget_matrix",
            json!({ "query": { "year": year, "view": view } }),
        )
    }

    fn calendar(&mut self, month: &str, view: &str) -> Value {
        self.ok(
            "report_month_calendar",
            json!({ "query": { "month": month, "view": view } }),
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
}

struct Purchase<'a> {
    card: &'a str,
    currency: &'a str,
    price: &'a str,
    n: u8,
    cuota: &'a str,
    date: &'a str,
    mode: Option<&'a str>,
    first_due: Option<&'a str>,
}

/// 600.000 in 6 × 104.500 (27.000 interest) on 2026-11-02: due 2026-12 … 2027-05.
fn fridge<'a>(card: &'a str, mode: Option<&'a str>) -> Purchase<'a> {
    Purchase {
        card,
        currency: "CLP",
        price: "600.000",
        n: 6,
        cuota: "104.500",
        date: "2026-11-02",
        mode,
        first_due: None,
    }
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
    v["minor"].as_str().unwrap().parse().unwrap()
}

/// A matrix row's actual for each month, January first.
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

/// The matrix's total expense per month, January first.
fn expense_actuals(m: &Value) -> Vec<i64> {
    m["summary"]["expense"]["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| minor(&c["actual"]))
        .collect()
}

fn calendar_expense_total(c: &Value) -> i64 {
    c["dayTotals"]["expense"]
        .as_array()
        .unwrap()
        .iter()
        .map(minor)
        .sum()
}

fn calendar_row_days(c: &Value, category: &str) -> Vec<i64> {
    c["rows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == category)
        .unwrap()["days"]
        .as_array()
        .unwrap()
        .iter()
        .map(minor)
        .collect()
}

fn excluded(report: &Value) -> Vec<(String, u64)> {
    report["excluded"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| {
            (
                e["currency"].as_str().unwrap().to_owned(),
                e["count"].as_u64().unwrap(),
            )
        })
        .collect()
}

const PER: Option<&str> = Some("per_installment");
const AT: Option<&str> = Some("at_purchase");

// ───────────────────────────── AC1 tracer ─────────────────────────────

/// AC1: a per_installment purchase counts 104.500 in each installment month (100.000 price +
/// 4.500 interest), nothing in the purchase month.
#[test]
fn req39_ac1_a_per_installment_purchase_counts_in_each_installment_month() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, PER));

    let y26 = env.matrix(2026, "combined");
    assert_eq!(row_actuals(&y26, &household())[10], 0, "November");
    assert_eq!(row_actuals(&y26, &repairs())[10], 0, "November");
    assert_eq!(row_actuals(&y26, &household())[11], 100_000, "December");
    assert_eq!(row_actuals(&y26, &repairs())[11], 4_500, "December");
    assert_eq!(expense_actuals(&y26)[10..], [0, 104_500]);

    let y27 = env.matrix(2027, "combined");
    assert_eq!(
        expense_actuals(&y27),
        [
            104_500, 104_500, 104_500, 104_500, 104_500, 0, 0, 0, 0, 0, 0, 0
        ]
    );
}

// ───────────────────────────── REQ-39 steps ─────────────────────────────

/// REQ-39 step 1 (AC2): the same purchase in both modes has the same year total and different
/// month actuals; the ledger is the same in both.
#[test]
fn req39_step1_same_purchase_both_modes_same_year_total_different_months() {
    let run = |mode| {
        let mut env = Env::new();
        let card = env.card("CLP", "household");
        // 2026-01-10 is first due in 2026-02: the schedule is Feb … Jul, inside 2026.
        env.purchase(Purchase {
            date: "2026-01-10",
            ..fridge(&card, mode)
        });
        let m = env.matrix(2026, "combined");
        let items = env.ok("tx_list", json!({ "query": { "view": "combined" } }))["items"].clone();
        let accounts = env.ok("account_list", json!({ "query": { "view": "combined" } }));
        let balance = accounts
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["account"]["id"] == card.as_str())
            .unwrap()["balance"]
            .clone();
        (m, items, balance)
    };
    let (at, at_items, at_balance) = run(AT);
    let (per, per_items, per_balance) = run(PER);

    let year = |m: &Value| minor(&m["summary"]["expense"]["year"]["actual"]);
    assert_eq!(year(&at), 627_000);
    assert_eq!(year(&per), 627_000);
    assert_eq!(expense_actuals(&at)[..8], [627_000, 0, 0, 0, 0, 0, 0, 0]);
    assert_eq!(
        expense_actuals(&per)[..8],
        [0, 104_500, 104_500, 104_500, 104_500, 104_500, 104_500, 0]
    );
    let row_year = |m: &Value, c: &str| row_actuals(m, c).iter().sum::<i64>();
    assert_eq!(row_year(&per, &household()), 600_000);
    assert_eq!(row_year(&per, &repairs()), 27_000);

    // The ledger never changes with the mode.
    let strip = |items: &Value| {
        items
            .as_array()
            .unwrap()
            .iter()
            .map(|i| {
                (
                    i["date"].clone(),
                    i["amount"].clone(),
                    i["categoryId"].clone(),
                )
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(strip(&at_items), strip(&per_items));
    assert_eq!(at_balance["minor"], per_balance["minor"]);
}

/// REQ-39 step 2 (AC3): every month's calendar expense total equals the matrix's expense
/// actual, in both modes; per_installment parts sit on the purchase day, clamped.
#[test]
fn req39_step2_calendar_month_total_equals_matrix_actual_in_both_modes() {
    for mode in [AT, PER] {
        let mut env = Env::new();
        let card = env.card("CLP", "household");
        // Bought on 2026-01-31, due Feb … May: day 31 clamps to Feb 28 and Apr 30.
        env.purchase(Purchase {
            n: 4,
            price: "400.000",
            cuota: "100.000",
            date: "2026-01-31",
            first_due: Some("2026-02"),
            ..fridge(&card, mode)
        });
        env.ok(
            "tx_create",
            json!({ "input": { "type": "expense", "accountId": card,
                    "categoryId": household(), "amount": { "amount": "7.000", "currency": "CLP" },
                    "date": "2026-03-15" } }),
        );
        let m = env.matrix(2026, "combined");
        let expense = expense_actuals(&m);
        for (i, month) in (1..=12).map(|n| format!("2026-{n:02}")).enumerate() {
            let c = env.calendar(&month, "combined");
            assert_eq!(calendar_expense_total(&c), expense[i], "{mode:?} {month}");
        }
        if mode == PER {
            let feb = calendar_row_days(&env.calendar("2026-02", "combined"), &household());
            assert_eq!(feb.len(), 28);
            assert_eq!(feb[27], 100_000, "Feb 28");
            let apr = calendar_row_days(&env.calendar("2026-04", "combined"), &household());
            assert_eq!(apr[29], 100_000, "Apr 30");
            let jan = env.calendar("2026-01", "combined");
            assert_eq!(calendar_expense_total(&jan), 0);
        } else {
            let jan = calendar_row_days(&env.calendar("2026-01", "combined"), &household());
            assert_eq!(jan[30], 400_000, "Jan 31");
        }
    }
}

/// REQ-39 step 3 (AC4): `settings_update {budgetMode}` changes the household default; a new
/// plan takes it, an old plan keeps its own.
#[test]
fn req39_step3_settings_update_sets_the_default_for_new_plans_only() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    let old = env.purchase(fridge(&card, None));
    assert_eq!(old["installment"]["budgetMode"], "per_installment");

    let s = env.ok(
        "settings_update",
        json!({ "input": { "budgetMode": "at_purchase" } }),
    );
    assert_eq!(s["budgetMode"], "at_purchase");
    assert_eq!(
        env.ok("settings_get", json!({}))["budgetMode"],
        "at_purchase"
    );

    let new = env.purchase(Purchase {
        date: "2026-11-03",
        ..fridge(&card, None)
    });
    assert_eq!(new["installment"]["budgetMode"], "at_purchase");

    // November: only the new plan, whole; December: the old plan's first installment only.
    let m = env.matrix(2026, "combined");
    assert_eq!(expense_actuals(&m)[10..], [627_000, 104_500]);
}

// ───────────────────────────── more criteria ─────────────────────────────

/// AC5: cash flow and spending attribute per installment too.
#[test]
fn req39_ac5_cash_flow_and_spending_attribute_per_installment() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, PER));
    let cf = env.cash_flow("2026-11", "2027-06");
    let months: Vec<i64> = cf["months"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| minor(&m["expense"]))
        .collect();
    assert_eq!(
        months,
        [0, 104_500, 104_500, 104_500, 104_500, 104_500, 104_500, 0]
    );
    assert_eq!(minor(&cf["months"][1]["freeCashFlow"]), -104_500);

    let s = env.spending("2027-01", "2027-02");
    assert_eq!(minor(&s["total"]), 209_000);
    let row = |s: &Value, c: &str| {
        minor(
            &s["rows"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["category"]["id"] == c)
                .unwrap()["amount"],
        )
    };
    assert_eq!(row(&s, &household()), 200_000);
    assert_eq!(row(&s, &repairs()), 9_000);
}

/// AC6: each month's price part + interest part = the installment; each leg's parts add up to
/// the leg; a zero-interest plan has only its price leg.
#[test]
fn req39_ac6_each_month_splits_into_price_and_interest_parts() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    // 100.000 in 3 × 33.500: 500 of interest spread with the price.
    env.purchase(Purchase {
        price: "100.000",
        n: 3,
        cuota: "33.500",
        ..fridge(&card, PER)
    });
    let y27 = env.matrix(2027, "combined");
    let y26 = env.matrix(2026, "combined");
    let price: Vec<i64> = [row_actuals(&y26, &household())[11]]
        .into_iter()
        .chain(row_actuals(&y27, &household())[..2].iter().copied())
        .collect();
    let interest: Vec<i64> = [row_actuals(&y26, &repairs())[11]]
        .into_iter()
        .chain(row_actuals(&y27, &repairs())[..2].iter().copied())
        .collect();
    assert_eq!(price.iter().sum::<i64>(), 100_000);
    assert_eq!(interest.iter().sum::<i64>(), 500);
    for i in 0..3 {
        assert_eq!(price[i] + interest[i], 33_500, "installment {}", i + 1);
        assert!(interest[i] >= 0);
    }

    let mut env = Env::new();
    let card = env.card("CLP", "household");
    env.purchase(Purchase {
        cuota: "100.000",
        ..fridge(&card, PER)
    });
    let y26 = env.matrix(2026, "combined");
    assert_eq!(row_actuals(&y26, &household())[11], 100_000);
    assert_eq!(row_actuals(&y26, &repairs())[11], 0);
}

/// AC7: the parent's actual per month is the sum of its children's.
#[test]
fn req39_ac7_the_parent_rolls_up_both_legs() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, PER));
    let y27 = env.matrix(2027, "combined");
    let (parent, a, b) = (
        row_actuals(&y27, &variable()),
        row_actuals(&y27, &household()),
        row_actuals(&y27, &repairs()),
    );
    for i in 0..12 {
        assert_eq!(parent[i], a[i] + b[i], "month {i}");
    }
    assert_eq!(parent[0], 104_500);
}

/// Edge: a range after the purchase counts its installments; a range before the first due
/// month counts nothing (contrast: at_purchase counts it all there).
#[test]
fn req39_edge_a_range_counts_only_its_own_installments() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, PER));
    assert_eq!(minor(&env.spending("2027-03", "2027-03")["total"]), 104_500);
    assert_eq!(minor(&env.spending("2026-11", "2026-11")["total"]), 0);

    let mut env = Env::new();
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, AT));
    assert_eq!(minor(&env.spending("2026-11", "2026-11")["total"]), 627_000);
    assert_eq!(minor(&env.spending("2027-03", "2027-03")["total"]), 0);
}

/// Edge: a USD per_installment plan is counted in `excluded` where one of its installments
/// falls, and nowhere else.
#[test]
fn req39_edge_a_foreign_plan_is_excluded_where_its_installments_fall() {
    let mut env = Env::new();
    let card = env.card("USD", "household");
    env.purchase(Purchase {
        currency: "USD",
        price: "300,00",
        n: 3,
        cuota: "100,00",
        ..fridge(&card, PER)
    });
    assert_eq!(excluded(&env.spending("2026-11", "2026-11")), []);
    assert_eq!(
        excluded(&env.spending("2027-01", "2027-02")),
        [("USD".to_owned(), 1)]
    );
    assert_eq!(
        excluded(&env.calendar("2027-02", "combined")),
        [("USD".to_owned(), 1)]
    );
    assert_eq!(excluded(&env.calendar("2027-03", "combined")), []);
    assert_eq!(
        excluded(&env.matrix(2026, "combined")),
        [("USD".to_owned(), 1)]
    );
}

/// Edge: the view filter applies every month — a personal card's plan is in the personal and
/// combined views, not the household one.
#[test]
fn req39_edge_a_personal_plan_follows_the_view_in_every_month() {
    let mut env = Env::new();
    let card = env.card("CLP", "personal");
    env.purchase(fridge(&card, PER));
    let y27 = |env: &mut Env, view| expense_actuals(&env.matrix(2027, view))[0];
    assert_eq!(y27(&mut env, "personal"), 104_500);
    assert_eq!(y27(&mut env, "combined"), 104_500);
    assert_eq!(y27(&mut env, "household"), 0);
}

/// Edge: `settings_update` with nothing changes nothing; an unknown key or mode is refused;
/// before onboarding it is `NOT_FOUND`.
#[test]
fn req39_edge_settings_update_refusals_and_no_op() {
    let mut env = Env::new();
    let before = env.ok("settings_get", json!({}));
    assert_eq!(env.ok("settings_update", json!({ "input": {} })), before);
    let e = env.err(
        "settings_update",
        json!({ "input": { "budgetMode": "monthly" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    let e = env.err(
        "settings_update",
        json!({ "input": { "budgetmode": "at_purchase" } }),
    );
    assert_eq!(e.code, ErrorCode::Validation);
    assert_eq!(env.ok("settings_get", json!({})), before);

    let mut bare = Env::bare();
    let e = bare.err(
        "settings_update",
        json!({ "input": { "budgetMode": "at_purchase" } }),
    );
    assert_eq!(e.code, ErrorCode::NotFound);
}

// ───────────────────────────── remediation (iteration 1) ─────────────────────────────

/// F3: an installment whose stored due month does not parse makes its plan report at
/// purchase; every report still answers.
#[test]
fn f3_an_unparsable_due_month_places_the_plan_at_purchase() {
    let mut env = Env::on_disk("f3");
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, PER));
    env.raw()
        .connection()
        .execute_batch("UPDATE installment SET due_month = '2027-13' WHERE number = 3")
        .unwrap();
    let y26 = env.matrix(2026, "combined");
    assert_eq!(expense_actuals(&y26)[10..], [627_000, 0]);
    assert_eq!(expense_actuals(&env.matrix(2027, "combined")), [0; 12]);
    env.calendar("2027-03", "combined");
    env.cash_flow("2026-01", "2027-12");
    env.spending("2027-01", "2027-12");
}

/// F5, F7: a new mode adds one household change for budget_mode; `{}` and the same mode
/// add none, and `{}` keeps a mode that is not the default.
#[test]
fn f5_settings_update_logs_one_change_and_no_op_logs_none() {
    let mut env = Env::on_disk("f5");
    let changes =
        |env: &Env| env.count("SELECT count(*) FROM change_log WHERE entity = 'household'");
    let before = changes(&env);
    env.ok(
        "settings_update",
        json!({ "input": { "budgetMode": "at_purchase" } }),
    );
    assert_eq!(changes(&env), before + 1);
    assert_eq!(
        env.count(
            "SELECT count(*) FROM change_log WHERE entity = 'household' \
             AND fields_json LIKE '%budget_mode%' AND fields_json NOT LIKE '%locale%'"
        ),
        1
    );
    assert_eq!(
        env.ok("settings_update", json!({ "input": {} }))["budgetMode"],
        "at_purchase"
    );
    env.ok(
        "settings_update",
        json!({ "input": { "budgetMode": "at_purchase" } }),
    );
    assert_eq!(changes(&env), before + 1);
    assert_eq!(
        env.ok("settings_get", json!({}))["budgetMode"],
        "at_purchase"
    );
}

/// F12: the store loads the plans dated in the range or with a live installment due in it,
/// and none whose plan, entry or only in-range installment is deleted.
#[test]
fn f12_plans_for_report_filters_dates_and_deleted_rows() {
    let mut env = Env::on_disk("f12");
    let card = env.card("CLP", "household");
    env.purchase(fridge(&card, PER));
    let plans = |env: &Env, from: &str, to: &str| {
        env.raw()
            .plans_for_report(&format!("{from}-01"), &format!("{to}-28"), from, to)
            .unwrap()
            .len()
    };
    assert_eq!(plans(&env, "2026-11", "2026-11"), 1, "dated in range");
    assert_eq!(plans(&env, "2027-05", "2027-05"), 1, "last installment");
    assert_eq!(plans(&env, "2027-06", "2027-12"), 0, "after the schedule");
    assert_eq!(plans(&env, "2026-01", "2026-10"), 0, "before the purchase");
    env.raw()
        .connection()
        .execute_batch("UPDATE installment SET deleted = 1 WHERE number = 6")
        .unwrap();
    assert_eq!(plans(&env, "2027-05", "2027-05"), 0, "deleted installment");
    env.raw()
        .connection()
        .execute_batch("UPDATE journal_entry SET deleted = 1 WHERE kind = 'installment_purchase'")
        .unwrap();
    assert_eq!(plans(&env, "2026-11", "2027-04"), 0, "deleted entry");
    env.raw()
        .connection()
        .execute_batch(
            "UPDATE journal_entry SET deleted = 0 WHERE kind = 'installment_purchase'; \
             UPDATE installment_plan SET deleted = 1",
        )
        .unwrap();
    assert_eq!(plans(&env, "2026-11", "2027-04"), 0, "deleted plan");
}

/// F13: deleting a per-installment purchase removes it from every month; restoring it brings
/// its installments back.
#[test]
fn f13_delete_and_restore_a_per_installment_purchase() {
    let mut env = Env::new();
    let card = env.card("CLP", "household");
    let id = env.purchase(fridge(&card, PER))["id"]
        .as_str()
        .unwrap()
        .to_owned();
    env.ok("tx_delete", json!({ "id": id }));
    assert_eq!(expense_actuals(&env.matrix(2026, "combined")), [0; 12]);
    assert_eq!(expense_actuals(&env.matrix(2027, "combined")), [0; 12]);
    env.ok("tx_restore", json!({ "id": id }));
    assert_eq!(
        expense_actuals(&env.matrix(2027, "combined"))[..6],
        [104_500, 104_500, 104_500, 104_500, 104_500, 0]
    );
}
