//! Acceptance tests for M5's contract (REQ-500, C0), through `commands::dispatch` and the files
//! both shells and the client are built from. The database is read back through a second
//! connection to the same file.

use std::path::{Path, PathBuf};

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
    /// Every table with its number of rows, the change log included.
    fn counts(&self) -> Vec<(String, i64)> {
        let raw = self.raw();
        raw.table_names()
            .unwrap()
            .into_iter()
            .map(|t| {
                let n = raw
                    .connection()
                    .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| r.get(0))
                    .unwrap();
                (t, n)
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

/// Documented arguments for every M5 command that needs the app (stubs until their slice).
fn stub_calls() -> Vec<(&'static str, Value)> {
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
            "import_workbook_stage",
            json!({ "input": { "path": "/nonexistent/casa.xlsx", "year": 2026, "accountId": "a", "budgetScope": "household",
                               "replacesBatchId": "b" } }),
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
            } } }),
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
            json!({ "input": { "batchId": "b", "budgetScope": "household",
                               "labels": [{ "name": "Fondo", "kind": "savings", "savingsAccountId": "s", "accountId": "a" }],
                               "months": [{ "period": "2026-11", "isIncluded": true }],
                               "budgets": [{ "rowId": "g", "useFile": true }] } }),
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

/// Tracer bullet.
#[test]
fn import_list_is_catalogued_and_answers_not_implemented() {
    assert!(COMMANDS.contains(&"import_list"));
    let r = dispatch(
        &mut App::open_in_memory().unwrap(),
        "import_list",
        json!({}),
    );
    assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{r:?}");
}

#[test]
fn the_catalogue_gains_the_36_m5_commands_and_each_dispatches() {
    let calls = stub_calls();
    assert_eq!(calls.len() + WHILE_RUNNING.len(), 36);
    let mut app = App::open_in_memory().unwrap();
    for name in calls.iter().map(|(n, _)| *n).chain(WHILE_RUNNING) {
        let listed = COMMANDS.iter().filter(|c| **c == name).count();
        assert_eq!(listed, 1, "{name} in COMMANDS");
    }
    for (name, args) in calls {
        let r = dispatch(&mut app, name, args);
        assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{name}: {r:?}");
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

#[test]
fn m5_stubs_write_nothing_before_and_after_onboarding() {
    let db = Db::new("stubs");
    for mut app in [db.app(), db.onboarded()] {
        let before = db.counts();
        for (name, args) in stub_calls() {
            let r = dispatch(&mut app, name, args);
            assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{name}: {r:?}");
            assert_eq!(db.counts(), before, "{name} wrote");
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
    for (name, args) in stub_calls() {
        let Some(key) = args.as_object().unwrap().keys().next().cloned() else {
            continue; // takes no arguments
        };
        refused(name, json!({}));
        refused(name, json!({ key.clone(): 1 }));
        if key != "id" {
            let mut extra = args.clone();
            extra[&key]["nope"] = json!(1);
            refused(name, extra);
        }
    }
    // A card statement in a workbook sheet, and a rule used on the open review, are accepted
    // shapes: past validation, they reach the stub.
    let with = |name: &str, pointer: &str, value: Value| {
        let (_, mut args) = stub_calls().into_iter().find(|(n, _)| *n == name).unwrap();
        *args.pointer_mut(pointer).unwrap() = value;
        args
    };
    let sheet = json!({
        "format": "xlsx", "sheet": "Hoja 1", "headerRow": 0,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "positive" },
        "decimalSeparator": ","
    });
    let mut on_review = with("rule_save", "/input/name", json!("Súper"));
    on_review["input"]["reviewId"] = json!("b");
    for (name, args) in [
        (
            "import_preview",
            with("import_preview", "/input/mapping", sheet),
        ),
        ("rule_save", on_review),
        (
            "import_stage",
            json!({ "input": { "path": "/nonexistent/nov.csv", "accountId": "a",
            "profile": { "type": "saved", "id": "p" } } }),
        ),
        (
            "import_rows_update",
            with(
                "import_rows_update",
                "/input/patch",
                json!({
                    "firstDueMonth": "2027-01", "choice": { "type": "installment_purchase" }
                }),
            ),
        ),
        (
            "rule_propose",
            json!({ "input": { "type": "entry", "entryId": "e" } }),
        ),
    ] {
        let r = dispatch(&mut app, name, args);
        assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{name}: {r:?}");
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
        let (_, mut args) = stub_calls().into_iter().find(|(n, _)| *n == name).unwrap();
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
    refused("rule_save", nested("rule_save", "/input/conditions/0"));
    refused("rule_save", nested("rule_save", "/input/actions/0"));
}

#[test]
fn a_refund_is_not_implemented_before_any_lookup_and_cannot_be_shared() {
    let db = Db::new("refund");
    let mut app = db.onboarded();
    let refund = json!({
        "type": "refund", "accountId": "nope", "categoryId": "nope",
        "amount": { "amount": "5.000", "currency": "CLP" }, "date": "2026-12-01",
        "description": "Cambio", "memo": ""
    });
    let before = db.counts();
    for (name, args) in [
        ("tx_create", json!({ "input": refund })),
        ("tx_update", json!({ "id": "nope", "input": refund })),
    ] {
        let r = dispatch(&mut app, name, args.clone());
        assert_eq!(code(&r), Some(ErrorCode::NotImplemented), "{name}: {r:?}");
        for key in ["split", "attributedMemberId"] {
            let mut args = args.clone();
            args["input"][key] = json!({ "mode": "equal", "parts": [] });
            let r = dispatch(&mut app, name, args);
            assert_eq!(code(&r), Some(ErrorCode::Validation), "{name} {key}: {r:?}");
        }
    }
    // An expense with the same unknown account is still looked up.
    let mut expense = refund.clone();
    expense["type"] = json!("expense");
    let r = dispatch(&mut app, "tx_create", json!({ "input": expense }));
    assert!(
        r.is_err() && code(&r) != Some(ErrorCode::NotImplemented),
        "{r:?}"
    );
    assert_eq!(db.counts(), before);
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
         INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,hlc,hlc_device) VALUES
             ('ph','Hogar','csv','mapping','{{}}','household',1,'a'), ('pd','Mac','csv','mapping','{{}}','device',1,'a');
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device) VALUES
             ('mh','ph','super','Súper','{from}',1,'a'), ('md','pd','super','Súper','{from}',1,'a');
         INSERT INTO import_batch (id,profile_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
             VALUES ('b','pd','x.csv','00','mapping','staged','2026-12-01',0,'');
         INSERT INTO import_row (id,batch_id,row_no,category_id,interest_category_id) VALUES ('r','b',1,'{from}','{from}');
         INSERT INTO import_label (batch_id,name_key,name,kind,category_id) VALUES ('b','super','Súper','expense','{from}');
         INSERT INTO import_budget_row (id,batch_id,row_no,kind,period,source_category,category_id,amount_minor,currency_code)
             VALUES ('g','b',1,'budget','2026-12','Súper','{from}',1000,'CLP');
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
    let seq = db.lines("SELECT CAST(ifnull(max(seq), 0) AS TEXT) FROM change_log")[0].clone();
    app.category_delete(&from, Some(&into)).unwrap();

    assert_eq!(
        db.lines(
            "SELECT category_id FROM rule_action UNION ALL SELECT category_id FROM import_category_mapping
             UNION ALL SELECT category_id FROM import_row UNION ALL SELECT interest_category_id FROM import_row
             UNION ALL SELECT category_id FROM import_budget_row UNION ALL SELECT category_id FROM import_label"
        ),
        vec![into.clone(); 8]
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
            "rule_action|ad|private",
            "rule_action|ah|household",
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
    ] {
        db.run(&insert);
        let e = app.category_delete(&cinema, None).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{table}: {e}");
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

#[test]
fn m5_wire_types_carry_money_as_money_dto_and_never_a_raw_row() {
    let source = repo_file("packages/api-client/src/bindings.ts");
    for name in [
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
        "RuleDto",
        "RuleSaveDto",
        "RuleApplyPreviewDto",
        "RuleApplyDto",
        "RuleProposalDto",
        "ImportMappingDto",
        "IgnoredSuggestionDto",
        "ImportProgressDto",
    ] {
        let body = binding(&source, name);
        for banned in ["raw", "_minor", "Minor", "sha256"] {
            assert!(!body.contains(banned), "{name} carries {banned}: {body}");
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
            vec![
                "\"committed\"",
                "\"needs_review\"",
                "rowIds: string[]",
                "budgetsChanged: boolean",
            ],
        ),
        ("RuleApplyPreviewDto", vec!["token: string"]),
        ("ImportDetectDto", vec!["openBatchId: string | null"]),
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
                "budgetCount: number",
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
            ],
        ),
        (
            "UnknownCategoryDto",
            vec![
                "chargeCount: number",
                "creditCount: number",
                "suggestedKind: ",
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
        ("ImportMappingDto", vec!["appliesTo: "]),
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
                "budgetCount: number",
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
        ("RuleApplyDto", vec!["changed: number", "skipped: number"]),
        (
            "RuleProposalDto",
            vec![
                "text: string",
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
            ],
        ),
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
    for (name, args) in stub_calls() {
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
    }
    for name in WHILE_RUNNING {
        assert!(
            handlers.contains(&format!(" {name},")),
            "{name} is not registered"
        );
        let body = shell.split(&format!("fn {name}(")).nth(1).unwrap();
        let body = body.split("\n}").next().unwrap();
        assert!(!body.contains("Core"), "{name} waits for the app: {body}");
    }
    assert!(
        shell.contains(".emit(\"import:progress\""),
        "no import:progress event"
    );
}
