//! JRN-3, M4's done-when ("cards, cuotas, recurring bills and a salary, USD/UF rates and an FX
//! exchange, all converted into CLP"), end to end through the HTTP shell on a real database
//! file: a household in CLP with a checking account, USD savings, a CLP Visa with a linked USD
//! section, a UF mortgage and a personal account; USD rates from a `fecha;valor` file and by
//! hand, UF rates by hand, and a mistyped rate deleted; an FX exchange; two installment
//! purchases, one per budget mode; USD card purchases (one before any rate); recurring rent,
//! electricity, a subscription, a salary and common charges still in their window, posted,
//! linked and skipped since the last run; detection and a dismissed suggestion; the FR-BU-06
//! flag; `report_upcoming`; the matrix and calendar in both budget modes; converted cash flow
//! and spending; `card_summary`; net worth by kind (DEC-125); the same numbers after a
//! reopen; and a rule deleted.
//!
//! "Today" is fixed at 2026-12-03 with `App::set_today`, the test hook R1's tests use: no
//! command sets it. Every other step is an HTTP request to [`crate::router`]. Amounts are
//! hand-computed in the comments next to each assertion. All data is synthetic (rule 7).

use std::path::Path as FsPath;
use std::sync::{Arc, Mutex};

use axum::Router;
use mr_krabs_core::App;
use mr_krabs_core::seed::seed_id;
use serde_json::{Value, json};

use crate::journey_support::{TempDir, clp, money, post, str_of};

const TODAY: &str = "2026-12-03";
/// Month indexes in `budget_matrix` (January = 0).
const SEP: usize = 8;
const OCT: usize = 9;
const NOV: usize = 10;
const DEC: usize = 11;

/// The devserver as `main` builds it, on the file at `path`, with today fixed.
fn serve_on(path: &FsPath, today: &str) -> Router {
    let mut app = App::open(path).unwrap();
    app.set_today(Some(today)).unwrap();
    crate::router(Arc::new(Mutex::new(app)))
}

fn minor(m: &Value) -> i64 {
    str_of(m, "minor")
        .parse()
        .unwrap_or_else(|_| panic!("minor is not an integer in {m}"))
}

/// The actuals of a list of `PlanActualDto`.
fn actuals(cells: &Value) -> Vec<i64> {
    cells
        .as_array()
        .unwrap()
        .iter()
        .map(|c| minor(&c["actual"]))
        .collect()
}

fn minors(list: &Value) -> Vec<i64> {
    list.as_array().unwrap().iter().map(minor).collect()
}

/// The row of a report whose category is `id`.
fn row<'a>(rows: &'a Value, id: &str) -> &'a Value {
    rows.as_array()
        .unwrap()
        .iter()
        .find(|r| r["category"]["id"] == id)
        .unwrap_or_else(|| panic!("category {id} has no row"))
}

/// `[(currency, count)]` of an `excluded` / `converted` list.
fn counts(list: &Value) -> Vec<(String, u64)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|c| {
            (
                str_of(c, "currency").to_owned(),
                c["count"].as_u64().unwrap(),
            )
        })
        .collect()
}

fn usd(n: u64) -> Vec<(String, u64)> {
    vec![("USD".to_owned(), n)]
}

/// `days` (minor units, day 1 first) with `cells` (day, amount) set and every other day 0.
fn days(n: usize, cells: &[(usize, i64)]) -> Vec<i64> {
    let mut v = vec![0; n];
    for &(day, amount) in cells {
        v[day - 1] = amount;
    }
    v
}

async fn account(app: &Router, input: Value) -> String {
    let created = post(app, "account_create", json!({ "input": input })).await;
    str_of(&created, "id").to_owned()
}

/// `tx_create`; answers the new entry's id.
async fn create(app: &Router, input: Value) -> String {
    let created = post(app, "tx_create", json!({ "input": input })).await;
    str_of(&created, "id").to_owned()
}

/// An expense of `amount` (a `MoneyInput`) from `account` against `category`.
async fn expense(
    app: &Router,
    account: &str,
    category: &str,
    amount: Value,
    date: &str,
    description: &str,
) -> String {
    create(
        app,
        json!({
            "type": "expense", "accountId": account, "categoryId": category,
            "amount": amount, "date": date, "description": description
        }),
    )
    .await
}

async fn rule(app: &Router, input: Value) -> String {
    let created = post(app, "recurring_upsert", json!({ "input": input })).await;
    str_of(&created, "id").to_owned()
}

/// `(ruleName, date, overdue, actionable)` of each occurrence.
fn occurrences(list: &Value) -> Vec<(String, String, bool, bool)> {
    list.as_array()
        .unwrap()
        .iter()
        .map(|o| {
            (
                str_of(o, "ruleName").to_owned(),
                str_of(o, "date").to_owned(),
                o["overdue"].as_bool().unwrap(),
                o["actionable"].as_bool().unwrap(),
            )
        })
        .collect()
}

/// `report_upcoming`'s items as `(type, date, name, amount minor or null, flag)`: the amount is
/// a card payment's left to pay and an installment's amount; the flag is `overdue` for an
/// occurrence and a card payment, and `paymentListed` for an installment.
fn upcoming(dto: &Value) -> Vec<(String, String, String, Option<i64>, bool)> {
    dto["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            let kind = str_of(i, "type").to_owned();
            let date = str_of(i, "date").to_owned();
            match kind.as_str() {
                "occurrence" => (
                    kind,
                    date,
                    str_of(i, "ruleName").to_owned(),
                    None,
                    i["overdue"].as_bool().unwrap(),
                ),
                "card_due" => (
                    kind,
                    date,
                    str_of(i, "accountName").to_owned(),
                    Some(minor(&i["leftToPay"])),
                    i["overdue"].as_bool().unwrap(),
                ),
                _ => (
                    kind,
                    date,
                    format!(
                        "{} {}/{}",
                        str_of(i, "description"),
                        i["number"],
                        i["installments"]
                    ),
                    Some(minor(&i["amount"])),
                    i["paymentListed"].as_bool().unwrap(),
                ),
            }
        })
        .collect()
}

fn item(
    kind: &str,
    date: &str,
    name: &str,
    amount: Option<i64>,
    flag: bool,
) -> (String, String, String, Option<i64>, bool) {
    (kind.into(), date.into(), name.into(), amount, flag)
}

/// `(month, date, assets, liabilities, netWorth)` of each net-worth point.
fn points(dto: &Value) -> Vec<(String, String, i64, i64, i64)> {
    dto["points"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                str_of(p, "month").to_owned(),
                str_of(p, "date").to_owned(),
                minor(&p["assets"]),
                minor(&p["liabilities"]),
                minor(&p["netWorth"]),
            )
        })
        .collect()
}

fn point(month: &str, date: &str, a: i64, l: i64, n: i64) -> (String, String, i64, i64, i64) {
    (month.into(), date.into(), a, l, n)
}

#[tokio::test]
async fn jrn3_m4_month_over_http_on_a_file_db() {
    let dir = TempDir::new("jrn3");
    let db = dir.0.join("mrkrabs.sqlite");
    let app = serve_on(&db, TODAY);

    // Seeded categories (UUIDv5 from their seed keys, ADR-0008).
    let housing = seed_id("expense.fixed.housing");
    let electricity = seed_id("expense.fixed.electricity");
    let internet = seed_id("expense.fixed.internet");
    let supermarket = seed_id("expense.food.supermarket");
    let travel = seed_id("expense.leisure.travel");
    let household_goods = seed_id("expense.variable.household");
    let interest_fees = seed_id("expense.debt.interest_fees");
    let software = seed_id("expense.subscriptions.software");
    let streaming = seed_id("expense.subscriptions.streaming");
    let common_charges = seed_id("expense.fixed.common_charges");
    let salary = seed_id("income.salary");
    let variable = seed_id("expense.variable");

    // ── 1. Household in CLP; checking, USD savings, a CLP Visa with a USD section, a UF
    //       mortgage, and a personal account (for the view filter) ──
    let household = post(
        &app,
        "household_create",
        json!({ "input": {
            "name": "Casa", "myName": "Yo", "baseCurrency": "CLP", "locale": "es-CL"
        } }),
    )
    .await;
    assert_eq!(household["baseCurrency"], "CLP");
    let checking = account(
        &app,
        json!({
            "name": "Cuenta corriente", "kind": "checking", "currency": "CLP",
            "openingBalance": { "amount": clp("3.000.000"), "date": "2026-09-01" }
        }),
    )
    .await;
    let usd_savings = account(
        &app,
        json!({
            "name": "Ahorro dólares", "kind": "savings", "currency": "USD",
            "openingBalance": { "amount": money("1.000,00", "USD"), "date": "2026-09-01" }
        }),
    )
    .await;
    // The USD section first: the CLP card links to it (DEC-102 Q4).
    let visa_usd = account(
        &app,
        json!({ "name": "Visa USD", "kind": "credit_card", "currency": "USD" }),
    )
    .await;
    let visa = account(
        &app,
        json!({
            "name": "Visa", "kind": "credit_card", "currency": "CLP",
            "creditLimit": clp("2.000.000"), "statementDay": 25, "dueDay": 5,
            "linkedAccountId": visa_usd
        }),
    )
    .await;
    let visa_detail = post(&app, "account_get", json!({ "id": visa })).await;
    assert_eq!(visa_detail["account"]["statementDay"], 25);
    assert_eq!(visa_detail["account"]["dueDay"], 5);
    assert_eq!(visa_detail["account"]["linkedAccountId"], visa_usd);
    assert_eq!(visa_detail["account"]["creditLimit"]["minor"], "2000000");
    // A liability's opening balance is what it owes: negative (UF has 4 decimals).
    let mortgage = account(
        &app,
        json!({
            "name": "Hipoteca", "kind": "mortgage", "currency": "CLF",
            "openingBalance": { "amount": money("-2.500,0000", "CLF"), "date": "2026-09-01" }
        }),
    )
    .await;
    let mortgage_detail = post(&app, "account_get", json!({ "id": mortgage })).await;
    assert_eq!(mortgage_detail["balance"]["minor"], "-25000000");
    let _personal = account(
        &app,
        json!({
            "name": "Cuenta personal", "kind": "checking", "currency": "CLP",
            "scope": "personal",
            "openingBalance": { "amount": clp("200.000"), "date": "2026-09-01" }
        }),
    )
    .await;

    // ── 2. Rates: USD/CLP from a `fecha;valor` file (header, both date forms), one by hand;
    //       UF/CLP by hand. Then an FX exchange CLP → USD ──
    let csv = dir.0.join("dolar.csv");
    std::fs::write(
        &csv,
        "fecha;valor\n30-09-2026;900,00\n31-10-2026;920,00\n2026-11-30;940,00\n",
    )
    .unwrap();
    let import = json!({ "input": {
        "path": csv.to_str().unwrap(), "base": "USD", "quote": "CLP", "overwrite": false
    } });
    let imported = post(&app, "fx_rate_import_csv", import.clone()).await;
    assert_eq!(
        imported,
        json!({ "added": 3, "replaced": 0, "unchanged": 0 })
    );
    // The same file again changes nothing.
    let again = post(&app, "fx_rate_import_csv", import).await;
    assert_eq!(again, json!({ "added": 0, "replaced": 0, "unchanged": 3 }));
    let manual = post(
        &app,
        "fx_rate_upsert",
        json!({ "input": { "base": "USD", "quote": "CLP", "date": "2026-12-01", "rate": "945,50" } }),
    )
    .await;
    assert_eq!(manual["rate"], "945,50");
    assert_eq!(manual["source"], "manual");
    // A mistyped rate for 12-02 (ten times too high), then deleted: had it stayed, the 12-02
    // USD purchase would convert at it.
    let typo = post(
        &app,
        "fx_rate_upsert",
        json!({ "input": { "base": "USD", "quote": "CLP", "date": "2026-12-02", "rate": "9.455,00" } }),
    )
    .await;
    assert_eq!(typo["date"], "2026-12-02");
    assert_eq!(typo["rate"], "9.455,00");
    post(&app, "fx_rate_delete", json!({ "id": typo["id"] })).await;
    for (date, rate) in [
        ("2026-09-30", "39.000"),
        ("2026-10-31", "39.100"),
        ("2026-11-30", "39.200"),
        ("2026-12-01", "39.250"),
    ] {
        post(
            &app,
            "fx_rate_upsert",
            json!({ "input": { "base": "CLF", "quote": "CLP", "date": date, "rate": rate } }),
        )
        .await;
    }
    let usd_rates = post(&app, "fx_rate_list", json!({ "query": { "base": "USD" } })).await;
    let mut listed: Vec<(&str, &str, &str)> = usd_rates
        .as_array()
        .unwrap()
        .iter()
        .map(|r| (str_of(r, "date"), str_of(r, "rate"), str_of(r, "source")))
        .collect();
    listed.sort_unstable();
    assert_eq!(
        listed,
        vec![
            ("2026-09-30", "900,00", "import"),
            ("2026-10-31", "920,00", "import"),
            ("2026-11-30", "940,00", "import"),
            ("2026-12-01", "945,50", "manual"),
        ]
    );

    // 470.000 CLP leave checking, 500,00 USD arrive in savings: one four-leg transfer.
    let fx = post(
        &app,
        "tx_create",
        json!({ "input": {
            "type": "fx_exchange", "fromAccountId": checking, "fromAmount": clp("470.000"),
            "toAccountId": usd_savings, "toAmount": money("500,00", "USD"),
            "date": "2026-12-02", "description": "Compra de dólares"
        } }),
    )
    .await;
    assert_eq!(fx["kind"], "transfer");
    assert_eq!(fx["amount"]["minor"], "470000");
    assert_eq!(fx["toAmount"]["minor"], "50000");
    assert_eq!(fx["toAmount"]["currency"], "USD");

    // ── 3. Cards: a purchase in cuotas per budget mode, a plain card purchase, USD purchases
    //       on the USD section, and (later, step 6) a card payment ──
    // The household default decides each new plan's mode (DEC-100 Q2).
    let settings = post(
        &app,
        "settings_update",
        json!({ "input": { "budgetMode": "at_purchase" } }),
    )
    .await;
    assert_eq!(settings["budgetMode"], "at_purchase");
    // Pasajes, 10-10: in the cycle closing 10-25, due 11-05 → first cuota 2026-11.
    // 3 × 100.000, no interest.
    let pasajes = create(
        &app,
        json!({
            "type": "installment_purchase", "accountId": visa, "categoryId": travel,
            "price": clp("300.000"), "installments": 3, "installmentAmount": clp("100.000"),
            "date": "2026-10-10", "description": "Pasajes"
        }),
    )
    .await;
    let settings = post(
        &app,
        "settings_update",
        json!({ "input": { "budgetMode": "per_installment" } }),
    )
    .await;
    assert_eq!(settings["budgetMode"], "per_installment");
    let got = post(&app, "settings_get", json!({})).await;
    assert_eq!(got["budgetMode"], "per_installment");

    // Refrigerador, 11-20: cycle closing 11-25, due 12-05 → first cuota 2026-12.
    // 6 × 105.000 = 630.000 owed; price 600.000, interest 30.000 (DEC-102 Q5).
    let preview = post(
        &app,
        "installment_plan_preview",
        json!({ "input": {
            "accountId": visa, "price": clp("600.000"), "installments": 6,
            "installmentAmount": clp("105.000"), "date": "2026-11-20"
        } }),
    )
    .await;
    assert_eq!(preview["total"]["minor"], "630000");
    assert_eq!(preview["interest"]["minor"], "30000");
    // Pasajes had no interest: no interest category has been used yet.
    assert_eq!(preview["defaultInterestCategoryId"], Value::Null);
    let schedule: Vec<(&str, i64)> = preview["schedule"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| (str_of(i, "dueMonth"), minor(&i["amount"])))
        .collect();
    assert_eq!(
        schedule,
        vec![
            ("2026-12", 105_000),
            ("2027-01", 105_000),
            ("2027-02", 105_000),
            ("2027-03", 105_000),
            ("2027-04", 105_000),
            ("2027-05", 105_000),
        ]
    );
    let refrigerador = create(
        &app,
        json!({
            "type": "installment_purchase", "accountId": visa, "categoryId": household_goods,
            "price": clp("600.000"), "installments": 6, "installmentAmount": clp("105.000"),
            "interestCategoryId": interest_fees, "interestRate": "0,83",
            "date": "2026-11-20", "description": "Refrigerador"
        }),
    )
    .await;
    // A plan in each mode, each from the default when it was created.
    let p = post(&app, "tx_get", json!({ "id": pasajes })).await;
    assert_eq!(p["installment"]["budgetMode"], "at_purchase");
    assert_eq!(p["installment"]["firstDueMonth"], "2026-11");
    assert_eq!(p["amount"]["minor"], "300000");
    let r = post(&app, "tx_get", json!({ "id": refrigerador })).await;
    assert_eq!(r["installment"]["budgetMode"], "per_installment");
    assert_eq!(r["installment"]["firstDueMonth"], "2026-12");
    assert_eq!(r["installment"]["interest"]["minor"], "30000");
    assert_eq!(r["installment"]["interestCategoryId"], interest_fees);
    assert_eq!(r["installment"]["interestRate"], "0,83");
    assert_eq!(r["amount"]["minor"], "630000");

    expense(
        &app,
        &visa,
        &supermarket,
        clp("80.000"),
        "2026-11-15",
        "Supermercado",
    )
    .await;
    expense(
        &app,
        &checking,
        &supermarket,
        clp("45.000"),
        "2026-12-01",
        "Feria",
    )
    .await;
    // USD on the section: 09-15 is before the first USD rate (09-30): left out of reports.
    expense(
        &app,
        &visa_usd,
        &software,
        money("20,00", "USD"),
        "2026-09-15",
        "App anual",
    )
    .await;
    // 12-02: latest rate on or before is 945,50 (12-01): 33,33 × 945,50 = 31.513,515 → 31.514.
    expense(
        &app,
        &visa_usd,
        &software,
        money("33,33", "USD"),
        "2026-12-02",
        "Software",
    )
    .await;

    // ── 4. Recurring: rent (exact), electricity (range, 5-day window), a subscription,
    //       salary (approximate, 25th–30th); seeded entries for linking and detection ──
    for date in ["2026-09-08", "2026-10-08", "2026-11-08"] {
        expense(&app, &checking, &internet, clp("25.990"), date, "Internet").await;
    }
    let luz_payment = expense(
        &app,
        &checking,
        &electricity,
        clp("52.000"),
        "2026-11-12",
        "Luz",
    )
    .await;
    let monthly = |day: i64| json!({ "freq": "monthly", "interval": 1, "monthDay": day });
    let rent = rule(
        &app,
        json!({
            "name": "Arriendo", "kind": "bill",
            "template": { "type": "expense", "accountId": checking, "categoryId": housing },
            "recurrence": monthly(1), "startDate": "2026-11-01",
            "amount": { "mode": "exact", "amount": clp("650.000") }
        }),
    )
    .await;
    let luz = rule(
        &app,
        json!({
            "name": "Luz", "kind": "bill",
            "template": { "type": "expense", "accountId": checking, "categoryId": electricity },
            "recurrence": monthly(10), "startDate": "2026-11-10", "windowDays": 5,
            "amount": { "mode": "range", "min": clp("30.000"), "max": clp("45.000") }
        }),
    )
    .await;
    let stream = rule(
        &app,
        json!({
            "name": "Streaming", "kind": "subscription",
            "template": { "type": "expense", "accountId": checking, "categoryId": streaming },
            "recurrence": monthly(15), "startDate": "2026-11-15",
            "amount": { "mode": "exact", "amount": clp("8.990") }
        }),
    )
    .await;
    let sueldo = rule(
        &app,
        json!({
            "name": "Sueldo", "kind": "income",
            "template": { "type": "income", "accountId": checking, "categoryId": salary },
            "recurrence": monthly(25), "startDate": "2026-11-25", "windowDays": 5,
            "amount": { "mode": "approximate", "amount": clp("1.800.000"), "tolerancePct": 5 }
        }),
    )
    .await;

    // Common charges on the 30th, payable for 5 days: on 12-03 the 11-30 occurrence is still
    // in its window (to 12-05), so it is due but not overdue.
    let common = rule(
        &app,
        json!({
            "name": "Gastos comunes", "kind": "bill",
            "template": { "type": "expense", "accountId": checking, "categoryId": common_charges },
            "recurrence": monthly(30), "startDate": "2026-11-30", "windowDays": 5,
            "amount": { "mode": "exact", "amount": clp("120.000") }
        }),
    )
    .await;

    // Since last run on 12-03: every unpaid occurrence up to today, by date. Windows ended for
    // rent 11-01 and 12-01, electricity (11-15), streaming (11-15) and salary (11-30): overdue.
    // Common charges' window runs to 12-05: not overdue. Only each rule's oldest one is
    // actionable.
    let since = post(&app, "recurring_since_last_run", json!({})).await;
    let o = |name: &str, date: &str, actionable: bool| -> (String, String, bool, bool) {
        (name.into(), date.into(), true, actionable)
    };
    let due = |name: &str, date: &str| -> (String, String, bool, bool) {
        (name.into(), date.into(), false, true)
    };
    assert_eq!(
        occurrences(&since),
        vec![
            o("Arriendo", "2026-11-01", true),
            o("Luz", "2026-11-10", true),
            o("Streaming", "2026-11-15", true),
            o("Sueldo", "2026-11-25", true),
            due("Gastos comunes", "2026-11-30"),
            o("Arriendo", "2026-12-01", false),
        ]
    );

    // Post rent's 11-01 as expected.
    let posted = post(
        &app,
        "recurring_post",
        json!({ "input": {
            "ruleId": rent, "occurrenceDate": "2026-11-01", "amount": clp("650.000")
        } }),
    )
    .await;
    assert_eq!(posted["date"], "2026-11-01");
    assert_eq!(posted["recurringRuleId"], rent);
    // Link electricity's 11-10 to the payment already entered on 11-12 (in its window).
    let candidates = post(
        &app,
        "recurring_candidates",
        json!({ "input": { "ruleId": luz, "occurrenceDate": "2026-11-10" } }),
    )
    .await;
    let candidate_ids: Vec<&str> = candidates
        .as_array()
        .unwrap()
        .iter()
        .map(|c| str_of(c, "id"))
        .collect();
    assert_eq!(candidate_ids, vec![luz_payment.as_str()]);
    let linked = post(
        &app,
        "recurring_link",
        json!({ "input": {
            "ruleId": luz, "occurrenceDate": "2026-11-10", "entryId": luz_payment
        } }),
    )
    .await;
    assert_eq!(linked["recurringRuleId"], luz);
    // Skip streaming's 11-15.
    let skipped = post(
        &app,
        "recurring_skip",
        json!({ "input": { "ruleId": stream, "occurrenceDate": "2026-11-15" } }),
    )
    .await;
    assert_eq!(skipped["nextDate"], "2026-12-15");
    // The salary arrived on 11-28 (in its window), 1.850.000: within 1.800.000 ± 5 %.
    post(
        &app,
        "recurring_post",
        json!({ "input": {
            "ruleId": sueldo, "occurrenceDate": "2026-11-25",
            "amount": clp("1.850.000"), "date": "2026-11-28"
        } }),
    )
    .await;
    let since = post(&app, "recurring_since_last_run", json!({})).await;
    assert_eq!(
        occurrences(&since),
        vec![
            due("Gastos comunes", "2026-11-30"),
            o("Arriendo", "2026-12-01", true)
        ]
    );

    // Detection: the three unlinked "Internet" payments, a month apart on the 8th, all
    // 25.990. No other account, category and description repeats three times.
    let suggestions = post(&app, "recurring_detect", json!({ "query": {} })).await;
    let suggestions = suggestions.as_array().unwrap();
    assert_eq!(suggestions.len(), 1, "{suggestions:?}");
    let s = &suggestions[0];
    assert_eq!(s["kind"], "bill");
    assert_eq!(s["accountId"], checking);
    assert_eq!(s["categoryId"], internet);
    assert_eq!(
        s["recurrence"],
        json!({ "freq": "monthly", "interval": 1, "monthDay": 8 })
    );
    assert_eq!(s["startDate"], "2026-12-08");
    assert_eq!(s["windowDays"], 0);
    assert_eq!(s["amount"]["mode"], "exact");
    assert_eq!(s["amount"]["amount"]["minor"], "25990");
    assert_eq!(s["count"], 3);
    assert_eq!(s["lastDate"], "2026-11-08");
    // Dismissed on this device, it is not offered again.
    post(
        &app,
        "recurring_dismiss",
        json!({ "input": { "key": s["key"] } }),
    )
    .await;
    let suggestions = post(&app, "recurring_detect", json!({ "query": {} })).await;
    assert_eq!(suggestions, json!([]));

    // ── 5. FR-BU-06: electricity was paid 52.000, outside 30.000–45.000 ──
    let rules = post(&app, "recurring_list", json!({})).await;
    let paid = |id: &str| -> (String, i64, Value) {
        let r = rules
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == id)
            .unwrap();
        let last = &r["lastPaid"];
        (
            str_of(last, "date").to_owned(),
            minor(&last["amount"]),
            last["flag"].clone(),
        )
    };
    assert_eq!(
        paid(&luz),
        ("2026-11-10".into(), 52_000, json!("out_of_range"))
    );
    assert_eq!(
        paid(&rent),
        ("2026-11-01".into(), 650_000, json!("in_range"))
    );
    assert_eq!(
        paid(&sueldo),
        ("2026-11-25".into(), 1_850_000, json!("in_range"))
    );

    // ── 6. report_upcoming, 30 days from 12-03 (to 2027-01-02) ──
    // Overdue first: rent 12-01 comes before common charges 11-30, which is earlier but still
    // in its window. Then by date; on one date a card's payment comes before the
    // cuotas it includes. Visa's next due is 12-05 for the cycle 10-26..11-25: Supermercado
    // 80.000 + cuotas due in December (Pasajes 2/3 100.000, Refrigerador 1/6 105.000) =
    // 285.000. Older debt is overdue, on its own due date (X-116): Pasajes 1/3, due 11-05 and
    // never paid, 100.000. The USD section bills nothing in that cycle, but its 20,00 of 09-15,
    // due 10-05, was never paid either: overdue, in USD: 1 excluded.
    let expected_upcoming = vec![
        item("card_due", "2026-10-05", "Visa USD", Some(2_000), true),
        item("card_due", "2026-11-05", "Visa", Some(100_000), true),
        item("occurrence", "2026-12-01", "Arriendo", None, true),
        item("occurrence", "2026-11-30", "Gastos comunes", None, false),
        item("card_due", "2026-12-05", "Visa", Some(285_000), false),
        item(
            "installment",
            "2026-12-05",
            "Pasajes 2/3",
            Some(100_000),
            true,
        ),
        item(
            "installment",
            "2026-12-05",
            "Refrigerador 1/6",
            Some(105_000),
            true,
        ),
        item("occurrence", "2026-12-10", "Luz", None, false),
        item("occurrence", "2026-12-15", "Streaming", None, false),
        item("occurrence", "2026-12-25", "Sueldo", None, false),
        item("occurrence", "2026-12-30", "Gastos comunes", None, false),
        item("occurrence", "2027-01-01", "Arriendo", None, false),
    ];
    let coming = post(&app, "report_upcoming", json!({ "query": { "days": 30 } })).await;
    assert_eq!(upcoming(&coming), expected_upcoming);
    assert_eq!(counts(&coming["excluded"]), usd(1));
    assert_eq!(counts(&coming["converted"]), vec![]);
    let card_item = &coming["items"][4];
    assert_eq!(card_item["cardId"], visa);
    assert_eq!(minor(&card_item["billed"]), 285_000);
    assert_eq!(coming["items"][0]["cardId"], visa);
    assert_eq!(minor(&coming["items"][0]["billed"]), 2_000);

    // A payment pays the oldest statement first (DEC-132). 200.000 on 12-02 pays November's
    // overdue 100.000 and 100.000 of the 285.000: 185.000 left. A further 85.000 on
    // 12-03 leaves 100.000: still listed, and so is the payment its cuotas are part of. The
    // statement keeps billing 285.000, and pesos never pay the USD section.
    let pay = |amount: &str, date: &str| {
        json!({
            "type": "transfer", "fromAccountId": checking, "toAccountId": visa,
            "amount": clp(amount), "date": date, "description": "Pago Visa"
        })
    };
    create(&app, pay("200.000", "2026-12-02")).await;
    let coming = post(&app, "report_upcoming", json!({ "query": { "days": 30 } })).await;
    let mut partly_paid = expected_upcoming.clone();
    partly_paid.remove(1);
    partly_paid[3] = item("card_due", "2026-12-05", "Visa", Some(185_000), false);
    assert_eq!(upcoming(&coming), partly_paid);
    assert_eq!(minor(&coming["items"][3]["billed"]), 285_000);
    create(&app, pay("85.000", "2026-12-03")).await;
    let coming = post(&app, "report_upcoming", json!({ "query": { "days": 30 } })).await;
    let mut paid_again = expected_upcoming.clone();
    paid_again.remove(1);
    paid_again[3] = item("card_due", "2026-12-05", "Visa", Some(100_000), false);
    assert_eq!(upcoming(&coming), paid_again);
    assert_eq!(minor(&coming["items"][3]["billed"]), 285_000);

    // ── 7. Matrix and calendar in both budget modes ──
    // A plan for the household line in December, to show plan vs real.
    post(
        &app,
        "budget_set",
        json!({ "input": {
            "period": "2026-12", "categoryId": household_goods, "scope": "household",
            "amount": "120.000"
        } }),
    )
    .await;
    let matrix = post(
        &app,
        "budget_matrix",
        json!({ "query": { "year": 2026, "view": "household" } }),
    )
    .await;
    let rows = &matrix["rows"];
    // At purchase: Pasajes' 300.000 all in October.
    let travel_row = actuals(&row(rows, &travel)["months"]);
    assert_eq!(
        (travel_row[OCT], travel_row[NOV], travel_row[DEC]),
        (300_000, 0, 0)
    );
    // Per installment: Refrigerador's price 600.000 and interest 30.000 spread over its six
    // cuotas — 100.000 + 5.000 a month from December (the rest in 2027); nothing in November.
    let goods = row(rows, &household_goods);
    let goods_row = actuals(&goods["months"]);
    assert_eq!((goods_row[NOV], goods_row[DEC]), (0, 100_000));
    assert_eq!(minor(&goods["months"][DEC]["planned"]), 120_000);
    assert_eq!(minor(&goods["months"][DEC]["diff"]), 20_000);
    let interest_row = actuals(&row(rows, &interest_fees)["months"]);
    assert_eq!((interest_row[NOV], interest_row[DEC]), (0, 5_000));
    // The group rolls up its children.
    assert_eq!(actuals(&row(rows, &variable)["months"])[DEC], 100_000);
    // Converted: the 12-02 USD purchase as 31.514; the 09-15 one has no rate and is left out.
    let software_row = actuals(&row(rows, &software)["months"]);
    assert_eq!((software_row[SEP], software_row[DEC]), (0, 31_514));
    assert_eq!(counts(&matrix["excluded"]), usd(1));
    assert_eq!(counts(&matrix["converted"]), usd(1));
    // Expense per month:
    //   Sep: Internet 25.990
    //   Oct: Internet 25.990 + Pasajes 300.000 = 325.990
    //   Nov: Arriendo 650.000 + Luz 52.000 + Internet 25.990 + Supermercado 80.000 = 807.990
    //   Dec: Feria 45.000 + Software 31.514 + Refrigerador 100.000 + interest 5.000 = 181.514
    let summary = &matrix["summary"];
    let expense_months = actuals(&summary["expense"]["months"]);
    assert_eq!(
        expense_months[SEP..=DEC].to_vec(),
        vec![25_990, 325_990, 807_990, 181_514]
    );
    assert_eq!(minor(&summary["expense"]["year"]["actual"]), 1_341_484);
    assert_eq!(actuals(&summary["income"]["months"])[NOV], 1_850_000);
    // Saved: the FX exchange into USD savings counts its CLP side, 470.000 (DEC-114).
    assert_eq!(actuals(&summary["saved"]["months"])[DEC], 470_000);
    // Free cash flow = income − expense − saved: Nov 1.850.000 − 807.990 = 1.042.010;
    // Dec 0 − 181.514 − 470.000 = −651.514.
    let fcf = actuals(&summary["freeCashFlow"]["months"]);
    assert_eq!((fcf[NOV], fcf[DEC]), (1_042_010, -651_514));

    // Calendar month total = matrix actual, in both modes: October holds the at-purchase plan
    // on its purchase day, December the per-installment parts on the purchase's day (20).
    let october = post(
        &app,
        "report_month_calendar",
        json!({ "query": { "month": "2026-10", "view": "household" } }),
    )
    .await;
    let oct_days = minors(&october["dayTotals"]["expense"]);
    assert_eq!(oct_days, days(31, &[(8, 25_990), (10, 300_000)]));
    assert_eq!(oct_days.iter().sum::<i64>(), expense_months[OCT]);
    let december = post(
        &app,
        "report_month_calendar",
        json!({ "query": { "month": "2026-12", "view": "household" } }),
    )
    .await;
    let dec_days = minors(&december["dayTotals"]["expense"]);
    assert_eq!(
        dec_days,
        days(31, &[(1, 45_000), (2, 31_514), (20, 105_000)])
    );
    assert_eq!(dec_days.iter().sum::<i64>(), expense_months[DEC]);
    assert_eq!(
        minors(&row(&december["rows"], &interest_fees)["days"]),
        days(31, &[(20, 5_000)])
    );
    assert_eq!(counts(&december["converted"]), usd(1));
    assert_eq!(counts(&december["excluded"]), vec![]);
    let september = post(
        &app,
        "report_month_calendar",
        json!({ "query": { "month": "2026-09", "view": "household" } }),
    )
    .await;
    assert_eq!(counts(&september["excluded"]), usd(1));
    assert_eq!(counts(&september["converted"]), vec![]);

    // ── 8. Converted cash flow and spending; card_summary with the USD section ──
    let flow = post(
        &app,
        "report_cash_flow",
        json!({ "query": { "from": "2026-09", "to": "2026-12", "view": "household" } }),
    )
    .await;
    let line = |key: &str| -> Vec<i64> {
        flow["months"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| minor(&m[key]))
            .collect()
    };
    assert_eq!(line("income"), vec![0, 0, 1_850_000, 0]);
    assert_eq!(line("expense"), vec![25_990, 325_990, 807_990, 181_514]);
    assert_eq!(line("saved"), vec![0, 0, 0, 470_000]);
    assert_eq!(
        line("freeCashFlow"),
        vec![-25_990, -325_990, 1_042_010, -651_514]
    );
    assert_eq!(counts(&flow["excluded"]), usd(1));
    assert_eq!(counts(&flow["converted"]), usd(1));
    let spending = post(
        &app,
        "report_spending",
        json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "household" } }),
    )
    .await;
    assert_eq!(minor(&spending["total"]), 181_514);
    assert_eq!(minor(&row(&spending["rows"], &software)["amount"]), 31_514);
    assert_eq!(counts(&spending["converted"]), usd(1));

    // On 12-03 the Visa owes Pasajes 300.000 + Supermercado 80.000 + Refrigerador 630.000 −
    // payments 200.000 + 85.000 = 725.000, plus its USD section's 20,00 + 33,33 = 53,33 USD at today's
    // rate 945,50 = 50.423,515 → 50.424: used 775.424 of 2.000.000, available 1.224.576,
    // 3877 bp (38,8 %).
    let card = post(
        &app,
        "card_summary",
        json!({ "query": { "accountId": visa } }),
    )
    .await;
    assert_eq!(minor(&card["used"]), 775_424);
    assert_eq!(minor(&card["available"]), 1_224_576);
    assert_eq!(card["usedShare"]["bp"], 3877);
    assert_eq!(card["limitState"], "ok");
    let cycle = |c: &Value| {
        (
            str_of(c, "from").to_owned(),
            str_of(c, "to").to_owned(),
            str_of(c, "dueDate").to_owned(),
            minor(&c["billed"]),
        )
    };
    let c = |from: &str, to: &str, due: &str, billed: i64| {
        (from.to_owned(), to.to_owned(), due.to_owned(), billed)
    };
    assert_eq!(
        cycle(&card["closed"]),
        c("2026-10-26", "2026-11-25", "2026-12-05", 285_000)
    );
    // The open cycle bills the cuotas due in January: Pasajes 3/3 100.000 + Refrigerador 2/6
    // 105.000 = 205.000. The payments (285.000) went to the 385.000 owed before it, so none of
    // them lowers it (DEC-132).
    assert_eq!(
        cycle(&card["open"]),
        c("2026-11-26", "2026-12-25", "2027-01-05", 205_000)
    );
    let section = &card["linked"];
    assert_eq!(section["accountId"], visa_usd);
    assert_eq!(section["state"], "included");
    assert_eq!(section["used"]["minor"], "5333");
    assert_eq!(section["used"]["currency"], "USD");
    assert_eq!(
        cycle(&section["open"]),
        c("2026-11-26", "2026-12-25", "2027-01-05", 3_333)
    );
    assert_eq!(counts(&card["converted"]), usd(2));
    assert_eq!(counts(&card["excluded"]), vec![]);
    let plans: Vec<(&str, u64, &str, i64)> = card["plans"]
        .as_array()
        .unwrap()
        .iter()
        .map(|p| {
            (
                str_of(p, "description"),
                p["nextNumber"].as_u64().unwrap(),
                str_of(p, "nextDueMonth"),
                minor(&p["remaining"]),
            )
        })
        .collect();
    assert_eq!(
        plans,
        vec![
            ("Pasajes", 2, "2026-12", 200_000),
            ("Refrigerador", 1, "2026-12", 630_000),
        ]
    );

    // ── 9. Net worth, 2026-09..2026-12, by kind (DEC-125) ──
    // Liabilities: both card accounts and the mortgage; every balance converted at its
    // point's date (Dec: today, 12-03).
    //   Sep 30 (USD 900, UF 39.000): checking 3.000.000 − 25.990 = 2.974.010; savings
    //     1.000,00 USD = 900.000; Visa USD −20,00 = −18.000; mortgage −2.500 UF = −97.500.000
    //     → assets 3.874.010, liabilities 97.518.000, net −93.643.990.
    //   Oct 31 (920, 39.100): checking 2.948.020; savings 920.000; Visa −300.000; Visa USD
    //     −18.400; mortgage −97.750.000 → 3.868.020 / 98.068.400 / −94.200.380.
    //   Nov 30 (940, 39.200): checking 2.948.020 − 25.990 − 650.000 − 52.000 + 1.850.000 =
    //     4.070.030; savings 940.000; Visa −1.010.000; Visa USD −18.800; mortgage
    //     −98.000.000 → 5.010.030 / 99.028.800 / −94.018.770.
    //   Dec 03 (945,50, 39.250): checking 4.070.030 − 45.000 − 470.000 − 200.000 − 85.000
    //     = 3.270.030; savings 1.500,00 USD = 1.418.250; Visa −725.000; Visa USD −53,33 =
    //     −50.424; mortgage −98.125.000 → 4.688.280 / 98.900.424 / −94.212.144.
    let worth = post(
        &app,
        "report_net_worth",
        json!({ "query": { "from": "2026-09", "to": "2026-12", "view": "household" } }),
    )
    .await;
    assert_eq!(
        points(&worth),
        vec![
            point("2026-09", "2026-09-30", 3_874_010, 97_518_000, -93_643_990),
            point("2026-10", "2026-10-31", 3_868_020, 98_068_400, -94_200_380),
            point("2026-11", "2026-11-30", 5_010_030, 99_028_800, -94_018_770),
            point("2026-12", "2026-12-03", 4_688_280, 98_900_424, -94_212_144),
        ]
    );
    assert_eq!(
        counts(&worth["converted"]),
        vec![("CLF".to_owned(), 1), ("USD".to_owned(), 2)]
    );
    assert_eq!(counts(&worth["excluded"]), vec![]);
    assert_eq!(worth["isEmpty"], false);
    // The personal view sees only the personal account.
    let personal = post(
        &app,
        "report_net_worth",
        json!({ "query": { "from": "2026-09", "to": "2026-12", "view": "personal" } }),
    )
    .await;
    assert_eq!(
        points(&personal),
        vec![
            point("2026-09", "2026-09-30", 200_000, 0, 200_000),
            point("2026-10", "2026-10-31", 200_000, 0, 200_000),
            point("2026-11", "2026-11-30", 200_000, 0, 200_000),
            point("2026-12", "2026-12-03", 200_000, 0, 200_000),
        ]
    );
    assert_eq!(counts(&personal["converted"]), vec![]);

    // ── 10. Reopen the file: the same numbers ──
    drop(app);
    let app = serve_on(&db, TODAY);
    let matrix_again = post(
        &app,
        "budget_matrix",
        json!({ "query": { "year": 2026, "view": "household" } }),
    )
    .await;
    assert_eq!(matrix_again, matrix);
    let worth_again = post(
        &app,
        "report_net_worth",
        json!({ "query": { "from": "2026-09", "to": "2026-12", "view": "household" } }),
    )
    .await;
    assert_eq!(worth_again, worth);
    // The skip, the link and the posts survived too: only common charges and rent are pending.
    let since = post(&app, "recurring_since_last_run", json!({})).await;
    assert_eq!(
        occurrences(&since),
        vec![
            due("Gastos comunes", "2026-11-30"),
            o("Arriendo", "2026-12-01", true)
        ]
    );
    // On 12-06 the 12-05 due date has passed: the next card payments are due 2027-01-05, 30 days
    // ahead, and what is still owed is overdue in its own row (X-116). Visa bills 205.000 and has
    // 100.000 of the last statement left. Its USD section bills the 33,33 of 12-02 and has the
    // 20,00 of 09-15 left.
    drop(app);
    let app = serve_on(&db, "2026-12-06");
    let coming = post(&app, "report_upcoming", json!({ "query": { "days": 30 } })).await;
    let payments: Vec<(&str, &str, i64, i64)> = coming["items"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|i| i["type"] == "card_due")
        .map(|i| {
            (
                str_of(i, "date"),
                str_of(i, "accountName"),
                minor(&i["billed"]),
                minor(&i["leftToPay"]),
            )
        })
        .collect();
    assert_eq!(
        payments,
        vec![
            ("2026-10-05", "Visa USD", 2_000, 2_000),
            ("2026-12-05", "Visa", 285_000, 100_000),
            ("2027-01-05", "Visa", 205_000, 205_000),
            ("2027-01-05", "Visa USD", 3_333, 3_333),
        ]
    );
    drop(app);
    let app = serve_on(&db, TODAY);
    // Deleting a rule removes it and its pending occurrences.
    post(&app, "recurring_delete", json!({ "id": common })).await;
    let rules = post(&app, "recurring_list", json!({})).await;
    let names: Vec<&str> = rules
        .as_array()
        .unwrap()
        .iter()
        .map(|r| str_of(r, "name"))
        .collect();
    assert!(!names.contains(&"Gastos comunes"), "{names:?}");
    assert_eq!(names.len(), 4);
    let since = post(&app, "recurring_since_last_run", json!({})).await;
    assert_eq!(occurrences(&since), vec![o("Arriendo", "2026-12-01", true)]);
}
