//! Undoing the household's yearly workbook (REQ-514): criterion 37 of its brief. The rule for any
//! order of imports is proved in `mrk-domain`.

use mrk_fixtures::{Part, household_mixed};
use pretty_assertions::{assert_eq, assert_ne};

use super::undo::{opening, with};
use super::workbook::{MARKET, SALARY, all_labels};
use super::workbook_commit::{coming, first_salary};
use super::*;

impl Env {
    fn undo_preview(&mut self, book: &Value) -> Value {
        self.ok("import_undo_preview", json!({ "id": book["batch"]["id"] }))
    }
    fn undo_workbook(&mut self, book: &Value) -> Value {
        let preview = self.undo_preview(book);
        let answer = self.ok("import_undo", with(&preview));
        assert_eq!(answer["type"], "undone", "{answer}");
        preview
    }
    /// The live opening balance of an account, moved by hand.
    fn correct_opening(&self, account: &str, by: i64) {
        self.sql(&format!(
            "UPDATE posting SET amount_minor = amount_minor
                 + CASE WHEN account_id IS NULL THEN -({by}) ELSE {by} END
             WHERE entry_id = (SELECT e.id FROM journal_entry e JOIN posting p ON p.entry_id = e.id
                 WHERE e.kind = 'opening_balance' AND p.account_id = '{}')",
            self.accounts[account]
        ));
    }
    /// A workbook in "wallet", with the months from this one on.
    fn wallet_book(&mut self, seed: u64, from: u32) -> Value {
        let year = household_mixed(seed);
        let mut input = self.workbook_input(&year);
        input["accountId"] = json!(self.accounts["wallet"]);
        let book = self.ok("import_workbook_stage", json!({ "input": input }));
        let months =
            (1..=12).map(|m| json!({ "period": format!("2026-{m:02}"), "isIncluded": m >= from }));
        let months: Vec<Value> = months.collect();
        let changes = json!({ "labels": all_labels(), "months": months, "isPrepared": true });
        let book = self.update(&book, changes);
        // Rows of one file that look like the other's are new ones all the same.
        let every = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let input = json!({ "batchId": book["batch"]["id"], "rows": every,
                            "patch": { "choice": { "type": "create" } } });
        self.ok("import_rows_update", json!({ "input": input }));
        self.record(&book["batch"]);
        book
    }
    fn wallet(&mut self) {
        let opening = json!({ "amount": clp(500_000), "date": "2026-06-01" });
        self.account(
            "wallet",
            json!({ "kind": "cash", "openingBalance": opening }),
        );
    }
    fn first_day(&self, book: &Value) -> String {
        self.lines(&format!(
            "SELECT min(entry_date) FROM journal_entry WHERE import_batch_id = '{}'",
            text(&book["batch"]["id"])
        ))[0]
            .clone()
    }
}

#[test]
fn workbook_ac37_an_undo_leaves_everything_as_it_was() {
    let mut env = Env::new("wb-37");
    env.wallet();
    let year = household_mixed(3);
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["wallet"]);
    let names = ["checking", "wallet", "savings"];
    let before: Vec<_> = names.iter().map(|n| env.held(n)).collect();
    let book = env.opened_whole(&year, labels);
    // A transfer too: its other account gets back what it gave.
    let sent = env.first_of(&book, MARKET);
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.patch(&book, &sent, json!({ "choice": to }));
    env.record(&book["batch"]);
    let moved: Vec<_> = names.iter().map(|n| env.held(n)).collect();
    for (after, before) in moved.iter().zip(&before) {
        assert_eq!(after.0, before.0);
        assert_ne!(after.1, before.1);
    }
    let preview = env.undo_workbook(&book);
    assert_eq!(preview["openingBalanceCount"], 3);
    assert_eq!(preview["deletedCount"], coming(&year).len());
    assert_eq!(preview["blockers"], json!([]));
    let after: Vec<_> = names.iter().map(|n| env.held(n)).collect();
    assert_eq!(after, before);

    // And the file can be imported again.
    let book = env.opened(&year);
    let rows = env.rows(&book["batch"]);
    assert!(rows.iter().all(|r| r["seenBefore"].is_null()));
    env.record(&book["batch"]);
    assert_eq!(env.held("checking").0, 0);
}

#[test]
fn workbook_ac37_two_workbooks_go_back_in_any_order() {
    for order in [[0, 1], [1, 0]] {
        let mut env = Env::new(&format!("wb-37-{}", order[0]));
        env.wallet();
        let before = env.held("wallet");
        let books = [env.wallet_book(3, 1), env.wallet_book(5, 3)];
        let first = [env.first_day(&books[0]), env.first_day(&books[1])];
        assert!(first[0] < first[1]);
        assert_eq!(env.held("wallet").0, 500_000);
        env.undo_workbook(&books[order[0]]);
        let (today, opening) = env.held("wallet");
        assert_eq!(today, 500_000, "{order:?}");
        // No later than the first movement of the one that stays, and not earlier.
        assert_eq!(opening.unwrap().1, first[order[1]], "{order:?}");
        env.undo_workbook(&books[order[1]]);
        assert_eq!(env.held("wallet"), before, "{order:?}");
    }
}

#[test]
fn workbook_ac37_a_correction_by_hand_stays_and_asks_for_the_preview_again() {
    let mut env = Env::new("wb-37c");
    env.wallet();
    let book = env.wallet_book(3, 1);
    let preview = env.undo_preview(&book);
    assert_eq!(preview["openingBalanceCount"], 1);
    env.correct_opening("wallet", 7_000);
    let answer = env.ok("import_undo", with(&preview));
    assert_eq!(answer["type"], "preview_changed");
    assert_eq!(env.held("wallet").0, 507_000);
    assert_ne!(answer["preview"]["token"], preview["token"]);
    let answer = env.ok("import_undo", with(&answer["preview"]));
    assert_eq!(answer["type"], "undone");
    let corrected = Some((507_000, "2026-06-01".to_owned()));
    assert_eq!(env.held("wallet"), (507_000, corrected));
}

#[test]
fn workbook_ac37_an_account_archived_since_gets_its_opening_balance_back() {
    let mut env = Env::new("wb-37d");
    env.wallet();
    let before = env.held("wallet");
    let book = env.wallet_book(3, 1);
    let wallet = json!({ "id": env.accounts["wallet"] });
    env.ok("account_archive", wallet.clone());
    env.undo_workbook(&book);
    assert_eq!(env.held("wallet"), before);
    assert_eq!(env.ok("account_get", wallet)["account"]["isArchived"], true);
}

/// N-565: a transfer between two workbooks goes back with the one that recorded it.
#[test]
fn workbook_ac37_two_workbooks_with_one_transfer_go_back_in_any_order() {
    for order in [[0, 1], [1, 0]] {
        let mut env = Env::new(&format!("wb-37e-{}", order[0]));
        let books = env.two_sides();
        env.record(&books[0]["batch"]);
        env.record(&books[1]["batch"]);
        env.undo_workbook(&books[order[0]]);
        env.undo_workbook(&books[order[1]]);
        assert_eq!(env.held("checking"), (0, None), "{order:?}");
        assert_eq!(env.held("savings"), (0, None), "{order:?}");
        assert_eq!(env.entries(), 0);
    }
}

#[test]
fn workbook_ac37_both_sides_in_one_workbook_go_back_together() {
    let mut env = Env::new("wb-37f");
    let book = env.both_sides();
    env.record(&book["batch"]);
    let preview = env.undo_workbook(&book);
    assert_eq!(preview["restoredCount"], 0);
    assert_eq!(preview["laterMerges"], json!([]));
    assert_eq!(env.entries(), 0);
    assert_eq!(
        [env.held("checking"), env.held("savings")],
        [(0, None), (0, None)]
    );
}

#[test]
fn workbook_ac37_a_failure_while_undoing_leaves_everything_as_it_was() {
    let mut env = Env::new("wb-37g");
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["savings"]);
    let year = household_mixed(3);
    let book = env.opened_whole(&year, labels);
    env.record(&book["batch"]);
    let undo = with(&env.undo_preview(&book));
    for index in [
        "journal_entry(kind) WHERE kind = 'opening_balance' AND deleted = 1",
        "import_batch(extractor) WHERE status = 'reverted' OR id = 'other'",
    ] {
        if index.starts_with("import_batch") {
            // The second import undone fails here.
            env.sql(
                "INSERT INTO import_batch (id,file_name,file_sha256,extractor,status,created_at,hlc,
                     hlc_device) VALUES ('other','x','y','workbook','reverted','2025-01-01',1,'a')",
            );
        }
        env.sql(&format!("CREATE UNIQUE INDEX stop ON {index}"));
        let error = env.refused("import_undo", undo.clone());
        assert_eq!(error.code, ErrorCode::Internal, "{index}");
        env.sql("DROP INDEX stop");
    }
    env.ok("import_undo", undo);
    assert!(year.rows.iter().any(|r| r.part == Part::Savings));
    assert_eq!(env.entries(), 0);
}

/// What an account received adds up to nothing, so its opening balance didn't move.
#[test]
fn workbook_ac37_an_opening_balance_that_stayed_is_not_counted() {
    let mut env = Env::new("wb-37h");
    let opening = json!({ "amount": clp(500_000), "date": "2025-01-01" });
    env.account(
        "wallet",
        json!({ "kind": "cash", "openingBalance": opening }),
    );
    let before = env.held("wallet");
    let book = env.stage_workbook(&household_mixed(3));
    env.sql(&format!(
        "UPDATE import_row SET amount_minor = 7000,
             raw_json = json_set(raw_json, '$.minor', 7000) WHERE source_category = '{SALARY}';
         UPDATE import_row SET amount_minor = -7000,
             raw_json = json_set(raw_json, '$.minor', 7000) WHERE source_category = '{MARKET}'"
    ));
    let book = env.update(&book, json!({ "labels": all_labels(), "isPrepared": true }));
    for name in [SALARY, MARKET] {
        let row = env.first_of(&book, name);
        env.patch(&book, &row, json!({ "accountId": env.accounts["wallet"] }));
    }
    let wallet = env.accounts["wallet"].clone();
    assert_eq!(
        env.saldos(&book, &wallet),
        Some([500_000, 500_000, 500_000])
    );
    env.record(&book["batch"]);
    assert_eq!(env.held("wallet"), before);
    let preview = env.undo_workbook(&book);
    assert_eq!(preview["openingBalanceCount"], 1);
    assert_eq!(env.held("wallet"), before);
}

/// A conversion that a later import joined stays (DEC-553), and the opening balance goes back all
/// the same (DEC-509): what is left is what the later import says.
#[test]
fn workbook_ac37_a_conversion_that_stays_leaves_what_the_later_statement_says() {
    let mut env = Env::new("wb-37i");
    let (book, entry) = env.converting("2026-01-05", "2026-01-05");
    let amount = env.first_of(&book, SALARY)["amount"]["minor"].clone();
    let amount: i64 = text(&amount).parse().unwrap();
    env.record(&book["batch"]);
    assert_eq!(env.held("savings").0, 0);
    let csv = format!("Fecha;Detalle;Monto\n05/01/2026;Abono inventado;{amount}\n");
    let statement = env.stage_csv("a.csv", "savings", &csv);
    assert_eq!(env.rows(&statement)[0]["decision"], "merge");
    env.record(&statement);
    assert_eq!(env.held("savings").0, 0);
    let preview = env.undo_workbook(&book);
    assert_eq!(preview["restoredCount"], 0);
    assert_eq!(env.held("savings"), (amount, None));
    let legs =
        format!("SELECT leg FROM posting WHERE entry_id = '{entry}' AND deleted = 0 ORDER BY leg");
    assert_eq!(env.lines(&legs), ["account", "account"]);
}

/// DEC-590: until then its transactions fix it.
#[test]
fn after_undo_of_a_workbook_its_opening_balance_can_be_changed() {
    let mut env = Env::new("wb-after");
    env.wallet();
    let before = env.held("wallet");
    let book = env.wallet_book(3, 1);
    let mut change = opening(&env, "wallet", 600_000);
    change["input"]["kind"] = json!("cash");
    let refused = env.refused("account_update", change.clone());
    assert_eq!(field_of(&refused), ["openingBalance.amount"]);
    env.undo_workbook(&book);
    assert_eq!(env.held("wallet"), before);
    let one = "SELECT id FROM journal_entry WHERE import_batch_id IS NOT NULL ORDER BY id LIMIT 1";
    let after = env.ledger();
    let refused = env.refused("tx_restore", json!({ "id": env.lines(one)[0] }));
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(env.ledger(), after);
    env.ok("account_update", change);
    let changed = (600_000, Some((600_000, "2026-10-01".to_owned())));
    assert_eq!(env.held("wallet"), changed);
}

/// The only transaction there is of a statement that was undone, but the workbook that counted it
/// still stands: its own undo takes back what it moved, so nothing else changes it before (DEC-509).
#[test]
fn after_undo_a_workbook_that_stands_still_fixes_the_opening_balance_it_moved() {
    let mut env = Env::new("wb-after-both");
    let line = format!("05/01/2026;A MI OTRA CUENTA;-{}", first_salary());
    let csv = format!("Fecha;Detalle;Monto\n{line}\n");
    let statement = env.recorded("enero.csv", "checking", &csv);
    let entry = text(&env.rows(&statement)[0]["matchedEntryId"]);
    let book = env.converting_one(&entry, "2026-01-05");
    env.record(&book["batch"]);
    env.undo(&statement);
    let change = opening(&env, "savings", 600_000);
    let refused = env.refused("account_update", change.clone());
    assert_eq!(field_of(&refused), ["openingBalance.amount"]);
    env.undo_workbook(&book);
    assert_eq!(env.held("savings"), (0, None));
    env.ok("account_update", change);
    assert_eq!(env.held("savings").0, 600_000);
}

/// A backup brings the import back with its opening balance, and it can still be undone.
#[test]
fn workbook_ac40_a_backup_brings_it_back_and_it_can_be_undone() {
    let mut env = Env::new("wb-40c");
    let before = env.held("checking");
    let book = env.opened(&household_mixed(3));
    env.record(&book["batch"]);
    let entries = format!(
        "SELECT id || '|' || deleted FROM journal_entry WHERE import_batch_id = '{}' ORDER BY id",
        text(&book["batch"]["id"])
    );
    let (held, written) = (env.held("checking"), env.lines(&entries));
    assert!(held.1.is_some() && !written.is_empty());
    let folder = env.dir.join("copias");
    std::fs::create_dir_all(&folder).unwrap();
    let pass = "frase de prueba 1";
    let input = json!({ "folder": folder.display().to_string(), "passphrase": pass });
    let made = env.ok("backup_create", json!({ "input": input }));
    env.undo_workbook(&book);
    assert_ne!(env.lines(&entries), written);

    let path = folder.join(text(&made["fileName"]));
    let input = json!({ "path": path.display().to_string(), "passphrase": pass });
    env.ok("backup_restore", json!({ "input": input }));
    assert_eq!(env.lines(&entries), written);
    assert_eq!(env.held("checking"), held);
    env.undo_workbook(&book);
    assert_eq!(env.held("checking"), before);
}
