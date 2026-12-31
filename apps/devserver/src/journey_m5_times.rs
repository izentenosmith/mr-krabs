//! REQ-519: a bank's file and the household's workbook within DEC-505's times, as the user meets
//! them: over HTTP, on a database file, with 20,000 transactions that an import recorded. One test
//! and one request at a time, and nothing else running. A time says nothing in a debug build, so
//! it only counts with `--release`:
//!
//! `cargo test --release -p mrk-devserver journey_m5_times -- --nocapture --test-threads=1`

use std::time::Instant;

use axum::Router;
use mr_krabs_core::seed::seed_id;
use mrk_fixtures::{household_full, household_year, sized};
use serde_json::{Value, json};

use crate::journey_m5::{commit, with_amount};
use crate::journey_m5_workbook::{confirm, headings, open, stage};
use crate::journey_support::{TempDir, create, input, list, onboard, post, query, serve_on, write};

const FILTERS: [&str; 5] = ["unresolved", "duplicates", "transfers", "errors", "all"];

/// The times of one file, against the most that DEC-505 allows for its rows.
struct Clock {
    rows: usize,
    missed: Vec<String>,
}

impl Clock {
    /// Notes how long something took, since `start`.
    fn stop(&mut self, what: &str, start: Instant, most: u128) {
        self.note(what, start.elapsed().as_millis(), most);
    }

    fn note(&mut self, what: &str, took: u128, most: u128) {
        let line = format!("{what}, {} rows: {took} ms of {most}", self.rows);
        println!("{line}");
        if took > most {
            self.missed.push(line);
        }
    }
}

/// Every row that isn't a match is new and in one category, whatever the app made of it.
fn every_row(batch: &Value) -> Value {
    json!({ "batchId": batch["id"],
        "rows": { "type": "filter", "filter": "all", "exceptIds": [] },
        "patch": { "choice": { "type": "create" }, "categoryId": seed_id("expense.food") } })
}

fn page(batch: &Value, filter: &str) -> Value {
    json!({ "batchId": batch["id"], "filter": filter, "limit": 500 })
}

/// Leaves the format known and 20,000 transactions recorded.
async fn record_20_000(app: &Router, dir: &TempDir, account: &str) -> Value {
    let path = write(dir, "antes.csv", &sized::csv_of_movements(1, 20_000).bytes);
    let detected = input(app, "import_detect", json!({ "path": path })).await;
    let signed = json!({ "type": "single", "column": 2, "charges": "negative" });
    let format = json!({ "type": "new", "name": "Corriente ficticia", "scope": "household",
                         "mapping": with_amount(&detected, signed) });
    let stage = json!({ "path": path, "accountId": account, "profile": format });
    let batch = input(app, "import_stage", stage).await;
    input(app, "import_rows_update", every_row(&batch)).await;
    let done = commit(app, &batch).await;
    assert_eq!(done["createdCount"], 20_000);
    done["profileId"].clone()
}

#[tokio::test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
async fn req_519_a_bank_file_goes_in_and_comes_back_out_in_time() {
    let dir = TempDir::new("req-519");
    let app = serve_on(&dir.0.join("mrkrabs.sqlite"), "2026-12-02");
    onboard(&app).await;
    let account = json!({ "name": "Cuenta corriente", "kind": "checking", "currency": "CLP" });
    let account = create(&app, "account_create", account).await;
    let format = record_20_000(&app, &dir, &account).await;

    let mut missed = Vec::new();
    for (rows, prepare, open, save) in [
        (500_usize, 1_000, 1_000, 2_000),
        (20_000, 10_000, 1_000, 30_000),
    ] {
        let seed = u64::try_from(rows).unwrap();
        let file = sized::csv_of_movements(seed, rows);
        let path = write(&dir, &format!("{rows}.csv"), &file.bytes);
        let mut clock = Clock {
            rows,
            missed: Vec::new(),
        };

        // With a format it knows, the user waits for both at once.
        let start = Instant::now();
        let detected = input(&app, "import_detect", json!({ "path": path })).await;
        assert_eq!(detected["profiles"][0]["id"], format);
        let stage = json!({ "path": path, "accountId": account,
                            "profile": { "type": "saved", "id": format } });
        let batch = input(&app, "import_stage", stage).await;
        clock.stop("read and prepare", start, prepare);
        assert_eq!(batch["counts"]["all"], rows);

        // What the page asks for when it opens.
        let id = json!({ "id": batch["id"] });
        let start = Instant::now();
        post(&app, "import_get", id.clone()).await;
        post(&app, "import_unknown_categories", id.clone()).await;
        query(&app, "import_rows", page(&batch, "unresolved")).await;
        clock.stop("open the review", start, open);
        let mut first = Value::Null;
        for filter in FILTERS {
            let start = Instant::now();
            let shown = query(&app, "import_rows", page(&batch, filter)).await;
            clock.stop(&format!("filter {filter}"), start, open);
            if filter == "all" {
                first = list(&shown["items"])[0]["id"].clone();
            }
        }

        let one = json!({ "batchId": batch["id"], "rows": { "type": "ids", "ids": [first] },
            "patch": { "categoryId": seed_id("expense.food") } });
        for (what, change, count) in [
            ("edit one row", one, 1),
            ("edit every row", every_row(&batch), rows),
        ] {
            let start = Instant::now();
            let answer = input(&app, "import_rows_update", change).await;
            clock.stop(what, start, open);
            assert_eq!(answer["changed"], count, "{what}");
        }

        let start = Instant::now();
        let done = commit(&app, &batch).await;
        clock.stop("commit", start, save);
        assert_eq!(done["createdCount"], rows);

        let start = Instant::now();
        let preview = post(&app, "import_undo_preview", id).await;
        clock.stop("undo preview", start, save);
        assert_eq!(preview["deletedCount"], rows);
        let token = json!({ "batchId": batch["id"], "token": preview["token"] });
        let start = Instant::now();
        let answer = input(&app, "import_undo", token).await;
        clock.stop("undo", start, save);
        // So the next file finds the same 20,000 recorded.
        assert_eq!(answer["type"], "undone");
        missed.append(&mut clock.missed);
    }
    assert!(missed.is_empty(), "{missed:#?}");
}

/// The workbook has a few hundred rows, so its limits are those of 500.
#[tokio::test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
async fn req_519_the_workbook_goes_in_and_comes_back_out_in_time() {
    let dir = TempDir::new("req-519-workbook");
    let app = serve_on(&dir.0.join("mrkrabs.sqlite"), "2027-01-04");
    onboard(&app).await;
    let account = |name: &str, kind: &str| json!({ "name": name, "kind": kind, "currency": "CLP" });
    let bank = create(&app, "account_create", account("Corriente", "checking")).await;
    // Away from what is recorded, so that every row is new.
    let home = create(&app, "account_create", account("Hogar", "checking")).await;
    let wallet = create(&app, "account_create", account("Efectivo", "cash")).await;
    record_20_000(&app, &dir, &bank).await;
    let year = household_year(1);
    let path = write(&dir, "planilla.xlsx", &year.bytes);
    let mut clock = Clock {
        rows: year.rows.len(),
        missed: Vec::new(),
    };

    let start = Instant::now();
    input(&app, "import_detect", json!({ "path": path })).await;
    let confirmed = headings(&app, &path).await;
    clock.stop("list the headings", start, 1_000);

    // From the file to its rows in the review: both steps in one limit.
    let start = Instant::now();
    let book = stage(&app, confirmed, &home).await;
    let book = open(&app, &book, &wallet).await;
    clock.stop("read and prepare", start, 1_000);
    let batch = &book["batch"];
    assert_eq!(batch["counts"]["all"], year.rows.len());

    let id = json!({ "id": batch["id"] });
    let start = Instant::now();
    post(&app, "import_workbook_get", id.clone()).await;
    query(&app, "import_rows", page(batch, "all")).await;
    clock.stop("open the review", start, 1_000);

    let start = Instant::now();
    let done = commit(&app, batch).await;
    clock.stop("commit", start, 2_000);
    assert_eq!(done["createdCount"], year.rows.len());

    let start = Instant::now();
    let preview = post(&app, "import_undo_preview", id).await;
    clock.stop("undo preview", start, 2_000);
    let token = json!({ "batchId": batch["id"], "token": preview["token"] });
    let start = Instant::now();
    let answer = input(&app, "import_undo", token).await;
    clock.stop("undo", start, 2_000);
    assert_eq!(answer["type"], "undone");
    assert!(clock.missed.is_empty(), "{:#?}", clock.missed);
}

/// Reads the review's rows page after page, as the app does once the user has reached the last.
/// DEC-505 limits each read and not all of them together, so their sum is only printed.
async fn read_every_row(app: &Router, batch: &Value, what: &str, clock: &mut Clock) {
    let (mut read, mut rows, mut slowest) = (0, 0, 0);
    let mut asked = page(batch, "all");
    let start = Instant::now();
    loop {
        let one = Instant::now();
        let shown = query(app, "import_rows", asked.clone()).await;
        slowest = slowest.max(one.elapsed().as_millis());
        read += 1;
        rows += list(&shown["items"]).len();
        if shown["nextCursor"].is_null() {
            break;
        }
        asked["cursor"] = shown["nextCursor"].clone();
    }
    let took = start.elapsed().as_millis();
    println!("{what}, {rows} rows in {read} reads: {took} ms");
    assert_eq!(rows, clock.rows, "{what}");
    clock.note(&format!("{what}, the slowest read"), slowest, 1_000);
}

/// A workbook with an amount every day in 48 labels. With all its rows on screen, a change makes
/// the app read them all again.
#[tokio::test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
async fn req_519_every_row_of_a_long_workbook_is_read_in_time() {
    let dir = TempDir::new("req-519-long-workbook");
    let app = serve_on(&dir.0.join("mrkrabs.sqlite"), "2027-01-04");
    onboard(&app).await;
    let account = |name: &str| json!({ "name": name, "kind": "checking", "currency": "CLP" });
    let bank = create(&app, "account_create", account("Corriente")).await;
    let home = create(&app, "account_create", account("Hogar")).await;
    record_20_000(&app, &dir, &bank).await;
    let year = household_full(1, 48);
    let path = write(&dir, "planilla.xlsx", &year.bytes);
    let mut clock = Clock {
        rows: year.rows.len(),
        missed: Vec::new(),
    };

    let confirmed = headings(&app, &path).await;
    let book = stage(&app, confirmed, &home).await;
    let food = seed_id("expense.food");
    let labels = list(&book["labels"]).iter().map(|l| {
        json!({ "name": l["name"], "part": l["part"], "kind": "expense", "categoryId": food,
                "accountId": null })
    });
    let book = confirm(&app, &book, labels.collect()).await;
    let batch = &book["batch"];
    read_every_row(&app, batch, "read every row", &mut clock).await;

    // On the workbook's page: a label takes another category.
    let label = &list(&book["labels"])[0];
    let change = json!({ "batchId": batch["id"], "labels": [{ "name": label["name"],
        "part": label["part"], "kind": "expense", "categoryId": seed_id("expense.leisure"),
        "accountId": null }] });
    let start = Instant::now();
    input(&app, "import_workbook_update", change).await;
    clock.stop("change a label", start, 10_000);
    read_every_row(&app, batch, "read every row again", &mut clock).await;
    assert!(clock.missed.is_empty(), "{:#?}", clock.missed);
}
