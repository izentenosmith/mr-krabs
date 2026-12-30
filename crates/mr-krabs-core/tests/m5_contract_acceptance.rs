//! Acceptance tests for M5's contract (REQ-500, C0), through `commands::dispatch` and the files
//! both shells and the client are built from. The database is read back through a second
//! connection to the same file.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use mr_krabs_core::api::ImportStep;
use mr_krabs_core::commands::{COMMANDS, dispatch};
use mr_krabs_core::seed::seed_id;
use mr_krabs_core::{App, ErrorCode};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

struct Db {
    dir: PathBuf,
    path: PathBuf,
}

impl Db {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-c0-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Self {
            path: dir.join("mrkrabs.sqlite"),
            dir,
        }
    }
    fn app(&self) -> App {
        App::open(&self.path).unwrap()
    }
    fn onboarded(&self) -> App {
        let mut app = self.app();
        dispatch(
            &mut app,
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        )
        .unwrap();
        app
    }
    fn raw(&self) -> Store {
        Store::open(&self.path).unwrap()
    }
    fn run(&self, sql: &str) {
        self.raw().connection().execute_batch(sql).unwrap();
    }
    fn lines(&self, sql: &str) -> Vec<String> {
        let raw = self.raw();
        let mut stmt = raw.connection().prepare(sql).unwrap();
        stmt.query_map([], |r| r.get::<_, String>(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
    /// Every table with all its rows, the change log included.
    fn contents(&self) -> Vec<(String, Vec<String>)> {
        let raw = self.raw();
        raw.table_names()
            .unwrap()
            .into_iter()
            .map(|t| {
                let mut stmt = raw
                    .connection()
                    .prepare(&format!("SELECT * FROM {t}"))
                    .unwrap();
                let columns = stmt.column_count();
                let rows = stmt
                    .query_map([], |r| {
                        Ok((0..columns)
                            .map(|i| format!("{:?}|", r.get_ref(i).unwrap()))
                            .collect())
                    })
                    .unwrap()
                    .map(Result::unwrap)
                    .collect();
                (t, rows)
            })
            .collect()
    }
}

impl Drop for Db {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn repo_file(path: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .join(path);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The commands that answer without the app: they read and stop a running import.
const WHILE_RUNNING: [&str; 2] = ["import_progress", "import_cancel"];

/// The commands whose slice has landed: `m5_reader_acceptance.rs`, `m5_staging_acceptance.rs` and
/// `rules_commands.rs` prove what they do.
const BUILT: [&str; 35] = [
    "import_workbook_headings",
    "import_workbook_stage",
    "import_workbook_get",
    "import_workbook_update",
    "import_detect",
    "import_preview",
    "import_profile_list",
    "import_profile_save",
    "import_profile_delete",
    "import_stage",
    "import_get",
    "import_rows",
    "import_list",
    "import_account_set",
    "import_commit",
    "import_undo_preview",
    "import_undo",
    "import_discard",
    "import_rows_update",
    "import_rows_share",
    "import_unknown_categories",
    "import_category_resolve",
    "rule_list",
    "rule_save",
    "rule_move",
    "rule_delete",
    "rule_apply_preview",
    "rule_apply",
    "rule_propose",
    "import_mapping_list",
    "import_mapping_update",
    "import_mapping_delete",
    "suggestion_ignore",
    "suggestion_ignored_list",
    "suggestion_restore",
];

/// The calls that still answer `NOT_IMPLEMENTED`.
fn stub_calls() -> Vec<(&'static str, Value)> {
    let mut calls = m5_calls();
    calls.retain(|(name, _)| !BUILT.contains(name));
    calls
}

/// Documented arguments for every M5 command that needs the app.
fn m5_calls() -> Vec<(&'static str, Value)> {
    let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
    let mapping = json!({
        "format": "csv", "encoding": "windows1252", "delimiter": ";", "headerRow": 3,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "debit_credit", "debitColumn": 2, "creditColumn": 3 },
        "decimalSeparator": ",", "categoryColumn": 4, "installmentColumn": 5, "balanceColumn": 6
    });
    let rule = json!({
        "name": "Supermercado", "isEnabled": true, "scope": "device",
        "conditions": [
            { "type": "description", "op": "contains", "text": "SUPER" },
            { "type": "amount", "from": clp("1.000"), "to": clp("90.000") },
            { "type": "account", "accountId": "a" },
            { "type": "date", "from": "2026-01-01", "to": "2026-12-31" }
        ],
        "actions": [
            { "type": "category", "categoryId": "c" },
            { "type": "memo", "text": "compra del mes" },
            { "type": "status", "status": "cleared" }
        ]
    });
    vec![
        (
            "import_detect",
            json!({ "input": { "path": "/nonexistent/nov.csv" } }),
        ),
        (
            "import_preview",
            json!({ "input": { "path": "/nonexistent/nov.csv", "mapping": mapping } }),
        ),
        ("import_profile_list", json!({})),
        (
            "import_profile_save",
            json!({ "input": { "name": "Banco X", "scope": "device", "mapping": mapping } }),
        ),
        ("import_profile_delete", json!({ "id": "p" })),
        (
            "import_stage",
            json!({ "input": { "path": "/nonexistent/nov.csv", "accountId": "a", "replacesBatchId": "b",
                               "profile": { "type": "new", "name": "Banco X", "scope": "device", "mapping": mapping } } }),
        ),
        (
            "import_workbook_headings",
            json!({ "input": { "path": "/nonexistent/casa.xlsx", "year": 2026,
                               "answers": [{ "key": "COMIDA", "answer": null }] } }),
        ),
        (
            "import_workbook_stage",
            json!({ "input": { "path": "/nonexistent/casa.xlsx", "year": 2026, "accountId": "a", "fingerprint": "00",
                               "answers": [{ "key": "COMIDA", "answer": "expense" }], "replacesBatchId": "b" } }),
        ),
        ("import_list", json!({})),
        ("import_get", json!({ "id": "b" })),
        (
            "import_account_set",
            json!({ "input": { "batchId": "b", "accountId": "a" } }),
        ),
        (
            "import_rows",
            json!({ "query": { "batchId": "b", "filter": "unresolved", "limit": 100 } }),
        ),
        (
            "import_rows_update",
            json!({ "input": { "batchId": "b", "rows": { "type": "ids", "ids": ["r1", "r2"] }, "patch": {
                "categoryId": "c", "memo": "nota", "choice": { "type": "merge", "entryId": "e" }
            } } }),
        ),
        (
            "import_rows_share",
            json!({ "input": { "batchId": "b", "rows": { "type": "filter", "filter": "unresolved", "exceptIds": ["r1"] }, "split": {
                "mode": "equal", "parts": [{ "memberId": "m" }, { "newParticipantName": "Ana" }]
            }, "isUsual": false } }),
        ),
        ("import_unknown_categories", json!({ "id": "b" })),
        (
            "import_category_resolve",
            json!({ "input": { "batchId": "b", "name": "Súper", "appliesTo": "charges",
                               "target": { "type": "category", "categoryId": "c" } } }),
        ),
        ("import_discard", json!({ "id": "b" })),
        ("import_commit", json!({ "id": "b" })),
        ("import_undo_preview", json!({ "id": "b" })),
        (
            "import_undo",
            json!({ "input": { "batchId": "b", "token": "t" } }),
        ),
        ("import_workbook_get", json!({ "id": "b" })),
        (
            "import_workbook_update",
            json!({ "input": { "batchId": "b",
                               "labels": [{ "name": "Fondo", "part": "savings", "kind": "expense", "categoryId": "c", "accountId": "a" }],
                               "months": [{ "period": "2026-11", "isIncluded": true }] } }),
        ),
        ("rule_list", json!({})),
        ("rule_save", json!({ "input": rule })),
        ("rule_move", json!({ "input": { "id": "r", "index": 0 } })),
        ("rule_delete", json!({ "id": "r" })),
        ("rule_apply_preview", json!({ "input": { "ruleId": "r" } })),
        (
            "rule_propose",
            json!({ "input": { "type": "row", "rowId": "r1" } }),
        ),
        (
            "rule_apply",
            json!({ "input": { "ruleId": "r", "entryIds": ["e1", "e2"], "token": "t" } }),
        ),
        ("import_mapping_list", json!({})),
        (
            "import_mapping_update",
            json!({ "input": { "id": "m", "target": { "type": "account", "accountId": "a" } } }),
        ),
        ("import_mapping_delete", json!({ "id": "m" })),
        (
            "suggestion_ignore",
            json!({ "input": { "description": "SUPER", "categoryId": "c" } }),
        ),
        ("suggestion_ignored_list", json!({})),
        ("suggestion_restore", json!({ "id": "s" })),
    ]
}

fn code(r: &Result<Value, mr_krabs_core::ApiError>) -> Option<ErrorCode> {
    r.as_ref().err().map(|e| e.code)
}

#[test]
fn import_list_is_catalogued_and_empty_at_first() {
    assert!(COMMANDS.contains(&"import_list"));
    let mut app = App::open_in_memory().unwrap();
    assert_eq!(
        dispatch(&mut app, "import_list", json!({})).unwrap(),
        json!([])
    );
}

#[test]
fn the_catalogue_gains_the_37_m5_commands_and_each_dispatches() {
    let calls = m5_calls();
    assert_eq!(calls.len() + WHILE_RUNNING.len(), 37);
    let mut app = App::open_in_memory().unwrap();
    for name in calls.iter().map(|(n, _)| *n).chain(WHILE_RUNNING) {
        let listed = COMMANDS.iter().filter(|c| **c == name).count();
        assert_eq!(listed, 1, "{name} in COMMANDS");
    }
    for (name, args) in stub_calls() {
        let r = dispatch(&mut app, name, args);
        assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{name}: {r:?}");
        // Its own stub, not another command's.
        let message = r.unwrap_err().message;
        assert_eq!(message.split(' ').next(), Some(name), "{message}");
    }
    // Nothing is running: no progress to show and nothing to cancel.
    assert_eq!(
        dispatch(&mut app, "import_progress", json!({})).unwrap(),
        Value::Null
    );
    assert_eq!(
        dispatch(&mut app, "import_cancel", json!({})).unwrap(),
        json!(false)
    );
}

/// The app's own control: what a slice begins is what every shell sees.
#[test]
fn a_running_import_is_seen_and_cancelled_through_the_commands() {
    let mut app = App::open_in_memory().unwrap();
    let run = app.import_control().begin(ImportStep::Matching, Some(4));
    let seen = dispatch(&mut app, "import_progress", json!({})).unwrap();
    assert_eq!(
        seen,
        json!({ "step": "matching", "done": 0, "total": 4, "cancellable": true })
    );
    assert_eq!(
        dispatch(&mut app, "import_cancel", json!({})).unwrap(),
        json!(true)
    );
    assert_eq!(run.advance(1).unwrap_err().code, ErrorCode::ImportCancelled);
}

#[test]
fn m5_stubs_write_nothing_before_and_after_onboarding() {
    let db = Db::new("stubs");
    for onboarded in [false, true] {
        let mut app = if onboarded { db.onboarded() } else { db.app() };
        let households = db.lines("SELECT id FROM household").len();
        assert_eq!(households, usize::from(onboarded));
        let before = db.contents();
        for (name, args) in stub_calls() {
            let r = dispatch(&mut app, name, args);
            assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{name}: {r:?}");
            assert_eq!(db.contents(), before, "{name} wrote");
        }
    }
}

#[test]
fn malformed_arguments_and_unknown_keys_are_validation_errors() {
    let mut app = App::open_in_memory().unwrap();
    let mut refused = |name: &str, args: Value| {
        let r = dispatch(&mut app, name, args.clone());
        assert_eq!(
            code(&r),
            Some(ErrorCode::Validation),
            "{name} {args}: {r:?}"
        );
    };
    for (name, args) in m5_calls() {
        let Some(key) = args.as_object().unwrap().keys().next().cloned() else {
            continue; // takes no arguments
        };
        refused(name, json!({}));
        refused(name, json!({ key.clone(): 1 }));
        // The message never says what was sent: it may be a path or a bank's text (DEC-504).
        for args in [
            json!({ key.clone(): "SECRETO" }),
            json!({ key.clone(): { "SECRETO": 1 } }),
        ] {
            if key == "id" && args["id"].is_string() {
                continue;
            }
            let e = dispatch(&mut App::open_in_memory().unwrap(), name, args).unwrap_err();
            assert_eq!(e.code, ErrorCode::Validation, "{name}");
            assert!(!e.message.contains("SECRETO"), "{name}: {}", e.message);
        }
        if key != "id" {
            let mut extra = args.clone();
            extra[&key]["nope"] = json!(1);
            refused(name, extra);
        }
    }
    // A card statement in a workbook sheet is an accepted shape: past validation, it reaches the
    // stub, or the file or account that isn't there.
    let with = |name: &str, pointer: &str, value: Value| {
        let (_, mut args) = m5_calls().into_iter().find(|(n, _)| *n == name).unwrap();
        *args.pointer_mut(pointer).unwrap() = value;
        args
    };
    let sheet = json!({
        "format": "xlsx", "sheet": "Hoja 1", "headerRow": 0,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "positive" },
        "decimalSeparator": ","
    });
    for (name, args) in [
        (
            "import_preview",
            with("import_preview", "/input/mapping", sheet),
        ),
        (
            "import_stage",
            json!({ "input": { "path": "/nonexistent/nov.csv",
            "accountId": "00000000-0000-7000-8000-0000000000ff",
            "profile": { "type": "saved", "id": "p" } } }),
        ),
        (
            "import_rows_update",
            json!({ "input": { "batchId": "00000000-0000-7000-8000-0000000000ff",
            "rows": { "type": "ids", "ids": [] },
            "patch": {
                "firstDueMonth": "2027-01", "choice": { "type": "installment_purchase" }
            } } }),
        ),
    ] {
        let r = dispatch(&mut app, name, args);
        let stub_or_file = match name {
            "import_preview" => ErrorCode::ImportParse,
            "import_stage" | "import_rows_update" => ErrorCode::NotFound,
            _ => ErrorCode::NotImplemented,
        };
        assert_eq!(code(&r), Some(stub_or_file), "{name}: {r:?}");
    }
    let mut refused = |name: &str, args: Value| {
        let r = dispatch(&mut app, name, args.clone());
        assert_eq!(
            code(&r),
            Some(ErrorCode::Validation),
            "{name} {args}: {r:?}"
        );
    };
    // Inside the nested shapes too.
    let nested = |name: &str, pointer: &str| {
        let (_, mut args) = m5_calls().into_iter().find(|(n, _)| *n == name).unwrap();
        args.pointer_mut(pointer).unwrap()["nope"] = json!(1);
        args
    };
    refused("import_preview", nested("import_preview", "/input/mapping"));
    refused(
        "import_rows_update",
        nested("import_rows_update", "/input/patch"),
    );
    refused(
        "import_rows_update",
        nested("import_rows_update", "/input/patch/choice"),
    );
    refused(
        "import_rows_share",
        nested("import_rows_share", "/input/rows"),
    );
    for (name, pointer) in [
        ("import_preview", "/input/mapping/amount"),
        ("import_stage", "/input/profile"),
        ("import_stage", "/input/profile/mapping"),
        ("import_rows_share", "/input/split"),
        ("import_category_resolve", "/input/target"),
        ("import_workbook_update", "/input/labels/0"),
        ("import_workbook_update", "/input/months/0"),
        ("import_workbook_headings", "/input/answers/0"),
        ("import_workbook_stage", "/input/answers/0"),
        ("import_mapping_update", "/input/target"),
    ] {
        refused(name, nested(name, pointer));
    }
    // A label is its name and its part of the sheet (DEC-511), `null` when it depends on the row.
    for part in [None, Some(json!("other"))] {
        let (_, mut args) = m5_calls()
            .into_iter()
            .find(|(n, _)| *n == "import_workbook_update")
            .unwrap();
        let label = args.pointer_mut("/input/labels/0").unwrap();
        match part {
            Some(part) => label["part"] = part,
            None => drop(label.as_object_mut().unwrap().remove("part")),
        }
        refused("import_workbook_update", args);
    }
    // A patch leaves out what it doesn't change; `null` is not a way to clear.
    for (name, pointer, key) in [
        ("import_profile_save", "/input", "mapping"),
        ("import_workbook_update", "/input", "accountId"),
        ("import_workbook_update", "/input", "isPrepared"),
        ("import_workbook_update", "/input", "labels"),
        ("import_workbook_update", "/input", "months"),
    ] {
        let (_, mut args) = m5_calls().into_iter().find(|(n, _)| *n == name).unwrap();
        args.pointer_mut(pointer).unwrap()[key] = Value::Null;
        refused(name, args);
    }
    refused(
        "import_stage",
        with(
            "import_stage",
            "/input/profile",
            json!({ "type": "saved", "id": "p", "mapping": null }),
        ),
    );
    for key in [
        "choice",
        "categoryId",
        "description",
        "memo",
        "status",
        "accountId",
        "date",
        "amount",
        "installment",
        "firstDueMonth",
        "cashPrice",
        "interestCategoryId",
    ] {
        refused(
            "import_rows_update",
            with("import_rows_update", "/input/patch", json!({ key: null })),
        );
    }
    refused("rule_save", nested("rule_save", "/input/conditions/0"));
    refused("rule_save", nested("rule_save", "/input/actions/0"));
}

#[test]
fn a_refund_cannot_be_shared_or_attributed_on_the_wire() {
    let db = Db::new("refund");
    let mut app = db.onboarded();
    let refund = json!({
        "type": "refund", "accountId": "nope", "categoryId": "nope",
        "amount": { "amount": "5.000", "currency": "CLP" }, "date": "2026-12-01",
        "description": "Cambio", "memo": ""
    });
    let before = db.contents();
    for (name, args) in [
        ("tx_create", json!({ "input": refund })),
        ("tx_update", json!({ "id": "nope", "input": refund })),
    ] {
        for (key, value) in [
            ("split", json!({ "mode": "equal", "parts": [] })),
            ("attributedMemberId", json!("m")),
        ] {
            let mut args = args.clone();
            args["input"][key] = value;
            let r = dispatch(&mut app, name, args);
            assert_eq!(code(&r), Some(ErrorCode::Validation), "{name} {key}: {r:?}");
        }
    }
    assert_eq!(db.contents(), before);
}

/// Rules, remembered categories, staged rows and ignored suggestions on Supermercado, and one
/// rule and one profile kept to this Mac.
fn merge_fixture(db: &Db) -> (App, String, String) {
    let app = db.onboarded();
    let (from, into) = (
        seed_id("expense.food.supermarket"),
        seed_id("expense.food.delivery"),
    );
    db.run(&format!(
        "INSERT INTO rule (id,name,scope,hlc,hlc_device) VALUES ('rh','Hogar','household',1,'a'), ('rd','Mac','device',1,'a');
         INSERT INTO rule_action (id,rule_id,action,category_id,hlc,hlc_device) VALUES
             ('ah','rh','set_category','{from}',1,'a'), ('ad','rd','set_category','{from}',1,'a');
         INSERT INTO rule_action (id,rule_id,action,category_id,hlc,hlc_device,deleted) VALUES ('az','rh','set_category','{from}',1,'a',1);
         INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device) VALUES
             ('ph','Hogar','csv','mapping','{{}}','household',1,'a'), ('pd','Mac','csv','mapping','{{}}','device',1,'a');
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device) VALUES
             ('mh','ph','super','Súper','{from}',1,'a'), ('md','pd','super','Súper','{from}',1,'a');
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device,deleted) VALUES
             ('mz','ph','super','Súper','{from}',1,'a',1);
         INSERT INTO import_batch (id,profile_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
             VALUES ('b','pd','x.csv','00','mapping','staged','2026-12-01',0,'');
         INSERT INTO import_row (id,batch_id,row_no,category_id,interest_category_id) VALUES ('r','b',1,'{from}','{from}');
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('b','super','expense','Súper','expense','{from}');
         INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,source_category,category_id,amount_minor,currency_code)
             VALUES ('g','b',1,'budget','2026-12','expense','Súper','{from}',1000,'CLP');
         INSERT INTO ignored_suggestion (id,text_key,text_shown,category_id) VALUES
             ('s1','super','SUPER','{from}'), ('s2','super','SUPER','{into}'), ('s3','pan','PAN','{from}');"
    ))
    ;
    (app, from, into)
}

#[test]
fn merging_a_category_moves_every_m5_reference_and_logs_the_replicated_ones() {
    let db = Db::new("merge");
    let (mut app, from, into) = merge_fixture(&db);
    // What an import that is over names is moved too.
    db.run(&format!(
        "INSERT INTO import_batch (id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device) VALUES ('c1','c1','c1','mapping','committed','2026-12-01',0,'');
             INSERT INTO import_row (id,batch_id,row_no,category_id,interest_category_id) VALUES ('rc1','c1',1,'{from}','{from}');
             INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('c1','super','expense','Súper','expense','{from}');
             INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,category_id,amount_minor,currency_code) VALUES ('gc1','c1',1,'budget','2026-12','expense','{from}',1000,'CLP');
             INSERT INTO import_batch (id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device) VALUES ('c2','c2','c2','mapping','discarded','2026-12-01',0,'');
             INSERT INTO import_row (id,batch_id,row_no,category_id,interest_category_id) VALUES ('rc2','c2',1,'{from}','{from}');
             INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('c2','super','expense','Súper','expense','{from}');
             INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,category_id,amount_minor,currency_code) VALUES ('gc2','c2',1,'budget','2026-12','expense','{from}',1000,'CLP');
             INSERT INTO import_batch (id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device) VALUES ('c3','c3','c3','mapping','reverted','2026-12-01',0,'');
             INSERT INTO import_row (id,batch_id,row_no,category_id,interest_category_id) VALUES ('rc3','c3',1,'{from}','{from}');
             INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('c3','super','expense','Súper','expense','{from}');
             INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,category_id,amount_minor,currency_code) VALUES ('gc3','c3',1,'budget','2026-12','expense','{from}',1000,'CLP');"
    ));
    let seq = db.lines("SELECT CAST(ifnull(max(seq), 0) AS TEXT) FROM change_log")[0].clone();
    app.category_delete(&from, Some(&into)).unwrap();

    assert_eq!(
        db.lines(
            "SELECT category_id FROM rule_action UNION ALL SELECT category_id FROM import_category_mapping
             UNION ALL SELECT category_id FROM import_row UNION ALL SELECT interest_category_id FROM import_row
             UNION ALL SELECT category_id FROM import_budget_row UNION ALL SELECT category_id FROM import_label"
        ),
        vec![into.clone(); 22]
    );
    assert_eq!(
        db.lines("SELECT text_key || '|' || category_id FROM ignored_suggestion ORDER BY text_key"),
        [format!("pan|{into}"), format!("super|{into}")]
    );
    assert_eq!(
        db.lines(&format!(
            "SELECT entity || '|' || entity_id || '|' || visibility FROM change_log
             WHERE seq > {seq} AND entity <> 'category' ORDER BY entity, entity_id"
        )),
        [
            "import_category_mapping|md|private",
            "import_category_mapping|mh|household",
            "import_category_mapping|mz|household",
            "rule_action|ad|private",
            "rule_action|ah|household",
            "rule_action|az|household",
        ]
    );
}

#[test]
fn merging_a_category_leaves_the_rows_of_every_other_one() {
    let db = Db::new("merge-others");
    let (mut app, from, into) = merge_fixture(&db);
    let other = seed_id("expense.leisure.cinema");
    db.run(&format!(
        "INSERT INTO import_row (id,batch_id,row_no,category_id,interest_category_id) VALUES ('ox','b',2,'{other}','{other}'), ('on','b',3,NULL,NULL);
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('b','ox','expense','Ox','expense','{other}');
         INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,category_id,amount_minor,currency_code)
             VALUES ('ox','b',2,'budget','2026-12','expense','{other}',1000,'CLP');
         INSERT INTO ignored_suggestion (id,text_key,text_shown,category_id) VALUES ('ox','super','SUPER','{other}');
         INSERT INTO rule_action (id,rule_id,action,category_id,hlc,hlc_device) VALUES ('ox','rh','set_category','{other}',1,'a');
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device)
             VALUES ('ox','ph','ox','Ox','{other}',1,'a');"
    ));
    let rows = "SELECT id || ifnull(category_id,'-') || ifnull(interest_category_id,'-') FROM import_row WHERE id IN ('ox','on')
         UNION ALL SELECT name_key || category_id FROM import_label WHERE name_key = 'ox'
         UNION ALL SELECT id || category_id FROM import_budget_row WHERE id = 'ox'
         UNION ALL SELECT id || category_id FROM ignored_suggestion WHERE id = 'ox'
         UNION ALL SELECT id || category_id FROM rule_action WHERE id = 'ox'
         UNION ALL SELECT id || category_id FROM import_category_mapping WHERE id = 'ox' ORDER BY 1";
    let before = db.lines(rows);
    assert_eq!(before.len(), 7);
    app.category_delete(&from, Some(&into)).unwrap();
    assert_eq!(db.lines(rows), before);
}

/// What was only chosen in an open workbook goes back to "not chosen yet"; a committed import
/// keeps what it did.
#[test]
fn deleting_a_category_resets_the_workbook_choices_that_named_it() {
    let db = Db::new("reset");
    let mut app = db.onboarded();
    let cinema = seed_id("expense.leisure.cinema");
    let other = seed_id("expense.food.delivery");
    db.run(&format!(
        "INSERT INTO import_batch (id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device) VALUES
             ('b','x.xlsx','00','mapping','staged','2026-12-01',0,''), ('c','y.xlsx','01','mapping','committed','2026-12-01',0,''),
             ('d','z.xlsx','02','mapping','discarded','2026-12-01',0,''), ('e','w.xlsx','03','mapping','reverted','2026-12-01',0,'');
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES
             ('b','otra','expense','Otra','expense','{other}'), ('c','cine','expense','Cine','expense','{cinema}'),
             ('d','cine','expense','Cine','expense','{cinema}'), ('e','cine','expense','Cine','expense','{cinema}');
         INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,category_id,amount_minor,currency_code,decision) VALUES
             ('i','b',2,'budget','2026-12','expense','{other}',1000,'CLP','accept'), ('j','b',3,'budget','2026-12','expense','{cinema}',1000,'CLP','skip'),
             ('k','d',1,'budget','2026-12','expense','{cinema}',1000,'CLP','accept'), ('l','e',1,'budget','2026-12','expense','{cinema}',1000,'CLP','accept');
         INSERT INTO ignored_suggestion (id,text_key,text_shown,category_id) VALUES ('t','cine','CINE','{other}');
         INSERT INTO import_label (batch_id,name_key,sheet_part,name,kind,category_id) VALUES ('b','cine','expense','Cine','expense','{cinema}');
         INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,sheet_part,category_id,amount_minor,currency_code,decision) VALUES
             ('g','b',1,'budget','2026-12','expense','{cinema}',1000,'CLP','accept'), ('h','c',1,'budget','2026-12','expense','{cinema}',1000,'CLP','accept');
         INSERT INTO ignored_suggestion (id,text_key,text_shown,category_id) VALUES ('s','cine','CINE','{cinema}');
         INSERT INTO rule (id,name,scope,hlc,hlc_device,deleted) VALUES ('r','R','device',1,'a',1);
         INSERT INTO rule_action (id,rule_id,action,category_id,hlc,hlc_device,deleted) VALUES ('a','r','set_category','{cinema}',1,'a',1);
         INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device) VALUES ('p','P','csv','mapping','{{}}','device',1,'a');
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device,deleted)
             VALUES ('m','p','cine','Cine','{cinema}',1,'a',1);"
    ));
    // Deleted rules and names nobody can see don't ask for a merge target either.
    app.category_delete(&cinema, None).unwrap();
    assert_eq!(
        db.lines(
            "SELECT batch_id || '|' || name || '|' || kind || '|' || ifnull(category_id,'-') FROM import_label
             UNION ALL SELECT id || '|' || decision || '|' || ifnull(category_id,'-') FROM import_budget_row
             UNION ALL SELECT id FROM ignored_suggestion ORDER BY 1"
        ),
        [
            "b|Cine|expense|-".to_owned(),
            format!("b|Otra|expense|{other}"),
            format!("c|Cine|expense|{cinema}"),
            format!("d|Cine|expense|{cinema}"),
            format!("e|Cine|expense|{cinema}"),
            "g|pending|-".to_owned(),
            format!("h|accept|{cinema}"),
            format!("i|accept|{other}"),
            "j|skip|-".to_owned(),
            format!("k|accept|{cinema}"),
            format!("l|accept|{cinema}"),
            "t".to_owned(),
        ]
    );
}

#[test]
fn deleting_a_category_an_m5_row_uses_asks_for_a_merge_target() {
    let db = Db::new("used");
    let mut app = db.onboarded();
    let cinema = seed_id("expense.leisure.cinema");
    db.run(
        "INSERT INTO rule (id,name,scope,hlc,hlc_device) VALUES ('ru','R','household',1,'a');
         INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device)
             VALUES ('p','P','csv','mapping','{}','household',1,'a');
         INSERT INTO import_batch (id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
             VALUES ('b','x.csv','00','mapping','staged','2026-12-01',0,'');",
    );
    for (table, insert) in [
        (
            "rule_action",
            format!(
                "INSERT INTO rule_action (id,rule_id,action,category_id,hlc,hlc_device) VALUES ('x','ru','set_category','{cinema}',1,'a')"
            ),
        ),
        (
            "import_category_mapping",
            format!(
                "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device) VALUES ('x','p','cine','Cine','{cinema}',1,'a')"
            ),
        ),
        (
            "import_row",
            format!(
                "INSERT INTO import_row (id,batch_id,row_no,category_id) VALUES ('x','b',1,'{cinema}')"
            ),
        ),
        (
            "import_row",
            format!(
                "INSERT INTO import_row (id,batch_id,row_no,interest_category_id) VALUES ('x','b',1,'{cinema}')"
            ),
        ),
    ] {
        db.run(&insert);
        let e = app.category_delete(&cinema, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{table}: {e}");
        let fields = e.fields.unwrap();
        assert_eq!(
            fields["mergeIntoId"], "errors.field.mergeRequired",
            "{table}"
        );
        db.run(&format!("DELETE FROM {table} WHERE id = 'x'"));
    }
    app.category_delete(&cinema, None).unwrap();
}

/// The body of `export type <name> = …` in the generated bindings.
fn binding<'a>(source: &'a str, name: &str) -> &'a str {
    source
        .split(&format!("export type {name} = "))
        .nth(1)
        .and_then(|rest| rest.split("export type ").next())
        .unwrap_or_else(|| panic!("bindings.ts has no {name}"))
}

/// `roots` and every type they are made of, `MoneyDto` left out.
fn reachable(source: &str, roots: &[&str]) -> BTreeSet<String> {
    let mut seen = BTreeSet::new();
    let mut next: Vec<String> = roots.iter().map(|r| (*r).to_owned()).collect();
    while let Some(name) = next.pop() {
        if name == "MoneyDto" || !seen.insert(name.clone()) {
            continue;
        }
        let words = binding(source, &name).split(|c: char| !c.is_alphanumeric());
        next.extend(
            words
                .filter(|w| source.contains(&format!("export type {w} = ")))
                .map(str::to_owned),
        );
    }
    seen
}

#[test]
fn m5_wire_types_carry_money_as_money_dto_and_never_a_raw_row() {
    let source = repo_file("packages/api-client/src/bindings.ts");
    let returned = [
        "ImportDetectDto",
        "ImportPreviewDto",
        "ImportProfileDto",
        "ImportBatchDto",
        "ImportRowDto",
        "UnknownCategoryDto",
        "ImportRowsChangeDto",
        "ImportClosingDto",
        "ImportCommitDto",
        "ImportUndoPreviewDto",
        "ImportUndoDto",
        "ImportWorkbookDto",
        "ImportWorkbookHeadingsDto",
        "RuleDto",
        "RuleSaveDto",
        "RuleApplyPreviewDto",
        "RuleApplyDto",
        "RuleProposalDto",
        "ImportMappingDto",
        "IgnoredSuggestionDto",
        "ImportProgressDto",
    ];
    let types = reachable(&source, &returned);
    for nested in [
        "ImportIssueDto",
        "ImportMonthDto",
        "ImportCandidateDto",
        "RuleApplyRowDto",
    ] {
        assert!(types.contains(nested), "{nested} is not reached");
    }
    for name in &types {
        let body = binding(&source, name);
        for banned in ["raw", "_minor", "Minor", "sha256"] {
            assert!(!body.contains(banned), "{name} carries {banned}: {body}");
        }
        // An amount of money is never a plain number.
        for field in body
            .split(['{', ',', ';', '\n'])
            .filter(|f| f.contains(": number"))
        {
            let field = field.trim().to_lowercase();
            let money = [
                "amount",
                "price",
                "balance",
                "sheet",
                "file:",
                "app:",
                "rowstotal",
                "total",
                "today",
                "opening",
            ];
            let name_of = field.split([':', '?']).next().unwrap();
            let counts = name_of.ends_with("count")
                && !["account", "discount"].iter().any(|w| name_of.ends_with(w))
                // Rows and installments.
                || name_of == "total"
                    && ["ImportProgressDto", "InstallmentRefDto"].contains(&name.as_str());
            assert!(
                counts || name_of.ends_with("column") || !money.iter().any(|m| field.contains(m)),
                "{name}: {field}"
            );
        }
    }
    // What each shape has to say, field by field.
    for (name, fields) in [
        (
            "ImportRowDto",
            vec![
                "amount: MoneyDto | null",
                "firstDueMonth: string | null",
                "pendingReason: ",
            ],
        ),
        (
            "ImportCommitDto",
            vec!["\"committed\"", "\"needs_review\"", "rowIds: string[]"],
        ),
        ("RuleApplyPreviewDto", vec!["token: string"]),
        (
            "ImportDetectDto",
            vec![
                "openBatchId: string | null",
                "mapping: ColumnMappingDraft | null",
            ],
        ),
        (
            "ImportIssueDto",
            vec!["isCorrected: boolean", "isCharge: boolean | null"],
        ),
        (
            "ImportLabelDto",
            vec![
                "part: ImportSheetPart | null",
                "kind: ImportLabelKind | null",
                "isMissing: boolean",
                "isRemembered: boolean",
            ],
        ),
        (
            "ColumnMapping",
            vec![
                "sheet: string | null",
                "dateFormat: ",
                "decimalSeparator: ",
                "categoryColumn: number | null",
                "installmentColumn: number | null",
                "balanceColumn: number | null",
            ],
        ),
        ("AmountColumns", vec!["charges: "]),
        (
            "ImportBatchDto",
            vec![
                "closing: ImportClosingDto | null",
                "canCommit: boolean",
                "warnings: ImportWarningDto[]",
                "transactionCount: number",
                "openingBalanceCount: number",
            ],
        ),
        (
            "ImportClosingDto",
            vec![
                "date: string",
                "file: MoneyDto",
                "app: MoneyDto",
                "agrees: boolean",
            ],
        ),
        (
            "ImportRowsChangeDto",
            vec![
                "batch: ImportBatchDto",
                "changed: number",
                "skipped: number",
                "askedAgain: ImportAskedAgainDto[]",
            ],
        ),
        (
            "UnknownCategoryDto",
            vec![
                "chargeCount: number",
                "creditCount: number",
                "suggestedKind: ",
                "isRemembered: boolean",
            ],
        ),
        (
            "ImportWarningDto",
            vec![
                "code: ",
                "rowCount: number",
                "rowIds: string[]",
                "accountIds: string[]",
                "months: string[]",
                "date: string | null",
            ],
        ),
        (
            "ImportMappingDto",
            vec!["appliesTo: ", "part: ImportSheetPart | null"],
        ),
        ("ImportLabelInput", vec!["part: ImportSheetPart | null"]),
        (
            "ImportAskedAgainDto",
            vec![
                "row: ImportRowDto,",
                "dropped: ImportDroppedField[],",
                "checkCashPrice: boolean,",
            ],
        ),
        (
            "ImportDroppedField",
            vec![
                "\"choice\"",
                "\"split\"",
                "\"account\"",
                "\"category\"",
                "\"cash_price\"",
                "\"interest_category\"",
                "\"first_due_month\"",
            ],
        ),
        (
            "ImportLabelRefDto",
            vec!["name: string", "part: ImportSheetPart,"],
        ),
        (
            "ImportSheetPart",
            vec!["\"income\"", "\"expense\"", "\"savings\""],
        ),
        (
            "UnpaidRecurringDto",
            vec!["count: number", "names: string[]"],
        ),
        ("LaterMergeDto", vec!["count: number", "fileName: string"]),
        (
            "ImportUndoPreviewDto",
            vec![
                "unpaidRecurring: UnpaidRecurringDto",
                "laterMerges: LaterMergeDto[]",
                "token: string",
                "openingBalanceCount: number",
            ],
        ),
        (
            "ImportUndoDto",
            vec![
                "\"undone\"",
                "\"preview_changed\"",
                "preview: ImportUndoPreviewDto",
            ],
        ),
        (
            "RuleSaveDto",
            vec!["rule: RuleDto", "reviewRowsChanged: number | null"],
        ),
        (
            "RuleApplyDto",
            vec![
                "\"applied\"",
                "changed: number",
                "skipped: number",
                "\"rule_changed\"",
            ],
        ),
        (
            "RuleProposalDto",
            vec![
                "texts: string[]",
                "categoryId: string | null",
                "scope: ",
                "isCovered: boolean",
            ],
        ),
        (
            "ImportProgressDto",
            vec![
                "step: ",
                "done: number",
                "total: number",
                "cancellable: boolean",
            ],
        ),
        (
            "ImportIssueCode",
            vec![
                "date_unreadable",
                "date_missing",
                "amount_unreadable",
                "amount_missing",
                "both_amounts",
                "formula_no_result",
                "installment_unreadable",
                "other_table",
            ],
        ),
        ("ImportField", vec!["description"]),
    ] {
        let body = binding(&source, name);
        for field in fields {
            assert!(body.contains(field), "{name} has no `{field}`: {body}");
        }
    }
    assert!(binding(&source, "TxKind").contains("\"refund\""));
    let errors = binding(&source, "ErrorCode");
    assert!(errors.contains("IMPORT_PARSE") && errors.contains("IMPORT_CANCELLED"));
}

/// Read from the source, like `tauri_shell_registers_the_catalogue`: no required CI job runs
/// the desktop shell.
#[test]
fn the_desktop_shell_runs_m5_commands_off_the_main_thread_and_emits_progress() {
    let shell = repo_file("apps/desktop/src-tauri/src/lib.rs");
    let handlers = shell.split("generate_handler![").nth(1).unwrap();
    for (name, args) in m5_calls() {
        assert!(
            handlers.contains(&format!(" {name},")),
            "{name} is not registered"
        );
        let signature = shell
            .split(&format!("#[tauri::command(async)]\nfn {name}("))
            .nth(1)
            .and_then(|rest| rest.split(") ->").next())
            .unwrap_or_else(|| panic!("{name} is not an async command"));
        for key in args.as_object().unwrap().keys() {
            assert!(signature.contains(&format!("{key}: ")), "{name}: no {key}");
        }
        let body = shell.split(&format!("\nfn {name}(")).nth(1).unwrap();
        let body = body.split("\n}").next().unwrap();
        assert!(
            body.contains(&format!("app.{name}(")) || body.contains(&format!("App::{name})")),
            "{name} calls something else: {body}"
        );
    }
    for name in WHILE_RUNNING {
        assert!(
            handlers.contains(&format!(" {name},")),
            "{name} is not registered"
        );
        let body = shell.split(&format!("fn {name}(")).nth(1).unwrap();
        let body = body.split("\n}").next().unwrap();
        assert!(!body.contains("Core"), "{name} waits for the app: {body}");
        let method = name.strip_prefix("import_").unwrap();
        let (_, body) = body.split_once("{\n").unwrap();
        assert_eq!(body.trim(), format!("imports.{method}()"), "{name}");
    }
    assert!(
        shell.contains(".emit(\"import:progress\", progress)"),
        "no import:progress event"
    );
    // The control the shell keeps is the app's own.
    for wiring in ["= core.import_control();", "app.manage(imports);"] {
        assert!(shell.contains(wiring), "no `{wiring}`");
    }
}
