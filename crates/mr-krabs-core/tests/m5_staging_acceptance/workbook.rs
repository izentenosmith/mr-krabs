//! Preparing the household's yearly workbook (REQ-514): `acNN` is the criterion of the workbook's
//! brief. How the file is read is proved in `mrk-import`.

use std::collections::BTreeSet;

use mrk_fixtures::{
    HouseholdYear, household_full, household_loose, household_mixed, household_template,
    household_year,
};
use pretty_assertions::{assert_eq, assert_ne};

use super::*;

pub(super) const SALARY: &str = "Sueldo ficticio";
pub(super) const MARKET: &str = "Feria inventada";
pub(super) const OTHERS: &str = "Otros inventados";
pub(super) const FUND: &str = "Fondo ficticio";
const FILE: &str = "planilla.xlsx";

fn salary() -> String {
    seed_id("income.salary")
}

pub(super) fn heading_input(path: &str, answers: &Value) -> Value {
    json!({ "input": { "path": path, "year": 2026, "answers": answers } })
}

pub(super) fn label(name: &str, part: &str, kind: &str, category: Option<String>) -> Value {
    let mut label = json!({ "name": name, "part": part, "kind": kind });
    if let Some(id) = category {
        label["categoryId"] = json!(id);
    }
    label
}

/// Every label of the mixed year with its target.
pub(super) fn all_labels() -> Value {
    json!([
        label(SALARY, "income", "income", Some(salary())),
        label(OTHERS, "income", "income", Some(salary())),
        label(MARKET, "expense", "expense", Some(food())),
        label(OTHERS, "expense", "expense", Some(food())),
    ])
}

pub(super) fn find<'a>(list: &'a Value, key: &str, value: &str) -> &'a Value {
    let found = list.as_array().unwrap().iter().find(|v| v[key] == value);
    found.unwrap_or_else(|| panic!("no {value}"))
}

pub(super) fn label_of<'a>(book: &'a Value, name: &str, part: &str) -> &'a Value {
    let labels = book["labels"].as_array().unwrap();
    let found = labels
        .iter()
        .find(|l| l["name"] == name && l["part"] == part);
    found.unwrap_or_else(|| panic!("no label {name}"))
}

pub(super) fn minor(money: &Value) -> i64 {
    text(&money["minor"]).parse().unwrap()
}

/// What the file adds to an account, savings left out.
pub(super) fn net(
    year: &HouseholdYear,
    is_wanted: impl Fn(&mrk_fixtures::HouseholdRow) -> bool,
) -> i64 {
    let rows = year.rows.iter().filter(|r| is_wanted(r));
    rows.map(|r| match r.part {
        mrk_fixtures::Part::Income => r.amount_minor,
        mrk_fixtures::Part::Expense => -r.amount_minor,
        mrk_fixtures::Part::Savings => 0,
    })
    .sum()
}

impl Env {
    /// What `import_workbook_stage` takes, each heading answered as the file means it.
    pub(super) fn workbook_input(&mut self, year: &HouseholdYear) -> Value {
        let path = self.write(FILE, &year.bytes);
        let list = self.ok("import_workbook_headings", heading_input(&path, &json!([])));
        let answers = array(&list["headings"]).into_iter().map(|h| {
            let part = year.rows.iter().find(|r| h["name"] == r.heading);
            let part = part.map(|r| format!("{:?}", r.part).to_lowercase());
            json!({ "key": h["key"], "answer": part })
        });
        json!({ "path": path, "year": 2026, "accountId": self.accounts["checking"],
            "answers": answers.collect::<Vec<_>>(), "fingerprint": list["fingerprint"] })
    }
    pub(super) fn stage_workbook(&mut self, year: &HouseholdYear) -> Value {
        let input = self.workbook_input(year);
        self.ok("import_workbook_stage", json!({ "input": input }))
    }
    pub(super) fn update(&mut self, book: &Value, mut changes: Value) -> Value {
        changes["batchId"] = book["batch"]["id"].clone();
        self.ok("import_workbook_update", json!({ "input": changes }))
    }
    fn update_refused(&mut self, book: &Value, mut changes: Value) -> ApiError {
        changes["batchId"] = book["batch"]["id"].clone();
        self.refused("import_workbook_update", json!({ "input": changes }))
    }
    /// The mixed year with every label placed and its review opened.
    pub(super) fn opened(&mut self, year: &HouseholdYear) -> Value {
        let book = self.stage_workbook(year);
        self.update(&book, json!({ "labels": all_labels(), "isPrepared": true }))
    }
    pub(super) fn patch(&mut self, book: &Value, row: &Value, patch: Value) -> Value {
        let input = json!({ "batchId": book["batch"]["id"], "patch": patch,
            "rows": { "type": "ids", "ids": [row["id"]] } });
        self.ok("import_rows_update", json!({ "input": input }))
    }
    /// What an earlier workbook's import leaves.
    fn remember(&self, name: &str, part: &str, category: &str) {
        self.sql(&format!(
            "INSERT INTO import_profile
                 (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device)
                 VALUES ('w','Planilla del hogar','xlsx','workbook','{{}}','household',1,'a');
             INSERT INTO import_category_mapping
                 (id,profile_id,source_name_key,source_name,sheet_part,category_id,hlc,hlc_device)
                 VALUES ('m1','w','{name}','{name}','{part}','{category}',1,'a');"
        ));
    }
    /// The row of a review with this line.
    pub(super) fn line(&mut self, book: &Value, row: &Value) -> Value {
        let rows = self.rows(&book["batch"]);
        let found = rows.into_iter().find(|r| r["line"] == row["line"]);
        found.expect("the row is in the review")
    }
    /// One number of the database.
    pub(super) fn count(&self, sql: &str) -> usize {
        self.lines(&format!("SELECT CAST(({sql}) AS TEXT)"))[0]
            .parse()
            .unwrap()
    }
    pub(super) fn has_text(&self, wanted: &str) -> bool {
        let files = ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"].map(|f| self.dir.join(f));
        let mut contents = files.iter().filter_map(|f| std::fs::read(f).ok());
        contents.any(|bytes| {
            bytes
                .windows(wanted.len())
                .any(|part| part == wanted.as_bytes())
        })
    }
}

#[test]
fn workbook_ac19_detecting_a_workbook_says_its_year_and_its_open_review() {
    let mut env = Env::new("wb-19");
    let year = household_mixed(3);
    let path = env.write(FILE, &year.bytes);
    let detect = json!({ "input": { "path": path } });
    let seen = env.ok("import_detect", detect.clone());
    assert_eq!(
        json!([
            seen["kind"],
            seen["year"],
            seen["mapping"],
            seen["profiles"],
            seen["openBatchId"],
            seen["preview"]["rows"]
        ]),
        json!(["workbook", 2026, null, [], null, []])
    );
    let book = env.stage_workbook(&year);
    let seen = env.ok("import_detect", detect);
    assert_eq!(seen["openBatchId"], book["batch"]["id"]);
}

#[test]
fn workbook_ac20_a_review_keeps_every_row_label_and_month_and_records_nothing() {
    let mut env = Env::new("wb-20");
    let year = household_mixed(3);
    let (ledger, logged) = (env.ledger(), env.logged(0).len());
    let book = env.stage_workbook(&year);
    assert_eq!((env.ledger(), env.logged(0).len()), (ledger, logged));
    let batch = &book["batch"];
    assert_eq!(
        json!([
            batch["kind"],
            batch["status"],
            batch["year"],
            batch["isPrepared"]
        ]),
        json!(["workbook", "staged", 2026, false])
    );
    assert_eq!(array(&book["labels"]).len(), 5);
    assert_eq!(array(&book["months"]).len(), 12);
    let kept = env.lines(
        "SELECT txn_date || '|' || description || '|' || source_category || '|' || sheet_part || '|'
             || amount_minor || '|' || ifnull(json_extract(raw_json, '$.note'), '-')
         FROM import_row ORDER BY row_no",
    );
    let expected = year.rows.iter().map(|r| {
        let part = format!("{:?}", r.part).to_lowercase();
        let amount = match r.part {
            mrk_fixtures::Part::Income => r.amount_minor,
            _ => -r.amount_minor,
        };
        let note = r.note.as_deref().unwrap_or("-");
        let (name, month, day) = (r.label, r.month, r.day);
        format!("2026-{month:02}-{day:02}|{name}|{name}|{part}|{amount}|{note}")
    });
    assert_eq!(kept, expected.collect::<Vec<_>>());
    // May's total says one peso more than its rows.
    let months = array(&book["months"]);
    let disagree = months.iter().filter(|m| m["agrees"] == false);
    let disagree: Vec<&Value> = disagree.map(|m| &m["period"]).collect();
    assert_eq!(disagree, [&json!("2026-05")]);

    let opened = env.update(&book, json!({ "labels": all_labels(), "isPrepared": true }));
    let rows = env.rows(&opened["batch"]);
    let noted = year
        .rows
        .iter()
        .find(|r| r.note.is_some() && r.part != mrk_fixtures::Part::Savings);
    let noted = noted.unwrap();
    let date = format!("2026-{:02}-{:02}", noted.month, noted.day);
    let row = rows
        .iter()
        .find(|r| r["date"] == date && r["memo"] == json!(noted.note));
    let row = row.expect("the row with its note");
    assert_eq!(row["description"], noted.label);
    assert_eq!(row["accountId"], env.accounts["checking"]);
}

#[test]
fn workbook_ac21_a_month_with_something_recorded_starts_unticked() {
    let mut env = Env::new("wb-21");
    env.spend("savings", "2026-03-31", "Algo", 1_000);
    env.spend("checking", "2026-03-01", "Otra cosa", 2_000);
    env.spend("checking", "2025-04-01", "De otro año", 2_000);
    let book = env.stage_workbook(&household_mixed(3));
    for month in array(&book["months"]) {
        let is_march = month["period"] == "2026-03";
        assert_eq!(month["isIncluded"], !is_march, "{month}");
        assert_eq!(month["existingCount"], if is_march { 2 } else { 0 });
    }
    let ticked = json!({ "months": [{ "period": "2026-03", "isIncluded": true }] });
    let book = env.update(&book, ticked.clone());
    assert_eq!(
        find(&book["months"], "period", "2026-03")["isIncluded"],
        true
    );

    // A month without amounts can't be ticked.
    env.ok("import_discard", json!({ "id": book["batch"]["id"] }));
    let book = env.stage_workbook(&household_loose(3));
    let march = find(&book["months"], "period", "2026-03");
    assert_eq!(
        json!([march["isIncluded"], march["rowCount"]]),
        json!([false, 0])
    );
    let error = env.update_refused(&book, ticked);
    assert_eq!(field_of(&error), ["months.0.isIncluded"]);
}

#[test]
fn workbook_ac22_a_label_takes_what_is_remembered_or_a_category_of_its_name() {
    let mut env = Env::new("wb-22");
    let year = household_mixed(3);
    let named = env.ok(
        "category_create",
        json!({ "input": { "name": "feria  INVENTADA", "kind": "expense" } }),
    );
    env.remember("otros inventados", "income", &salary());
    let book = env.stage_workbook(&year);
    let state = |name: &str, part: &str| {
        let l = label_of(&book, name, part);
        json!([l["kind"], l["categoryId"], l["isMissing"]])
    };
    assert_eq!(
        state(MARKET, "expense"),
        json!(["expense", named["id"], false])
    );
    assert_eq!(state(OTHERS, "income"), json!(["income", salary(), false]));
    // The same name in another part is another label (DEC-511).
    assert_eq!(state(OTHERS, "expense"), json!(["expense", null, true]));
    assert_eq!(state(SALARY, "income"), json!(["income", null, true]));
    assert_eq!(state(FUND, "savings"), json!(["skip", null, false]));
    assert_eq!(book["missingCount"], 2);
    assert_eq!(book["labels"][0]["isMissing"], true);
    assert_eq!(book["labels"][1]["isMissing"], true);

    // Without a ticked month no label is needed.
    let months = array(&book["months"]);
    let months = months
        .iter()
        .map(|m| json!({ "period": m["period"], "isIncluded": false }));
    let book = env.update(&book, json!({ "months": months.collect::<Vec<_>>() }));
    assert_eq!(book["missingCount"], 0);
}

#[test]
fn workbook_ac23_changes_prepare_again_only_the_rows_they_touch() {
    let mut env = Env::new("wb-23");
    let year = household_mixed(3);
    let book = env.opened(&year);
    assert_eq!(book["batch"]["isPrepared"], true);
    let rows = env.rows(&book["batch"]);
    let of = |name: &str| {
        let found = rows.iter().filter(|r| r["fileDescription"] == name);
        found.cloned().collect::<Vec<_>>()
    };
    let (market, pay) = (of(MARKET), of(SALARY));
    // The user's own category and an omitted row.
    env.patch(&book, &market[0], json!({ "categoryId": pharmacy() }));
    env.patch(&book, &pay[0], json!({ "choice": { "type": "skip" } }));

    // Another category keeps the one that the user chose.
    let other = seed_id("expense.transport");
    let to_other = json!([label(MARKET, "expense", "expense", Some(other.clone()))]);
    let book = env.update(&book, json!({ "labels": to_other }));
    let now = |env: &mut Env, row: &Value| {
        let rows = env.rows(&book["batch"]);
        at(&rows, u32::try_from(row["line"].as_u64().unwrap()).unwrap()).clone()
    };
    assert_eq!(now(&mut env, &market[0])["categoryId"], pharmacy());
    assert_eq!(now(&mut env, &market[1])["categoryId"], other);
    assert_eq!(now(&mut env, &pay[0])["decision"], "skip");

    // Another account: its rows start again, the rest stay.
    let mut moved = label(MARKET, "expense", "expense", Some(other.clone()));
    moved["accountId"] = json!(env.accounts["savings"]);
    env.update(&book, json!({ "labels": [moved] }));
    let again = now(&mut env, &market[0]);
    assert_eq!(
        json!([again["categoryId"], again["accountId"]]),
        json!([other, env.accounts["savings"]])
    );
    assert_eq!(now(&mut env, &pay[0])["decision"], "skip");

    // Another type turns the amount.
    let turned = label(OTHERS, "expense", "income", Some(salary()));
    let before = of(OTHERS);
    let before = before.iter().find(|r| minor(&r["amount"]) < 0).unwrap();
    env.update(&book, json!({ "labels": [turned] }));
    assert_eq!(
        minor(&now(&mut env, before)["amount"]),
        -minor(&before["amount"])
    );

    // The default account: every row that follows it starts again.
    let account = env.account("other", json!({ "kind": "checking" }));
    env.update(&book, json!({ "accountId": account }));
    let again = now(&mut env, &pay[0]);
    assert_eq!(
        json!([again["accountId"], again["decision"]]),
        json!([account, "create"])
    );
}

#[test]
fn workbook_ac23_a_row_can_go_to_its_own_account() {
    let mut env = Env::new("wb-23b");
    let book = env.opened(&household_mixed(3));
    let rows = env.rows(&book["batch"]);
    let savings = env.accounts["savings"].clone();
    env.patch(&book, &rows[0], json!({ "accountId": savings }));
    let after = env.rows(&book["batch"]);
    assert_eq!(after[0]["accountId"], savings);
    assert_eq!(after[1]["accountId"], env.accounts["checking"]);
    // A transfer to the account it is in is refused, and to the one it left isn't.
    let patch = |row: &Value, account: &str| {
        json!({ "input": { "batchId": book["batch"]["id"],
            "rows": { "type": "ids", "ids": [row["id"]] },
            "patch": { "choice": { "type": "transfer", "accountId": account } } } })
    };
    let error = env.refused("import_rows_update", patch(&rows[0], &savings));
    assert_eq!(field_of(&error), ["choice.accountId"]);
    let checking = env.accounts["checking"].clone();
    env.ok("import_rows_update", patch(&rows[0], &checking));

    // Nor to an account that a workbook can't have.
    let dollars = json!({ "name": "dollars", "kind": "checking", "currency": "USD" });
    let dollars = env.ok("account_create", json!({ "input": dollars }));
    let old = env.account("old", json!({ "kind": "checking" }));
    env.ok("account_archive", json!({ "id": old }));
    for account in [&dollars["id"], &json!(old)] {
        let to = json!({ "input": { "batchId": book["batch"]["id"],
            "rows": { "type": "ids", "ids": [rows[1]["id"]] },
            "patch": { "accountId": account } } });
        let error = env.refused("import_rows_update", to);
        assert_eq!(field_of(&error), ["accountId"]);
    }
}

#[test]
fn workbook_ac23_a_row_that_leaves_or_moves_loses_what_was_chosen() {
    let mut env = Env::new("wb-23c");
    let year = household_mixed(3);
    let first = year.rows.iter().find(|r| r.label == MARKET && r.month == 1);
    let first = first.unwrap();
    let book = env.opened(&year);
    let day = format!("2026-01-{:02}", first.day);
    let entry = env.spend("checking", &day, MARKET, first.amount_minor);
    // The other side of a transfer, in a statement of the other account.
    let csv = format!(
        "Fecha;Detalle;Monto\n{:02}/01/2026;Abono inventado;{}\n",
        first.day, first.amount_minor
    );
    let statement = env.stage_csv("a.csv", "savings", &csv);
    let is_first = |r: &&Value| r["date"] == day.as_str() && r["fileDescription"] == MARKET;
    let rows = env.rows(&book["batch"]);
    let row = rows.iter().find(is_first).unwrap().clone();
    let side = env.rows(&statement)[0]["id"].clone();
    let savings = env.accounts["savings"].clone();
    let january = |is: bool| json!({ "months": [{ "period": "2026-01", "isIncluded": is }] });

    // Unticked, it lets the other side go, and it comes back as new.
    let pair = json!({ "type": "transfer", "accountId": savings, "rowId": side });
    let answer = env.patch(&book, &row, json!({ "choice": pair }));
    assert_eq!(answer["batch"]["hasChoices"], true);
    assert_eq!(env.rows(&statement)[0]["pairedRowId"], row["id"]);
    env.update(&book, january(false));
    let side = &env.rows(&statement)[0];
    assert_eq!(side["pairedRowId"], Value::Null, "{side}");
    assert_ne!(side["decision"], "transfer");
    env.ok("import_discard", json!({ "id": statement["id"] }));
    env.update(&book, january(true));
    let row = env.line(&book, &row);
    assert_ne!(row["decision"], "transfer");

    // Merged, it adds nothing to its account.
    let opening = |env: &mut Env| {
        let id = json!({ "id": book["batch"]["id"] });
        let page = env.ok("import_workbook_get", id);
        minor(&page["balances"][0]["openingAfter"])
    };
    let create = json!({ "choice": { "type": "create" } });
    env.patch(&book, &row, create);
    let before = opening(&mut env);
    let merge = json!({ "choice": { "type": "merge", "entryId": entry } });
    env.patch(&book, &row, merge);
    assert_eq!(opening(&mut env), before - first.amount_minor);

    // In another account it can't be merged with that one.
    env.patch(&book, &row, json!({ "accountId": savings }));
    let moved = env.line(&book, &row);
    assert_eq!(
        json!([moved["accountId"], moved["matchedEntryId"]]),
        json!([savings, null])
    );
    assert_ne!(moved["decision"], "merge");
    // Back in its label's, it follows the label again.
    let checking = env.accounts["checking"].clone();
    env.patch(&book, &row, json!({ "accountId": checking }));
    let own = "SELECT count(*) FROM import_row WHERE account_id IS NOT NULL";
    assert_eq!(env.count(own), 0);

    // With every row prepared again, nothing of the user's is left.
    let other = env.account("other", json!({ "kind": "checking" }));
    let kept = env.update(&book, january(true));
    assert_eq!(kept["batch"]["hasChoices"], true);
    let moved = env.update(&book, json!({ "accountId": other }));
    assert_eq!(moved["batch"]["hasChoices"], false);

    // Nor with every month left out: the rows that were never in it keep nothing.
    let row = env.rows(&book["batch"])[0].clone();
    let answer = env.patch(&book, &row, json!({ "accountId": savings }));
    assert_eq!(answer["batch"]["hasChoices"], true);
    let months = array(&book["months"]).into_iter();
    let months = months.map(|m| json!({ "period": m["period"], "isIncluded": false }));
    let none = env.update(&book, json!({ "months": months.collect::<Vec<_>>() }));
    assert_eq!(none["batch"]["hasChoices"], false);
}

#[test]
fn workbook_ac23_money_out_never_takes_a_category_of_income() {
    let mut env = Env::new("wb-23d");
    let book = env.stage_workbook(&household_mixed(3));
    // As a cell with a minus is read.
    env.sql(&format!(
        "UPDATE import_row SET amount_minor = -900, raw_json = json_set(raw_json, '$.minor', -900)
             WHERE row_no = (SELECT min(row_no) FROM import_row WHERE source_category = '{SALARY}')"
    ));
    let book = env.update(&book, json!({ "labels": all_labels(), "isPrepared": true }));
    let rows = env.rows(&book["batch"]);
    let pay = rows.iter().filter(|r| r["fileDescription"] == SALARY);
    let (out, usual): (Vec<&Value>, Vec<&Value>) = pay.partition(|r| minor(&r["amount"]) < 0);
    assert_eq!(out.len(), 1);
    assert_eq!(out[0]["categoryId"], Value::Null);
    assert!(usual.iter().all(|r| r["categoryId"] == salary()));
}

#[test]
fn workbook_ac24_a_target_archived_since_can_stay_but_not_be_picked() {
    let mut env = Env::new("wb-24b");
    let category = env.ok(
        "category_create",
        json!({ "input": { "name": "Prueba", "kind": "expense" } }),
    );
    let id = text(&category["id"]);
    let book = env.stage_workbook(&household_mixed(3));
    let mine = label(MARKET, "expense", "expense", Some(id.clone()));
    env.update(&book, json!({ "labels": [mine] }));
    env.ok(
        "category_archive",
        json!({ "input": { "id": id, "archived": true } }),
    );
    let mut same = label(MARKET, "expense", "expense", Some(id.clone()));
    same["accountId"] = json!(env.accounts["savings"]);
    let book = env.update(&book, json!({ "labels": [same] }));
    let market = label_of(&book, MARKET, "expense");
    assert_eq!(
        json!([market["categoryId"], market["isMissing"]]),
        json!([id, true])
    );
    let picked = label(OTHERS, "expense", "expense", Some(id));
    let error = env.update_refused(&book, json!({ "labels": [picked] }));
    assert_eq!(field_of(&error), ["labels.0.categoryId"]);
}

#[test]
fn workbook_ac22_a_label_of_an_account_not_shared_is_not_remembered() {
    let mut env = Env::new("wb-22b");
    let hidden = env.account(
        "hidden",
        json!({ "kind": "checking", "scope": "personal", "visibility": "private" }),
    );
    let book = env.stage_workbook(&household_mixed(3));
    let is_remembered = |book: &Value| {
        let market = label_of(book, MARKET, "expense")["isRemembered"].clone();
        json!([market, label_of(book, SALARY, "income")["isRemembered"]])
    };
    assert_eq!(is_remembered(&book), json!([true, true]));
    assert_eq!(label_of(&book, FUND, "savings")["isRemembered"], false);
    let mut market = label(MARKET, "expense", "expense", Some(food()));
    market["accountId"] = json!(hidden);
    let book = env.update(&book, json!({ "labels": [market] }));
    assert_eq!(is_remembered(&book), json!([false, true]));
}

#[test]
fn workbook_ac24_the_review_has_only_what_is_imported_once_opened() {
    let mut env = Env::new("wb-24");
    let year = household_mixed(3);
    let first = year.rows.iter().find(|r| r.label == MARKET && r.month == 1);
    let first = first.unwrap();
    let book = env.stage_workbook(&year);
    assert_eq!(env.rows(&book["batch"]).len(), 0);
    let error = env.update_refused(&book, json!({ "isPrepared": true }));
    assert_eq!(field_of(&error), ["isPrepared"]);

    // Recorded in January, which stays ticked: matched only when it shows.
    let day = format!("2026-01-{:02}", first.day);
    env.spend("checking", &day, MARKET, first.amount_minor);
    let book = env.update(
        &book,
        json!({ "labels": all_labels(), "isPrepared": true,
            "months": [{ "period": "2026-02", "isIncluded": false }] }),
    );
    let rows = env.rows(&book["batch"]);
    let expected = year.rows.iter().filter(|r| r.label != FUND && r.month != 2);
    assert_eq!(rows.len(), expected.count());
    let found = rows
        .iter()
        .find(|r| r["date"] == day && r["fileDescription"] == MARKET)
        .unwrap();
    assert!(!array(&found["candidates"]).is_empty(), "{found}");

    // A label without a target closes it, and so does archiving the target.
    let open = json!([label(MARKET, "expense", "expense", None)]);
    let book = env.update(&book, json!({ "labels": open }));
    assert_eq!(
        json!([book["batch"]["isPrepared"], book["missingCount"]]),
        json!([false, 1])
    );
    assert_eq!(env.rows(&book["batch"]).len(), 0);
    let mut aside = label(MARKET, "expense", "expense", Some(food()));
    aside["accountId"] = json!(env.account("aside", json!({ "kind": "checking" })));
    let book = env.update(&book, json!({ "labels": [aside], "isPrepared": true }));
    assert_eq!(book["batch"]["isPrepared"], true);
    env.ok(
        "account_archive",
        json!({ "id": env.accounts["aside"].clone() }),
    );
    let book = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    assert_eq!(
        json!([book["batch"]["isPrepared"], book["missingCount"]]),
        json!([false, 1])
    );
}

#[test]
fn workbook_ac25_the_balances_follow_every_change_and_today_stays() {
    let mut env = Env::new("wb-25");
    let year = household_mixed(3);
    let wallet = env.account(
        "wallet",
        json!({ "kind": "checking",
            "openingBalance": { "amount": clp(500_000), "date": "2026-06-15" } }),
    );
    let book = env.stage_workbook(&year);
    let book = env.update(&book, json!({ "labels": all_labels() }));
    let checking = env.accounts["checking"].clone();
    let first = |is_wanted: &dyn Fn(&mrk_fixtures::HouseholdRow) -> bool| {
        let days = year.rows.iter().filter(|r| is_wanted(r));
        let (month, day) = days.map(|r| (r.month, r.day)).min().unwrap();
        format!("2026-{month:02}-{day:02}")
    };
    let all = net(&year, |_| true);
    let only = &book["balances"][0];
    assert_eq!(array(&book["balances"]).len(), 1);
    assert_eq!(
        json!([
            only["accountId"],
            only["openingBefore"],
            only["openingBeforeDate"],
            minor(&only["openingAfter"]),
            only["openingAfterDate"],
            minor(&only["today"])
        ]),
        json!([checking, null, null, -all, first(&|r| r.label != FUND), 0])
    );

    // A label of its own account, and a month less.
    let mut market = label(MARKET, "expense", "expense", Some(food()));
    market["accountId"] = json!(wallet);
    let book = env.update(
        &book,
        json!({ "labels": [market],
            "months": [{ "period": "2026-01", "isIncluded": false }] }),
    );
    let of_market = |r: &mrk_fixtures::HouseholdRow| r.label == MARKET && r.month != 1;
    let of_wallet = find(&book["balances"], "accountId", &wallet);
    assert_eq!(
        json!([
            minor(&of_wallet["openingBefore"]),
            of_wallet["openingBeforeDate"],
            minor(&of_wallet["openingAfter"]),
            of_wallet["openingAfterDate"],
            minor(&of_wallet["today"])
        ]),
        json!([
            500_000,
            "2026-06-15",
            500_000 - net(&year, of_market),
            first(&of_market),
            500_000
        ])
    );
    let rest = net(&year, |r| r.label != MARKET && r.month != 1);
    let of_checking = find(&book["balances"], "accountId", &checking);
    assert_eq!(minor(&of_checking["openingAfter"]), -rest);

    // An omitted row doesn't count.
    let book = env.update(&book, json!({ "isPrepared": true }));
    let rows = env.rows(&book["batch"]);
    let row = rows.iter().find(|r| r["accountId"] == checking).unwrap();
    env.patch(&book, row, json!({ "choice": { "type": "skip" } }));
    let book = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    let of_checking = find(&book["balances"], "accountId", &checking);
    assert_eq!(
        minor(&of_checking["openingAfter"]),
        -(rest - minor(&row["amount"]))
    );
}

#[test]
fn workbook_ac27_what_a_workbook_can_not_take_is_refused() {
    let mut env = Env::new("wb-27");
    let year = household_mixed(3);
    let input = env.workbook_input(&year);
    let old = env.account("old", json!({ "kind": "checking" }));
    env.ok("account_archive", json!({ "id": old }));
    let input_usd = json!({ "name": "dollars", "kind": "checking", "currency": "USD" });
    let dollars = text(&env.ok("account_create", json!({ "input": input_usd }))["id"]);
    let mine = env.account("mine", json!({ "kind": "checking", "scope": "personal" }));
    let me = env.lines("SELECT id FROM member")[0].clone();
    let split = json!({ "type": "expense", "accountId": mine,
        "categoryId": food(), "amount": clp(1_000), "date": "2025-01-01", "description": "x",
        "split": { "mode": "equal", "parts": [{ "memberId": me }, { "newParticipantName": "Ana" }] } });
    env.ok("tx_create", json!({ "input": split }));
    let owed = env.lines("SELECT id FROM account WHERE system_role = 'receivable'");
    assert_eq!(owed.len(), 1);

    let with = |changes: Value| {
        let mut input = input.clone();
        for (key, value) in changes.as_object().unwrap() {
            input[key] = value.clone();
        }
        json!({ "input": input })
    };
    for id in [&old, &dollars].into_iter().chain(&owed) {
        let error = env.refused("import_workbook_stage", with(json!({ "accountId": id })));
        assert_eq!(field_of(&error), ["accountId"]);
    }
    let error = env.refused("import_workbook_stage", with(json!({ "year": 1800 })));
    assert_eq!(field_of(&error), ["year"]);
    let statement = env.stage_csv(
        "a.csv",
        "checking",
        "Fecha;Detalle;Monto\n01/02/2026;a;-1\n",
    );
    let replaces = with(json!({ "replacesBatchId": statement["id"] }));
    let error = env.refused("import_workbook_stage", replaces);
    assert_eq!(field_of(&error), ["replacesBatchId"]);
    let path = env.write("template.xlsx", &household_template(3).bytes);
    let error = env.refused("import_workbook_headings", heading_input(&path, &json!([])));
    assert_eq!(field_of(&error), ["year"]);

    let book = env.ok("import_workbook_stage", with(json!({})));
    let wrong = |category: String| json!({ "labels": [label(MARKET, "expense", "expense", Some(category))] });
    let goes_to = |id: &str| {
        let mut to = label(MARKET, "expense", "expense", Some(food()));
        to["accountId"] = json!(id);
        json!({ "labels": [to] })
    };
    let unknown = label("Nada", "expense", "expense", None);
    let part = label(MARKET, "income", "income", None);
    let month = json!({ "months": [{ "period": "2025-01", "isIncluded": false }] });
    for (changes, field) in [
        (wrong(salary()), "labels.0.categoryId"),
        (wrong(NOBODY.into()), "labels.0.categoryId"),
        (goes_to(&old), "labels.0.accountId"),
        (goes_to(&dollars), "labels.0.accountId"),
        (json!({ "labels": [unknown] }), "labels.0.name"),
        (json!({ "labels": [part] }), "labels.0.name"),
        (json!({ "accountId": old }), "accountId"),
        (json!({ "accountId": dollars }), "accountId"),
        (month, "months.0.period"),
    ] {
        let error = env.update_refused(&book, changes);
        assert_eq!(field_of(&error), [field]);
    }
    for id in &owed {
        let error = env.update_refused(&book, goes_to(id));
        assert_eq!(field_of(&error), ["labels.0.accountId"]);
    }
    let set = json!({ "input": { "batchId": book["batch"]["id"],
        "accountId": env.accounts["savings"] } });
    env.refused("import_account_set", set);

    // The accounts it uses can't become something else.
    let mut market = label(MARKET, "expense", "expense", Some(food()));
    market["accountId"] = json!(env.accounts["savings"]);
    env.update(&book, json!({ "labels": [market] }));
    for name in ["checking", "savings"] {
        for (kind, currency) in [("cash", "CLP"), (name, "USD")] {
            let input = json!({ "name": name, "kind": kind, "currency": currency });
            let args = json!({ "id": env.accounts[name], "input": input });
            env.refused("account_update", args);
        }
    }
}

#[test]
fn workbook_ac28_a_review_that_goes_leaves_no_text() {
    let mut env = Env::new("wb-28");
    let year = household_mixed(3);
    let book = env.stage_workbook(&year);
    assert!(env.has_text(MARKET) && env.has_text("Compra ficticia"));
    // Replaced by the same file: one review, with nothing of the old one.
    let mut input = env.workbook_input(&year);
    input["replacesBatchId"] = book["batch"]["id"].clone();
    let again = env.ok("import_workbook_stage", json!({ "input": input }));
    assert_ne!(again["batch"]["id"], book["batch"]["id"]);
    assert_eq!(env.list().len(), 1);
    assert_eq!(
        env.count("SELECT count(*) FROM import_row"),
        year.rows.len()
    );
    env.ok("import_discard", json!({ "id": again["batch"]["id"] }));
    for gone in [MARKET, FUND, "Compra ficticia"] {
        assert!(!env.has_text(gone), "{gone}");
    }
    for table in ["import_row", "import_label", "import_month"] {
        assert_eq!(env.count(&format!("SELECT count(*) FROM {table}")), 0);
    }
}

#[test]
fn workbook_ac49_the_headings_are_listed_and_nothing_is_kept() {
    let mut env = Env::new("wb-49");
    let year = household_year(3);
    let path = env.write(FILE, &year.bytes);
    let before = env.contents();
    let list = env.ok("import_workbook_headings", heading_input(&path, &json!([])));
    let names: Vec<String> = array(&list["headings"])
        .iter()
        .map(|h| text(&h["name"]))
        .collect();
    let mut expected: Vec<&str> = Vec::new();
    for row in &year.rows {
        if !expected.contains(&row.heading) {
            expected.push(row.heading);
        }
    }
    assert_eq!(names, expected);
    for h in array(&list["headings"]) {
        let rows = year.rows.iter().filter(|r| h["name"] == r.heading);
        assert_eq!(h["amountCount"], rows.clone().count(), "{h}");
        let total: i64 = rows.map(|r| r.amount_minor).sum();
        assert_eq!(minor(&h["total"]), total, "{h}");
    }
    let fixed = find(&list["headings"], "name", "GASTOS FIJOS");
    assert_eq!(fixed["proposed"], "expense");
    // Its savings have no amounts this year.
    find(&list["unused"], "name", "AHORRO E INVERSIONES");

    // What is under one that is said to be none goes to the heading before.
    let of = |list: &Value, name: &str| {
        let heading = find(&list["headings"], "name", name);
        heading["amountCount"].as_u64().unwrap()
    };
    let food = find(&list["headings"], "name", "COMIDA");
    let answers = json!([{ "key": food["key"], "answer": "not_heading" }]);
    let more = env.ok("import_workbook_headings", heading_input(&path, &answers));
    assert_eq!(more["fingerprint"], list["fingerprint"]);
    assert_eq!(
        of(&more, "GASTOS VARIABLES"),
        of(&list, "GASTOS VARIABLES") + of(&list, "COMIDA")
    );

    // Refusals say nothing of the file, and nothing is ever kept.
    let twice = json!([{ "key": "SECRETO", "answer": null }, { "key": "SECRETO", "answer": null }]);
    let error = env.refused("import_workbook_headings", heading_input(&path, &twice));
    assert!(!format!("{error:?}").contains("SECRETO"));
    let csv = env.write("a.csv", b"Fecha;Detalle;Monto\n01/02/2026;SECRETO;-1\n");
    let error = env.refused("import_workbook_headings", heading_input(&csv, &json!([])));
    assert_eq!(field_of(&error), ["file"]);
    assert!(!format!("{error:?}").contains("SECRETO"));
    assert_eq!(env.contents(), before);
}

#[test]
fn workbook_ac50_preparing_needs_an_answer_for_each_heading_of_this_file() {
    let mut env = Env::new("wb-50");
    let year = household_mixed(3);
    let book = env.stage_workbook(&year);
    let mut input = env.workbook_input(&year);
    input["replacesBatchId"] = book["batch"]["id"].clone();
    let mut missing = input.clone();
    missing["answers"].as_array_mut().unwrap().pop();
    let mut empty = input.clone();
    empty["answers"][0]["answer"] = Value::Null;
    let mut extra = input.clone();
    let more = json!({ "key": "NO ESTÁ", "answer": "expense" });
    extra["answers"].as_array_mut().unwrap().push(more);
    let mut other = input.clone();
    other["fingerprint"] = json!("00");
    for (input, field, reason) in [
        (missing, "headings", "errors.import.headingsMissing"),
        (empty, "headings", "errors.import.headingsMissing"),
        (extra, "file", "errors.import.headingsChanged"),
        (other, "file", "errors.import.headingsChanged"),
    ] {
        let error = env.refused("import_workbook_stage", json!({ "input": input }));
        assert_eq!(error.fields.unwrap()[field], reason);
    }
    env.ok("import_workbook_stage", json!({ "input": input }));
}

#[test]
fn workbook_ac51_a_label_that_asks_waits_for_its_type() {
    let mut env = Env::new("wb-51");
    // What another year said of a name that asks doesn't answer for this one.
    env.remember("saldo", "income", &salary());
    let mut input = env.workbook_input(&household_loose(3));
    for answer in input["answers"].as_array_mut().unwrap() {
        if answer["answer"] == "expense" {
            answer["answer"] = json!("depends_on_row");
        }
    }
    let book = env.ok("import_workbook_stage", json!({ "input": input }));
    let asks = |book: &Value| {
        let labels = array(&book["labels"]).into_iter();
        let labels = labels.filter(|l| l["kind"].is_null());
        labels.collect::<Vec<_>>()
    };
    let waiting = asks(&book);
    assert!(!waiting.is_empty());
    let seen: BTreeSet<String> = waiting
        .iter()
        .map(|l| format!("{} {} {}", l["name"], l["part"], l["isMissing"]))
        .collect();
    let expected = [
        r#""Cosas inventadas" null true"#,
        r#""Feria inventada" null true"#,
        r#""Saldo" "income" true"#,
    ];
    assert_eq!(seen, expected.map(str::to_owned).into());
    assert_eq!(book["sumsLeftOutCount"], 12);
    let last = waiting.iter().find(|l| l["part"].is_null()).unwrap();
    // It still waits after the app is closed and opened.
    let id = book["batch"]["id"].clone();
    env.app = App::open(&env.dir.join("mrkrabs.sqlite")).unwrap();
    let book = env.ok("import_workbook_get", json!({ "id": id }));
    assert_eq!(asks(&book), waiting);
    let missing = |book: &Value| {
        let labels = array(&book["labels"]).into_iter();
        labels
            .filter(|l| l["isMissing"] == true)
            .collect::<Vec<_>>()
    };
    assert_eq!(book["missingCount"], missing(&book).len());

    // Everything but one of them: it is still closed.
    let place = |l: &Value| {
        let is_income = l["part"] == "income";
        let (kind, id) = match is_income {
            true => ("income", salary()),
            false => ("expense", food()),
        };
        json!({ "name": l["name"], "part": l["part"], "kind": kind, "categoryId": id })
    };
    let labels: Vec<Value> = missing(&book)
        .iter()
        .filter(|l| l["name"] != last["name"])
        .map(place)
        .collect();
    let book = env.update(&book, json!({ "labels": labels }));
    assert_eq!(
        json!([book["missingCount"], book["batch"]["canCommit"]]),
        json!([1, false])
    );
    env.update_refused(&book, json!({ "isPrepared": true }));
    let placed = place(last);
    let book = env.update(&book, json!({ "labels": [placed], "isPrepared": true }));
    assert_eq!(
        json!([book["missingCount"], book["batch"]["isPrepared"]]),
        json!([0, true])
    );
    let names: BTreeSet<String> = env
        .rows(&book["batch"])
        .iter()
        .filter(|r| minor(&r["amount"]) < 0)
        .map(|r| text(&r["fileDescription"]))
        .collect();
    assert!(names.contains(&text(&last["name"])));
}

/// The headings are read, and a workbook is prepared, under the same control as a statement.
#[test]
fn workbook_ac49_reading_a_workbook_can_be_cancelled() {
    let mut env = Env::new("wb-49b");
    let year = household_mixed(3);
    let input = json!({ "input": env.workbook_input(&year) });
    let headings = heading_input(&text(&input["input"]["path"]), &json!([]));
    let control = env.app.import_control();
    let steps = [
        ("import_workbook_headings", "reading", headings),
        ("import_workbook_stage", "reading", input.clone()),
        ("import_workbook_stage", "matching", input.clone()),
        ("import_workbook_stage", "preparing", input.clone()),
    ];
    for (command, step, args) in steps {
        let reached = Arc::new(Mutex::new(false));
        let (stop, seen) = (control.clone(), Arc::clone(&reached));
        control.on_progress(move |p| {
            if p.is_some_and(|p| json!(p.step) == step && p.cancellable) {
                *seen.lock().unwrap() = stop.cancel();
            }
        });
        let error = env.refused(command, args);
        assert_eq!(error.code, ErrorCode::ImportCancelled, "{command} {step}");
        assert!(
            *reached.lock().unwrap(),
            "{command}: {step} was never reached"
        );
        assert!(control.progress().is_none());
    }
    // The list ends by refusing a cancel, so that one that was accepted always stops it.
    let last = Arc::new(Mutex::new(true));
    let seen = Arc::clone(&last);
    control.on_progress(move |p| {
        if let Some(p) = p {
            *seen.lock().unwrap() = p.cancellable;
        }
    });
    let headings = heading_input(&text(&input["input"]["path"]), &json!([]));
    env.ok("import_workbook_headings", headings);
    assert!(!*last.lock().unwrap());
    control.on_progress(|_| ());
    env.ok("import_workbook_stage", input);
}

/// A preparation that ends badly leaves nothing of the file, not even in the log. Both kinds of file
/// are saved by the same code; only a long one is written to the log before it ends.
#[test]
fn workbook_ac28_a_preparation_that_fails_leaves_no_text() {
    let mut env = Env::new("wb-28b");
    let file = sized::csv_of_movements(7, 20_000);
    let input = env.stage_input("a.csv", "checking", &file.bytes, month_mapping(CHECKING));
    let control = env.app.import_control();
    let stop = control.clone();
    control.on_progress(move |p| {
        if p.is_some_and(|p| json!(p.step) == "preparing" && p.done > 0) {
            stop.cancel();
        }
    });
    let error = env.refused("import_stage", json!({ "input": input }));
    assert_eq!(error.code, ErrorCode::ImportCancelled);
    let content = String::from_utf8_lossy(&file.bytes).into_owned();
    let cells = content.lines().skip(content.lines().count() / 2);
    let words = cells.take(5).flat_map(|line| line.split([';', ' ']));
    let words = words.filter(|w| w.len() > 5 && w.chars().all(|c| c.is_ascii_alphabetic()));
    let words: BTreeSet<&str> = words.collect();
    assert!(!words.is_empty());
    for gone in words {
        assert!(!env.has_text(gone), "{gone}");
    }
}

#[test]
fn workbook_ac25_an_account_in_use_keeps_its_balance_of_today() {
    let mut env = Env::new("wb-25b");
    let year = household_mixed(3);
    let wallet = env.account(
        "wallet",
        json!({ "kind": "checking",
            "openingBalance": { "amount": clp(500_000), "date": "2025-01-01" } }),
    );
    env.spend("wallet", "2025-02-01", "Otra cosa", 20_000);
    let book = env.opened(&year);
    let rows = env.rows(&book["batch"]);
    // One row moved there by hand, which its label doesn't say.
    let moved = rows
        .iter()
        .find(|r| r["fileDescription"] == MARKET)
        .unwrap();
    env.patch(&book, moved, json!({ "accountId": wallet }));
    let id = json!({ "id": book["batch"]["id"] });
    let book = env.ok("import_workbook_get", id);
    let of = |account: &str| {
        let b = find(&book["balances"], "accountId", account);
        json!([
            minor(&b["openingAfter"]),
            b["openingAfterDate"],
            minor(&b["today"])
        ])
    };
    let amount = minor(&moved["amount"]);
    assert!(amount < 0);
    assert_eq!(
        of(&wallet),
        json!([500_000 - amount, "2025-01-01", 480_000])
    );
    let checking = env.accounts["checking"].clone();
    assert_eq!(of(&checking)[0], json!(-(net(&year, |_| true) - amount)));
}

#[test]
fn workbook_ac20_a_row_without_a_date_waits_and_moves_no_balance() {
    let mut env = Env::new("wb-20b");
    let year = household_mixed(3);
    let book = env.stage_workbook(&year);
    // As a number under a day that its month doesn't have.
    let issue = json!([{ "code": "date_unreadable", "field": "date", "cell": "31",
        "isCharge": null, "isCorrected": false }]);
    env.sql(&format!(
        "UPDATE import_row SET txn_date = NULL, issues_json = '{issue}'
             WHERE row_no = (SELECT min(row_no) FROM import_row WHERE source_category = '{MARKET}')"
    ));
    let book = env.update(&book, json!({ "labels": all_labels(), "isPrepared": true }));
    let rows = env.rows(&book["batch"]);
    let undated: Vec<&Value> = rows.iter().filter(|r| r["date"].is_null()).collect();
    assert_eq!(undated.len(), 1);
    assert_eq!(undated[0]["decision"], "pending");
    assert_eq!(book["batch"]["canCommit"], false);
    let after = minor(&book["balances"][0]["openingAfter"]);
    assert_eq!(after, minor(&undated[0]["amount"]) - net(&year, |_| true));
    // Also once the user gives it a day of a month that is left out: it is still matched.
    let february = json!({ "months": [{ "period": "2026-02", "isIncluded": false }] });
    env.update(&book, february);
    env.spend(
        "checking",
        "2026-02-10",
        MARKET,
        -minor(&undated[0]["amount"]),
    );
    env.patch(&book, undated[0], json!({ "date": "2026-02-10" }));
    let dated = env.line(&book, undated[0]);
    assert!(!array(&dated["candidates"]).is_empty(), "{dated}");
    // It is of its sheet's month all the same.
    let january = json!({ "months": [{ "period": "2026-01", "isIncluded": false }] });
    let book = env.update(&book, january);
    let rows = env.rows(&book["batch"]);
    assert!(rows.iter().all(|r| !r["date"].is_null()));
}

#[test]
fn workbook_ac22_a_label_only_in_a_month_left_out_is_not_needed() {
    let mut env = Env::new("wb-22c");
    let book = env.stage_workbook(&household_mixed(3));
    env.sql(&format!(
        "DELETE FROM import_row WHERE source_category = '{MARKET}'
             AND json_extract(raw_json, '$.month') <> '2026-02'"
    ));
    let id = json!({ "id": book["batch"]["id"] });
    let missing = |book: &Value| label_of(book, MARKET, "expense")["isMissing"].clone();
    assert_eq!(missing(&env.ok("import_workbook_get", id)), true);
    let february = json!({ "months": [{ "period": "2026-02", "isIncluded": false }] });
    let book = env.update(&book, february);
    assert_eq!(missing(&book), false);
    let mut others = all_labels();
    others
        .as_array_mut()
        .unwrap()
        .retain(|l| l["name"] != MARKET);
    let book = env.update(&book, json!({ "labels": others, "isPrepared": true }));
    assert_eq!(book["batch"]["isPrepared"], true);
    // Back with its month, it closes the review.
    let february = json!({ "months": [{ "period": "2026-02", "isIncluded": true }] });
    let book = env.update(&book, february);
    assert_eq!(
        json!([book["batch"]["isPrepared"], book["missingCount"]]),
        json!([false, 1])
    );
}

#[test]
fn workbook_ac23_another_default_account_leaves_the_labels_that_have_their_own() {
    let mut env = Env::new("wb-23e");
    let book = env.opened(&household_mixed(3));
    let mut market = label(MARKET, "expense", "expense", Some(food()));
    market["accountId"] = json!(env.accounts["savings"]);
    let book = env.update(&book, json!({ "labels": [market] }));
    let rows = env.rows(&book["batch"]);
    let of = |name: &str| rows.iter().find(|r| r["fileDescription"] == name).unwrap();
    let (kept, follows) = (of(MARKET), of(SALARY));
    for row in [kept, follows] {
        env.patch(&book, row, json!({ "choice": { "type": "skip" } }));
    }
    let other = env.account("other", json!({ "kind": "checking" }));
    let book = env.update(&book, json!({ "accountId": other }));
    let (kept, follows) = (env.line(&book, kept), env.line(&book, follows));
    assert_eq!(
        json!([
            kept["accountId"],
            kept["decision"],
            follows["accountId"],
            follows["decision"]
        ]),
        json!([env.accounts["savings"], "skip", other, "create"])
    );
}

#[test]
fn workbook_ac20_the_page_says_what_each_month_and_label_has() {
    let mut env = Env::new("wb-20c");
    let year = household_mixed(3);
    let book = env.stage_workbook(&year);
    let sum = |month: i8| {
        let rows = year.rows.iter().filter(|r| r.month == month);
        let signed = rows.map(|r| match r.part {
            mrk_fixtures::Part::Income => r.amount_minor,
            _ => -r.amount_minor,
        });
        signed.sum::<i64>()
    };
    for (number, month) in (1i8..).zip(array(&book["months"])) {
        let rows = year.rows.iter().filter(|r| r.month == number).count();
        assert_eq!(month["period"], format!("2026-{number:02}"));
        assert_eq!(month["rowCount"], rows);
        assert_eq!(minor(&month["rowsTotal"]), sum(number));
        // May's says one peso more than its rows, all of the sign of its first row.
        let more = (minor(&month["sheetTotal"]) - sum(number)).abs();
        assert_eq!(more, i64::from(number == 5), "{month}");
    }
    for l in array(&book["labels"]) {
        let rows = year.rows.iter().filter(|r| {
            l["name"] == r.label && l["part"] == format!("{:?}", r.part).to_lowercase()
        });
        assert_eq!(l["rowCount"], rows.count(), "{l}");
    }
}

#[test]
fn workbook_ac24_a_category_deleted_closes_the_review_that_uses_it() {
    let mut env = Env::new("wb-24c");
    let input = json!({ "input": { "name": "Prueba", "kind": "expense" } });
    let id = text(&env.ok("category_create", input)["id"]);
    let book = env.opened(&household_mixed(3));
    let mine = label(MARKET, "expense", "expense", Some(id.clone()));
    let book = env.update(&book, json!({ "labels": [mine] }));
    assert_eq!(book["batch"]["isPrepared"], true);
    // While a row has it, it can't be deleted alone.
    let delete = json!({ "input": { "id": id } });
    env.refused("category_delete", delete.clone());
    for row in env.rows(&book["batch"]) {
        if row["categoryId"] == id {
            env.patch(&book, &row, json!({ "categoryId": food() }));
        }
    }
    env.ok("category_delete", delete);
    let listed = env.list();
    let listed = listed.iter().find(|b| b["id"] == book["batch"]["id"]);
    assert_eq!(listed.unwrap()["isPrepared"], false);
}

#[test]
fn workbook_ac27_an_update_says_each_thing_once() {
    let mut env = Env::new("wb-27b");
    let book = env.stage_workbook(&household_mixed(3));
    let market = |id: String| label(MARKET, "expense", "expense", Some(id));
    let month = |is: bool| json!({ "period": "2026-01", "isIncluded": is });
    for (changes, field) in [
        (
            json!({ "labels": [market(food()), market(pharmacy())] }),
            "labels.1.name",
        ),
        (
            json!({ "months": [month(true), month(false)] }),
            "months.1.period",
        ),
    ] {
        let error = env.update_refused(&book, changes);
        assert_eq!(field_of(&error), [field]);
    }
}

#[test]
fn workbook_ac24_a_review_with_nothing_to_import_cannot_be_recorded() {
    let mut env = Env::new("wb-24d");
    let book = env.stage_workbook(&household_mixed(3));
    let months = array(&book["months"]).into_iter();
    let months = months.map(|m| json!({ "period": m["period"], "isIncluded": false }));
    let months = months.collect::<Vec<_>>();
    let book = env.update(&book, json!({ "months": months, "isPrepared": true }));
    assert_eq!(
        json!([
            book["missingCount"],
            book["batch"]["counts"]["all"],
            book["batch"]["canCommit"]
        ]),
        json!([0, 0, false])
    );
}

#[test]
fn workbook_ac24_a_rule_made_from_the_review_changes_only_what_it_shows() {
    let mut env = Env::new("wb-24e");
    let year = household_mixed(3);
    let book = env.opened(&year);
    let january = json!({ "months": [{ "period": "2026-01", "isIncluded": false }] });
    let book = env.update(&book, january);
    let input = json!({ "name": "Feria", "isEnabled": true, "scope": "household",
        "reviewId": book["batch"]["id"],
        "conditions": [{ "type": "description", "op": "contains", "text": MARKET }],
        "actions": [{ "type": "memo", "text": "De la regla" }] });
    let saved = env.ok("rule_save", json!({ "input": input.clone() }));
    let shown = year
        .rows
        .iter()
        .filter(|r| r.label == MARKET && r.month != 1);
    let shown = shown.filter(|r| r.note.is_none()).count();
    assert!(shown > 0);
    assert_eq!(saved["reviewRowsChanged"], shown);
    let kept = "SELECT count(*) FROM import_row WHERE memo = 'De la regla'";
    assert_eq!(env.count(kept), shown);
    // The rest takes it when it comes in.
    let january = json!({ "months": [{ "period": "2026-01", "isIncluded": true }] });
    env.update(&book, january);
    let all = year.rows.iter().filter(|r| r.label == MARKET);
    let all = all.filter(|r| r.note.is_none()).count();
    assert!(all > shown);
    assert_eq!(env.count(kept), all);

    // A closed review takes one too, since opening it again prepares no row.
    let mut closed = input;
    closed["name"] = json!("Sueldo");
    closed["conditions"][0]["text"] = json!(SALARY);
    closed["actions"][0]["text"] = json!("De la otra");
    env.update(&book, json!({ "isPrepared": false }));
    env.ok("rule_save", json!({ "input": closed }));
    env.update(&book, json!({ "isPrepared": true }));
    let paid = year.rows.iter().filter(|r| r.label == SALARY);
    let paid = paid.filter(|r| r.note.is_none()).count();
    assert!(paid > 0);
    assert_eq!(
        env.count("SELECT count(*) FROM import_row WHERE memo = 'De la otra'"),
        paid
    );
}

#[test]
fn workbook_ac19_a_statement_of_the_same_file_is_not_its_open_review() {
    let mut env = Env::new("wb-19b");
    let year = household_mixed(3);
    let book = env.stage_workbook(&year);
    let hash = env.lines("SELECT file_sha256 FROM import_batch")[0].clone();
    env.ok("import_discard", json!({ "id": book["batch"]["id"] }));
    let csv = "Fecha;Detalle;Monto\n01/02/2026;a;-1\n";
    env.stage_csv("a.csv", "checking", csv);
    env.sql(&format!("UPDATE import_batch SET file_sha256 = '{hash}'"));
    let path = env.write(FILE, &year.bytes);
    let seen = env.ok("import_detect", json!({ "input": { "path": path } }));
    assert_eq!(seen["openBatchId"], Value::Null);
}

/// Criterion 41, for what PR 2 adds: every month ticked, and transactions recorded on every day.
/// A debug time says nothing.
#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn workbook_ac41_a_workbook_is_prepared_and_read_within_its_budget() {
    let mut env = Env::new("wb-41");
    env.record_many();
    let mut slow = Vec::new();
    for (labels, most) in [(2, 1_000), (54, 10_000)] {
        let year = household_full(3, labels);
        let rows = year.rows.len();
        let input = json!({ "input": env.workbook_input(&year) });
        let mut time = |command: &str, args: Value, most: u128| {
            timed(&mut env, &mut slow, rows, (command, args), most)
        };
        // From the file to its rows in the review: both steps in one limit.
        let start = std::time::Instant::now();
        let book = time("import_workbook_stage", input, most);
        let id = &book["batch"]["id"];
        let months = array(&book["months"]).into_iter();
        let months = months.map(|m| json!({ "period": m["period"], "isIncluded": true }));
        let placed = array(&book["labels"]).into_iter().map(|l| {
            let name = text(&l["name"]);
            label(&name, "expense", "expense", Some(food()))
        });
        let (months, placed): (Vec<Value>, Vec<Value>) = (months.collect(), placed.collect());
        let open = json!({ "input": { "batchId": id, "months": months, "labels": placed,
            "isPrepared": true } });
        let book = time("import_workbook_update", open, most);
        let took = start.elapsed().as_millis();
        println!("prepared, {rows} rows: {took} ms");
        assert!(took < most, "prepared, {rows} rows: {took} ms");
        assert_eq!(book["batch"]["counts"]["all"], rows);
        let seen = array(&time("import_workbook_get", json!({ "id": id }), 1_000)["balances"]);
        assert_eq!(seen.len(), 1);
        let one = label("Gasto inventado 1", "expense", "expense", Some(pharmacy()));
        let one = json!({ "input": { "batchId": id, "labels": [one] } });
        // With every row on screen, the label's change waits for them (X-1502).
        let whole = json!({ "query": { "batchId": id, "filter": "all", "limit": 20_000 } });
        let start = std::time::Instant::now();
        time("import_workbook_update", one, most);
        let read = time("import_rows", whole, 1_000);
        let took = start.elapsed().as_millis();
        println!("changed and read, {rows} rows: {took} ms");
        assert!(took < 1_000, "changed and read, {rows} rows: {took} ms");
        assert_eq!(array(&read["items"]).len(), rows);
        // Every row again, away from what is recorded and back to it.
        let accounts = [
            env.accounts["savings"].clone(),
            env.accounts["checking"].clone(),
        ];
        for account in accounts {
            let all = json!({ "input": { "batchId": id, "accountId": account } });
            let call = ("import_workbook_update", all);
            timed(&mut env, &mut slow, rows, call, most);
        }
        env.ok("import_discard", json!({ "id": id }));
    }
    assert!(slow.is_empty(), "{slow:#?}");
}

#[test]
fn workbook_ac27_the_account_of_one_row_cannot_become_something_else() {
    let mut env = Env::new("wb-27c");
    let book = env.opened(&household_mixed(3));
    let row = env.rows(&book["batch"])[0].clone();
    let savings = env.accounts["savings"].clone();
    let args = |kind: &str, currency: &str| {
        let input = json!({ "name": "savings", "kind": kind, "currency": currency });
        json!({ "id": savings, "input": input })
    };
    env.ok("account_update", args("cash", "CLP"));
    env.patch(&book, &row, json!({ "accountId": savings }));
    for (kind, currency) in [("savings", "CLP"), ("cash", "USD")] {
        env.refused("account_update", args(kind, currency));
    }
}

impl Env {
    /// The opening balance of an account before and after the import, and its balance today.
    pub(super) fn saldos(&mut self, book: &Value, account: &str) -> Option<[i64; 3]> {
        let id = json!({ "id": book["batch"]["id"] });
        let page = self.ok("import_workbook_get", id);
        let balances = array(&page["balances"]).into_iter();
        let mut found = balances.filter(|b| b["accountId"] == account);
        let of = |money: &Value| match money.is_null() {
            true => 0,
            false => minor(money),
        };
        let balance = found.next().map(|b| {
            [
                of(&b["openingBefore"]),
                of(&b["openingAfter"]),
                of(&b["today"]),
            ]
        });
        assert!(found.next().is_none(), "an account is there once");
        balance
    }
}

/// N-565: Commit would move the other account of a transfer, so its opening balance takes that side.
#[test]
fn workbook_ac25_the_other_account_of_a_transfer_keeps_its_balance_of_today() {
    let mut env = Env::new("wb-25c");
    let year = household_mixed(3);
    let wallet = env.account(
        "wallet",
        json!({ "kind": "checking",
            "openingBalance": { "amount": clp(500_000), "date": "2025-01-01" } }),
    );
    env.spend("wallet", "2025-02-01", "Otra cosa", 20_000);
    let checking = env.accounts["checking"].clone();
    let all = net(&year, |_| true);
    let book = env.opened(&year);
    let rows = env.rows(&book["batch"]);
    let of = |name: &'static str| rows.iter().filter(move |r| r["fileDescription"] == name);
    let (out, pay) = (of(MARKET).next().unwrap(), of(SALARY).next().unwrap());
    let to = |account: &str| json!({ "choice": { "type": "transfer", "accountId": account } });
    assert_eq!(env.saldos(&book, &wallet), None);

    // It gets what goes out of the row's account, whose side stays as it was.
    env.patch(&book, out, to(&wallet));
    let sent = -minor(&out["amount"]);
    assert!(sent > 0);
    assert_eq!(
        env.saldos(&book, &wallet),
        Some([500_000, 500_000 - sent, 480_000])
    );
    assert_eq!(env.saldos(&book, &checking), Some([0, -all, 0]));
    let page = env.get(&book["batch"]);
    let warning = find(&page["warnings"], "code", "opening_balance_changes");
    let mut warned: Vec<String> = array(&warning["accountIds"]).iter().map(text).collect();
    warned.sort();
    let mut both = vec![wallet.clone(), checking.clone()];
    both.sort();
    assert_eq!(warned, both);

    // Money in comes out of it.
    env.patch(&book, pay, to(&wallet));
    let received = minor(&pay["amount"]);
    let after = 500_000 - sent + received;
    assert_eq!(env.saldos(&book, &wallet), Some([500_000, after, 480_000]));

    // Also with rows of its own.
    let own = of(MARKET).nth(1).unwrap();
    env.patch(&book, own, json!({ "accountId": wallet }));
    let after = after - minor(&own["amount"]);
    assert_eq!(env.saldos(&book, &wallet), Some([500_000, after, 480_000]));

    // And when it is the default one, from a row that is in another: both sides cancel out there.
    let last = of(MARKET).nth(2).unwrap();
    let savings = env.accounts["savings"].clone();
    env.patch(&book, last, json!({ "accountId": savings }));
    let amount = minor(&last["amount"]);
    let rest = all - minor(&own["amount"]) - amount;
    assert_eq!(env.saldos(&book, &checking), Some([0, -rest, 0]));
    env.patch(&book, last, to(&checking));
    assert_eq!(env.saldos(&book, &savings), Some([0, -amount, 0]));
    assert_eq!(env.saldos(&book, &checking), Some([0, amount - rest, 0]));

    // Omitted, it moves neither.
    env.patch(&book, out, json!({ "choice": { "type": "skip" } }));
    let after = after + sent;
    assert_eq!(env.saldos(&book, &wallet), Some([500_000, after, 480_000]));
}

#[test]
fn workbook_ac25_a_side_that_a_row_brings_is_not_counted_twice() {
    let mut env = Env::new("wb-25d");
    let year = household_mixed(3);
    let book = env.opened(&year);
    let rows = env.rows(&book["batch"]);
    let row = rows
        .iter()
        .find(|r| r["fileDescription"] == MARKET)
        .unwrap();
    let savings = env.accounts["savings"].clone();
    let amount = -minor(&row["amount"]);
    let date = text(&row["date"]);
    let csv = format!(
        "Fecha;Detalle;Monto\n{}/{}/2026;Abono inventado;{amount}\n",
        &date[8..],
        &date[5..7]
    );
    let statement = env.stage_csv("a.csv", "savings", &csv);
    // Said without that row, nothing is guessed: it counts, and the row is still suggested.
    let alone = json!({ "type": "transfer", "accountId": savings });
    env.patch(&book, row, json!({ "choice": alone }));
    assert_eq!(env.saldos(&book, &savings), Some([0, -amount, 0]));
    let suggested = array(&env.line(&book, row)["candidates"]);
    let side = env.rows(&statement)[0]["id"].clone();
    assert!(
        suggested.iter().any(|c| c["rowId"] == side),
        "{suggested:?}"
    );
    let pair = json!({ "type": "transfer", "accountId": savings, "rowId": side });
    env.patch(&book, row, json!({ "choice": pair }));
    assert_eq!(env.line(&book, row)["pairedRowId"], side);
    assert_eq!(env.saldos(&book, &savings), None);

    // Of another workbook, which will find it recorded: this one's to count.
    let statement = text(&statement["id"]);
    let year_of = |env: &Env, year: &str| {
        env.sql(&format!(
            "UPDATE import_batch_local SET workbook_year = {year}, is_prepared = 1
                 WHERE batch_id = '{statement}'"
        ));
    };
    year_of(&env, "2025");
    assert_eq!(env.saldos(&book, &savings), Some([0, -amount, 0]));
    year_of(&env, "NULL");
    assert_eq!(env.saldos(&book, &savings), None);
    // Nor when the statement's row is no longer its other side.
    env.sql(&format!(
        "UPDATE import_row SET paired_row_id = NULL WHERE batch_id = '{statement}'"
    ));
    assert_eq!(env.saldos(&book, &savings), Some([0, -amount, 0]));
}

#[test]
fn workbook_ac27_the_other_account_of_a_transfer_cannot_change_its_currency() {
    let mut env = Env::new("wb-27d");
    let book = env.opened(&household_mixed(3));
    let row = env.rows(&book["batch"])[0].clone();
    let savings = env.accounts["savings"].clone();
    let to = json!({ "choice": { "type": "transfer", "accountId": savings } });
    env.patch(&book, &row, to);
    let input = json!({ "name": "savings", "kind": "savings", "currency": "USD" });
    env.refused("account_update", json!({ "id": savings, "input": input }));
}

/// Each side is of its own account, and both are recorded as one, on the day of either.
#[test]
fn workbook_ac25_both_sides_of_a_transfer_in_the_same_workbook_count_once() {
    let mut env = Env::new("wb-25e");
    let year = household_mixed(3);
    let first = year.rows.iter().find(|r| r.label == MARKET).unwrap();
    let (day, amount) = (first.day, first.amount_minor);
    let book = env.stage_workbook(&year);
    // The only other income is the day after, for as much.
    let income = format!("source_category = '{OTHERS}' AND sheet_part = 'income'");
    env.sql(&format!(
        "DELETE FROM import_row WHERE {income}
             AND row_no > (SELECT min(row_no) FROM import_row WHERE {income});
         UPDATE import_row SET txn_date = '2026-01-{:02}', amount_minor = {amount},
             raw_json = json_set(raw_json, '$.minor', {amount}) WHERE {income}",
        day + 1
    ));
    let savings = env.accounts["savings"].clone();
    let mut labels = all_labels();
    labels[1]["accountId"] = json!(savings);
    let book = env.update(&book, json!({ "labels": labels, "isPrepared": true }));
    let rows = env.rows(&book["batch"]);
    let of = |name: &str, account: &str| {
        let mut found = rows.iter();
        let found = found.find(|r| r["fileDescription"] == name && r["accountId"] == account);
        found.unwrap().clone()
    };
    let checking = env.accounts["checking"].clone();
    let (out, side) = (of(MARKET, &checking), of(OTHERS, &savings));
    assert_eq!(minor(&out["amount"]), -minor(&side["amount"]));
    let pair = json!({ "type": "transfer", "accountId": savings, "rowId": side["id"] });
    env.patch(&book, &out, json!({ "choice": pair }));
    assert_eq!(env.line(&book, &side)["pairedRowId"], out["id"]);
    let rest = net(&year, |r| {
        r.label != OTHERS || r.part != mrk_fixtures::Part::Income
    });
    assert_eq!(env.saldos(&book, &savings), Some([0, -amount, 0]));
    assert_eq!(env.saldos(&book, &checking), Some([0, -rest, 0]));
    let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    let date = |page: &Value, account: &str| {
        find(&page["balances"], "accountId", account)["openingAfterDate"].clone()
    };
    assert_eq!(date(&page, &savings), format!("2026-01-{day:02}"));
    // The one that goes out is the earlier, and keeps its own day: alone in its account it shows.
    env.sql(&format!(
        "UPDATE import_row SET txn_date = NULL WHERE id NOT IN ('{}', '{}')",
        text(&out["id"]),
        text(&side["id"]),
    ));
    let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    assert_eq!(date(&page, &checking), format!("2026-01-{day:02}"));
}

#[test]
fn workbook_ac25_a_row_of_zero_moves_no_date() {
    let mut env = Env::new("wb-25f");
    let book = env.stage_workbook(&household_mixed(3));
    let book = env.update(&book, json!({ "labels": all_labels() }));
    let before = book["balances"][0]["openingAfterDate"].clone();
    // Before every other row of the account.
    env.sql(&format!(
        "INSERT INTO import_row (id, batch_id, row_no, txn_date, description, source_category,
             sheet_part, amount_minor, currency_code, raw_json)
             SELECT 'zero', batch_id, 90000, '2025-12-31', description, source_category,
                 sheet_part, 0, currency_code, json_set(raw_json, '$.minor', 0)
             FROM import_row WHERE source_category = '{MARKET}' ORDER BY row_no LIMIT 1"
    ));
    let page = env.ok("import_workbook_get", json!({ "id": book["batch"]["id"] }));
    assert_eq!(page["balances"][0]["openingAfterDate"], before);
}
