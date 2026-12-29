//! JRN-2, M2's done-when ("the household can run a month entirely in Mr Krabs"), end to end
//! through the HTTP shell on a real database file: onboarding in CLP, category edits (rename,
//! create under a group, move), budgets for November (one on a group) copied into December,
//! a month of transactions, then the plan-vs-real matrix, the month calendar, cash flow,
//! spending and the drill-down, with exact amounts, and the same matrix after a reopen.
//!
//! Every step is an HTTP request to [`crate::router`] except one: no M2 command writes a
//! refund, so the single refund entry is written straight into the file: balanced legs with
//! foreign keys enforced, but no change-log row (it would not replicate). Reports read only
//! the ledger rows, so this is enough to prove how they net a refund.
//!
//! All data is synthetic (CLAUDE.md rule 7).

use std::path::Path as FsPath;

use axum::Router;
use mr_krabs_core::seed::seed_id;
use serde_json::{Value, json};

use crate::journey_support::{TempDir, clp, find_category, money, post, serve, str_of};

const NOV: &str = "2026-11";
const DEC: &str = "2026-12";
/// Month indexes in `budget_matrix` (January = 0).
const NOV_I: usize = 10;
const DEC_I: usize = 11;
/// Synthetic, UUID-shaped ids of the refund written into the file.
const REFUND: &str = "0190b000-0000-7000-8000-00000000f001";
const REFUND_ACCOUNT_LEG: &str = "0190b000-0000-7000-8000-00000000f002";
const REFUND_CATEGORY_LEG: &str = "0190b000-0000-7000-8000-00000000f003";

fn minor(m: &Value) -> i64 {
    str_of(m, "minor")
        .parse()
        .unwrap_or_else(|_| panic!("minor is not an integer in {m}"))
}

/// `(planned, actual, diff)` of a `PlanActualDto`, in minor units.
fn pad(cell: &Value) -> (i64, i64, i64) {
    (
        minor(&cell["planned"]),
        minor(&cell["actual"]),
        minor(&cell["diff"]),
    )
}

/// The row of a report whose category is `id`.
fn row<'a>(rows: &'a Value, id: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == id)
        .unwrap_or_else(|| panic!("category {id} has no row"))
}

/// `days` (minor units, day 1 first) with `cells` (day, amount) set and every other day 0.
fn days(n: usize, cells: &[(usize, i64)]) -> Vec<i64> {
    let mut v = vec![0; n];
    for &(day, amount) in cells {
        v[day - 1] = amount;
    }
    v
}

fn minors(list: &Value) -> Vec<i64> {
    list.as_array().unwrap().iter().map(minor).collect()
}

async fn budget(app: &Router, period: &str, category: &str, amount: &str) {
    let line = post(
        app,
        "budget_set",
        json!({ "input": {
            "period": period, "categoryId": category, "scope": "household", "amount": amount
        } }),
    )
    .await;
    assert_eq!(line["categoryId"], category);
    assert_eq!(line["period"], period);
}

/// `tx_create` of an expense or income; answers the new entry's id.
async fn tx(
    app: &Router,
    kind: &str,
    account: &str,
    category: &str,
    amount: Value,
    date: &str,
) -> String {
    let created = post(
        app,
        "tx_create",
        json!({ "input": {
            "type": kind, "accountId": account, "categoryId": category,
            "amount": amount, "date": date
        } }),
    )
    .await;
    assert_eq!(created["kind"], kind);
    str_of(&created, "id").to_owned()
}

/// Ids of the entries `tx_list` answers for a category drill-down (one page holds them all).
async fn drill_down(app: &Router, category: &str) -> Vec<String> {
    let page = post(
        app,
        "tx_list",
        json!({ "query": { "view": "combined", "categoryId": category } }),
    )
    .await;
    assert_eq!(page["nextCursor"], Value::Null);
    let mut ids: Vec<String> = page["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| str_of(r, "id").to_owned())
        .collect();
    ids.sort();
    ids
}

/// A refund of `amount` CLP into `account` from `category`, written into the file: the account
/// leg +, the category leg −, with foreign keys on. It bypasses the change log (see the module
/// doc); its HLC only has to satisfy the schema.
fn write_refund(db: &FsPath, account: &str, category: &str, amount: i64, date: &str) {
    let conn = rusqlite::Connection::open(db).unwrap();
    conn.pragma_update(None, "foreign_keys", true).unwrap();
    let device: String = conn
        .query_row("SELECT id FROM device WHERE is_local = 1", [], |r| r.get(0))
        .unwrap();
    let hlc: i64 = conn
        .query_row("SELECT max(hlc) + 1 FROM change_log", [], |r| r.get(0))
        .unwrap();
    conn.execute(
        "INSERT INTO journal_entry (id, entry_date, kind, description, hlc, hlc_device) \
         VALUES (?1, ?2, 'regular', 'Devolución', ?3, ?4)",
        rusqlite::params![REFUND, date, hlc, device],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO posting (id, entry_id, leg, account_id, amount_minor, currency_code, \
             status, hlc, hlc_device) \
         VALUES (?1, ?2, 'account', ?3, ?4, 'CLP', 'cleared', ?5, ?6)",
        rusqlite::params![REFUND_ACCOUNT_LEG, REFUND, account, amount, hlc, device],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO posting (id, entry_id, leg, category_id, amount_minor, currency_code, \
             hlc, hlc_device) \
         VALUES (?1, ?2, 'category', ?3, ?4, 'CLP', ?5, ?6)",
        rusqlite::params![REFUND_CATEGORY_LEG, REFUND, category, -amount, hlc, device],
    )
    .unwrap();
}

#[tokio::test]
async fn jrn2_m2_month_over_http_on_a_file_db() {
    let dir = TempDir::new("jrn2");
    let db = dir.0.join("mrkrabs.sqlite");
    let app = serve(&db);

    // ── Onboarding in CLP, a checking account and a USD account ──
    let household = post(
        &app,
        "household_create",
        json!({ "input": {
            "name": "Casa", "myName": "Yo", "baseCurrency": "CLP", "locale": "es-CL"
        } }),
    )
    .await;
    assert_eq!(household["baseCurrency"], "CLP");
    let checking = post(
        &app,
        "account_create",
        json!({ "input": {
            "name": "Cuenta corriente", "kind": "checking", "currency": "CLP",
            "openingBalance": { "amount": clp("2.000.000"), "date": "2026-11-01" }
        } }),
    )
    .await;
    let checking = str_of(&checking, "id").to_owned();
    let dollars = post(
        &app,
        "account_create",
        json!({ "input": {
            "name": "Cuenta dólares", "kind": "checking", "currency": "USD",
            "openingBalance": { "amount": money("500,00", "USD"), "date": "2026-11-01" }
        } }),
    )
    .await;
    let dollars = str_of(&dollars, "id").to_owned();
    let savings = seed_id("account.savings");

    // ── Categories: rename a seeded one, create one under a group, move one ──
    let income = seed_id("income");
    let salary = seed_id("income.salary");
    let fixed = seed_id("expense.fixed");
    let housing = seed_id("expense.fixed.housing");
    let variable = seed_id("expense.variable");
    let food = seed_id("expense.food");
    let supermarket = seed_id("expense.food.supermarket");
    let restaurants = seed_id("expense.food.restaurants");
    let leisure = seed_id("expense.leisure");
    let travel = seed_id("expense.leisure.travel");

    let renamed = post(
        &app,
        "category_update",
        json!({ "input": { "id": supermarket, "name": "Supermercado y feria" } }),
    )
    .await;
    assert_eq!(renamed["name"], "Supermercado y feria");
    let pet = post(
        &app,
        "category_create",
        json!({ "input": { "kind": "expense", "parentId": variable, "name": "Mascota" } }),
    )
    .await;
    assert_eq!(pet["parentId"], variable.as_str());
    let pet = str_of(&pet, "id").to_owned();
    let moved = post(
        &app,
        "category_move",
        json!({ "input": { "id": restaurants, "parentId": leisure, "index": 0 } }),
    )
    .await;
    assert_eq!(moved["parentId"], leisure.as_str());

    // Criterion 1: the tree shows all three edits.
    let tree = post(
        &app,
        "category_tree",
        json!({ "query": { "kind": "expense" } }),
    )
    .await;
    assert!(find_category(&tree, "Supermercado").is_none());
    let node = find_category(&tree, "Supermercado y feria").expect("renamed node");
    assert_eq!(node["id"], supermarket.as_str());
    assert_eq!(node["parentId"], food.as_str());
    let under = |group: &str| -> Vec<String> {
        find_category(&tree, group).expect(group)["children"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| str_of(c, "id").to_owned())
            .collect()
    };
    assert!(under("Gastos variables").contains(&pet));
    assert_eq!(under("Ocio").first(), Some(&restaurants));
    assert!(!under("Comida").contains(&restaurants));

    // ── Budgets for November (one on a group), one December slot pre-filled, then copy ──
    for (category, amount) in [
        (&salary, "2.500.000"),
        (&housing, "700.000"),
        (&supermarket, "400.000"),
        (&food, "50.000"),
        (&restaurants, "60.000"),
        (&pet, "30.000"),
    ] {
        budget(&app, NOV, category, amount).await;
    }
    budget(&app, DEC, &supermarket, "450.000").await;
    let copied = post(
        &app,
        "budget_copy_month",
        json!({ "input": { "from": NOV, "to": DEC } }),
    )
    .await;
    assert_eq!(
        copied,
        json!(5),
        "the pre-filled December slot is not overwritten"
    );

    // ── A month of transactions ──
    tx(
        &app,
        "income",
        &checking,
        &salary,
        clp("2.450.000"),
        "2026-11-05",
    )
    .await;
    tx(
        &app,
        "expense",
        &checking,
        &housing,
        clp("700.000"),
        "2026-11-05",
    )
    .await;
    let super_1 = tx(
        &app,
        "expense",
        &checking,
        &supermarket,
        clp("85.000"),
        "2026-11-08",
    )
    .await;
    let super_2 = tx(
        &app,
        "expense",
        &checking,
        &supermarket,
        clp("120.500"),
        "2026-11-15",
    )
    .await;
    let on_group = tx(
        &app,
        "expense",
        &checking,
        &food,
        clp("15.000"),
        "2026-11-15",
    )
    .await;
    let dinner = tx(
        &app,
        "expense",
        &checking,
        &restaurants,
        clp("32.000"),
        "2026-11-20",
    )
    .await;
    tx(
        &app,
        "expense",
        &checking,
        &pet,
        clp("18.990"),
        "2026-11-22",
    )
    .await;
    let trip = tx(
        &app,
        "expense",
        &dollars,
        &travel,
        money("45,00", "USD"),
        "2026-11-21",
    )
    .await;
    let transfer = post(
        &app,
        "tx_create",
        json!({ "input": {
            "type": "transfer", "fromAccountId": checking, "toAccountId": savings,
            "amount": clp("300.000"), "date": "2026-11-25"
        } }),
    )
    .await;
    assert_eq!(transfer["kind"], "transfer");
    write_refund(&db, &checking, &supermarket, 10_500, "2026-11-18");

    let usd_once = json!([{ "currency": "USD", "count": 1 }]);

    // ── Criterion 2: the plan-vs-real matrix ──
    let matrix = post(
        &app,
        "budget_matrix",
        json!({ "query": { "year": 2026, "view": "combined" } }),
    )
    .await;
    assert_eq!(matrix["baseCurrency"], "CLP");
    assert_eq!(
        matrix["excluded"], usd_once,
        "the USD expense is counted, not summed"
    );
    let rows = &matrix["rows"];
    let nov = |id: &str| pad(&row(rows, id)["months"][NOV_I]);
    let dec = |id: &str| pad(&row(rows, id)["months"][DEC_I]);
    assert_eq!(nov(&income), (2_500_000, 2_450_000, 50_000));
    assert_eq!(nov(&salary), (2_500_000, 2_450_000, 50_000));
    assert_eq!(nov(&fixed), (700_000, 700_000, 0));
    assert_eq!(nov(&housing), (700_000, 700_000, 0));
    // Net of the refund: 85.000 + 120.500 − 10.500.
    assert_eq!(nov(&supermarket), (400_000, 195_000, 205_000));
    // The group's own line and entry plus its children's; Restaurantes moved out.
    assert_eq!(minor(&row(rows, &food)["ownPlanned"][NOV_I]), 50_000);
    assert_eq!(row(rows, &food)["category"]["isGroup"], true);
    assert_eq!(nov(&food), (450_000, 210_000, 240_000));
    assert_eq!(nov(&restaurants), (60_000, 32_000, 28_000));
    // The USD trip is not in Ocio.
    assert_eq!(nov(&leisure), (60_000, 32_000, 28_000));
    assert_eq!(nov(&travel), (0, 0, 0));
    assert_eq!(nov(&pet), (30_000, 18_990, 11_010));
    assert_eq!(nov(&variable), (30_000, 18_990, 11_010));
    assert_eq!(
        str_of(&row(rows, &food)["months"][NOV_I]["actual"], "display"),
        "$210.000"
    );

    let summary = &matrix["summary"];
    assert_eq!(
        pad(&summary["income"]["months"][NOV_I]),
        (2_500_000, 2_450_000, 50_000)
    );
    assert_eq!(
        pad(&summary["expense"]["months"][NOV_I]),
        (1_240_000, 960_990, 279_010)
    );
    assert_eq!(
        pad(&summary["saved"]["months"][NOV_I]),
        (0, 300_000, -300_000)
    );
    // Free cash flow: 2.450.000 − 960.990 − 300.000.
    assert_eq!(
        minor(&summary["freeCashFlow"]["months"][NOV_I]["actual"]),
        1_189_010
    );

    // December: the copied plan, the kept pre-filled slot, nothing spent yet.
    assert_eq!(dec(&supermarket), (450_000, 0, 450_000));
    assert_eq!(dec(&food), (500_000, 0, 500_000));
    assert_eq!(dec(&salary), (2_500_000, 0, 2_500_000));
    assert_eq!(dec(&housing), (700_000, 0, 700_000));
    assert_eq!(dec(&restaurants), (60_000, 0, 60_000));
    assert_eq!(dec(&pet), (30_000, 0, 30_000));
    assert_eq!(pad(&row(rows, &food)["year"]), (950_000, 210_000, 740_000));
    for i in (0..12).filter(|&i| i != NOV_I && i != DEC_I) {
        assert_eq!(
            pad(&summary["expense"]["months"][i]),
            (0, 0, 0),
            "month {i}"
        );
    }

    // ── Criterion 3: the month calendar ──
    let calendar = post(
        &app,
        "report_month_calendar",
        json!({ "query": { "month": NOV, "view": "combined" } }),
    )
    .await;
    assert_eq!(calendar["daysInMonth"], 30);
    assert_eq!(calendar["excluded"], usd_once);
    let expense_days = minors(&calendar["dayTotals"]["expense"]);
    assert_eq!(
        expense_days,
        days(
            30,
            &[
                (5, 700_000),
                (8, 85_000),
                (15, 135_500),
                (18, -10_500),
                (20, 32_000),
                (22, 18_990)
            ]
        )
    );
    assert_eq!(expense_days.iter().sum::<i64>(), 960_990);
    assert_eq!(
        minors(&calendar["dayTotals"]["income"]),
        days(30, &[(5, 2_450_000)]),
        "the opening balance on day 1 is not income"
    );
    let cal = &calendar["rows"];
    assert_eq!(
        minors(&row(cal, &supermarket)["days"]),
        days(30, &[(8, 85_000), (15, 120_500), (18, -10_500)])
    );
    assert_eq!(minor(&row(cal, &supermarket)["total"]), 195_000);
    assert_eq!(
        minors(&row(cal, &food)["days"]),
        days(30, &[(8, 85_000), (15, 135_500), (18, -10_500)])
    );
    assert_eq!(minor(&row(cal, &food)["total"]), 210_000);

    // ── Criterion 4: cash flow ──
    let flow = post(
        &app,
        "report_cash_flow",
        json!({ "query": { "from": NOV, "to": DEC, "view": "combined" } }),
    )
    .await;
    assert_eq!(flow["excluded"], usd_once);
    let months = flow["months"].as_array().unwrap();
    assert_eq!(months.len(), 2);
    let n = &months[0];
    assert_eq!(n["month"], NOV);
    assert_eq!(
        [
            minor(&n["income"]),
            minor(&n["expense"]),
            minor(&n["saved"]),
            minor(&n["freeCashFlow"])
        ],
        [2_450_000, 960_990, 300_000, 1_189_010]
    );
    assert_eq!(
        [
            minor(&n["plot"]["income"]),
            minor(&n["plot"]["expense"]),
            minor(&n["plot"]["saved"]),
            minor(&n["plot"]["freeCashFlow"])
        ],
        [2_450_000, -960_990, -300_000, 1_189_010]
    );
    // 300.000 ÷ 2.450.000 = 12,24 %.
    assert_eq!(
        n["savingsRate"],
        json!({ "bp": 1224, "display": { "es-CL": "12,2\u{a0}%", "en": "12.2%" } })
    );
    let d = &months[1];
    assert_eq!(d["month"], DEC);
    for line in ["income", "expense", "saved", "freeCashFlow"] {
        assert_eq!(minor(&d[line]), 0, "December {line}");
    }
    assert_eq!(d["savingsRate"], Value::Null);

    // ── Criterion 5: spending by category ──
    let spending = post(
        &app,
        "report_spending",
        json!({ "query": { "from": NOV, "to": NOV, "view": "combined" } }),
    )
    .await;
    assert_eq!(minor(&spending["total"]), 960_990);
    assert_eq!(spending["excluded"], usd_once);
    let roots: Vec<&Value> = spending["rows"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["category"]["depth"] == 0)
        .collect();
    let spent: Vec<(String, i64, Option<i64>)> = roots
        .iter()
        .take(4)
        .map(|r| {
            (
                str_of(&r["category"], "id").to_owned(),
                minor(&r["amount"]),
                r["share"]["bp"].as_i64(),
            )
        })
        .collect();
    assert_eq!(
        spent,
        vec![
            (fixed.clone(), 700_000, Some(7_284)),
            (food.clone(), 210_000, Some(2_185)),
            (leisure.clone(), 32_000, Some(333)),
            (variable.clone(), 18_990, Some(198)),
        ],
        "largest first, shares by largest remainder"
    );
    let shown: Vec<&str> = roots
        .iter()
        .take(4)
        .map(|r| str_of(&r["share"]["display"], "es-CL"))
        .collect();
    assert_eq!(
        shown,
        ["72,8\u{a0}%", "21,9\u{a0}%", "3,3\u{a0}%", "2,0\u{a0}%"]
    );
    assert!(roots.iter().skip(4).all(|r| minor(&r["amount"]) == 0));
    let share_sum: i64 = roots.iter().filter_map(|r| r["share"]["bp"].as_i64()).sum();
    assert_eq!(share_sum, 10_000);
    assert_eq!(
        roots
            .iter()
            .filter(|r| r["category"]["kind"] != "expense")
            .count(),
        0,
        "spending lists expense categories only"
    );

    // ── Criterion 6: drill-down from a group returns its descendants' entries ──
    let mut expected = vec![super_1, super_2, on_group, REFUND.to_owned()];
    expected.sort();
    assert_eq!(drill_down(&app, &food).await, expected);
    let mut expected = vec![dinner, trip];
    expected.sort();
    assert_eq!(drill_down(&app, &leisure).await, expected);

    // ── Criterion 7: the same matrix after reopening the file ──
    drop(app);
    let reopened = serve(&db);
    let again = post(
        &reopened,
        "budget_matrix",
        json!({ "query": { "year": 2026, "view": "combined" } }),
    )
    .await;
    assert_eq!(again, matrix);
}
