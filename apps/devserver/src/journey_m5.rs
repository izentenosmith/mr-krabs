//! M5's journeys through the HTTP shell, on a real database file.
//!
//! JRN-500: a month from a bank's CSV, with a line that was already recorded, a transfer whose
//! other side is in the savings account's own file, a category name that the app doesn't know, a
//! purchase and its refund, a rule made during the review, and a purchase shared with the other
//! member. JRN-502: a card's `.xls` with cuotas known, new and already begun, its payments, and a
//! subscription; then the checking account's side of the payments. Both are undone, and everything
//! the user sees is as before.
//!
//! "Today" is fixed with `App::set_today`, as in M3's and M4's journeys. Every other step is an
//! HTTP request to [`crate::router`], with files that `mrk-fixtures` writes from the movements
//! listed here, so that each amount can be worked out by hand in the comments. All of it is
//! invented (rule 7).

use std::collections::BTreeMap;

use axum::Router;
use mr_krabs_core::seed::seed_id;
use mrk_fixtures::{
    ChargeSign, Column, Currency, DateStyle, Encoding, Format, Holds, Installment,
    InstallmentStyle, Movement, StatementLayout, layouts, statement,
};
use pretty_assertions::{assert_eq, assert_ne};
use serde_json::{Value, json};

use crate::journey_support::{
    TempDir, clp, create, input, list, minor, onboard, post, query, serve_on, str_of, write,
};

/// November in `budget_matrix`.
const NOV: usize = 10;

/// A checking account's file that brings the bank's own categories. No layout of the generator's
/// does.
static WITH_CATEGORIES: StatementLayout = StatementLayout {
    format: Format::Csv {
        separator: ';',
        encoding: Encoding::Utf8,
    },
    currency: Currency::CLP,
    above: &[&["Banco Ficticio", "Cuenta corriente 000-000-1"], &[]],
    has_titles: true,
    columns: &[
        Column {
            title: "Fecha",
            holds: Holds::Date,
        },
        Column {
            title: "Descripción",
            holds: Holds::Text,
        },
        Column {
            title: "Categoría",
            holds: Holds::Category,
        },
        Column {
            title: "Monto",
            holds: Holds::Amount(ChargeSign::Negative),
        },
        Column {
            title: "Saldo",
            holds: Holds::Balance,
        },
    ],
    decimal: ',',
    thousands: Some('.'),
    date: DateStyle::DayMonthYear,
    installments: InstallmentStyle::Short,
    below: &[],
};

// ───────────────────────────── what both journeys do ─────────────────────────────

fn layout(name: &str) -> &'static StatementLayout {
    let found = layouts::STATEMENTS.iter().find(|(n, _)| *n == name);
    found.unwrap_or_else(|| panic!("no layout {name}")).1
}

/// A movement of a file; money out is negative.
fn movement(date: &str, text: &str, amount: i64, balance: i64) -> Movement {
    Movement {
        date: date.parse().unwrap(),
        text: text.to_owned(),
        amount_minor: amount,
        balance_minor: balance,
        installment: None,
        category: None,
    }
}

/// What the user adds to the columns that the app found: where the amounts are, and their sign.
pub fn with_amount(detected: &Value, amount: Value) -> Value {
    let mut mapping = detected["mapping"].clone();
    assert!(mapping["amount"].is_null(), "the app never guesses it");
    mapping["amount"] = amount;
    mapping
}

/// Reads a file for the first time: the app finds its columns, and the user says where the
/// amounts are and names the format.
async fn read_new(app: &Router, path: &str, account: &str, name: &str, amount: Value) -> Value {
    let detected = input(app, "import_detect", json!({ "path": path })).await;
    assert_eq!(detected["profiles"], json!([]), "{name} is a new format");
    let format = json!({ "type": "new", "name": name, "scope": "household",
                         "mapping": with_amount(&detected, amount) });
    let stage = json!({ "path": path, "accountId": account, "profile": format });
    let batch = input(app, "import_stage", stage).await;
    assert_eq!(batch["status"], "staged");
    batch
}

/// Reads a file whose format the app recognises, with the account it was last used with.
async fn read_known(app: &Router, path: &str, account: &str, format: &Value) -> Value {
    let detected = input(app, "import_detect", json!({ "path": path })).await;
    let known: Vec<Value> = list(&detected["profiles"])
        .iter()
        .map(|p| json!([p["id"], p["lastAccountId"]]))
        .collect();
    assert_eq!(json!(known), json!([[format, account]]));
    let stage = json!({ "path": path, "accountId": account,
                        "profile": { "type": "saved", "id": format } });
    input(app, "import_stage", stage).await
}

pub async fn rows(app: &Router, batch: &Value) -> Vec<Value> {
    let all = json!({ "batchId": batch["id"], "filter": "all", "limit": 500 });
    let page = query(app, "import_rows", all).await;
    assert!(page["nextCursor"].is_null());
    list(&page["items"]).clone()
}

/// The row of a line of the file.
async fn row(app: &Router, batch: &Value, line: u32) -> Value {
    let rows = rows(app, batch).await;
    let found = rows.into_iter().find(|r| r["line"] == line);
    found.unwrap_or_else(|| panic!("no line {line}"))
}

fn decision(row: &Value) -> Value {
    json!([row["decision"], row["pendingReason"]])
}

/// Changes one line, which must take the change.
async fn change(app: &Router, batch: &Value, line: u32, patch: Value) -> Value {
    let id = row(app, batch, line).await["id"].clone();
    let one = json!({ "batchId": batch["id"], "rows": { "type": "ids", "ids": [id] },
                      "patch": patch });
    let answer = input(app, "import_rows_update", one).await;
    assert_eq!(answer["changed"], 1, "line {line}: {answer}");
    row(app, batch, line).await
}

/// Gives a line its category.
async fn categorize(app: &Router, batch: &Value, line: u32, category: &str) -> Value {
    change(app, batch, line, json!({ "categoryId": seed_id(category) })).await
}

async fn can_commit(app: &Router, batch: &Value) -> bool {
    let batch = post(app, "import_get", json!({ "id": batch["id"] })).await;
    batch["canCommit"].as_bool().unwrap()
}

/// The app's closing balance, which must agree with the file's.
async fn closing(app: &Router, batch: &Value) -> i64 {
    let batch = post(app, "import_get", json!({ "id": batch["id"] })).await;
    let closing = &batch["closing"];
    assert_eq!(closing["agrees"], true, "{closing}");
    assert_eq!(closing["app"]["minor"], closing["file"]["minor"]);
    minor(&closing["app"])
}

pub async fn commit(app: &Router, batch: &Value) -> Value {
    let answer = post(app, "import_commit", json!({ "id": batch["id"] })).await;
    assert_eq!(answer["type"], "committed", "{answer}");
    answer["batch"].clone()
}

/// Undoes an import as the dialog does, and gives how many transactions it said it would delete.
pub async fn undo(app: &Router, batch: &Value) -> u64 {
    let preview = post(app, "import_undo_preview", json!({ "id": batch["id"] })).await;
    assert_eq!(preview["blockers"], json!([]));
    let token = json!({ "batchId": batch["id"], "token": preview["token"] });
    let answer = input(app, "import_undo", token).await;
    assert_eq!(answer["type"], "undone", "{answer}");
    assert_eq!(answer["batch"]["status"], "reverted");
    preview["deletedCount"].as_u64().unwrap()
}

/// Everything the user sees of their money, by the command that gives it.
pub async fn seen(app: &Router, cards: &[&str]) -> BTreeMap<String, Value> {
    let months = json!({ "from": "2026-08", "to": "2026-12", "view": "combined" });
    let mut seen = BTreeMap::new();
    for (command, asked) in [
        ("account_list", json!({ "view": "combined" })),
        ("tx_list", json!({ "view": "combined", "limit": 500 })),
        ("report_spending", months.clone()),
        ("report_cash_flow", months.clone()),
        ("report_net_worth", months),
        (
            "report_month_calendar",
            json!({ "month": "2026-11", "view": "combined" }),
        ),
        ("budget_matrix", json!({ "year": 2026, "view": "combined" })),
        ("report_upcoming", json!({ "days": 60, "view": "combined" })),
    ] {
        seen.insert(command.to_owned(), query(app, command, asked).await);
    }
    for command in ["settle_up_summary", "recurring_list"] {
        seen.insert(command.to_owned(), post(app, command, json!({})).await);
    }
    for card in cards {
        let summary = query(app, "card_summary", json!({ "accountId": card })).await;
        seen.insert(format!("card_summary {card}"), summary);
    }
    seen
}

pub fn balance(seen: &BTreeMap<String, Value>, account: &str) -> i64 {
    let accounts = list(&seen["account_list"]);
    let found = accounts.iter().find(|a| a["account"]["id"] == account);
    minor(&found.expect("an account")["balance"])
}

fn transactions(seen: &BTreeMap<String, Value>) -> &Vec<Value> {
    assert!(seen["tx_list"]["nextCursor"].is_null());
    list(&seen["tx_list"]["items"])
}

fn transaction<'a>(seen: &'a BTreeMap<String, Value>, id: &Value) -> &'a Value {
    let found = transactions(seen).iter().find(|t| t["id"] == *id);
    found.unwrap_or_else(|| panic!("no transaction {id}"))
}

/// `[date, text, kind, category, amount, status]` of what an import added, by date.
pub fn added(now: &BTreeMap<String, Value>, before: &BTreeMap<String, Value>) -> Vec<Value> {
    let mut new: Vec<&Value> = transactions(now)
        .iter()
        .filter(|t| transactions(before).iter().all(|b| b["id"] != t["id"]))
        .collect();
    new.sort_by_key(|t| t["date"].to_string());
    new.iter()
        .map(|t| {
            json!([
                t["date"],
                t["description"],
                t["kind"],
                t["categoryId"],
                minor(&t["amount"]),
                t["status"]
            ])
        })
        .collect()
}

/// One of [`added`], as it is worked out by hand. The bank says it happened, so it is confirmed.
fn entry(date: &str, text: &str, kind: &str, category: Option<&str>, amount: i64) -> Value {
    json!([date, text, kind, category.map(seed_id), amount, "cleared"])
}

/// The amounts of categories in a report's rows, 0 for one that has none.
pub fn by_category(rows: &Value, wanted: &[&str], amount: impl Fn(&Value) -> i64) -> Vec<i64> {
    let of = |key: &&str| {
        let id = json!(seed_id(key));
        let row = list(rows).iter().find(|r| r["category"]["id"] == id);
        row.map_or(0, &amount)
    };
    wanted.iter().map(of).collect()
}

// ───────────────────────────── JRN-500 ─────────────────────────────

/// The accounts and the members of the household.
struct Home {
    checking: String,
    savings: String,
    me: String,
    partner: String,
}

/// Two members, and a checking and a savings account of the first one: only a purchase from a
/// personal account can be shared.
async fn household(app: &Router) -> Home {
    onboard(app).await;
    let pair = json!({ "displayName": "Pareja", "color": "member_b" });
    let partner = create(app, "member_add", pair).await;
    let boot = post(app, "app_bootstrap", json!({})).await;
    let me = str_of(&boot["me"], "id").to_owned();
    let account = |name: &str, kind: &str, opening: &str| {
        json!({ "name": name, "kind": kind, "currency": "CLP", "scope": "personal",
                "visibility": "shared_full",
                "openingBalance": { "amount": clp(opening), "date": "2026-10-31" } })
    };
    let checking = account("Cuenta corriente", "checking", "1.000.000");
    let savings = account("Ahorro", "savings", "500.000");
    Home {
        checking: create(app, "account_create", checking).await,
        savings: create(app, "account_create", savings).await,
        me,
        partner,
    }
}

/// An expense recorded by hand and still pending. Only a rule can make one pending, so one is
/// used and deleted.
async fn pending_expense(app: &Router, home: &Home) -> String {
    let groceries = json!({ "type": "expense", "accountId": home.checking,
        "categoryId": seed_id("expense.food.supermarket"), "amount": clp("18.500"),
        "date": "2026-11-04", "description": "Almacén barrio" });
    let groceries = create(app, "tx_create", groceries).await;
    let rule = json!({ "name": "Por confirmar", "isEnabled": true, "scope": "household",
        "conditions": [{ "type": "description", "op": "is", "text": "Almacén barrio" }],
        "actions": [{ "type": "status", "status": "pending" }] });
    let rule = input(app, "rule_save", rule).await["rule"]["id"].clone();
    let found = input(app, "rule_apply_preview", json!({ "ruleId": rule })).await;
    let apply = json!({ "ruleId": rule, "entryIds": [groceries], "token": found["token"] });
    let applied = input(app, "rule_apply", apply).await;
    assert_eq!(
        applied,
        json!({ "type": "applied", "changed": 1, "skipped": 0 })
    );
    post(app, "rule_delete", json!({ "id": rule })).await;
    groceries
}

// The lines of the checking account's file: its titles are on the third.
const SALARY: u32 = 4;
const GROCERIES: u32 = 5;
const TO_SAVINGS: u32 = 6;
const PET: u32 = 7;
const PET_REFUND: u32 = 8;
const TOLLS: [u32; 2] = [9, 10];
const DINNER: u32 = 11;
const CINEMA: u32 = 12;
// And of the savings account's: on the first.
const FROM_CHECKING: u32 = 2;
const INTEREST: u32 = 3;

/// The checking account's November, from the 1.000.000 of the opening balance.
fn checking_month() -> Vec<u8> {
    let named = |m: Movement| Movement {
        category: Some("Mascotas".to_owned()),
        ..m
    };
    let movements = [
        movement(
            "2026-11-03",
            "SUELDO EMPRESA FICTICIA",
            1_200_000,
            2_200_000,
        ),
        // Recorded by hand the day before.
        movement("2026-11-05", "COMPRA ALMACEN BARRIO", -18_500, 2_181_500),
        movement("2026-11-07", "TRASPASO A AHORRO", -100_000, 2_081_500),
        named(movement(
            "2026-11-10",
            "TIENDA PATITAS FELICES",
            -24_000,
            2_057_500,
        )),
        named(movement(
            "2026-11-12",
            "DEVOLUCION PATITAS FELICES",
            6_000,
            2_063_500,
        )),
        movement(
            "2026-11-14",
            "PEAJE AUTOPISTA FICTICIA 0412",
            -9_990,
            2_053_510,
        ),
        movement(
            "2026-11-20",
            "PEAJE AUTOPISTA FICTICIA 0987",
            -5_010,
            2_048_500,
        ),
        movement(
            "2026-11-22",
            "CENA RESTAURANTE INVENTADO",
            -40_000,
            2_008_500,
        ),
        movement("2026-11-25", "CINE IMAGINARIO", -12_500, 1_996_000),
    ];
    statement(&WITH_CATEGORIES, &movements).bytes
}

/// The savings account's November, from 500.000. The transfer arrives a day later.
fn savings_month() -> Vec<u8> {
    let movements = [
        movement(
            "2026-11-08",
            "ABONO DESDE CUENTA CORRIENTE",
            100_000,
            600_000,
        ),
        movement("2026-11-30", "INTERESES GANADOS", 1_250, 601_250),
    ];
    statement(layout("account-cargo-abono-csv"), &movements).bytes
}

/// What only the user knows, the same each time the files are read: three categories, and that the
/// dinner is shared.
async fn answer_the_rest(app: &Router, home: &Home, checking: &Value, savings: &Value) {
    categorize(app, checking, SALARY, "income.salary").await;
    let dinner = categorize(app, checking, DINNER, "expense.food.restaurants").await;
    categorize(app, checking, CINEMA, "expense.leisure.cinema").await;
    categorize(app, savings, INTEREST, "income.other").await;
    let halves = json!({ "mode": "equal",
        "parts": [{ "memberId": home.me }, { "memberId": home.partner }] });
    let share = json!({ "batchId": checking["id"], "split": halves,
        "rows": { "type": "ids", "ids": [dinner["id"]] } });
    assert_eq!(input(app, "import_rows_share", share).await["changed"], 1);
}

/// The transfer is one row in each review, each the other's side.
async fn check_the_pair(app: &Router, home: &Home, checking: &Value, savings: &Value) {
    let out = row(app, checking, TO_SAVINGS).await;
    let back = row(app, savings, FROM_CHECKING).await;
    for (one, other, account) in [(&out, &back, &home.savings), (&back, &out, &home.checking)] {
        assert_eq!(decision(one), json!(["transfer", null]));
        assert_eq!(one["pairedRowId"], other["id"]);
        assert_eq!(one["transferAccountId"], json!(account));
    }
}

/// Criteria 3, 4, 7, 8 and 9: the household after both files, worked out by hand.
fn check_november(
    now: &BTreeMap<String, Value>,
    before: &BTreeMap<String, Value>,
    home: &Home,
    by_hand: &str,
) {
    // 1.000.000 + 1.200.000 − 18.500 − 100.000 − 24.000 + 6.000 − 9.990 − 5.010 − 40.000 − 12.500,
    // the balance that the bank prints; and 500.000 + 100.000 + 1.250.
    assert_eq!(balance(now, &home.checking), 1_996_000);
    assert_eq!(balance(now, &home.savings), 601_250);

    // Eight new ones from the checking account's nine lines, and the interest: the groceries and
    // the savings side of the transfer were there.
    assert_eq!(transactions(now).len(), transactions(before).len() + 9);
    let pet = Some("expense.variable.household");
    let tolls = Some("expense.transport.parking_tolls");
    let dinner = Some("expense.food.restaurants");
    let cinema = Some("expense.leisure.cinema");
    let (salary, other) = (Some("income.salary"), Some("income.other"));
    let expected = [
        entry(
            "2026-11-03",
            "SUELDO EMPRESA FICTICIA",
            "income",
            salary,
            1_200_000,
        ),
        // On the day that the checking account's file says: it was recorded first.
        entry(
            "2026-11-07",
            "TRASPASO A AHORRO",
            "transfer",
            None,
            -100_000,
        ),
        entry(
            "2026-11-10",
            "TIENDA PATITAS FELICES",
            "expense",
            pet,
            -24_000,
        ),
        entry(
            "2026-11-12",
            "DEVOLUCION PATITAS FELICES",
            "refund",
            pet,
            6_000,
        ),
        entry(
            "2026-11-14",
            "PEAJE AUTOPISTA FICTICIA 0412",
            "expense",
            tolls,
            -9_990,
        ),
        entry(
            "2026-11-20",
            "PEAJE AUTOPISTA FICTICIA 0987",
            "expense",
            tolls,
            -5_010,
        ),
        entry(
            "2026-11-22",
            "CENA RESTAURANTE INVENTADO",
            "expense",
            dinner,
            -40_000,
        ),
        entry("2026-11-25", "CINE IMAGINARIO", "expense", cinema, -12_500),
        entry("2026-11-30", "INTERESES GANADOS", "income", other, 1_250),
    ];
    assert_eq!(added(now, before), expected);
    let kept = transaction(now, &json!(by_hand));
    let mut cleared = transaction(before, &json!(by_hand)).clone();
    assert_eq!(cleared["status"], "pending");
    cleared["status"] = json!("cleared");
    assert_eq!(*kept, cleared, "its text, date and category are the user's");
    let of_kind = |kind: &str| -> Vec<&Value> {
        let all = transactions(now).iter();
        all.filter(|t| t["kind"] == kind).collect()
    };
    assert_eq!(of_kind("transfer").len(), 1);
    let refunds = of_kind("refund");
    assert_eq!(refunds.len(), 1);
    assert_eq!(minor(&refunds[0]["amount"]), 6_000);

    // Groceries 18.500 + dinner 40.000; tolls 9.990 + 5.010; the cinema; the pet 24.000 − 6.000.
    let categories = [
        "expense.food",
        "expense.food.supermarket",
        "expense.food.restaurants",
        "expense.transport.parking_tolls",
        "expense.leisure",
        "expense.variable.household",
        "expense.fixed",
    ];
    let spent = [58_500, 18_500, 40_000, 15_000, 12_500, 18_000, 0];
    let spending = &now["report_spending"];
    let amounts = by_category(&spending["rows"], &categories, |r| minor(&r["amount"]));
    assert_eq!(amounts, spent);
    assert_eq!(minor(&spending["total"]), 104_000);
    let matrix = &now["budget_matrix"]["rows"];
    let november = by_category(matrix, &categories, |r| minor(&r["months"][NOV]["actual"]));
    assert_eq!(november, spent);

    let months = list(&now["report_cash_flow"]["months"]);
    let month = months.iter().find(|m| m["month"] == "2026-11").unwrap();
    let line = ["income", "expense", "saved", "freeCashFlow"].map(|key| minor(&month[key]));
    // 1.200.000 + 1.250; what the transfer saved; 1.201.250 − 104.000 − 100.000.
    assert_eq!(line, [1_201_250, 104_000, 100_000, 997_250]);

    // Half of the dinner, and nothing else is shared.
    let owed = list(&now["settle_up_summary"]["balances"]);
    assert_eq!(owed.len(), 1);
    assert_eq!(owed[0]["debtorMemberId"], json!(home.partner));
    assert_eq!(owed[0]["creditorMemberId"], json!(home.me));
    assert_eq!(minor(&owed[0]["amount"]), 20_000);
    let shared = transactions(now).iter().filter(|t| t["isShared"] == true);
    let shared: Vec<&str> = shared.map(|t| str_of(t, "description")).collect();
    assert_eq!(shared, ["CENA RESTAURANTE INVENTADO"]);
}

#[tokio::test]
async fn jrn_500_a_bank_month_goes_in_and_comes_back_out() {
    let dir = TempDir::new("jrn-500");
    let db = dir.0.join("mrkrabs.sqlite");
    let today = "2026-12-02";
    let app = serve_on(&db, today);
    let home = household(&app).await;
    let groceries = pending_expense(&app, &home).await;
    let before = seen(&app, &[]).await;
    assert_eq!(balance(&before, &home.checking), 981_500);

    // ── 1. Both files are read: nothing of the user's money moves ──
    let checking_file = write(&dir, "corriente-noviembre.csv", &checking_month());
    let savings_file = write(&dir, "ahorro-noviembre.csv", &savings_month());
    let signed = json!({ "type": "single", "column": 3, "charges": "negative" });
    let checking = read_new(
        &app,
        &checking_file,
        &home.checking,
        "Corriente ficticia",
        signed,
    )
    .await;
    let two = json!({ "type": "debit_credit", "debitColumn": 3, "creditColumn": 4 });
    let savings = read_new(&app, &savings_file, &home.savings, "Ahorro ficticio", two).await;
    assert_eq!(checking["counts"]["all"], 9);
    assert_eq!(seen(&app, &[]).await, before);

    let known = row(&app, &checking, GROCERIES).await;
    assert_eq!(decision(&known), json!(["merge", null]));
    assert_eq!(known["matchedEntryId"], json!(groceries));
    check_the_pair(&app, &home, &checking, &savings).await;

    // ── 2. A rule made from one toll gives its category to both ──
    let toll = row(&app, &checking, TOLLS[0]).await;
    let proposed = json!({ "type": "row", "rowId": toll["id"] });
    let proposed = input(&app, "rule_propose", proposed).await;
    assert_eq!(proposed["texts"], json!(["PEAJE AUTOPISTA FICTICIA"]));
    let tolls = seed_id("expense.transport.parking_tolls");
    let conditions: Vec<Value> = list(&proposed["texts"])
        .iter()
        .map(|text| json!({ "type": "description", "op": "contains", "text": text }))
        .collect();
    let rule = json!({ "isEnabled": true, "scope": proposed["scope"], "conditions": conditions,
        "actions": [{ "type": "category", "categoryId": tolls }], "reviewId": checking["id"] });
    let saved = input(&app, "rule_save", rule).await;
    assert_eq!(saved["reviewRowsChanged"], 2);
    let rule = saved["rule"]["id"].clone();
    let by_rule = json!([tolls, "rule", rule]);
    for line in TOLLS {
        let toll = row(&app, &checking, line).await;
        let category = json!([toll["categoryId"], toll["categorySource"], toll["ruleId"]]);
        assert_eq!(category, by_rule);
    }

    // ── 3. The unknown name holds Commit until it is answered, once for both rows ──
    answer_the_rest(&app, &home, &checking, &savings).await;
    assert!(can_commit(&app, &savings).await);
    assert!(!can_commit(&app, &checking).await);
    let id = json!({ "id": checking["id"] });
    let unknown = post(&app, "import_unknown_categories", id.clone()).await;
    let unknown: Vec<Value> = list(&unknown)
        .iter()
        .map(|u| json!([u["name"], u["chargeCount"], u["creditCount"]]))
        .collect();
    assert_eq!(unknown, [json!(["Mascotas", 1, 1])]);
    let pets = json!(seed_id("expense.variable.household"));
    let answer = json!({ "batchId": checking["id"], "name": "Mascotas", "appliesTo": "both",
        "target": { "type": "category", "categoryId": pets } });
    input(&app, "import_category_resolve", answer).await;
    for (line, is_refund) in [(PET, false), (PET_REFUND, true)] {
        let pet = row(&app, &checking, line).await;
        assert_eq!(
            json!([pet["categoryId"], pet["isRefund"]]),
            json!([pets, is_refund])
        );
    }
    assert!(can_commit(&app, &checking).await);
    assert_eq!(closing(&app, &checking).await, 1_996_000);
    assert_eq!(closing(&app, &savings).await, 601_250);
    // After every choice of the review, still nothing.
    assert_eq!(seen(&app, &[]).await, before);

    // ── 4. Commit ──
    commit(&app, &checking).await;
    let half = seen(&app, &[]).await;
    assert_eq!(balance(&half, &home.savings), 600_000);
    let transfer = row(&app, &checking, TO_SAVINGS).await["matchedEntryId"].clone();
    commit(&app, &savings).await;
    let now = seen(&app, &[]).await;
    // The savings side is the same transfer; only the interest is new.
    let side = row(&app, &savings, FROM_CHECKING).await;
    assert_eq!(side["matchedEntryId"], transfer);
    assert_eq!(transactions(&now).len(), transactions(&half).len() + 1);
    check_november(&now, &before, &home, &groceries);

    drop(app);
    let app = serve_on(&db, today);
    assert_eq!(seen(&app, &[]).await, now, "after closing the app");

    // ── 5. Undone, the later one first ──
    assert_eq!(undo(&app, &savings).await, 1);
    assert_eq!(seen(&app, &[]).await, half);
    assert_eq!(undo(&app, &checking).await, 8);
    let undone = seen(&app, &[]).await;
    assert_ne!(undone, now);
    assert_eq!(undone, before);

    // ── 6. The same files again: the app remembers how to read them, and nothing else ──
    let again = &checking["profileId"];
    let checking = read_known(&app, &checking_file, &home.checking, again).await;
    let again = &savings["profileId"];
    let savings = read_known(&app, &savings_file, &home.savings, again).await;
    for batch in [&checking, &savings] {
        let rows = rows(&app, batch).await;
        assert!(rows.iter().all(|r| r["seenBefore"].is_null()), "{rows:?}");
    }
    let id = json!({ "id": checking["id"] });
    let unknown = post(&app, "import_unknown_categories", id).await;
    assert_eq!(unknown, json!([]), "the name is remembered");
    for line in TOLLS {
        let toll = row(&app, &checking, line).await;
        let category = json!([toll["categoryId"], toll["categorySource"], toll["ruleId"]]);
        assert_eq!(category, by_rule);
    }
    let known = row(&app, &checking, GROCERIES).await;
    assert_eq!(known["matchedEntryId"], json!(groceries));
    check_the_pair(&app, &home, &checking, &savings).await;
    answer_the_rest(&app, &home, &checking, &savings).await;
    commit(&app, &checking).await;
    commit(&app, &savings).await;
    check_november(&seen(&app, &[]).await, &before, &home, &groceries);
}

// ───────────────────────────── JRN-502 ─────────────────────────────

// The lines of the card's file: its titles are on the third, and two closing lines at the end.
const SOFA: u32 = 4;
const MUSIC: u32 = 5;
const TELEVISION: u32 = 6;
const TRIP: u32 = 7;
const PAID: u32 = 8;
const PAID_UNSIGNED: u32 = 9;
const SUPERMARKET: u32 = 10;
const CARD_LINES: std::ops::RangeInclusive<u32> = SOFA..=SUPERMARKET;

/// The card's statement of 10 December. The bank dates each cuota on the day of the purchase.
fn card_statement() -> Vec<u8> {
    let cuota = |m: Movement, number, of| Movement {
        installment: Some(Installment { number, of }),
        ..m
    };
    let charge = |date, text, amount: i64| movement(date, text, -amount, 0);
    let movements = [
        cuota(charge("2026-10-20", "SOFA INVENTADO", 30_000), 2, 6),
        charge("2026-11-15", "MUSICA FICTICIA", 7_990),
        cuota(charge("2026-11-18", "TELEVISOR IMAGINARIO", 50_000), 1, 3),
        cuota(charge("2026-08-20", "VIAJE INVENTADO", 20_000), 4, 12),
        // Written with a minus, as money in: a charge has no sign in this file.
        movement("2026-11-24", "PAGO RECIBIDO", 30_000, 0),
        // And this one is a payment too, written as if it were one more charge.
        charge("2026-12-02", "MONTO CANCELADO", 45_000),
        charge("2026-12-05", "SUPERMERCADO FICTICIO", 60_000),
    ];
    statement(layout("card-xls"), &movements).bytes
}

/// The checking account's side of both payments, from 2.000.000.
fn payments_statement() -> Vec<u8> {
    let movements = [
        movement("2026-11-24", "PAGO TARJETA FICTICIA", -30_000, 1_970_000),
        movement("2026-12-02", "PAGO TARJETA FICTICIA", -45_000, 1_925_000),
    ];
    statement(layout("account-csv"), &movements).bytes
}

/// `[from, to, due, billed]`.
fn cycle(c: &Value) -> Value {
    json!([c["from"], c["to"], c["dueDate"], minor(&c["billed"])])
}

/// `[description, next cuota, its month, cuotas, what is left]` of each plan, by description.
fn plans(card: &Value) -> Vec<Value> {
    let plan = |p: &Value| {
        json!([
            p["description"],
            p["nextNumber"],
            p["nextDueMonth"],
            p["installments"],
            minor(&p["remaining"])
        ])
    };
    let mut plans: Vec<Value> = list(&card["plans"]).iter().map(plan).collect();
    plans.sort_by_key(|p| p[0].as_str().unwrap().to_owned());
    plans
}

#[tokio::test]
async fn jrn_502_a_card_statement_goes_in_and_comes_back_out() {
    let dir = TempDir::new("jrn-502");
    // The day after the statement closes.
    let app = serve_on(&dir.0.join("mrkrabs.sqlite"), "2026-12-11");
    onboard(&app).await;
    let checking = json!({ "name": "Cuenta corriente", "kind": "checking", "currency": "CLP",
        "openingBalance": { "amount": clp("2.000.000"), "date": "2026-10-01" } });
    let checking = create(&app, "account_create", checking).await;
    let card = json!({ "name": "Tarjeta", "kind": "credit_card", "currency": "CLP",
        "statementDay": 10, "dueDay": 25 });
    let card = create(&app, "account_create", card).await;

    // Recorded by hand: a sofa in 6 cuotas of 30.000 from November, the payment of the first, and
    // a subscription that nobody has paid since 15 November.
    let sofa = json!({ "type": "installment_purchase", "accountId": card,
        "categoryId": seed_id("expense.variable.household"), "price": clp("180.000"),
        "installments": 6, "installmentAmount": clp("30.000"), "firstDueMonth": "2026-11",
        "date": "2026-10-20", "description": "Sofa inventado" });
    create(&app, "tx_create", sofa).await;
    let paid = json!({ "type": "transfer", "fromAccountId": checking, "toAccountId": card,
        "amount": clp("30.000"), "date": "2026-11-24", "description": "Pago tarjeta" });
    let paid = create(&app, "tx_create", paid).await;
    let music = json!({ "name": "Musica ficticia", "kind": "subscription",
        "template": { "type": "expense", "accountId": card,
            "categoryId": seed_id("expense.subscriptions.streaming") },
        "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 15 },
        "startDate": "2026-11-15",
        "amount": { "mode": "exact", "amount": clp("7.990") } });
    let music = create(&app, "recurring_upsert", music).await;

    let next_date = |seen: &BTreeMap<String, Value>| {
        let items = list(&seen["recurring_list"]);
        let found = items.iter().find(|i| i["id"] == json!(music));
        found.expect("the subscription")["nextDate"].clone()
    };
    let summary_of = |seen: &BTreeMap<String, Value>| seen[&format!("card_summary {card}")].clone();
    let cards = [card.as_str()];
    let before = seen(&app, &cards).await;
    let summary = summary_of(&before);
    // 180.000 − 30.000. The payment covered November's cuota, so December's and January's are
    // each billed whole.
    assert_eq!(minor(&summary["used"]), 150_000);
    let closed = |billed: i64| json!(["2026-11-11", "2026-12-10", "2026-12-25", billed]);
    let open = |billed: i64| json!(["2026-12-11", "2027-01-10", "2027-01-25", billed]);
    assert_eq!(cycle(&summary["closed"]), closed(30_000));
    assert_eq!(cycle(&summary["open"]), open(30_000));
    // December's cuota is due on the 25th, so on the 11th it is still to pay: 5 of 30.000.
    let sofa = json!(["Sofa inventado", 2, "2026-12", 6, 150_000]);
    assert_eq!(plans(&summary), std::slice::from_ref(&sofa));
    assert_eq!(next_date(&before), "2026-11-15");

    // ── 1. What the app makes of each line ──
    let card_file = write(&dir, "tarjeta-diciembre.xls", &card_statement());
    let unsigned = json!({ "type": "single", "column": 4, "charges": "positive" });
    let bill = read_new(&app, &card_file, &card, "Tarjeta ficticia", unsigned).await;
    let proposed: Vec<Value> = rows(&app, &bill).await.iter().map(decision).collect();
    assert_eq!(
        json!(proposed),
        json!([
            ["installment_known", null],
            ["create", null],
            ["pending", "category_missing"],
            ["pending", "choose_installment"],
            ["merge", null],
            ["pending", "maybe_payment"],
            ["pending", "category_missing"],
            // The total and the line below it.
            ["skip", null],
            ["skip", null]
        ])
    );
    let subscription = row(&app, &bill, MUSIC).await;
    assert_eq!(subscription["recurringRuleId"], json!(music));
    let joined = row(&app, &bill, PAID).await;
    assert_eq!(joined["matchedEntryId"], json!(paid));

    // ── 2. What the user answers ──
    let television = categorize(&app, &bill, TELEVISION, "expense.variable.household").await;
    assert_eq!(decision(&television), json!(["installment_purchase", null]));
    let rest = json!({ "choice": { "type": "installment_rest" },
        "categoryId": seed_id("expense.leisure.travel") });
    let trip = change(&app, &bill, TRIP, rest).await;
    assert_eq!(trip["restCount"], 9);
    let turned = change(&app, &bill, PAID_UNSIGNED, json!({ "direction": "credit" })).await;
    assert_eq!(minor(&turned["amount"]), 45_000);
    assert_eq!(decision(&turned), json!(["pending", "account_missing"]));
    let from = json!({ "choice": { "type": "transfer", "accountId": checking } });
    change(&app, &bill, PAID_UNSIGNED, from).await;
    assert!(!can_commit(&app, &bill).await);
    categorize(&app, &bill, SUPERMARKET, "expense.food.supermarket").await;
    assert!(can_commit(&app, &bill).await);
    assert_eq!(seen(&app, &cards).await, before);

    // ── 3. Commit ──
    commit(&app, &bill).await;
    let now = seen(&app, &cards).await;
    // The subscription, the television, the trip, the second payment and the supermarket.
    assert_eq!(transactions(&now).len(), transactions(&before).len() + 5);
    let streaming = Some("expense.subscriptions.streaming");
    let home = Some("expense.variable.household");
    let travel = Some("expense.leisure.travel");
    let food = Some("expense.food.supermarket");
    let expected = [
        // On the day of the purchase, with every cuota that is left.
        entry("2026-08-20", "VIAJE INVENTADO", "expense", travel, -180_000),
        entry(
            "2026-11-15",
            "MUSICA FICTICIA",
            "expense",
            streaming,
            -7_990,
        ),
        entry(
            "2026-11-18",
            "TELEVISOR IMAGINARIO",
            "expense",
            home,
            -150_000,
        ),
        entry("2026-12-02", "MONTO CANCELADO", "transfer", None, -45_000),
        entry(
            "2026-12-05",
            "SUPERMERCADO FICTICIO",
            "expense",
            food,
            -60_000,
        ),
    ];
    assert_eq!(added(&now, &before), expected);
    for by_hand in transactions(&before) {
        assert_eq!(transaction(&now, &by_hand["id"]), by_hand);
    }
    let summary = summary_of(&now);
    // 150.000 + 7.990 + 3 × 50.000 + 9 × 20.000 − 45.000 + 60.000.
    assert_eq!(minor(&summary["used"]), 502_990);
    // December: 7.990 + 60.000 and the cuotas 30.000 + 50.000 + 20.000 = 167.990. Of the 75.000
    // paid, 30.000 went to November's cuota and 45.000 come off it.
    assert_eq!(cycle(&summary["closed"]), closed(122_990));
    assert_eq!(cycle(&summary["open"]), open(100_000));
    assert_eq!(
        plans(&summary),
        [
            sofa,
            // 3 of 50.000, the first in December.
            json!(["TELEVISOR IMAGINARIO", 1, "2026-12", 3, 150_000]),
            // 9 of 20.000 are left: the fourth of 12 is December's.
            json!(["VIAJE INVENTADO", 1, "2026-12", 9, 180_000]),
        ]
    );
    assert_eq!(next_date(&now), "2026-12-15");
    // 2.000.000 − 30.000 − 45.000.
    assert_eq!(balance(&now, &checking), 1_925_000);

    // ── 4. The checking account's file joins both payments and adds none ──
    let file = write(&dir, "corriente-diciembre.csv", &payments_statement());
    let signed = json!({ "type": "single", "column": 2, "charges": "negative" });
    let payments = read_new(&app, &file, &checking, "Corriente ficticia", signed).await;
    let second = row(&app, &bill, PAID_UNSIGNED).await["matchedEntryId"].clone();
    let joined: Vec<Value> = rows(&app, &payments)
        .await
        .iter()
        .map(|r| json!([r["decision"], r["matchedEntryId"]]))
        .collect();
    assert_eq!(joined, [json!(["merge", paid]), json!(["merge", second])]);
    assert_eq!(closing(&app, &payments).await, 1_925_000);
    commit(&app, &payments).await;
    assert_eq!(seen(&app, &cards).await, now);

    // ── 5. The same statement again brings nothing ──
    let again = read_known(&app, &card_file, &card, &bill["profileId"]).await;
    for line in CARD_LINES {
        let row = row(&app, &again, line).await;
        let arrived = json!([row["decision"], row["seenBefore"]]);
        assert_eq!(arrived, json!(["skip", "imported"]), "line {line}");
    }
    let again = post(&app, "import_get", json!({ "id": again["id"] })).await;
    assert_eq!(again["transactionCount"], 0);
    post(&app, "import_discard", json!({ "id": again["id"] })).await;
    assert_eq!(seen(&app, &cards).await, now);

    // ── 6. Undone, the later one first ──
    assert_eq!(undo(&app, &payments).await, 0);
    assert_eq!(seen(&app, &cards).await, now);
    assert_eq!(undo(&app, &bill).await, 5);
    assert_eq!(seen(&app, &cards).await, before);
}
