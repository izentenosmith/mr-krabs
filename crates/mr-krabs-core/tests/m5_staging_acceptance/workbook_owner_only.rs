//! An account of the other person that isn't shared as "Completa", once their Mac is paired
//! (DEC-589, DEC-593): the workbook treats it as an archived one, with its own reason.

use mrk_fixtures::household_mixed;
use pretty_assertions::assert_eq;

use super::undo::with;
use super::workbook::{MARKET, SALARY, all_labels, label_of, minor};
use super::*;

/// The description of an expense of the partner's, which no fixture has.
const INVENTED: &str = "Encargo de la pareja";
const PAN: &str = "Fecha;Detalle;Monto\n10/11/2026;KIOSCO;-5.000\n";

impl Env {
    /// What this person may see of the partner's account from now on.
    fn sees(&self, visibility: &str) {
        self.sql(&format!(
            "UPDATE account SET visibility = '{visibility}' WHERE id = '{}'",
            self.accounts["theirs"]
        ));
    }
    /// As when its owner makes it private: this Mac doesn't have it any more.
    fn hide(&self, account: &str, is_hidden: bool) {
        self.sql(&format!(
            "UPDATE account SET deleted = {} WHERE id = '{}'",
            u8::from(is_hidden),
            self.accounts[account]
        ));
    }
    /// Another account of the partner's, seen like the first one.
    fn segunda(&mut self, partner: &str) {
        let input = json!({ "kind": "savings", "scope": "personal", "ownerMemberId": partner,
            "visibility": "shared_summary" });
        self.account("segunda", input);
    }
    /// `[ownerOnly, isArchived]` of an account in the user's list.
    fn listed(&mut self, account: &str) -> Value {
        let id = json!(self.accounts[account]);
        let list = self.ok("account_list", json!({ "query": { "view": "combined" } }));
        let list = array(&list);
        let found = list.iter().find(|a| a["account"]["id"] == id);
        let found = &found.expect("the account is listed")["account"];
        json!([found["ownerOnly"], found["isArchived"]])
    }
    fn page(&mut self, book: &Value) -> Value {
        self.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }))
    }
    /// An opened workbook with this default account.
    fn book_in(&mut self, account: &str) -> Value {
        let mut input = self.workbook_input(&household_mixed(3));
        input["accountId"] = json!(self.accounts[account]);
        let book = self.ok("import_workbook_stage", json!({ "input": input }));
        self.update(&book, json!({ "labels": all_labels(), "isPrepared": true }))
    }
    /// The rows of a label.
    fn rows_of(&mut self, book: &Value, name: &str) -> Vec<Value> {
        let mut rows = self.rows(&book["batch"]);
        rows.retain(|r| r["fileDescription"] == name);
        rows
    }
    /// A workbook with one row of its own in an account.
    fn book_with_a_row_in(&mut self, account: &str) -> (Value, Value) {
        let book = self.book_in("checking");
        let row = self.first_of(&book, MARKET);
        let to = json!({ "accountId": self.accounts[account], "choice": { "type": "create" } });
        self.patch(&book, &row, to);
        (book, row)
    }
    /// An opened workbook with a row that converts an expense of the partner's, and that expense.
    fn book_that_converts_theirs(&mut self) -> (Value, Value, Value) {
        let year = household_mixed(3);
        let first = year.rows.iter().find(|r| r.label == SALARY).unwrap();
        let date = format!("2026-{:02}-{:02}", first.month, first.day);
        let entry = json!(self.spend("theirs", &date, INVENTED, first.amount_minor));
        let book = self.opened_whole(&year, all_labels());
        let row = self.first_of(&book, SALARY);
        let to = json!({ "choice": { "type": "convert", "entryId": entry } });
        self.patch(&book, &row, to);
        (book, row, entry)
    }
    /// The review's warnings of accounts that only their owner corrects.
    fn owner_only(&mut self, book: &Value) -> Vec<Value> {
        let mut warnings = array(&self.get(&book["batch"])["warnings"]);
        let codes = ["account_owner_only", "converts_owner_only"];
        warnings.retain(|w| codes.iter().any(|c| w["code"] == *c));
        warnings
    }
    fn can_commit(&mut self, book: &Value) -> bool {
        self.get(&book["batch"])["canCommit"] == true
    }
    /// The refusal of a commit that leaves the review and the ledger as they were.
    fn stopped(&mut self, book: &Value) -> ApiError {
        let before = self.ledger();
        let error = self.commit_error(book);
        assert_eq!(self.ledger(), before);
        assert_eq!(self.get(&book["batch"])["status"], "staged");
        assert_eq!(error.code, ErrorCode::Conflict);
        error
    }
}

fn theirs_only(env: &Env) -> Value {
    json!({ "reason": "ownerOnly", "account": env.accounts["theirs"] })
}

fn ids_in(rows: &Value) -> BTreeSet<String> {
    array(rows).iter().map(text).collect()
}

#[test]
fn owner_only_ac01_a_label_that_goes_there_waits_and_its_account_says_why() {
    let mut env = Env::new("oo-01");
    let partner = env.partners();
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["theirs"]);
    let book = env.opened_whole(&household_mixed(3), labels);
    assert_eq!(book["missingCount"], 0);
    assert_eq!(env.listed("theirs"), json!([false, false]));
    let market = |book: &Value| {
        let label = label_of(book, MARKET, "expense");
        json!([label["accountId"], label["isMissing"]])
    };

    env.paired(&partner);
    let closed = env.page(&book);
    assert_eq!(market(&closed), json!([env.accounts["theirs"], true]));
    assert_eq!(closed["missingCount"], 1);
    assert_eq!(env.listed("theirs"), json!([true, false]));
    let error = env.update_refused(&book, json!({ "isPrepared": true }));
    assert_eq!(field_of(&error), ["isPrepared"]);

    env.sees("shared_full");
    let open = env.page(&book);
    assert_eq!(market(&open), json!([env.accounts["theirs"], false]));
    assert_eq!(env.listed("theirs"), json!([false, false]));
    let open = env.update(&book, json!({ "isPrepared": true }));
    assert_eq!(open["batch"]["isPrepared"], true);
}

#[test]
fn owner_only_ac02_it_cannot_be_chosen_anywhere_in_a_workbook() {
    for place in ["stage", "default", "label", "row", "transfer"] {
        let mut env = Env::new(&format!("oo-02-{place}"));
        let partner = env.partners();
        env.paired(&partner);
        let theirs = json!(env.accounts["theirs"]);
        let (command, input, field) = if place == "stage" {
            let mut input = env.workbook_input(&household_mixed(3));
            input["accountId"] = theirs;
            ("import_workbook_stage", input, "accountId")
        } else {
            let book = env.book_in("checking");
            let id = &book["batch"]["id"];
            let row = env.first_of(&book, MARKET);
            let of_row = |patch: Value| {
                json!({ "batchId": id, "patch": patch,
                        "rows": { "type": "ids", "ids": [row["id"]] } })
            };
            match place {
                "default" => (
                    "import_workbook_update",
                    json!({ "batchId": id, "accountId": theirs }),
                    "accountId",
                ),
                "label" => {
                    let mut label = all_labels()[2].clone();
                    label["accountId"] = theirs;
                    let input = json!({ "batchId": id, "labels": [label] });
                    ("import_workbook_update", input, "labels.0.accountId")
                }
                "row" => (
                    "import_rows_update",
                    of_row(json!({ "accountId": theirs })),
                    "accountId",
                ),
                _ => {
                    let choice = json!({ "type": "transfer", "accountId": theirs });
                    let input = of_row(json!({ "choice": choice }));
                    ("import_rows_update", input, "choice.accountId")
                }
            }
        };
        let args = json!({ "input": input });
        let error = env.refused(command, args.clone());
        assert_eq!(error.code, ErrorCode::Validation, "{place}");
        assert_eq!(
            json!(error.fields),
            json!({ field: "errors.field.ownerOnly" }),
            "{place}"
        );
        env.sees("shared_full");
        env.ok(command, args);
    }
}

#[test]
fn owner_only_ac03_a_default_account_closed_since_holds_the_review() {
    let mut env = Env::new("oo-03");
    let partner = env.partners();
    let book = env.book_in("theirs");
    assert!(env.can_commit(&book));
    env.paired(&partner);
    assert!(!env.can_commit(&book));
    let warnings = env.owner_only(&book);
    assert_eq!(warnings.len(), 1);
    assert_eq!(
        json!([
            warnings[0]["accountIds"],
            warnings[0]["rowIds"],
            warnings[0]["rowCount"]
        ]),
        json!([[env.accounts["theirs"]], [], 0])
    );
    env.sees("shared_full");
    assert!(env.can_commit(&book));
    assert_eq!(env.owner_only(&book), Vec::<Value>::new());
}

#[test]
fn owner_only_ac04_the_rows_that_go_there_are_named_and_ac05_those_left_out_are_not() {
    let mut env = Env::new("oo-04");
    let partner = env.partners();
    let book = env.book_in("checking");
    let rows = env.rows_of(&book, MARKET);
    let theirs = json!(env.accounts["theirs"]);
    let own = json!({ "accountId": theirs, "choice": { "type": "create" } });
    env.patch(&book, &rows[0], own);
    let sent = json!({ "choice": { "type": "transfer", "accountId": theirs } });
    env.patch(&book, &rows[1], sent);
    assert!(env.can_commit(&book));

    env.paired(&partner);
    assert!(!env.can_commit(&book));
    let warnings = env.owner_only(&book);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["accountIds"], json!([theirs]));
    let both = [&rows[0], &rows[1]].map(|r| text(&r["id"]));
    assert_eq!(ids_in(&warnings[0]["rowIds"]), BTreeSet::from(both.clone()));
    assert_eq!(warnings[0]["rowCount"], 2);

    env.patch(&book, &rows[0], json!({ "choice": { "type": "skip" } }));
    assert_eq!(
        ids_in(&env.owner_only(&book)[0]["rowIds"]),
        BTreeSet::from([both[1].clone()])
    );
    env.patch(&book, &rows[1], json!({ "choice": { "type": "skip" } }));
    assert_eq!(env.owner_only(&book), Vec::<Value>::new());
    env.record(&book["batch"]);
}

/// Two rows that add up to nothing leave its opening balance as it is, and it is closed all the
/// same.
#[test]
fn owner_only_ac05_an_opening_balance_that_stays_does_not_let_it_in() {
    let mut env = Env::new("oo-05");
    let partner = env.partners();
    let book = env.book_in("checking");
    for (name, amount) in [(SALARY, 5_000), (MARKET, -5_000)] {
        let row = env.first_of(&book, name);
        let to = json!({ "accountId": env.accounts["theirs"], "choice": { "type": "create" } });
        env.patch(&book, &row, to);
        env.sql(&format!(
            "UPDATE import_row SET amount_minor = {amount} WHERE id = '{}'",
            text(&row["id"])
        ));
    }
    let warnings = array(&env.get(&book["batch"])["warnings"]);
    let moved = warnings
        .iter()
        .find(|w| w["code"] == "opening_balance_changes");
    let moved = ids_in(&moved.expect("the others change")["accountIds"]);
    assert!(!moved.contains(&env.accounts["theirs"]));
    env.paired(&partner);
    assert!(!env.can_commit(&book));
    let error = env.stopped(&book);
    assert_eq!(json!(error.fields), theirs_only(&env));
}

#[test]
fn owner_only_ac06_commit_says_the_reason_and_writes_nothing() {
    for place in ["default", "label", "row", "transfer"] {
        for is_paired in [true, false] {
            let mut env = Env::new(&format!("oo-06-{place}-{is_paired}"));
            let partner = env.partners();
            let book = match place {
                "default" => env.book_in("theirs"),
                "label" => {
                    let mut labels = all_labels();
                    labels[2]["accountId"] = json!(env.accounts["theirs"]);
                    env.opened_whole(&household_mixed(3), labels)
                }
                "row" => env.book_with_a_row_in("theirs").0,
                _ => {
                    let book = env.book_in("checking");
                    let row = env.first_of(&book, MARKET);
                    let to = json!({ "type": "transfer", "accountId": env.accounts["theirs"] });
                    env.patch(&book, &row, json!({ "choice": to }));
                    book
                }
            };
            if is_paired {
                env.paired(&partner);
                let error = env.stopped(&book);
                assert_eq!(json!(error.fields), theirs_only(&env), "{place}");
            } else {
                env.record(&book["batch"]);
            }
        }
    }
}

#[test]
fn owner_only_ac06_its_owner_records_it() {
    let mut env = Env::new("oo-06-owner");
    env.own("mine", "checking", "shared_summary");
    let partner = env.partners();
    env.paired(&partner);
    assert_eq!(env.listed("mine"), json!([false, false]));
    let (book, _) = env.book_with_a_row_in("mine");
    env.record(&book["batch"]);
}

/// Joining a transaction there, or making one of theirs a transfer, is refused like a new one.
#[test]
fn owner_only_ac06_a_workbook_that_changes_what_is_there_is_refused() {
    for choice in ["merge", "convert"] {
        let mut env = Env::new(&format!("oo-06-{choice}"));
        let partner = env.partners();
        let year = household_mixed(3);
        let (label, account, code) = match choice {
            "merge" => (MARKET, "theirs", "account_owner_only"),
            _ => (SALARY, "savings", "converts_owner_only"),
        };
        let first = year.rows.iter().find(|r| r.label == label).unwrap();
        let date = format!("2026-{:02}-{:02}", first.month, first.day);
        let entry = env.spend("theirs", &date, label, first.amount_minor);
        env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
        let book = env.opened_whole(&year, all_labels());
        let row = env.first_of(&book, label);
        env.patch(&book, &row, json!({ "accountId": env.accounts[account] }));
        let chosen = json!({ "choice": { "type": choice, "entryId": entry } });
        env.patch(&book, &row, chosen);
        // What the row says about that transaction, and whether it still can be chosen.
        let said = |env: &mut Env| {
            let row = env.line(&book, &row);
            let of_it = |c: &&Value| c["entryId"] == json!(entry);
            let found = array(&row["candidates"]);
            let found = found.iter().find(of_it).expect("the candidate");
            let is_option = array(&row["options"]).contains(&json!(choice));
            json!([found["kind"], found["notConvertibleReason"], is_option])
        };
        if choice == "convert" {
            assert_eq!(said(&mut env), json!(["convertible", null, true]));
        }
        env.paired(&partner);
        if choice == "convert" {
            let why = json!(["not_convertible", "owner_only", false]);
            assert_eq!(said(&mut env), why);
        }
        // The review says so before, with the row, and it can't be chosen again.
        assert!(!env.can_commit(&book), "{choice}");
        let warnings = env.owner_only(&book);
        assert_eq!(warnings.len(), 1, "{choice}");
        assert_eq!(
            json!([
                warnings[0]["code"],
                warnings[0]["accountIds"],
                warnings[0]["rowIds"]
            ]),
            json!([code, [env.accounts["theirs"]], [row["id"]]]),
            "{choice}"
        );
        let error = env.stopped(&book);
        assert_eq!(json!(error.fields), theirs_only(&env), "{choice}");
        if choice == "convert" {
            let error = env.refused(
                "import_rows_update",
                json!({ "input": { "batchId": book["batch"]["id"],
                    "rows": { "type": "ids", "ids": [row["id"]] },
                    "patch": { "choice": { "type": choice, "entryId": entry } } } }),
            );
            let why = json!({ "choice.entryId": "errors.field.ownerOnly" });
            assert_eq!(json!(error.fields), why);
            env.patch(&book, &row, json!({ "choice": { "type": "create" } }));
            assert!(env.can_commit(&book));
        }
    }
}

/// Another account on the row helps in one and another choice in the other, so they are two.
#[test]
fn owner_only_ac04_rows_that_convert_are_said_apart_from_those_that_go_there() {
    let mut env = Env::new("oo-04-both");
    let partner = env.partners();
    let (book, converts, entry) = env.book_that_converts_theirs();
    let goes = env.first_of(&book, MARKET);
    let to = json!({ "accountId": env.accounts["theirs"], "choice": { "type": "create" } });
    env.patch(&book, &goes, to);
    env.paired(&partner);
    let said = |env: &mut Env| -> Vec<Value> {
        let warnings = env.owner_only(&book).into_iter();
        warnings
            .map(|w| json!([w["code"], w["accountIds"], w["rowIds"]]))
            .collect()
    };
    let theirs = json!([env.accounts["theirs"]]);
    let both = |accounts: &Value| {
        [
            json!(["account_owner_only", accounts, [goes["id"]]]),
            json!(["converts_owner_only", accounts, [converts["id"]]]),
        ]
    };
    assert_eq!(said(&mut env), both(&theirs));
    env.hide("theirs", true);
    assert_eq!(said(&mut env), both(&json!([])));
    // Nor does the row tell what it was.
    let row = env.line(&book, &converts);
    assert!(!array(&row["options"]).contains(&json!("convert")));
    let row = row.to_string();
    for word in [INVENTED, &text(&entry)] {
        assert_eq!(row.contains(word), word != INVENTED, "{word}");
    }
}

/// As when its owner's Mac takes the transaction back with the account.
#[test]
fn owner_only_ac08_a_row_does_not_tell_of_a_transaction_that_is_gone() {
    let mut env = Env::new("oo-08-gone");
    let partner = env.partners();
    let (book, row, entry) = env.book_that_converts_theirs();
    let tells = |env: &mut Env| env.line(&book, &row).to_string().contains(INVENTED);
    env.paired(&partner);
    assert!(tells(&mut env));
    env.hide("theirs", true);
    let id = text(&entry);
    env.sql(&format!(
        "UPDATE posting SET deleted = 1 WHERE entry_id = '{id}';
         UPDATE journal_entry SET deleted = 1 WHERE id = '{id}'"
    ));
    assert!(!tells(&mut env));
    // And it can't be recorded: the row goes back.
    assert_eq!(env.sent_back(&book["batch"]), [row["line"].clone()]);
    assert!(!tells(&mut env));
}

/// Commit asks about the accounts it writes to, and `openings_to_record` asserts that no other one's
/// opening balance moves. The other account of a transfer gets its side; that of a transaction that a
/// row converts had it already, so its opening balance stays.
#[test]
fn owner_only_ac06_every_opening_balance_that_moves_is_of_an_account_that_was_asked_about() {
    for choice in ["convert", "transfer"] {
        let mut env = Env::new(&format!("oo-06-moved-{choice}"));
        env.own("other", "checking", "shared_full");
        let year = household_mixed(3);
        let first = year.rows.iter().find(|r| r.label == SALARY).unwrap();
        let date = format!("2026-{:02}-{:02}", first.month, first.day);
        let to = match choice {
            "convert" => {
                let entry = env.spend("other", &date, "A la casa", first.amount_minor);
                json!({ "type": choice, "entryId": entry })
            }
            _ => json!({ "type": choice, "accountId": env.accounts["other"] }),
        };
        let book = env.opened_whole(&year, all_labels());
        let row = env.first_of(&book, SALARY);
        env.patch(&book, &row, json!({ "choice": to }));
        env.record(&book["batch"]);
        let moved =
            env.lines("SELECT DISTINCT entity_id FROM import_change WHERE entity = 'account'");
        assert!(
            moved.contains(&text(&row["accountId"])),
            "{choice}: {moved:?}"
        );
        let is_moved = moved.contains(&env.accounts["other"]);
        assert_eq!(is_moved, choice == "transfer", "{moved:?}");
    }
}

/// Of a bank's file, only those rows go back, and there they can go in as new ones.
#[test]
fn owner_only_ac10_a_statement_sends_back_the_rows_that_change_what_is_there() {
    for choice in ["merge", "convert"] {
        let mut env = Env::new(&format!("oo-10-{choice}"));
        env.category_rule("kiosco");
        let partner = env.partners();
        let entry = env.spend("theirs", "2026-11-10", "Compra", 3_000);
        env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
        let (account, line) = match choice {
            "merge" => ("theirs", "10/11/2026;COMPRA;-3.000"),
            _ => ("savings", "10/11/2026;ABONO;3.000"),
        };
        let csv = format!("Fecha;Detalle;Monto\n{line}\n20/11/2026;KIOSCO;-5.000\n");
        let batch = env.stage_csv("cartola.csv", account, &csv);
        env.choose(&batch, 2, json!({ "type": choice, "entryId": entry }));
        env.paired(&partner);
        let before = env.tx(&entry);
        assert_eq!(env.sent_back(&batch), [json!(2)], "{choice}");

        env.choose(&batch, 2, json!({ "type": "create" }));
        let category = match choice {
            "merge" => food(),
            _ => super::edits::salary(),
        };
        env.change(&batch, &[2], json!({ "categoryId": category }));
        env.record(&batch);
        assert_eq!(env.tx(&entry), before);
    }
}

#[test]
fn owner_only_ac07_an_undo_says_which_account_stops_it() {
    for is_deleted in [false, true] {
        let mut env = Env::new(&format!("oo-07-{is_deleted}"));
        let partner = env.partners();
        let (book, row) = env.book_with_a_row_in("theirs");
        env.record(&book["batch"]);
        let entry = env.line(&book, &row)["matchedEntryId"].clone();
        if is_deleted {
            env.ok("tx_delete", json!({ "id": entry }));
        }
        env.paired(&partner);
        let preview = env.ok("import_undo_preview", json!({ "id": book["batch"]["id"] }));
        let blockers = array(&preview["blockers"]);
        let blockers: Vec<_> = blockers
            .iter()
            .map(|b| json!([b["entryId"], b["reason"], b["accountId"]]))
            .collect();
        let error = env.refused("import_undo", with(&preview));
        assert_eq!(error.code, ErrorCode::Conflict);
        if is_deleted {
            // Only its opening balance is left, and no transaction to say so.
            assert_eq!(blockers, Vec::<Value>::new());
            assert_eq!(json!(error.fields), theirs_only(&env));
        } else {
            let theirs = json!(env.accounts["theirs"]);
            assert_eq!(blockers, [json!([entry, "owner_only", theirs])]);
            assert_eq!(error.fields, None);
        }
    }
}

#[test]
fn owner_only_ac07_another_reason_is_not_this_one() {
    let mut env = Env::new("oo-07-other");
    let partner = env.partners();
    let book = env.book_in("checking");
    let rows = env.rows_of(&book, MARKET);
    // One in an account that is open, and a transfer between theirs and one hidden later.
    env.patch(
        &book,
        &rows[1],
        json!({ "accountId": env.accounts["theirs"] }),
    );
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.patch(&book, &rows[1], json!({ "choice": to }));
    env.record(&book["batch"]);
    let [open, both] = [&rows[0], &rows[1]].map(|r| text(&env.line(&book, r)["matchedEntryId"]));
    env.reconcile(&open);
    env.sql(&format!(
        "UPDATE posting SET leg = 'hidden', account_id = NULL, status = NULL
             WHERE entry_id = '{both}' AND account_id = '{}'",
        env.accounts["savings"]
    ));
    env.paired(&partner);
    let preview = env.ok("import_undo_preview", json!({ "id": book["batch"]["id"] }));
    let blockers = array(&preview["blockers"]);
    let blockers: BTreeSet<_> = blockers
        .iter()
        .map(|b| json!([b["entryId"], b["reason"], b["accountId"]]).to_string())
        .collect();
    let wanted = [
        json!([open, "reconciled", null]),
        json!([both, "account_hidden", null]),
    ];
    assert_eq!(blockers, wanted.map(|b| b.to_string()).into());
    let error = env.refused("import_undo", with(&preview));
    assert_eq!(error.fields, None);
}

#[test]
fn owner_only_ac08_a_hidden_account_is_never_named_nor_counted() {
    let mut env = Env::new("oo-08");
    let partner = env.partners();
    env.segunda(&partner);
    let book = env.book_in("checking");
    let rows = env.rows_of(&book, MARKET);
    for (row, account) in rows.iter().zip(["theirs", "segunda"]) {
        let to = json!({ "accountId": env.accounts[account], "choice": { "type": "create" } });
        env.patch(&book, row, to);
    }
    env.paired(&partner);
    let named = |warnings: &[Value]| -> BTreeSet<String> {
        warnings
            .iter()
            .flat_map(|w| ids_in(&w["accountIds"]))
            .collect()
    };
    let both = ["theirs", "segunda"].map(|a| env.accounts[a].clone());
    assert_eq!(named(&env.owner_only(&book)), both.clone().into());

    env.hide("theirs", true);
    env.hide("segunda", true);
    let log = Sink::default();
    let writer = log.clone();
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let _second = tracing::Dispatch::new(tracing_subscriber::registry());
    let (warnings, error) = tracing::subscriber::with_default(subscriber, || {
        (env.owner_only(&book), env.stopped(&book))
    });
    // One for both, with the user's own rows.
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["accountIds"], json!([]));
    let ids = [&rows[0], &rows[1]].map(|r| text(&r["id"]));
    assert_eq!(ids_in(&warnings[0]["rowIds"]), ids.into());
    assert_eq!(json!(error.fields), json!({ "reason": "ownerOnly" }));
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains("\"import_commit\""));
    let said = format!("{log}{error:?}{}{warnings:?}", json!(error));
    for word in both.iter().map(String::as_str).chain(["theirs", "segunda"]) {
        assert!(!said.contains(word), "{word}");
    }

    env.hide("theirs", false);
    env.hide("segunda", false);
    assert_eq!(named(&env.owner_only(&book)), both.into());
}

/// The workbook's own account, hidden while its review was open.
#[test]
fn owner_only_ac08_a_hidden_default_account_stops_it_without_a_name() {
    let mut env = Env::new("oo-08-book");
    let partner = env.partners();
    let book = env.book_in("theirs");
    env.paired(&partner);
    env.hide("theirs", true);
    assert!(!env.can_commit(&book));
    let warnings = env.owner_only(&book);
    assert_eq!(warnings.len(), 1);
    assert_eq!(warnings[0]["accountIds"], json!([]));
    let error = env.stopped(&book);
    assert_eq!(json!(error.fields), json!({ "reason": "ownerOnly" }));
}

/// Its rows can't be changed until it is another, so it is said apart from theirs.
#[test]
fn owner_only_ac08_a_hidden_default_account_is_said_apart_from_the_rows() {
    let mut env = Env::new("oo-08-both");
    let partner = env.partners();
    env.segunda(&partner);
    let book = env.book_in("theirs");
    let row = env.first_of(&book, MARKET);
    let to = json!({ "accountId": env.accounts["segunda"], "choice": { "type": "create" } });
    env.patch(&book, &row, to);
    env.paired(&partner);
    env.hide("theirs", true);
    env.hide("segunda", true);
    let warnings: Vec<_> = env
        .owner_only(&book)
        .iter()
        .map(|w| json!([w["accountIds"], w["rowIds"]]))
        .collect();
    assert_eq!(warnings, [json!([[], []]), json!([[], [row["id"]]])]);
    let error = env.refused(
        "import_rows_update",
        json!({ "input": { "batchId": book["batch"]["id"],
            "rows": { "type": "ids", "ids": [row["id"]] },
            "patch": { "choice": { "type": "skip" } } } }),
    );
    assert_eq!(json!(error.fields), json!({ "reason": "ownerOnly" }));
}

#[test]
fn owner_only_ac08_an_undo_does_not_name_a_hidden_account() {
    for is_deleted in [false, true] {
        let mut env = Env::new(&format!("oo-08-undo-{is_deleted}"));
        let partner = env.partners();
        let (book, row) = env.book_with_a_row_in("theirs");
        env.record(&book["batch"]);
        let entry = env.line(&book, &row)["matchedEntryId"].clone();
        if is_deleted {
            env.ok("tx_delete", json!({ "id": entry }));
        }
        env.paired(&partner);
        env.hide("theirs", true);
        let preview = env.ok("import_undo_preview", json!({ "id": book["batch"]["id"] }));
        let theirs = env.accounts["theirs"].clone();
        assert!(!preview.to_string().contains(&theirs));
        let blockers = array(&preview["blockers"]);
        let blockers: Vec<_> = blockers
            .iter()
            .map(|b| json!([b["entryId"], b["reason"], b["accountId"]]))
            .collect();
        let error = env.refused("import_undo", with(&preview));
        assert_eq!(error.code, ErrorCode::Conflict);
        if is_deleted {
            assert_eq!(blockers, Vec::<Value>::new());
            assert_eq!(json!(error.fields), json!({ "reason": "ownerOnly" }));
        } else {
            assert_eq!(blockers, [json!([entry, "owner_only", null])]);
            assert_eq!(error.fields, None);
        }
        assert!(!format!("{error:?}").contains(&theirs));
    }
}

#[test]
fn owner_only_ac09_of_two_accounts_the_refusal_names_one() {
    let mut env = Env::new("oo-09");
    let partner = env.partners();
    env.segunda(&partner);
    let book = env.book_in("checking");
    let rows = env.rows_of(&book, MARKET);
    for (row, account) in rows.iter().zip(["theirs", "segunda"]) {
        let to = json!({ "accountId": env.accounts[account], "choice": { "type": "create" } });
        env.patch(&book, row, to);
    }
    env.paired(&partner);
    let error = env.stopped(&book);
    assert_eq!(field_of(&error), ["account", "reason"]);
    let named = &error.fields.unwrap()["account"];
    assert!([&env.accounts["theirs"], &env.accounts["segunda"]].contains(&named));
}

/// DEC-759: new transactions still go in, so it isn't an archived one everywhere.
#[test]
fn owner_only_ac10_a_new_transaction_and_a_statement_still_go_in() {
    let mut env = Env::new("oo-10");
    env.category_rule("kiosco");
    let partner = env.partners();
    env.paired(&partner);
    assert_eq!(env.listed("theirs"), json!([true, false]));
    env.spend("theirs", "2026-11-09", "Pan", 1_000);

    let batch = env.stage_csv("suya.csv", "theirs", PAN);
    assert_eq!(
        json!([batch["canCommit"], batch["warnings"]]),
        json!([true, []])
    );
    env.record(&batch);

    let batch = env.stage_csv("mia.csv", "checking", PAN);
    let row = env.rows(&batch)[0].clone();
    let to = json!({ "type": "transfer", "accountId": env.accounts["theirs"] });
    let input = json!({ "batchId": batch["id"], "patch": { "choice": to },
        "rows": { "type": "ids", "ids": [row["id"]] } });
    env.ok("import_rows_update", json!({ "input": input }));
    let batch = env.get(&batch);
    assert_eq!(
        json!([batch["canCommit"], batch["warnings"]]),
        json!([true, []])
    );
    env.record(&batch);
}

/// DEC-593: as with an archived account, the app doesn't send a workbook's row there by itself.
#[test]
fn owner_only_ac02_the_app_does_not_pair_a_row_with_one_there() {
    let mut env = Env::new("oo-02-pair");
    let partner = env.partners();
    let book = env.book_in("checking");
    let rows = env.rows_of(&book, MARKET);
    let (row, another) = (rows[0].clone(), rows[1].clone());
    let (date, amount) = (text(&row["date"]), -minor(&row["amount"]));
    let day = format!("{}/{}/2026", &date[8..], &date[5..7]);
    let csv = format!("Fecha;Detalle;Monto\n{day};Abono inventado;{amount}\n");
    let statement = env.stage_csv("suya.csv", "theirs", &csv);
    let both = |env: &mut Env, memo: &str| {
        // Any change matches every review again.
        env.patch(&book, &another, json!({ "memo": memo }));
        [env.line(&book, &row), env.rows(&statement)[0].clone()]
            .map(|r| json!([r["decision"], r["pendingReason"]]))
    };
    let transfer = json!(["transfer", null]);
    let waits = json!(["pending", "account_missing"]);
    assert_eq!(both(&mut env, "uno"), [transfer.clone(), transfer.clone()]);
    env.paired(&partner);
    assert_eq!(both(&mut env, "dos"), [waits.clone(), waits]);
    assert_eq!(env.owner_only(&book), Vec::<Value>::new());
    env.sees("shared_full");
    assert_eq!(both(&mut env, "tres"), [transfer.clone(), transfer]);
}

/// Two bank files still are: new transactions go in (DEC-759).
#[test]
fn owner_only_ac10_two_statements_are_still_paired_there() {
    let mut env = Env::new("oo-10-pair");
    let partner = env.partners();
    env.paired(&partner);
    let mine = env.stage_csv("mia.csv", "checking", PAN);
    let deposit = "Fecha;Detalle;Monto\n10/11/2026;ABONO;5.000\n";
    let theirs = env.stage_csv("suya.csv", "theirs", deposit);
    for batch in [&mine, &theirs] {
        assert_eq!(env.rows(batch)[0]["decision"], "transfer");
    }
    env.record(&mine);
}

/// F265, known and older than DEC-593: what a friend owes the partner is on their "Por cobrar",
/// which only they correct once their Mac has joined. From then on this can be recorded and not
/// taken back, by hand or by a file.
#[test]
fn owner_only_a_friends_part_of_the_partners_expense_cannot_be_taken_back() {
    for from in ["workbook", "statement", "hand"] {
        for has_joined in [false, true] {
            let case = format!("{from}-{has_joined}");
            let mut env = Env::new(&format!("oo-friend-{case}"));
            let partner = env.partners();
            env.sees("shared_full");
            if has_joined {
                env.paired(&partner);
            }
            let split = json!({ "mode": "equal", "parts": [
                { "memberId": partner }, { "newParticipantName": "Amistad Inventada" }] });
            if from == "hand" {
                let input = json!({ "type": "expense", "accountId": env.accounts["theirs"],
                    "categoryId": food(), "amount": clp(5_000), "date": "2026-11-10",
                    "description": "Kiosco", "split": split });
                let entry = env.ok("tx_create", json!({ "input": input }))["id"].clone();
                let id = json!({ "id": entry });
                if has_joined {
                    let error = env.refused("tx_delete", id);
                    assert_eq!(error.code, ErrorCode::Conflict, "{case}");
                } else {
                    env.ok("tx_delete", id);
                }
                continue;
            }
            let (batch, id) = if from == "workbook" {
                let (book, row) = env.book_with_a_row_in("theirs");
                (book["batch"].clone(), row["id"].clone())
            } else {
                let batch = env.stage_csv("suya.csv", "theirs", PAN);
                let id = env.rows(&batch)[0]["id"].clone();
                (batch, id)
            };
            let rows = json!({ "type": "ids", "ids": [id] });
            let patch = json!({ "choice": { "type": "create" }, "categoryId": food() });
            let input = json!({ "batchId": batch["id"], "rows": rows, "patch": patch });
            env.ok("import_rows_update", json!({ "input": input }));
            let input = json!({ "batchId": batch["id"], "rows": rows, "split": split });
            env.ok("import_rows_share", json!({ "input": input }));
            env.record(&batch);

            let owed = env.lines("SELECT id FROM account WHERE system_role = 'receivable'");
            assert_eq!(owed.len(), 1, "{case}");
            let preview = env.ok("import_undo_preview", json!({ "id": batch["id"] }));
            let blockers = array(&preview["blockers"]).into_iter();
            let blockers: Vec<_> = blockers
                .map(|b| json!([b["reason"], b["accountId"]]))
                .collect();
            if has_joined {
                assert_eq!(blockers, [json!(["owner_only", owed[0]])], "{case}");
                let error = env.refused("import_undo", with(&preview));
                assert_eq!(error.code, ErrorCode::Conflict, "{case}");
            } else {
                assert_eq!(blockers, Vec::<Value>::new(), "{case}");
                env.ok("import_undo", with(&preview));
            }
        }
    }
}
