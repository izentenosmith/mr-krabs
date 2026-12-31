//! JRN-501: the household's workbook of a year through the HTTP shell, on a real database file. Its
//! headings are confirmed, each label gets a category and the food an account of its own, and the
//! year is recorded without moving what any account has today. Then it is undone, everything the
//! user sees is as before, and the same file goes in again.
//!
//! The file is `mrk-fixtures`' invented year, whose amounts are always the same for one seed; those
//! of February and August are written out here, so that their sums can be worked out by hand.
//! August is the month whose sheet lacks its row of days.

use std::collections::BTreeMap;

use axum::Router;
use mr_krabs_core::seed::seed_id;
use mrk_fixtures::{HouseholdYear, household_year};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::journey_m5::{added, balance, by_category, commit, rows, seen, undo};
use crate::journey_support::{
    TempDir, clp, create, input, list, minor, onboard, post, serve_on, str_of, write,
};

const SEED: u64 = 1;
// In `budget_matrix`.
const FEBRUARY: usize = 1;
const AUGUST: usize = 7;

/// What the user says each label is. Of food, the account is another one.
const LABELS: [(&str, &str); 16] = [
    ("Arriendo ficticio", "expense.fixed.housing"),
    ("Luz inventada", "expense.fixed.electricity"),
    ("Agua imaginaria", "expense.fixed.water"),
    ("Farmacia inventada", "expense.variable"),
    ("Regalos imaginarios", "expense.variable"),
    ("Supermercado ficticio", "expense.food.supermarket"),
    ("Feria inventada", "expense.food"),
    ("Delivery imaginario", "expense.food.delivery"),
    ("Bencina ficticia", "expense.transport.fuel"),
    ("Peajes imaginarios", "expense.transport.parking_tolls"),
    ("Música inventada", "expense.subscriptions.streaming"),
    ("Películas ficticias", "expense.subscriptions.streaming"),
    ("Cine imaginario", "expense.leisure.cinema"),
    ("Viajes inventados", "expense.leisure.travel"),
    ("Bicicleta ficticia", "expense.debt"),
    ("Computador imaginario", "expense.debt"),
];

/// The label's category. The sheets don't write each name the same all year.
fn category_of(name: &str) -> &'static str {
    let found = LABELS.iter().find(|(label, _)| name.starts_with(label));
    found.unwrap_or_else(|| panic!("no label {name}")).1
}

/// The year's headings, which the app lists before it reads any row, each said to be expenses.
pub async fn headings(app: &Router, path: &str) -> Value {
    let asked = json!({ "path": path, "year": 2026, "answers": [] });
    let found = input(app, "import_workbook_headings", asked).await;
    let answers: Vec<Value> = list(&found["headings"])
        .iter()
        .map(|h| json!({ "key": h["key"], "answer": "expense" }))
        .collect();
    json!({ "path": path, "year": 2026, "answers": answers, "fingerprint": found["fingerprint"] })
}

pub async fn stage(app: &Router, mut confirmed: Value, account: &str) -> Value {
    confirmed["accountId"] = json!(account);
    input(app, "import_workbook_stage", confirmed).await
}

/// Gives each label its category and goes on to the review.
pub async fn open(app: &Router, book: &Value, wallet: &str) -> Value {
    let labels: Vec<Value> = list(&book["labels"])
        .iter()
        // The savings have no amounts this year.
        .filter(|l| l["rowCount"] != 0)
        .map(|l| {
            let category = category_of(str_of(l, "name"));
            let is_food = category.starts_with("expense.food");
            json!({ "name": l["name"], "part": l["part"], "kind": "expense",
                    "categoryId": seed_id(category), "accountId": is_food.then_some(wallet) })
        })
        .collect();
    confirm(app, book, labels).await
}

/// Ticks every month and goes on to the review, with nothing missing.
pub async fn confirm(app: &Router, book: &Value, labels: Vec<Value>) -> Value {
    let months: Vec<Value> = list(&book["months"])
        .iter()
        .map(|m| json!({ "period": m["period"], "isIncluded": true }))
        .collect();
    let changes = json!({ "batchId": book["batch"]["id"], "labels": labels, "months": months,
                          "isPrepared": true });
    let book = input(app, "import_workbook_update", changes).await;
    assert_eq!(book["missingCount"], 0);
    book
}

/// `[amount, date]` of an account's opening balance, `null` without one.
async fn opening(app: &Router, account: &str) -> Value {
    let account = post(app, "account_get", json!({ "id": account })).await;
    match &account["openingBalance"] {
        Value::Null => Value::Null,
        opening => json!([minor(&opening["amount"]), opening["date"]]),
    }
}

/// The two months, against the amounts of the file.
fn check_months(now: &BTreeMap<String, Value>) {
    let categories = [
        "expense.fixed",
        "expense.fixed.housing",
        "expense.fixed.electricity",
        "expense.fixed.water",
        "expense.variable",
        "expense.food",
        "expense.food.supermarket",
        "expense.food.delivery",
        "expense.transport",
        "expense.transport.fuel",
        "expense.transport.parking_tolls",
        "expense.subscriptions",
        "expense.leisure",
        "expense.leisure.cinema",
        "expense.leisure.travel",
        "expense.debt",
    ];
    let february = [
        405_395, // 238.130 + 135.530 + 31.735
        238_130, // 13.340 + 113.280 + 111.510
        135_530, // one
        31_735,  // one
        322_956, // 122.700 + 91.439, and presents 108.817
        590_960, // 177.230 + 112.742, and the market 159.495 + 141.493
        177_230, // 19.257 + 120.010 + 37.963
        112_742, // one
        557_264, // 480.939 + 76.325
        480_939, // 166.145 + 180.413 + 134.381
        76_325,  // one
        782_731, // music 185.014 + 78.682 + 121.909, films 61.523 + 187.513 + 148.090
        285_152, // 111.600 + 173.552
        111_600, // one
        173_552, // one
        295_955, // 123.556 + 172.399
    ];
    let august = [
        354_807, // 122.019 + 159.479 + 73.309
        122_019, // one
        159_479, // 65.540 + 93.939
        73_309,  // one
        382_437, // 81.128, and presents 126.392 + 104.546 + 70.371
        612_177, // 56.059 + 326.210, and the market 4.869 + 183.356 + 41.683
        56_059,  // 17.439 + 38.620
        326_210, // 59.767 + 172.503 + 93.940
        477_401, // 340.567 + 136.834
        340_567, // 125.306 + 114.018 + 101.243
        136_834, // one
        496_342, // music 72.046 + 125.480, films 165.982 + 79.230 + 53.604
        219_932, // 194.013 + 25.919
        194_013, // 82.052 + 24.597 + 87.364
        25_919,  // one
        170_112, // 151.687 + 18.425
    ];
    let matrix = &now["budget_matrix"];
    let expense = &matrix["summary"]["expense"]["months"];
    for (month, spent, total) in [(FEBRUARY, february, 3_240_413), (AUGUST, august, 2_713_208)] {
        let actual = |r: &Value| minor(&r["months"][month]["actual"]);
        assert_eq!(by_category(&matrix["rows"], &categories, actual), spent);
        assert_eq!(minor(&expense[month]["actual"]), total);
    }
}

/// Each row of the file is one transaction, with nothing else but an opening balance, and each note
/// is its transaction's.
async fn check_rows(app: &Router, batch: &Value, year: &HouseholdYear, new: Vec<Value>) {
    let day = |month: i8, day: i8| format!("2026-{month:02}-{day:02}");
    let by_text = |mut rows: Vec<Value>| {
        rows.sort_by_key(Value::to_string);
        rows
    };
    let wanted = year.rows.iter().map(|r| {
        let category = seed_id(category_of(r.label));
        let date = day(r.month, r.day);
        json!([
            date,
            r.label,
            "expense",
            category,
            -r.amount_minor,
            "cleared"
        ])
    });
    // And the opening balance of the account that had none, as the review said.
    let opening = json!([
        "2026-01-01",
        "",
        "opening_balance",
        null,
        27_607_038,
        "cleared"
    ]);
    assert_eq!(by_text(new), by_text(wanted.chain([opening]).collect()));

    let mut notes = Vec::new();
    for row in rows(app, batch).await {
        let id = json!({ "id": row["matchedEntryId"] });
        let recorded = post(app, "tx_get", id).await;
        if recorded["memo"] != "" {
            notes.push(json!([
                recorded["date"],
                recorded["description"],
                recorded["memo"]
            ]));
        }
    }
    let noted = year.rows.iter().filter_map(|r| {
        let note = r.note.as_ref()?;
        Some(json!([day(r.month, r.day), r.label, note]))
    });
    let noted: Vec<Value> = noted.collect();
    assert_eq!(noted.len(), 12);
    assert_eq!(by_text(notes), by_text(noted));
}

#[tokio::test]
async fn jrn_501_a_workbook_year_goes_in_and_comes_back_out() {
    let dir = TempDir::new("jrn-501");
    let db = dir.0.join("mrkrabs.sqlite");
    let today = "2027-01-04";
    let app = serve_on(&db, today);
    onboard(&app).await;
    // One account without an opening balance, one with, and one that the file never touches.
    let account = |name: &str, kind: &str| json!({ "name": name, "kind": kind, "currency": "CLP" });
    let opened = |mut account: Value, amount: &str, date: &str| {
        account["openingBalance"] = json!({ "amount": clp(amount), "date": date });
        account
    };
    let checking = account("Cuenta corriente", "checking");
    let checking = create(&app, "account_create", checking).await;
    let wallet = opened(account("Efectivo", "cash"), "200.000", "2026-06-01");
    let wallet = create(&app, "account_create", wallet).await;
    let savings = opened(account("Ahorro", "savings"), "500.000", "2025-12-31");
    let savings = create(&app, "account_create", savings).await;
    let by_hand = json!({ "type": "expense", "accountId": savings,
        "categoryId": seed_id("expense.variable"), "amount": clp("12.345"),
        "date": "2026-03-14", "description": "Regalo recordado" });
    create(&app, "tx_create", by_hand).await;
    let before = seen(&app, &[]).await;
    let accounts = [&checking, &wallet, &savings].map(String::as_str);
    let held = [0, 200_000, 487_655];
    assert_eq!(accounts.map(|a| balance(&before, a)), held);

    // ── 1. The headings are confirmed, and the year waits to be placed ──
    let year = household_year(SEED);
    let path = write(&dir, "planilla.xlsx", &year.bytes);
    let detected = input(&app, "import_detect", json!({ "path": path })).await;
    assert_eq!(
        json!([detected["kind"], detected["year"]]),
        json!(["workbook", 2026])
    );
    let confirmed = headings(&app, &path).await;
    assert_eq!(list(&confirmed["answers"]).len(), 7);
    let book = stage(&app, confirmed, &checking).await;
    // March has something recorded already, so it starts out.
    let out: Vec<&Value> = list(&book["months"])
        .iter()
        .filter(|m| m["isIncluded"] == false)
        .map(|m| &m["period"])
        .collect();
    assert_eq!(out, ["2026-03"]);
    let book = open(&app, &book, &wallet).await;
    let batch = &book["batch"];
    assert_eq!(batch["canCommit"], true);
    assert_eq!(batch["counts"]["all"], 361);

    // ── 2. The review says how each opening balance moves; nothing is recorded yet ──
    let said = |account: &str| {
        let all = list(&book["balances"]).iter();
        let found = all.filter(|b| b["accountId"] == account).last();
        let b = found.unwrap_or_else(|| panic!("no balance of {account}"));
        let after = json!([minor(&b["openingAfter"]), b["openingAfterDate"]]);
        (after, minor(&b["today"]))
    };
    assert_eq!(list(&book["balances"]).len(), 2);
    // All that isn't food, 34.021.316 − 6.414.278, from the first day that any was spent.
    assert_eq!(said(&checking), (json!([27_607_038, "2026-01-01"]), 0));
    // The food, 6.414.278, and the 200.000 it had.
    assert_eq!(said(&wallet), (json!([6_614_278, "2026-01-03"]), 200_000));
    assert_eq!(seen(&app, &[]).await, before);

    // ── 3. Commit ──
    let done = commit(&app, batch).await;
    assert_eq!(done["createdCount"], 361);
    let now = seen(&app, &[]).await;
    assert_eq!(accounts.map(|a| balance(&now, a)), held);
    assert_eq!(opening(&app, &checking).await, said(&checking).0);
    assert_eq!(opening(&app, &wallet).await, said(&wallet).0);
    let untouched = json!([500_000, "2025-12-31"]);
    assert_eq!(opening(&app, &savings).await, untouched);
    check_months(&now);
    check_rows(&app, batch, &year, added(&now, &before)).await;

    drop(app);
    let app = serve_on(&db, today);
    assert_eq!(seen(&app, &[]).await, now, "after closing the app");

    // ── 4. Undone ──
    assert_eq!(undo(&app, batch).await, 361);
    assert_eq!(seen(&app, &[]).await, before);
    assert_eq!(opening(&app, &checking).await, Value::Null);
    assert_eq!(opening(&app, &wallet).await, json!([200_000, "2026-06-01"]));
    assert_eq!(opening(&app, &savings).await, untouched);

    // ── 5. The same workbook again, as if for the first time ──
    let confirmed = headings(&app, &path).await;
    let book = stage(&app, confirmed, &checking).await;
    let book = open(&app, &book, &wallet).await;
    let again = rows(&app, &book["batch"]).await;
    assert_eq!(again.len(), 361);
    assert!(again.iter().all(|r| r["seenBefore"].is_null()));
    let done = commit(&app, &book["batch"]).await;
    assert_eq!(done["createdCount"], 361);
    let now = seen(&app, &[]).await;
    assert_eq!(accounts.map(|a| balance(&now, a)), held);
    check_months(&now);
}
