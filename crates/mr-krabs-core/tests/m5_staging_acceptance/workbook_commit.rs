//! Recording the household's yearly workbook (REQ-514): criteria 30 to 36 and 38 to 41 of its brief.
//! Undoing it is in `workbook_undo`.

use mrk_fixtures::{HouseholdRow, HouseholdYear, Part, household_full, household_mixed};
use pretty_assertions::{assert_eq, assert_ne};

use super::commit::done;
use super::workbook::{
    FUND, MARKET, OTHERS, SALARY, all_labels, find, label, label_of, minor, net,
};
use super::*;

fn salary() -> String {
    seed_id("income.salary")
}

/// The rows of the file that come in: savings start as "No importar".
pub(super) fn coming(year: &HouseholdYear) -> Vec<&HouseholdRow> {
    let rows = year.rows.iter();
    rows.filter(|r| r.part != Part::Savings).collect()
}

/// An amount for the file, money out negative.
fn signed(row: &HouseholdRow) -> i64 {
    match row.part {
        Part::Income => row.amount_minor,
        _ => -row.amount_minor,
    }
}

impl Env {
    /// What an account has today, and its opening balance with its date.
    pub(super) fn held(&mut self, account: &str) -> (i64, Option<(i64, String)>) {
        let id = json!({ "id": self.accounts[account] });
        let seen = self.ok("account_get", id);
        let opening = &seen["openingBalance"];
        let opening =
            (!opening.is_null()).then(|| (minor(&opening["amount"]), text(&opening["date"])));
        (minor(&seen["balance"]), opening)
    }
    /// The mixed year with every label placed, every month ticked and its review opened.
    pub(super) fn opened_whole(&mut self, year: &HouseholdYear, labels: Value) -> Value {
        let book = self.stage_workbook(year);
        let months = array(&book["months"]).into_iter();
        let months = months.map(|m| json!({ "period": m["period"], "isIncluded": true }));
        let months: Vec<Value> = months.collect();
        let changes = json!({ "labels": labels, "months": months, "isPrepared": true });
        self.update(&book, changes)
    }
    /// The first row of a label, as the review shows it.
    pub(super) fn first_of(&mut self, book: &Value, name: &str) -> Value {
        let rows = self.rows(&book["batch"]);
        let found = rows.iter().find(|r| r["fileDescription"] == name);
        found.expect("a row of the label").clone()
    }
    /// The date, text, note, amount and category of each transaction of an import.
    fn written(&self, book: &Value) -> Vec<String> {
        self.lines(&format!(
            "SELECT e.entry_date || '|' || e.description || '|' || e.memo || '|' || a.amount_minor
                     || '|' || c.category_id
                 FROM journal_entry e
                 JOIN posting a ON a.entry_id = e.id AND a.leg = 'account'
                 JOIN posting c ON c.entry_id = e.id AND c.leg = 'category'
                 WHERE e.import_batch_id = '{}' AND e.deleted = 0 ORDER BY 1",
            text(&book["batch"]["id"])
        ))
    }
    fn commit_error(&mut self, book: &Value) -> ApiError {
        let id = json!({ "id": book["batch"]["id"] });
        self.call("import_commit", id).expect_err("a refusal")
    }
}

#[test]
fn workbook_ac30_every_row_is_a_transaction_and_todays_balance_stays() {
    let mut env = Env::new("wb-30");
    let year = household_mixed(3);
    let book = env.opened(&year);
    assert_eq!(book["batch"]["canCommit"], true);
    let batch = env.record(&book["batch"]);
    let rows = coming(&year);
    assert_eq!(done(&batch), json!([rows.len(), 0, 0]));

    let mut expected: Vec<String> = rows
        .iter()
        .map(|r| {
            let category = match r.part {
                Part::Income => salary(),
                _ => food(),
            };
            let note = r.note.as_deref().unwrap_or_default();
            let (month, day, amount) = (r.month, r.day, signed(r));
            format!(
                "2026-{month:02}-{day:02}|{}|{note}|{amount}|{category}",
                r.label
            )
        })
        .collect();
    expected.sort();
    assert_eq!(env.written(&book), expected);

    let first = expected[0][..10].to_owned();
    let opening = -net(&year, |_| true);
    assert_eq!(env.held("checking"), (0, Some((opening, first))));
    // The import shows what it recorded, and nothing of what it left out.
    let seen = env.get(&book["batch"]);
    assert_eq!(seen["counts"]["all"], rows.len());
    assert_eq!(seen["counts"]["unresolved"], 0);
    assert_eq!(seen["year"], 2026);
}

#[test]
fn workbook_ac31_it_creates_no_debt_between_the_two() {
    let mut env = Env::new("wb-31");
    let split = env.household();
    let input = json!({ "type": "expense", "accountId": env.accounts["mine"],
        "categoryId": food(), "amount": clp(10_000), "date": "2025-12-01",
        "description": "Compartido", "split": split });
    env.ok("tx_create", json!({ "input": input }));
    let before = env.ok("settle_up_summary", json!({}));
    let book = env.opened(&household_mixed(3));
    env.record(&book["batch"]);
    assert_eq!(env.ok("settle_up_summary", json!({})), before);
}

#[test]
fn workbook_ac32_each_opening_balance_takes_only_what_its_account_receives() {
    let mut env = Env::new("wb-32");
    let year = household_mixed(3);
    let paid = net(&year, |r| r.label == SALARY);
    let bought = net(&year, |r| r.label == MARKET);
    let opening = |amount: i64, date: &str| json!({ "amount": clp(amount), "date": date });
    // One ends at 0, one is older than the file, and one starts without.
    let pays = json!({ "kind": "checking", "openingBalance": opening(paid, "2026-06-01") });
    env.account("pays", pays);
    let wallet = json!({ "kind": "cash", "openingBalance": opening(500_000, "2024-01-01") });
    env.account("wallet", wallet);
    // Recorded already, and a row that the user omits.
    let merged = year
        .rows
        .iter()
        .find(|r| r.label == OTHERS && r.part == Part::Expense);
    let merged = merged.unwrap();
    let date = format!("2026-{:02}-{:02}", merged.month, merged.day);
    env.spend("checking", &date, OTHERS, merged.amount_minor);

    let mut labels = all_labels();
    labels[0]["accountId"] = json!(env.accounts["pays"]);
    labels[2]["accountId"] = json!(env.accounts["wallet"]);
    let book = env.opened_whole(&year, labels);
    let rows = env.rows(&book["batch"]);
    let of = |r: &&Value| r["fileDescription"] == OTHERS && r["date"] == *date;
    let row = rows.iter().find(of).unwrap().clone();
    let entry = array(&row["candidates"])[0]["entryId"].clone();
    env.patch(
        &book,
        &row,
        json!({ "choice": { "type": "merge", "entryId": entry } }),
    );
    let is_other = |r: &&Value| {
        r["fileDescription"] == OTHERS && r["id"] != row["id"] && minor(&r["amount"]) < 0
    };
    let omitted = rows.iter().find(is_other).unwrap().clone();
    env.patch(&book, &omitted, json!({ "choice": { "type": "skip" } }));

    let names = ["checking", "pays", "wallet"];
    let before: Vec<i64> = names.iter().map(|n| env.held(n).0).collect();
    let batch = env.record(&book["batch"]);
    assert_eq!(done(&batch), json!([coming(&year).len() - 2, 1, 1]));
    let after: Vec<_> = names.iter().map(|n| env.held(n)).collect();
    assert_eq!(
        after.iter().map(|(today, _)| *today).collect::<Vec<_>>(),
        before
    );

    let rest = net(&year, |r| r.label == OTHERS) + merged.amount_minor - minor(&omitted["amount"]);
    assert_eq!(after[0].1.as_ref().map(|(amount, _)| *amount), Some(-rest));
    assert_eq!(after[1].1, None);
    let kept = Some((500_000 - bought, "2024-01-01".to_owned()));
    assert_eq!(after[2].1, kept);
    // Its date is no later than the first movement of its account.
    let first = env.lines(&format!(
        "SELECT min(e.entry_date) FROM journal_entry e JOIN posting p ON p.entry_id = e.id
             WHERE p.account_id = '{}' AND e.import_batch_id IS NOT NULL",
        env.accounts["checking"]
    ));
    assert_eq!(after[0].1.as_ref().map(|(_, date)| date), first.first());
}

#[test]
fn workbook_ac33_commit_does_what_the_card_showed() {
    let mut env = Env::new("wb-33");
    let wallet = json!({ "kind": "cash",
        "openingBalance": { "amount": clp(500_000), "date": "2026-06-01" } });
    let wallet = env.account("wallet", wallet);
    let year = household_mixed(3);
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(wallet);
    let book = env.opened_whole(&year, labels);
    // A transfer too, whose other account has no row of its own.
    let sent = env.first_of(&book, OTHERS);
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
    env.patch(&book, &sent, json!({ "choice": to }));
    let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    assert_eq!(array(&page["balances"]).len(), 3);
    assert_eq!(page["batch"]["openingBalanceCount"], 3);

    // Recorded since, and like one of its rows: it goes back, and nothing is written.
    let row = env.first_of(&book, MARKET);
    let (date, amount) = (text(&row["date"]), -minor(&row["amount"]));
    let since = env.spend("wallet", &date, MARKET, amount);
    assert_eq!(env.sent_back(&book["batch"]), [row["line"].clone()]);
    env.ok("tx_delete", json!({ "id": since }));
    env.patch(&book, &row, json!({ "choice": { "type": "create" } }));
    assert_eq!(env.line(&book, &row)["categoryId"], food());

    env.record(&book["batch"]);
    for name in ["checking", "wallet", "savings"] {
        let shown = find(&page["balances"], "accountId", &env.accounts[name]).clone();
        let amount = minor(&shown["openingAfter"]);
        let expected = (amount != 0).then(|| (amount, text(&shown["openingAfterDate"])));
        assert_eq!(env.held(name), (minor(&shown["today"]), expected), "{name}");
    }
}

/// X-564: what the page counts is of the workbook, not of every open review. None of its rows are
/// matched until its page is done, so they count at Commit.
#[test]
fn workbook_ac28_the_rows_of_another_open_review_are_not_counted() {
    let mut env = Env::new("wb-28c");
    let year = household_mixed(3);
    let control = env.app.import_control();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&heard);
    control.on_progress(move |p| {
        if let Some(p) = p.filter(|p| json!(p.step) == "preparing") {
            sink.lock().unwrap().push((p.done, p.total));
        }
    });
    let preparing = || std::mem::take(&mut *heard.lock().unwrap());

    // One open before it, and one after.
    let other = "Fecha;Detalle;Monto\n01/11/2025;KIOSCO;-991\n02/11/2025;KIOSCO;-992\n";
    env.stage_csv("antes.csv", "savings", other);
    preparing();
    let book = env.stage_workbook(&year);
    let staged = preparing();
    assert!(!staged.is_empty());
    assert!(staged.iter().all(|p| *p == (0, Some(0))), "{staged:?}");

    let changes = json!({ "labels": all_labels(), "isPrepared": true });
    let book = env.update(&book, changes);
    env.stage_csv("despues.csv", "card", other);
    preparing();
    env.record(&book["batch"]);
    let committed = preparing();
    let own = u32::try_from(coming(&year).len()).unwrap();
    assert_eq!(committed.first(), Some(&(0, Some(own))));
    assert!(committed.iter().any(|(done, _)| *done > 2), "{committed:?}");
    let is_own = |(done, total): &(u32, Option<u32>)| *total == Some(own) && *done <= own;
    assert!(committed.iter().all(is_own), "{committed:?}");
}

#[test]
fn workbook_ac34_a_label_that_lost_its_target_opens_its_page_again() {
    let mut env = Env::new("wb-34");
    let book = env.opened(&household_mixed(3));
    let ledger = env.ledger();
    // Straight in the database: archived in the app, its review closes at once.
    env.sql(&format!(
        "UPDATE category SET is_archived = 1 WHERE id = '{}'",
        food()
    ));
    let archived = env.ledger();
    assert_ne!(archived, ledger);
    assert_eq!(env.commit_error(&book).code, ErrorCode::Validation);
    assert_eq!(env.ledger(), archived);
    let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    assert_eq!(page["batch"]["isPrepared"], false);
    assert_eq!(page["batch"]["canCommit"], false);
    assert_eq!(page["missingCount"], 2);
    // One that nobody opened isn't recorded either.
    env.sql("UPDATE category SET is_archived = 0");
    assert_eq!(env.commit_error(&book).code, ErrorCode::Validation);
    env.update(&book, json!({ "isPrepared": true }));
    env.record(&book["batch"]);
}

#[test]
fn workbook_ac34_a_row_that_waits_is_not_recorded() {
    let mut env = Env::new("wb-34b");
    let book = env.opened(&household_mixed(3));
    let row = env.first_of(&book, MARKET);
    env.sql(&format!(
        "UPDATE import_row SET decision = 'pending', decided_by = 'user',
             pending_reason = 'choose_match' WHERE id = '{}'",
        text(&row["id"])
    ));
    let ledger = env.ledger();
    assert_eq!(env.commit_error(&book).code, ErrorCode::Validation);
    assert_eq!(env.ledger(), ledger);
}

/// `[label, part, category]` of what the workbook's format remembers.
fn remembered(env: &Env) -> Vec<String> {
    env.lines(
        "SELECT m.source_name || '|' || m.sheet_part || '|' || m.category_id
             FROM import_category_mapping m JOIN import_profile p ON p.id = m.profile_id
             WHERE p.parser_kind = 'workbook' AND m.deleted = 0 ORDER BY 1",
    )
}

#[test]
fn workbook_ac35_what_each_label_means_is_remembered_for_the_next_file() {
    let mut env = Env::new("wb-35");
    env.own("hidden", "checking", "private");
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["hidden"]);
    let book = env.opened_whole(&household_mixed(3), labels.clone());
    let hidden = label_of(&book, MARKET, "expense");
    assert_eq!(hidden["isRemembered"], false);
    let batch = env.record(&book["batch"]);
    let formats = env.ok("import_profile_list", json!({}));
    let format = find(&formats, "name", "Planilla del hogar").clone();
    assert_eq!(format["scope"], "household");
    assert_eq!(batch["profileId"], format["id"]);
    // Neither the one whose account isn't shared, nor "No importar", nor any account.
    let (food, salary) = (food(), salary());
    let kept = [
        format!("{OTHERS}|expense|{food}"),
        format!("{OTHERS}|income|{salary}"),
        format!("{SALARY}|income|{salary}"),
    ];
    assert_eq!(remembered(&env), kept);
    let accounts = "SELECT id FROM import_category_mapping WHERE account_id IS NOT NULL";
    assert_eq!(env.lines(accounts), Vec::<String>::new());

    // Another file takes them, and what it says instead takes their place, in the same format.
    let next = env.stage_workbook(&household_mixed(5));
    for (name, part) in [(OTHERS, "expense"), (OTHERS, "income"), (SALARY, "income")] {
        let label = label_of(&next, name, part);
        assert_eq!(label["isMissing"], false, "{name}");
        assert!(label["categoryId"].is_string(), "{name}");
    }
    assert_eq!(
        label_of(&next, MARKET, "expense")["categoryId"],
        Value::Null
    );
    labels[2].as_object_mut().unwrap().remove("accountId");
    labels[3]["categoryId"] = json!(pharmacy());
    let months = json!([{ "period": "2026-01", "isIncluded": true }]);
    let changes = json!({ "labels": labels, "months": months, "isPrepared": true });
    let next = env.update(&next, changes);
    env.record(&next["batch"]);
    let mut kept = kept.to_vec();
    kept[0] = format!("{OTHERS}|expense|{}", pharmacy());
    kept.push(format!("{MARKET}|expense|{food}"));
    kept.sort();
    assert_eq!(remembered(&env), kept);
    assert_eq!(array(&env.ok("import_profile_list", json!({}))).len(), 1);
}

#[test]
fn workbook_ac35_with_a_personal_default_account_the_format_stays_on_this_mac() {
    let mut env = Env::new("wb-35b");
    env.own("hidden", "checking", "private");
    env.sql(
        "INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device)
             VALUES ('x','planilla del HOGAR','csv','mapping','{}','device',1,'a')",
    );
    let book = env.stage_workbook(&household_mixed(3));
    let changes = json!({ "accountId": env.accounts["hidden"], "labels": all_labels(),
                          "isPrepared": true });
    let book = env.update(&book, changes);
    assert_eq!(label_of(&book, MARKET, "expense")["isRemembered"], true);
    let skip = env.logged(0).len();
    env.record(&book["batch"]);
    let format =
        env.lines("SELECT name || '|' || scope FROM import_profile WHERE parser_kind = 'workbook'");
    assert_eq!(format, ["Planilla del hogar 2|device"]);
    assert_eq!(remembered(&env).len(), 4);
    let logged = env.logged(skip);
    assert!(logged.iter().all(|l| l.ends_with("|private")), "{logged:?}");
}

#[test]
fn workbook_ac36_the_same_file_again_is_already_imported() {
    let mut env = Env::new("wb-36");
    let year = household_mixed(3);
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["savings"]);
    let book = env.opened_whole(&year, labels.clone());
    env.record(&book["batch"]);
    let held = [env.held("checking"), env.held("savings")];

    let again = env.stage_workbook(&year);
    let months = array(&again["months"]);
    assert!(months.iter().all(|m| m["isIncluded"] == false));
    env.ok("import_discard", json!({ "id": again["batch"]["id"] }));
    let again = env.opened_whole(&year, labels);
    let rows = env.rows(&again["batch"]);
    assert_eq!(rows.len(), coming(&year).len());
    assert!(rows.iter().all(|r| r["seenBefore"] == "imported"));
    assert_eq!(again["balances"], json!([]));
    let batch = env.record(&again["batch"]);
    assert_eq!(batch["createdCount"], 0);
    assert_eq!([env.held("checking"), env.held("savings")], held);
}

#[test]
fn workbook_ac36_a_statement_of_one_of_its_months_warns_whatever_its_account() {
    let mut env = Env::new("wb-36b");
    let book = env.stage_workbook(&household_mixed(3));
    let changes = json!({ "labels": all_labels(), "isPrepared": true,
        "months": [{ "period": "2026-03", "isIncluded": false }] });
    let book = env.update(&book, changes);
    env.record(&book["batch"]);
    let csv = "Fecha;Detalle;Monto\n10/02/2026;a;-1\n10/03/2026;b;-2\n10/04/2026;c;-3\n";
    for account in ["checking", "card"] {
        let batch = env.stage_csv(&format!("{account}.csv"), account, csv);
        let warnings = env.get(&batch)["warnings"].clone();
        let warning = find(&warnings, "code", "workbook_months");
        assert_eq!(warning["months"], json!(["2026-02", "2026-04"]));
    }
}

/// Which account a row goes to is its label's to say, and Commit deletes the labels.
#[test]
fn workbook_ac36_a_recorded_row_keeps_its_account() {
    let mut env = Env::new("wb-36c");
    let mut labels = all_labels();
    let savings = env.accounts["savings"].clone();
    labels[2]["accountId"] = json!(savings);
    let book = env.opened_whole(&household_mixed(3), labels);
    env.record(&book["batch"]);
    let rows = env.rows(&book["batch"]);
    let own = rows.iter().filter(|r| r["accountId"] == savings).count();
    assert_eq!(
        own,
        env.count(
            "SELECT count(*) FROM posting p JOIN journal_entry e
        ON e.id = p.entry_id JOIN account a ON a.id = p.account_id
        WHERE a.name = 'savings' AND e.import_batch_id IS NOT NULL"
        )
    );
    assert!(own > 0 && own < rows.len());
}

#[test]
fn workbook_ac38_nothing_of_the_file_is_left_but_its_transactions() {
    let mut env = Env::new("wb-38");
    let year = household_mixed(3);
    let book = env.opened(&year);
    assert!(env.has_text(FUND));
    env.record(&book["batch"]);
    let rows = "SELECT count(*) FROM import_row WHERE coalesce(raw_json, source_category,
        description, edited_description, memo, amount_minor, item_json) IS NOT NULL";
    assert_eq!(env.count(rows), 0);
    assert_eq!(env.count("SELECT count(*) FROM import_label"), 0);
    let totals = "SELECT count(*) FROM import_month WHERE sheet_total_minor IS NOT NULL";
    assert_eq!(env.count(totals), 0);
    assert_eq!(env.count("SELECT count(*) FROM import_month"), 12);
    // Its rows never came in, so its name is nowhere: not in the file nor in its log.
    assert!(!env.has_text(FUND));
}

#[test]
fn workbook_ac38_the_import_is_as_private_as_what_it_wrote() {
    for (visibility, expected) in [("shared_full", "household"), ("private", "private")] {
        let mut env = Env::new(&format!("wb-38-{visibility}"));
        env.own("own", "checking", visibility);
        let mut labels = all_labels();
        labels[2]["accountId"] = json!(env.accounts["own"]);
        let book = env.opened_whole(&household_mixed(3), labels);
        let skip = env.logged(0).len();
        env.record(&book["batch"]);
        let logged: BTreeSet<String> = env.logged(skip).into_iter().collect();
        let is_import = |l: &&String| l.starts_with("import_");
        let mine: Vec<&String> = logged.iter().filter(is_import).collect();
        assert_eq!(
            mine,
            [
                &format!("import_batch|upsert|{expected}"),
                "import_category_mapping|upsert|household",
                "import_profile|upsert|household",
            ]
        );
    }
}

#[test]
fn workbook_ac39_a_failure_while_saving_leaves_everything_as_it_was() {
    let mut env = Env::new("wb-39");
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["savings"]);
    let book = env.opened_whole(&household_mixed(3), labels);
    let commit = json!({ "id": book["batch"]["id"] });
    // With room for only one of something, the second one fails.
    for index in [
        "journal_entry(kind) WHERE import_batch_id IS NOT NULL",
        "journal_entry(kind) WHERE kind = 'opening_balance'",
        "import_change(field) WHERE entity = 'account'",
        "import_category_mapping(profile_id)",
        "import_row(batch_id) WHERE description IS NULL",
        "change_log(op) WHERE entity IN ('import_batch', 'import_profile')",
    ] {
        env.sql(&format!("CREATE UNIQUE INDEX stop ON {index}"));
        let error = env.refused("import_commit", commit.clone());
        assert_eq!(error.code, ErrorCode::Internal, "{index}");
        env.sql("DROP INDEX stop");
    }
    env.record(&book["batch"]);
}

#[test]
fn workbook_ac39_an_opening_balance_out_of_range_is_refused_whole() {
    let mut env = Env::new("wb-39b");
    let opening = json!({ "amount": clp(1), "date": "2025-01-01" });
    env.account(
        "wallet",
        json!({ "kind": "cash", "openingBalance": opening }),
    );
    let mut labels = all_labels();
    labels[2]["accountId"] = json!(env.accounts["wallet"]);
    let book = env.opened_whole(&household_mixed(3), labels);
    env.sql(&format!(
        "UPDATE posting SET amount_minor = CASE WHEN account_id IS NULL THEN -{0} ELSE {0} END
             WHERE entry_id IN (SELECT id FROM journal_entry WHERE kind = 'opening_balance')",
        i64::MAX - 5
    ));
    let error = env.refused("import_commit", json!({ "id": book["batch"]["id"] }));
    assert_eq!(error.code, ErrorCode::Validation);
}

#[test]
fn workbook_ac40_the_reports_read_it_like_any_import_and_no_opening_balance_is_income() {
    let mut env = Env::new("wb-40");
    let year = household_mixed(3);
    let book = env.opened(&year);
    env.record(&book["batch"]);
    let query = json!({ "from": "2026-01", "to": "2026-12", "view": "household" });
    let flow = env.ok("report_cash_flow", json!({ "query": query }));
    for month in array(&flow["months"]) {
        let of = |part: Part| {
            let rows = year.rows.iter();
            let rows = rows.filter(|r| month["month"] == format!("2026-{:02}", r.month));
            rows.filter(|r| r.part == part)
                .map(|r| r.amount_minor)
                .sum::<i64>()
        };
        assert_eq!(minor(&month["income"]), of(Part::Income), "{month}");
        assert_eq!(minor(&month["expense"]), of(Part::Expense), "{month}");
    }
    let spent = env.ok("report_spending", json!({ "query": query }));
    assert_eq!(
        minor(&spent["total"]),
        -net(&year, |r| r.part == Part::Expense)
    );
}

#[test]
fn workbook_ac40_the_export_has_each_of_its_transactions() {
    let mut env = Env::new("wb-40b");
    let year = household_mixed(3);
    let book = env.opened(&year);
    env.record(&book["batch"]);
    let path = env.dir.join("movimientos.csv");
    let input = json!({ "query": { "view": "combined" }, "path": path });
    env.ok("tx_export_csv", json!({ "input": input }));
    let csv = std::fs::read_to_string(path).unwrap();
    let names = [SALARY, MARKET, OTHERS];
    let lines = csv.lines().map(|l| l.split(';').collect::<Vec<_>>());
    let lines = lines.filter(|l| names.contains(&l[2]));
    // Its day, its name and its amount.
    let mut lines: Vec<String> = lines.map(|l| [l[0], l[2], l[6]].join(";")).collect();
    let rows = coming(&year).into_iter();
    let row = |r: &HouseholdRow| {
        let day = format!("2026-{:02}-{:02}", r.month, r.day);
        format!("{day};{};{}", r.label, signed(r))
    };
    let mut expected: Vec<String> = rows.map(row).collect();
    lines.sort();
    expected.sort();
    assert_eq!(lines, expected);
}

/// Two workbooks that bring the two sides of one transfer (N-565): whichever is recorded second
/// joins it, and no balance of today moves.
#[test]
fn workbook_ac32_the_two_sides_in_two_workbooks_are_recorded_once_in_any_order() {
    for order in [[0, 1], [1, 0]] {
        let mut env = Env::new(&format!("wb-32-{}", order[0]));
        let books = env.two_sides();
        env.record(&books[order[0]]["batch"]);
        let held = [env.held("checking"), env.held("savings")];
        assert_eq!([held[0].0, held[1].0], [0, 0], "{order:?}");
        // What is left to record moves nothing of the first one's.
        let batch = env.record(&books[order[1]]["batch"]);
        assert_eq!(batch["mergedCount"], 1);
        assert_eq!([env.held("checking").0, env.held("savings").0], [0, 0]);
        let transfers = "SELECT count(*) FROM (SELECT entry_id FROM posting
            WHERE leg = 'account' AND deleted = 0 GROUP BY entry_id HAVING count(*) = 2)";
        assert_eq!(env.count(transfers), 1, "{order:?}");
    }
}

impl Env {
    /// A workbook in "checking" and another in "savings", with a transfer from the first one's
    /// first row to a row of the second one.
    pub(super) fn two_sides(&mut self) -> [Value; 2] {
        let year = household_mixed(3);
        let first = year.rows.iter().find(|r| r.label == MARKET).unwrap();
        let out = self.opened(&year);
        let input = {
            let mut input = self.workbook_input(&household_mixed(5));
            input["accountId"] = json!(self.accounts["savings"]);
            input
        };
        let side = self.ok("import_workbook_stage", json!({ "input": input }));
        self.sql(&format!(
            "UPDATE import_row SET txn_date = '2026-01-{:02}', amount_minor = {1},
                 raw_json = json_set(raw_json, '$.minor', {1})
                 WHERE id = (SELECT id FROM import_row WHERE batch_id = '{2}'
                     AND source_category = '{SALARY}' ORDER BY row_no LIMIT 1)",
            first.day,
            first.amount_minor,
            text(&side["batch"]["id"])
        ));
        let changes = json!({ "labels": all_labels(), "isPrepared": true });
        let side = self.update(&side, changes);
        let (from, to) = (self.first_of(&out, MARKET), self.first_of(&side, SALARY));
        let pair = json!({ "type": "transfer", "accountId": self.accounts["savings"],
                           "rowId": to["id"] });
        self.patch(&out, &from, json!({ "choice": pair }));
        assert_eq!(self.line(&side, &to)["pairedRowId"], from["id"]);
        [out, side]
    }
    /// One workbook with both sides of a transfer from "checking" to "savings".
    pub(super) fn both_sides(&mut self) -> Value {
        let year = household_mixed(3);
        let first = year.rows.iter().find(|r| r.label == MARKET).unwrap();
        let book = self.stage_workbook(&year);
        self.sql(&format!(
            "UPDATE import_row SET txn_date = '2026-01-{:02}', amount_minor = {1},
                 raw_json = json_set(raw_json, '$.minor', {1})
                 WHERE id = (SELECT id FROM import_row
                     WHERE source_category = '{SALARY}' ORDER BY row_no LIMIT 1)",
            first.day + 1,
            first.amount_minor
        ));
        let mut labels = all_labels();
        labels[0]["accountId"] = json!(self.accounts["savings"]);
        let book = self.update(&book, json!({ "labels": labels, "isPrepared": true }));
        let (from, to) = (self.first_of(&book, MARKET), self.first_of(&book, SALARY));
        let pair = json!({ "type": "transfer", "accountId": self.accounts["savings"],
                           "rowId": to["id"] });
        self.patch(&book, &from, json!({ "choice": pair }));
        assert_eq!(self.line(&book, &to)["pairedRowId"], from["id"]);
        book
    }
}

#[test]
fn workbook_ac32_both_sides_in_one_workbook_are_one_transfer() {
    let mut env = Env::new("wb-32c");
    let book = env.both_sides();
    let out = env.first_of(&book, MARKET);
    let count = env.rows(&book["batch"]).len();
    let batch = env.record(&book["batch"]);
    assert_eq!(done(&batch), json!([count - 1, 1, 0]));
    assert_eq!([env.held("checking").0, env.held("savings").0], [0, 0]);
    // Both rows say it, on the day of the first, with each side confirmed.
    let sides = env.lines(&format!(
        "SELECT r.decision || '|' || e.entry_date || '|' || p.status || '|' || p.amount_minor
             FROM import_row r JOIN journal_entry e ON e.id = r.matched_entry_id
             JOIN posting p ON p.entry_id = e.id AND p.account_id = r.account_id
             WHERE e.id = (SELECT matched_entry_id FROM import_row WHERE id = '{}')
             ORDER BY r.row_no",
        text(&out["id"])
    ));
    let (date, amount) = (text(&out["date"]), -minor(&out["amount"]));
    assert_eq!(sides.len(), 2);
    assert!(
        sides.contains(&format!("transfer|{date}|cleared|-{amount}")),
        "{sides:?}"
    );
    assert!(
        sides.contains(&format!("merge|{date}|cleared|{amount}")),
        "{sides:?}"
    );
}

/// The transaction moves to the account of the row, not to the review's.
#[test]
fn workbook_ac32_a_recorded_expense_becomes_a_transfer_to_the_rows_account() {
    let mut env = Env::new("wb-32d");
    let year = household_mixed(3);
    let first = year.rows.iter().find(|r| r.label == SALARY).unwrap();
    let date = format!("2026-{:02}-{:02}", first.month, first.day);
    let entry = env.spend("checking", &date, "A mi otra cuenta", first.amount_minor);
    let mut labels = all_labels();
    labels[0]["accountId"] = json!(env.accounts["savings"]);
    let book = env.opened_whole(&year, labels);
    let row = env.first_of(&book, SALARY);
    let choice = json!({ "type": "convert", "entryId": entry });
    env.patch(&book, &row, json!({ "choice": choice }));
    let before = [env.held("checking").0, env.held("savings").0];
    let batch = env.record(&book["batch"]);
    assert_eq!(batch["mergedCount"], 1);
    let legs = env.lines(&format!(
        "SELECT a.name || '|' || p.amount_minor FROM posting p JOIN account a ON a.id = p.account_id
             WHERE p.entry_id = '{entry}' AND p.deleted = 0 ORDER BY 1"
    ));
    let amount = first.amount_minor;
    assert_eq!(
        legs,
        [format!("checking|-{amount}"), format!("savings|{amount}")]
    );
    assert_eq!([env.held("checking").0, env.held("savings").0], before);
}

/// It confirms the side of its own account, not of the review's, and an undo puts it back. The
/// record is as private as that account too.
#[test]
fn workbook_ac32_a_merged_row_confirms_the_side_of_its_account() {
    let mut env = Env::new("wb-32f");
    env.own("own", "checking", "shared_summary");
    let year = household_mixed(3);
    let first = year.rows.iter().find(|r| r.label == MARKET).unwrap();
    let date = format!("2026-{:02}-{:02}", first.month, first.day);
    let entry = env.spend("own", &date, MARKET, first.amount_minor);
    env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
    let book = env.opened_whole(&year, all_labels());
    let row = env.first_of(&book, MARKET);
    env.patch(&book, &row, json!({ "accountId": env.accounts["own"] }));
    let choice = json!({ "type": "merge", "entryId": entry });
    env.patch(&book, &row, json!({ "choice": choice }));
    let skip = env.logged(0).len();
    env.record(&book["batch"]);
    let logged = env.logged(skip);
    let record = "import_batch|upsert|private".to_owned();
    assert!(logged.contains(&record), "{logged:?}");
    let status =
        format!("SELECT status FROM posting WHERE entry_id = '{entry}' AND account_id IS NOT NULL");
    assert_eq!(env.lines(&status), ["cleared"]);
    let preview = env.ok("import_undo_preview", json!({ "id": book["batch"]["id"] }));
    assert_eq!(preview["restoredCount"], 1);
    env.ok("import_undo", super::undo::with(&preview));
    assert_eq!(env.lines(&status), ["pending"]);
}

/// Without rows of its own it doesn't ask, so its category may be archived by now.
#[test]
fn workbook_ac35_an_archived_category_is_not_remembered() {
    let mut env = Env::new("wb-35c");
    let mut labels = all_labels();
    labels[2]["categoryId"] = json!(pharmacy());
    let book = env.opened_whole(&household_mixed(3), labels);
    env.sql(&format!(
        "DELETE FROM import_row_candidate;
         DELETE FROM import_row WHERE source_category = '{MARKET}';
         UPDATE category SET is_archived = 1 WHERE id = '{}'",
        pharmacy()
    ));
    env.record(&book["batch"]);
    let kept = remembered(&env);
    assert_eq!(kept.len(), 3, "{kept:?}");
    assert!(kept.iter().all(|k| !k.starts_with(MARKET)), "{kept:?}");
}

/// It keeps the day it was recorded with, so the opening balance is no later than that.
#[test]
fn workbook_ac32_a_converted_transaction_counts_on_its_own_day() {
    for (recorded, date) in [("2026-01-04", "2026-01-05"), ("2026-01-05", "2026-01-04")] {
        let mut env = Env::new(&format!("wb-32g-{recorded}"));
        let (book, _) = env.converting(recorded, date);
        env.record(&book["batch"]);
        let (today, opening) = env.held("savings");
        assert_eq!(today, 0);
        assert_eq!(opening.unwrap().1, recorded);
    }
}

/// Its account can be archived after the row went there: nothing is written, and no row changes.
#[test]
fn workbook_ac33_an_account_of_a_row_archived_since_stops_it() {
    let mut env = Env::new("wb-33b");
    let (book, _) = env.converting("2026-01-05", "2026-01-05");
    let rows = env.rows(&book["batch"]);
    let savings = json!({ "id": env.accounts["savings"] });
    env.ok("account_archive", savings.clone());
    assert_eq!(env.sent_back(&book["batch"]), Vec::<Value>::new());
    assert_eq!(env.rows(&book["batch"]), rows);
    env.ok("account_unarchive", savings);
    env.record(&book["batch"]);
}

/// Of any row that is recorded, and not of one that the user omits.
#[test]
fn workbook_ac33_only_the_account_of_a_row_that_is_recorded_stops_it() {
    let mut env = Env::new("wb-33c");
    let book = env.opened(&household_mixed(3));
    let row = env.first_of(&book, MARKET);
    let savings = json!({ "id": env.accounts["savings"] });
    env.patch(&book, &row, json!({ "accountId": savings["id"] }));
    env.ok("account_archive", savings);
    assert_eq!(env.sent_back(&book["batch"]), Vec::<Value>::new());
    env.patch(&book, &row, json!({ "choice": { "type": "skip" } }));
    env.record(&book["batch"]);
}

impl Env {
    /// A workbook whose first salary goes to "savings", as the other side of an expense recorded in
    /// "checking": the workbook and the expense.
    pub(super) fn converting(&mut self, recorded: &str, date: &str) -> (Value, String) {
        let year = household_mixed(3);
        let first = year.rows.iter().find(|r| r.label == SALARY).unwrap();
        let entry = self.spend("checking", recorded, "A mi otra cuenta", first.amount_minor);
        let book = self.stage_workbook(&year);
        self.sql(&format!(
            "UPDATE import_row SET txn_date = '{date}' WHERE id = (SELECT id FROM import_row
                 WHERE source_category = '{SALARY}' ORDER BY row_no LIMIT 1)"
        ));
        let january = json!([{ "period": "2026-01", "isIncluded": true }]);
        let changes = json!({ "labels": all_labels(), "months": january, "isPrepared": true });
        let book = self.update(&book, changes);
        let row = self.first_of(&book, SALARY);
        self.patch(
            &book,
            &row,
            json!({ "accountId": self.accounts["savings"] }),
        );
        let choice = json!({ "type": "convert", "entryId": entry });
        self.patch(&book, &row, json!({ "choice": choice }));
        (book, entry)
    }
}

/// A closed review keeps the rows of others among its candidates.
#[test]
fn workbook_ac38_the_rows_left_out_go_even_when_a_closed_workbook_knew_them() {
    let mut env = Env::new("wb-38c");
    let [out, side] = env.two_sides();
    env.update(&side, json!({ "isPrepared": false }));
    let january = json!([{ "period": "2026-01", "isIncluded": false }]);
    let out = env.update(&out, json!({ "months": january }));
    env.record(&out["batch"]);
    let side = env.update(&side, json!({ "isPrepared": true }));
    // Its other side is in no review now, so the user says what it was.
    assert_eq!(side["batch"]["counts"]["unresolved"], 1, "{side}");
    let left = env.first_of(&side, SALARY);
    assert_eq!(left["decision"], "pending", "{left}");
    env.patch(&side, &left, json!({ "choice": { "type": "create" } }));
    env.record(&side["batch"]);
}

/// What the household remembers doesn't say the name of what went to a private account.
#[test]
fn workbook_ac35_a_label_with_a_row_in_a_private_account_is_not_remembered() {
    let mut env = Env::new("wb-35d");
    env.own("hidden", "checking", "private");
    let book = env.opened(&household_mixed(3));
    let row = env.first_of(&book, MARKET);
    env.patch(&book, &row, json!({ "accountId": env.accounts["hidden"] }));
    let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    assert_eq!(label_of(&page, MARKET, "expense")["isRemembered"], false);
    assert_eq!(label_of(&page, SALARY, "income")["isRemembered"], true);
    env.record(&book["batch"]);
    let kept = remembered(&env);
    assert_eq!(kept.len(), 3, "{kept:?}");
    assert!(kept.iter().all(|k| !k.starts_with(MARKET)), "{kept:?}");
}

/// Nor does it when the private account is the other one of its transfer, chosen or converted.
#[test]
fn workbook_ac35_a_label_in_a_transaction_with_a_private_account_is_not_remembered() {
    for is_recorded in [false, true] {
        let mut env = Env::new(&format!("wb-35e-{is_recorded}"));
        env.own("hidden", "checking", "private");
        let year = household_mixed(3);
        let first = year.rows.iter().find(|r| r.label == SALARY).unwrap();
        let date = format!("2026-{:02}-{:02}", first.month, first.day);
        let choice = match is_recorded {
            true => {
                let entry = env.spend("hidden", &date, "A la casa", first.amount_minor);
                json!({ "type": "convert", "entryId": entry })
            }
            false => json!({ "type": "transfer", "accountId": env.accounts["hidden"] }),
        };
        let book = env.opened_whole(&year, all_labels());
        let row = env.first_of(&book, SALARY);
        env.patch(&book, &row, json!({ "choice": choice }));
        let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
        assert_eq!(label_of(&page, SALARY, "income")["isRemembered"], false);
        assert_eq!(label_of(&page, MARKET, "expense")["isRemembered"], true);
        env.record(&book["batch"]);
        let kept = remembered(&env);
        assert_eq!(kept.len(), 3, "{kept:?}");
        assert!(kept.iter().all(|k| !k.starts_with(SALARY)), "{kept:?}");
    }
}

/// The statement is recorded first: the workbook finds the transfer there, and keeps each balance
/// as it is by then.
#[test]
fn workbook_ac32_a_transfer_that_its_statement_recorded_first_is_not_moved() {
    let mut env = Env::new("wb-32h");
    let book = env.opened(&household_mixed(3));
    let row = env.first_of(&book, MARKET);
    let (date, amount) = (text(&row["date"]), -minor(&row["amount"]));
    let day = format!("{}/{}/2026", &date[8..], &date[5..7]);
    let csv = format!("Fecha;Detalle;Monto\n{day};Abono inventado;{amount}\n");
    let statement = env.stage_csv("a.csv", "savings", &csv);
    let side = env.rows(&statement)[0]["id"].clone();
    let to = json!({ "type": "transfer", "accountId": env.accounts["savings"], "rowId": side });
    env.patch(&book, &row, json!({ "choice": to }));
    env.record(&statement);
    let moved = [env.held("checking").0, env.held("savings").0];
    assert_eq!(moved, [-amount, amount]);
    assert_eq!(env.line(&book, &row)["decision"], "merge");
    env.record(&book["batch"]);
    assert_eq!([env.held("checking").0, env.held("savings").0], moved);
}

/// F238: only a linked row leaves the other account to its statement (DEC-503).
#[test]
fn workbook_ac32_a_transfer_and_its_statement_leave_the_balance_that_was_said() {
    for is_linked in [true, false] {
        let mut env = Env::new(&format!("wb-32-{is_linked}"));
        let book = env.opened(&household_mixed(3));
        let row = env.first_of(&book, MARKET);
        let (date, amount) = (text(&row["date"]), -minor(&row["amount"]));
        let csv = format!(
            "Fecha;Detalle;Monto\n{}/{}/2026;Abono inventado;{amount}\n",
            &date[8..],
            &date[5..7]
        );
        let statement = env.stage_csv("a.csv", "savings", &csv);
        let mut to = json!({ "type": "transfer", "accountId": env.accounts["savings"] });
        if is_linked {
            to["rowId"] = env.rows(&statement)[0]["id"].clone();
        }
        env.patch(&book, &row, json!({ "choice": to }));
        env.record(&book["batch"]);
        // Linked, the statement moves the balance; the workbook alone wrote its transaction.
        let today = if is_linked { amount } else { 0 };
        assert_eq!(env.held("savings").0, today, "the workbook alone");
        let line = env.rows(&statement)[0].clone();
        assert_eq!(line["decision"], "merge", "{line}");
        env.record(&statement);
        assert_eq!(env.held("savings").0, today, "both files");
        assert_eq!(env.held("checking").0, 0);
    }
}

/// Criterion 41. A debug time says nothing.
#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn workbook_ac41_a_workbook_is_recorded_and_undone_within_its_budget() {
    let mut slow = Vec::new();
    for (labels, page, most) in [(2, 1_000, 2_000), (54, 1_000, 30_000)] {
        let mut env = Env::new(&format!("wb-41-{labels}"));
        env.record_many();
        let year = household_full(3, labels);
        let rows = year.rows.len();
        let book = env.stage_workbook(&year);
        let months = array(&book["months"]).into_iter();
        let months = months.map(|m| json!({ "period": m["period"], "isIncluded": true }));
        let placed = array(&book["labels"]).into_iter().map(|l| {
            let name = text(&l["name"]);
            label(&name, "expense", "expense", Some(food()))
        });
        let (months, placed): (Vec<Value>, Vec<Value>) = (months.collect(), placed.collect());
        // Away from what is recorded, so that every row is new.
        let changes = json!({ "accountId": env.accounts["card"], "months": months,
                              "labels": placed, "isPrepared": true });
        let book = env.update(&book, changes);
        env.sql(
            "UPDATE import_row SET decision = 'create', decided_by = 'user', pending_reason = NULL,
                 matched_entry_id = NULL",
        );
        // F243: a tenth of them are paired with a row of a statement.
        let id = json!({ "id": book["batch"]["id"] });
        let paired = env.pair_many(&book, rows / 10);
        let seen = timed(
            &mut env,
            &mut slow,
            rows,
            ("import_workbook_get", id.clone()),
            page,
        );
        assert_eq!(array(&seen["balances"]).len(), 1);
        let answer = timed(
            &mut env,
            &mut slow,
            rows,
            ("import_commit", id.clone()),
            most,
        );
        assert_eq!(answer["type"], "committed", "{answer}");
        assert_eq!(answer["batch"]["createdCount"], rows);
        let joined = "SELECT count(*) FROM import_row WHERE decision = 'merge'";
        assert_eq!(env.count(joined), paired);
        let preview = timed(&mut env, &mut slow, rows, ("import_undo_preview", id), most);
        let undo = ("import_undo", super::undo::with(&preview));
        let answer = timed(&mut env, &mut slow, rows, undo, most);
        assert_eq!(answer["type"], "undone", "{answer}");
        assert_eq!(env.held("card"), (0, None));
    }
    assert!(slow.is_empty(), "{slow:#?}");
}

impl Env {
    /// Makes `count` rows of a workbook the transfers of as many of a statement of "savings".
    fn pair_many(&mut self, book: &Value, count: usize) -> usize {
        let batch = text(&book["batch"]["id"]);
        let rows = self.lines(&format!(
            "SELECT strftime('%d/%m/%Y', txn_date) || ';ABONO ' || row_no || ';' || -amount_minor
                 FROM import_row WHERE batch_id = '{batch}' ORDER BY row_no LIMIT {count}"
        ));
        let csv = format!("Fecha;Detalle;Monto\n{}\n", rows.join("\n"));
        let statement = text(&self.stage_csv("abonos.csv", "savings", &csv)["id"]);
        self.sql(&format!(
            "CREATE TEMP TABLE pair AS SELECT w.id AS out, s.id AS side
                 FROM (SELECT id, row_number() OVER (ORDER BY row_no) AS n FROM import_row
                       WHERE batch_id = '{batch}') w
                 JOIN (SELECT id, row_number() OVER (ORDER BY row_no) AS n FROM import_row
                       WHERE batch_id = '{statement}') s ON s.n = w.n;
             UPDATE import_row SET decision = 'transfer', decided_by = 'user',
                 pending_reason = NULL, category_id = NULL, category_source = NULL,
                 transfer_account_id = CASE batch_id WHEN '{batch}' THEN '{savings}' ELSE '{card}' END,
                 paired_row_id = (SELECT CASE import_row.id WHEN out THEN side ELSE out END
                                  FROM pair WHERE import_row.id IN (out, side))
                 WHERE id IN (SELECT out FROM pair UNION ALL SELECT side FROM pair);",
            savings = self.accounts["savings"],
            card = self.accounts["card"],
        ));
        count
    }
}

impl Env {
    /// An account of the partner's of which this person sees only the balance.
    fn partners(&mut self) -> String {
        let partner = json!({ "input": { "displayName": "Pareja", "color": "member_b" } });
        let partner = text(&self.ok("member_add", partner)["id"]);
        let theirs = json!({ "kind": "checking", "scope": "personal", "ownerMemberId": partner,
            "visibility": "shared_summary" });
        self.account("theirs", theirs);
        partner
    }
    /// Their Mac is paired: what is on that account is theirs to correct (DEC-759).
    fn paired(&self, partner: &str) {
        self.sql(&format!(
            "INSERT INTO device (id, member_id, name, is_local, paired_at) VALUES
                 ('0190d000-0000-7000-8000-0000000000b2', '{partner}', 'otro Mac', 0,
                  '2026-01-01T00:00:00Z')"
        ));
    }
}

/// X-768. Each row has its own account, so what counts is that one, not the review's.
#[test]
fn workbook_a_row_doesnt_change_what_is_on_an_account_only_its_owner_corrects() {
    let year = household_mixed(3);
    let first = year.rows.iter().find(|r| r.label == MARKET).unwrap();
    let date = format!("2026-{:02}-{:02}", first.month, first.day);
    for joins in [true, false] {
        let mut env = Env::new(&format!("wb-closed-{joins}"));
        let partner = env.partners();
        let entry = env.spend("theirs", &date, MARKET, first.amount_minor);
        env.sql("UPDATE posting SET status = 'pending' WHERE account_id IS NOT NULL");
        let book = env.opened_whole(&year, all_labels());
        let row = env.first_of(&book, MARKET);
        env.patch(&book, &row, json!({ "accountId": env.accounts["theirs"] }));
        let choice = match joins {
            true => json!({ "type": "merge", "entryId": entry }),
            // A new one moves the account's opening balance.
            false => json!({ "type": "create" }),
        };
        env.patch(&book, &row, json!({ "choice": choice }));
        env.paired(&partner);
        let before = env.ledger();
        let answer = env.call("import_commit", json!({ "id": book["batch"]["id"] }));
        match joins {
            true => assert_eq!(answer.unwrap()["type"], "needs_review"),
            false => assert_eq!(answer.unwrap_err().code, ErrorCode::Conflict),
        }
        assert_eq!(env.ledger(), before, "{joins}");
    }
}

/// X-768. Recorded before their Mac was paired, with nothing left on the account but its opening
/// balance: the undo doesn't move it either.
#[test]
fn workbook_an_undo_doesnt_move_the_opening_balance_of_an_account_only_its_owner_corrects() {
    for is_deleted in [false, true] {
        let mut env = Env::new(&format!("wb-closed-undo-{is_deleted}"));
        let partner = env.partners();
        let book = env.opened_whole(&household_mixed(3), all_labels());
        let row = env.first_of(&book, MARKET);
        env.patch(&book, &row, json!({ "accountId": env.accounts["theirs"] }));
        env.record(&book["batch"]);
        if is_deleted {
            let on_it = env.lines(&format!(
                "SELECT e.id FROM journal_entry e JOIN posting p ON p.entry_id = e.id
                     WHERE e.kind = 'regular' AND p.account_id = '{}'",
                env.accounts["theirs"]
            ));
            assert_eq!(on_it.len(), 1);
            env.ok("tx_delete", json!({ "id": on_it[0] }));
        }
        env.paired(&partner);
        let preview = env.ok("import_undo_preview", json!({ "id": book["batch"]["id"] }));
        assert_eq!(array(&preview["blockers"]).is_empty(), is_deleted);
        let before = env.ledger();
        let answer = env.call("import_undo", super::undo::with(&preview));
        assert_eq!(answer.unwrap_err().code, ErrorCode::Conflict);
        assert_eq!(env.ledger(), before, "{is_deleted}");
    }
}
