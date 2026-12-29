//! Acceptance tests for a PDF statement through the commands (REQ-521). What its rows are is proved
//! in `mrk-import`.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_fixtures::{PdfFile, PdfLayout, PdfLock, PdfOptions, pdf_statement};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const PASSWORD: &str = "clave-de-prueba-481";

struct Env {
    dir: PathBuf,
    app: App,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-p2-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut app = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
        let input = json!({ "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" });
        dispatch(&mut app, "household_create", json!({ "input": input })).unwrap();
        Self { dir, app }
    }
    fn write(&self, name: &str, content: &[u8]) -> String {
        let path = self.dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn account(&mut self, name: &str, currency: &str) -> String {
        let input = json!({ "name": name, "kind": "checking", "currency": currency });
        let account = self.call("account_create", input).unwrap();
        account["id"].as_str().unwrap().to_owned()
    }
    fn imports(&mut self) -> Vec<Value> {
        let imports = dispatch(&mut self.app, "import_list", json!({})).unwrap();
        imports.as_array().unwrap().clone()
    }
    /// Stages a PDF with the format chosen in `profile`.
    fn stage(&mut self, file: &[u8], account: &str, profile: Value) -> Result<Value, ApiError> {
        let path = self.write("cartola.pdf", file);
        let input = json!({ "path": path, "accountId": account, "profile": profile,
            "password": PASSWORD });
        self.call("import_stage", input)
    }
    /// The formats that a PDF is in.
    fn formats(&mut self, file: &[u8]) -> Vec<Value> {
        let path = self.write("otra.pdf", file);
        let input = json!({ "path": path, "password": PASSWORD });
        let detected = self.call("import_detect", input).unwrap();
        detected["profiles"].as_array().unwrap().clone()
    }
    fn call(&mut self, name: &str, input: Value) -> Result<Value, ApiError> {
        dispatch(&mut self.app, name, json!({ "input": input }))
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn statement(layout: PdfLayout, is_locked: bool) -> PdfFile {
    let options = PdfOptions {
        password: is_locked.then_some((PdfLock::Rc4With40Bits, PASSWORD)),
        ..PdfOptions::default()
    };
    pdf_statement(layout, &options)
}

/// The date, text and amount of each row of a preview.
fn rows(preview: &Value) -> Vec<(String, String, String)> {
    let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
    let row = |r: &Value| {
        let amount = text(&r["amount"]["minor"]);
        (text(&r["date"]), text(&r["description"]), amount)
    };
    preview["rows"]
        .as_array()
        .unwrap()
        .iter()
        .map(row)
        .collect()
}

#[test]
fn ac17_a_pdf_answers_its_rows_and_its_sums_without_a_mapping() {
    let mut env = Env::new("rows");
    for layout in PdfLayout::ALL {
        let file = statement(layout, layout.is_locked());
        let path = env.write("cartola.pdf", &file.bytes);
        let mut input = json!({ "path": path });
        if layout.is_locked() {
            input["password"] = json!(PASSWORD);
        }
        let detected = env.call("import_detect", input.clone()).unwrap();
        assert_eq!(detected["format"], "pdf", "{layout:?}");
        assert_eq!(
            (&detected["mapping"], &detected["sheets"]),
            (&json!(null), &json!([]))
        );

        let wanted: Vec<_> = file
            .rows
            .iter()
            .map(|r| {
                let amount = r.amount_minor.unwrap().to_string();
                (r.date.unwrap().to_string(), r.text.clone(), amount)
            })
            .collect();
        assert_eq!(rows(&detected["preview"]), wanted, "{layout:?}");
        let checks = detected["preview"]["checks"].as_array().unwrap();
        assert_eq!(checks.len(), file.checks.len());
        assert!(checks.iter().all(|c| c["matches"] == true), "{checks:?}");

        assert_eq!(
            env.call("import_preview", input).unwrap(),
            detected["preview"]
        );
    }
}

#[test]
fn ac17_the_preview_says_which_sum_differs_and_when_there_are_none() {
    let mut env = Env::new("sums");
    let missing = PdfOptions {
        without: Some(1),
        ..PdfOptions::default()
    };
    let bytes = pdf_statement(PdfLayout::AccountTwo, &missing).bytes;
    let path = env.write("cartola.pdf", &bytes);
    let preview = env.call("import_preview", json!({ "path": path })).unwrap();
    let checks = preview["checks"].as_array().unwrap();
    let wrong: Vec<&Value> = checks.iter().filter(|c| c["matches"] == false).collect();
    assert_eq!(wrong.len(), 3);
    assert_eq!(
        (&wrong[0]["kind"], &wrong[0]["date"]),
        (&json!("day_balance"), &json!("2026-11-03"))
    );
    let minor = |c: &Value, side: &str| c[side]["minor"].as_str().unwrap().to_owned();
    assert_eq!(minor(wrong[0], "file"), "1889560");
    assert_eq!(minor(wrong[0], "read"), "1928010");

    let without = PdfOptions {
        has_no_totals: true,
        ..PdfOptions::default()
    };
    let bytes = pdf_statement(PdfLayout::AccountTwo, &without).bytes;
    let path = env.write("cartola.pdf", &bytes);
    let preview = env.call("import_preview", json!({ "path": path })).unwrap();
    assert_eq!(preview.get("checks"), Some(&json!(null)));
    assert_eq!(rows(&preview).len(), 11);
}

/// Each sum under its own name, for every movement, though only the first ones are shown.
#[test]
fn ac17_a_long_file_shows_its_first_rows_and_the_sums_of_all() {
    use mrk_fixtures::PdfCheckKind::*;
    let mut env = Env::new("long");
    let many = PdfOptions {
        many: Some(45),
        ..PdfOptions::default()
    };
    let missing = PdfOptions {
        without: Some(1),
        ..PdfOptions::default()
    };
    for (layout, options) in [
        (PdfLayout::AccountOne, many),
        (PdfLayout::AccountTwo, missing.clone()),
        (PdfLayout::CardOne, missing),
    ] {
        let file = pdf_statement(layout, &options);
        let path = env.write("cartola.pdf", &file.bytes);
        let preview = env.call("import_preview", json!({ "path": path })).unwrap();
        assert_eq!(rows(&preview).len(), file.rows.len().min(20), "{layout:?}");
        let text = |v: &Value| v.as_str().unwrap_or_default().to_owned();
        let said: Vec<_> = preview["checks"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| {
                (
                    text(&c["kind"]),
                    text(&c["file"]["minor"]),
                    text(&c["read"]["minor"]),
                )
            })
            .collect();
        let wanted = file.checks.iter().map(|c| {
            let kind = match c.kind {
                Billed => "billed",
                Charges => "charges",
                Credits => "credits",
                Closing => "closing",
                DayBalance(_) => "day_balance",
            };
            (
                kind.to_owned(),
                c.file_minor.to_string(),
                c.read_minor.to_string(),
            )
        });
        let (mut said, mut wanted) = (said, wanted.collect::<Vec<_>>());
        said.sort();
        wanted.sort();
        assert_eq!(said, wanted, "{layout:?}");
    }
}

#[test]
fn ac18_another_file_answers_as_before_and_asks_for_its_mapping() {
    let mut env = Env::new("others");
    let csv = b"Fecha;Detalle;Monto\n01/11/2026;Tienda Ficticia;-990\n";
    let path = env.write("movimientos.csv", csv);
    let detected = env.call("import_detect", json!({ "path": path })).unwrap();
    assert_eq!(detected["format"], "csv");
    assert_eq!(detected["mapping"]["dateColumn"], 0);
    // No sums are looked for in it, unlike in a PDF where they are not found.
    assert_eq!(detected["preview"]["checks"], json!([]));
    let unmapped = env
        .call("import_preview", json!({ "path": path }))
        .unwrap_err();
    assert_eq!(unmapped.code, ErrorCode::Validation);
    assert_eq!(unmapped.fields.unwrap()["mapping"], "errors.field.required");
}

/// Another month of a layout.
fn next_month(layout: PdfLayout) -> PdfFile {
    let options = PdfOptions {
        crosses_year: true,
        ..PdfOptions::default()
    };
    pdf_statement(layout, &options)
}

#[test]
fn ac19_a_layout_already_used_answers_its_last_account() {
    let mut env = Env::new("formats");
    let (first, second) = (
        env.account("Cuenta Ficticia", "CLP"),
        env.account("Otra", "CLP"),
    );
    let layout = PdfLayout::AccountTwo;
    let file = statement(layout, false);
    assert_eq!(env.formats(&file.bytes), [] as [Value; 0]);

    let built_in = json!({ "type": "built_in" });
    let batch = env.stage(&file.bytes, &first, built_in.clone()).unwrap();
    assert_eq!(batch["accountId"], json!(first));
    assert_eq!(batch["counts"]["all"], json!(file.rows.len()));

    let month = next_month(layout).bytes;
    let formats = env.formats(&month);
    assert_eq!(formats.len(), 1);
    let id = formats[0]["id"].clone();
    assert_eq!(batch["profileId"], id);
    let wanted = json!({ "id": id, "name": "Cuenta Ficticia (PDF)", "scope": "device",
        "kind": "statement", "mapping": null, "lastAccountId": first });
    assert_eq!(formats[0], wanted);
    // What is kept names its layout: no bank, and no part of an account's number.
    let raw = Store::open(&env.dir.join("mrkrabs.sqlite")).unwrap();
    let kept: Vec<Option<String>> = raw
        .connection()
        .query_row(
            "SELECT p.format, p.parser_kind, p.bank, p.doc_type, p.mapping_json, b.extractor \
             FROM import_profile p JOIN import_batch b ON b.profile_id = p.id",
            [],
            |r| (0..6).map(|i| r.get(i)).collect(),
        )
        .unwrap();
    let wanted = [
        "pdf",
        "builtin",
        "account_two",
        "account_statement",
        "",
        "builtin",
    ];
    let kept: Vec<String> = kept.into_iter().map(Option::unwrap_or_default).collect();
    assert_eq!(kept, wanted);
    drop(raw);
    // Another layout is another format.
    let other = statement(PdfLayout::AccountOne, false).bytes;
    assert_eq!(env.formats(&other), [] as [Value; 0]);

    // The saved one, with another account: the last one used is the one that stays.
    let saved = json!({ "type": "saved", "id": id });
    let batch = env.stage(&month, &second, saved).unwrap();
    assert_eq!(env.formats(&month)[0]["lastAccountId"], json!(second));
    let moved = json!({ "batchId": batch["id"], "accountId": first });
    env.call("import_account_set", moved).unwrap();
    assert_eq!(env.formats(&month)[0]["lastAccountId"], json!(first));

    // Asked for again, it is the same one.
    env.stage(&month, &second, built_in).unwrap();
    let formats = env.formats(&month);
    assert_eq!((formats.len(), &formats[0]["id"]), (1, &id));
}

/// DEC-549 and DEC-550: the latest choice wins, and stays when its review is gone.
#[test]
fn ac19_the_account_last_chosen_for_a_layout_is_kept() {
    let mut env = Env::new("last");
    let layout = PdfLayout::CardTwo;
    let accounts = ["Una", "Dos", "Tres"].map(|name| env.account(name, "CLP"));
    let built_in = json!({ "type": "built_in" });
    let (file, month) = (statement(layout, false).bytes, next_month(layout).bytes);
    let last = |env: &mut Env| env.formats(&month)[0]["lastAccountId"].clone();

    let older = env.stage(&file, &accounts[0], built_in.clone()).unwrap();
    let newer = env.stage(&month, &accounts[1], built_in.clone()).unwrap();
    assert_eq!(last(&mut env), json!(accounts[1]));
    let moved = json!({ "batchId": older["id"], "accountId": accounts[2] });
    env.call("import_account_set", moved).unwrap();
    assert_eq!(last(&mut env), json!(accounts[2]), "an older review moved");

    env.stage(&month, &accounts[1], built_in).unwrap();
    for review in env.imports() {
        let id = json!({ "id": review["id"] });
        dispatch(&mut env.app, "import_discard", id).unwrap();
    }
    assert_eq!(env.imports(), [] as [Value; 0], "{}", newer["id"]);
    assert_eq!(last(&mut env), json!(accounts[1]), "every review discarded");
    let listed = dispatch(&mut env.app, "import_profile_list", json!({})).unwrap();
    assert_eq!(listed[0]["lastAccountId"], json!(accounts[1]));

    // One that can't take an import isn't offered.
    let archive = json!({ "id": accounts[1] });
    dispatch(&mut env.app, "account_archive", archive).unwrap();
    assert_eq!(last(&mut env), json!(null));
}

#[test]
fn ac19_a_format_of_a_pdf_is_renamed_and_deleted_as_any_other() {
    let mut env = Env::new("manage");
    let account = env.account("Cuenta Ficticia", "CLP");
    let built_in = json!({ "type": "built_in" });
    let bytes = |layout| statement(layout, false).bytes;
    env.stage(&bytes(PdfLayout::AccountOne), &account, built_in.clone())
        .unwrap();
    // Two layouts of the same account: no two formats have one name.
    env.stage(&bytes(PdfLayout::AccountTwo), &account, built_in.clone())
        .unwrap();
    let format = env.formats(&bytes(PdfLayout::AccountTwo)).remove(0);
    assert_eq!(format["name"], "Cuenta Ficticia (PDF) 2");

    let mut input = json!({ "id": format["id"], "name": "Cartola", "scope": "device" });
    let renamed = env.call("import_profile_save", input.clone()).unwrap();
    assert_eq!(
        (&renamed["name"], &renamed["mapping"]),
        (&json!("Cartola"), &json!(null))
    );
    assert_eq!(env.formats(&bytes(PdfLayout::AccountTwo)), [renamed]);
    // It has no columns to change.
    input["mapping"] = json!({ "format": "pdf", "sheet": null, "encoding": null,
        "delimiter": null, "headerRow": 0, "dateColumn": 0, "dateFormat": "dd/mm/yyyy",
        "descriptionColumn": 1, "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": null });
    input["path"] = json!(env.write("cartola.pdf", &bytes(PdfLayout::AccountTwo)));
    let refused = |e: ApiError| (e.code, e.fields.unwrap_or_default());
    let one = |field: &str, reason: &str| {
        let reason = format!("errors.field.{reason}");
        [(field.to_owned(), reason)].into_iter().collect()
    };
    let error = env.call("import_profile_save", input.clone()).unwrap_err();
    assert_eq!(
        refused(error),
        (ErrorCode::Validation, one("mapping", "notAllowed"))
    );
    // Nor is a PDF given some.
    input.as_object_mut().unwrap().remove("id");
    input["name"] = json!("Otra cartola");
    let error = env.call("import_profile_save", input.clone()).unwrap_err();
    assert_eq!(
        refused(error),
        (ErrorCode::Validation, one("mapping.format", "notAllowed"))
    );
    let new = json!({ "type": "new", "name": "Nueva", "scope": "device",
        "mapping": input["mapping"] });
    let error = env
        .stage(&bytes(PdfLayout::AccountTwo), &account, new)
        .unwrap_err();
    assert_eq!(
        refused(error),
        (ErrorCode::Validation, one("mapping.format", "notAllowed"))
    );

    let id = json!({ "id": format["id"] });
    dispatch(&mut env.app, "import_profile_delete", id).unwrap();
    assert_eq!(env.formats(&bytes(PdfLayout::AccountTwo)), [] as [Value; 0]);
    // The next import keeps one again.
    env.stage(&bytes(PdfLayout::AccountTwo), &account, built_in)
        .unwrap();
    assert_eq!(env.formats(&bytes(PdfLayout::AccountTwo)).len(), 1);
}

#[test]
fn ac19_a_format_goes_only_with_its_own_files() {
    let mut env = Env::new("mismatch");
    let (pesos, dollars) = (env.account("Pesos", "CLP"), env.account("Dólares", "USD"));
    let built_in = json!({ "type": "built_in" });
    let card = statement(PdfLayout::CardTwo, false).bytes;
    let batch = env.stage(&card, &pesos, built_in.clone()).unwrap();
    let saved = json!({ "type": "saved", "id": batch["profileId"] });
    let refused = |e: ApiError| {
        let fields = e.fields.unwrap_or_default().into_iter().collect::<Vec<_>>();
        (e.code, fields)
    };
    let one =
        |field: &str, reason: &str| vec![(field.to_owned(), format!("errors.field.{reason}"))];

    // Another layout, a file that is no PDF, and an account in another currency.
    let other = statement(PdfLayout::CardOne, false).bytes;
    let error = env.stage(&other, &pesos, saved).unwrap_err();
    assert_eq!(
        refused(error),
        (ErrorCode::Validation, one("profile", "invalid"))
    );
    let error = env.stage(&card, &dollars, built_in.clone()).unwrap_err();
    assert_eq!(
        refused(error),
        (
            ErrorCode::CurrencyMismatch,
            one("accountId", "currencyMismatch")
        )
    );
    let csv = env.write(
        "m.csv",
        b"Fecha;Detalle;Monto\n01/11/2026;Tienda Ficticia;-990\n",
    );
    let input = json!({ "path": csv, "accountId": pesos, "profile": built_in });
    let error = env.call("import_stage", input).unwrap_err();
    assert_eq!(
        refused(error),
        (ErrorCode::Validation, one("profile", "notAllowed"))
    );
    // Without its columns, that is what a file needs first, whatever its account.
    let unknown = "01a2b0cd-0000-7000-8000-000000000000";
    let input = json!({ "path": csv, "accountId": unknown });
    let error = env.call("import_preview", input).unwrap_err();
    let required = (ErrorCode::Validation, one("mapping", "required"));
    assert_eq!(refused(error), required);

    // Columns are refused, not ignored, and so is an account in another currency.
    let path = env.write("cartola.pdf", &card);
    let columns = json!({ "format": "csv", "sheet": null, "encoding": "utf8",
        "delimiter": ";", "headerRow": 1, "dateColumn": 0, "dateFormat": "dd/mm/yyyy",
        "descriptionColumn": 1, "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": null });
    let changed = json!({ "type": "saved", "id": batch["profileId"], "mapping": columns });
    let error = env.stage(&card, &pesos, changed).unwrap_err();
    let not_allowed = (ErrorCode::Validation, one("mapping", "notAllowed"));
    assert_eq!(refused(error), not_allowed);
    let input = json!({ "path": path, "mapping": columns });
    let error = env.call("import_preview", input).unwrap_err();
    assert_eq!(refused(error), not_allowed);
    let input = json!({ "path": path, "accountId": dollars });
    let error = env.call("import_preview", input).unwrap_err();
    let currency = one("accountId", "currencyMismatch");
    assert_eq!(refused(error), (ErrorCode::CurrencyMismatch, currency));
    let input = json!({ "path": path, "accountId": pesos });
    assert!(env.call("import_preview", input).is_ok());
    assert_eq!(env.imports().len(), 1);
}

#[derive(Clone, Default)]
struct Sink(Arc<Mutex<Vec<u8>>>);

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend(bytes);
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn ac27_the_password_is_in_no_error_log_or_table() {
    let sink = Sink::default();
    let writer = sink.clone();
    let log = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::new("trace"))
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    let mut env = Env::new("privacy");
    let card = env.account("Tarjeta", "CLP");
    let path = env.write("cartola.pdf", &statement(PdfLayout::CardOne, true).bytes);
    let mut said = String::new();
    tracing::subscriber::with_default(log, || {
        for command in ["import_detect", "import_preview", "import_stage"] {
            let mut errors = Vec::new();
            for password in [
                json!(null),
                json!("clave-mala-352"),
                json!([PASSWORD]),
                json!({ "text": PASSWORD }),
                json!(481_352),
                json!(PASSWORD.repeat(8)),
            ] {
                let mut input = json!({ "path": path, "password": password });
                if command == "import_stage" {
                    input["accountId"] = json!(card);
                    input["profile"] = json!({ "type": "built_in" });
                }
                let error = env.call(command, input).unwrap_err();
                said += &format!("{error} {error:?} {}", json!(error));
                let file = error.fields.as_ref().and_then(|f| f.get("file").cloned());
                errors.push((error.code, file));
            }
            let reason = |name: &str| Some(format!("errors.import.{name}"));
            assert_eq!(
                errors,
                [
                    (ErrorCode::ImportParse, reason("passwordNeeded")),
                    (ErrorCode::ImportParse, reason("passwordWrong")),
                    (ErrorCode::Validation, None),
                    (ErrorCode::Validation, None),
                    (ErrorCode::Validation, None),
                    // No PDF has one so long.
                    (ErrorCode::ImportParse, reason("passwordWrong")),
                ],
                "{command}"
            );
            let mut right = json!({ "path": path, "password": PASSWORD });
            if command == "import_stage" {
                right["accountId"] = json!(card);
                right["profile"] = json!({ "type": "built_in" });
            }
            said += &env.call(command, right).unwrap().to_string();
        }
    });
    said += &String::from_utf8_lossy(&sink.0.lock().unwrap());
    for entry in std::fs::read_dir(&env.dir).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_none_or(|e| e != "pdf") {
            said += &String::from_utf8_lossy(&std::fs::read(path).unwrap());
        }
    }
    for word in [PASSWORD, "clave-mala", "481352"] {
        assert!(!said.contains(word), "{word}");
    }
}

/// DEC-548: the review shows the same sums as the preview, also after it is moved or edited, and
/// they go with it.
#[test]
fn ac17_a_review_keeps_the_files_sums_until_it_is_discarded() {
    let mut env = Env::new("kept-sums");
    let (one, two) = (env.account("Una", "CLP"), env.account("Otra", "CLP"));
    let options = |without, has_no_totals| PdfOptions {
        without,
        has_no_totals,
        ..PdfOptions::default()
    };
    for layout in PdfLayout::ALL {
        for options in [
            options(None, false),
            options(Some(1), false),
            options(None, true),
        ] {
            let bytes = pdf_statement(layout, &options).bytes;
            let path = env.write("cartola.pdf", &bytes);
            let preview = env.call("import_preview", json!({ "path": path })).unwrap();
            let wanted = &preview["checks"];
            assert_eq!(wanted.is_null(), options.has_no_totals, "{layout:?}");

            let staged = env
                .stage(&bytes, &one, json!({ "type": "built_in" }))
                .unwrap();
            assert_eq!(staged.get("checks"), Some(wanted), "{layout:?}");
            let id = staged["id"].as_str().unwrap().to_owned();
            let query = json!({ "query": { "batchId": id, "filter": "all" } });
            let page = dispatch(&mut env.app, "import_rows", query).unwrap();
            let skip = json!({ "batchId": id, "rows": { "type": "ids", "ids": [page["items"][0]["id"]] },
                "patch": { "choice": { "type": "skip" } } });
            env.call("import_rows_update", skip).unwrap();
            let moved = json!({ "batchId": id, "accountId": two });
            let moved = env.call("import_account_set", moved).unwrap();
            assert_eq!(moved.get("checks"), Some(wanted), "{layout:?}");
            // As its warnings, only the review itself says them.
            assert_eq!(env.imports()[0]["checks"], json!([]));

            dispatch(&mut env.app, "import_discard", json!({ "id": id })).unwrap();
            let store = Store::open(&env.dir.join("mrkrabs.sqlite")).unwrap();
            let left = "SELECT count(*) FROM import_batch_local";
            let left = store
                .connection()
                .query_row(left, [], |r| r.get::<_, i64>(0));
            assert_eq!(left.unwrap(), 0);
        }
    }
}

/// Commit (REQ-512) records a PDF's rows and leaves none of its sums, in the database file either.
#[test]
fn ac17_a_committed_import_keeps_none_of_the_files_sums() {
    let food = mr_krabs_core::seed::seed_id("expense.food");
    for layout in PdfLayout::ALL {
        let mut env = Env::new("cleared-sums");
        let account = env.account("Una", "CLP");
        let bytes = statement(layout, false).bytes;
        let staged = env.stage(&bytes, &account, json!({ "type": "built_in" }));
        let id = staged.unwrap()["id"].clone();
        let all = json!({ "type": "filter", "filter": "all", "exceptIds": [] });
        let recorded = json!({ "batchId": id, "rows": all,
            "patch": { "choice": { "type": "create" }, "categoryId": food } });
        env.call("import_rows_update", recorded).unwrap();
        let holds_sums = |env: &Env| {
            let files = ["mrkrabs.sqlite", "mrkrabs.sqlite-wal"].map(|f| env.dir.join(f));
            files.iter().any(|f| {
                let bytes = std::fs::read(f).unwrap_or_default();
                bytes.windows(10).any(|w| w == b"file_minor")
            })
        };
        assert!(holds_sums(&env), "{layout:?}");

        let done = dispatch(&mut env.app, "import_commit", json!({ "id": id })).unwrap();
        assert_eq!(done["type"], "committed", "{layout:?}: {done}");
        assert_eq!(done["batch"]["checks"], json!([]), "{layout:?}");
        let store = Store::open(&env.dir.join("mrkrabs.sqlite")).unwrap();
        let kept = "SELECT count(*) FROM import_batch_local WHERE checks_json IS NOT NULL";
        let kept = store
            .connection()
            .query_row(kept, [], |r| r.get::<_, i64>(0));
        assert_eq!(kept.unwrap(), 0, "{layout:?}");
        assert!(!holds_sums(&env), "{layout:?}");
    }
}

#[test]
fn ac17_a_review_of_another_file_has_no_sums_to_compare() {
    let mut env = Env::new("other-sums");
    let account = env.account("Una", "CLP");
    let csv = "Fecha;Detalle;Monto\n03/12/2026;Tienda Ficticia;-1.000\n";
    let path = env.write("cartola.csv", csv.as_bytes());
    let mapping = json!({
        "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",", "categoryColumn": null, "installmentColumn": null,
        "balanceColumn": null
    });
    let profile = json!({ "type": "new", "name": "banco", "scope": "device", "mapping": mapping });
    let input = json!({ "path": path, "accountId": account, "profile": profile });
    let staged = env.call("import_stage", input).unwrap();
    assert_eq!(staged.get("checks"), Some(&json!([])));
}

/// They only inform, so without them the review says that they were not found, and nothing else
/// changes. What is stored is a file's, so nobody repeats it.
#[test]
fn ac27_sums_that_cannot_be_read_never_close_a_review() {
    let mut env = Env::new("bad-sums");
    let (one, two) = (env.account("Una", "CLP"), env.account("Otra", "CLP"));
    let bytes = statement(PdfLayout::AccountTwo, false).bytes;
    let staged = env
        .stage(&bytes, &one, json!({ "type": "built_in" }))
        .unwrap();
    let id = &staged["id"];
    let query = json!({ "query": { "batchId": id, "filter": "all" } });
    let page = dispatch(&mut env.app, "import_rows", query).unwrap();
    let skip = json!({ "batchId": id, "rows": { "type": "ids", "ids": [page["items"][0]["id"]] },
        "patch": { "choice": { "type": "skip" } } });
    let store = Store::open(&env.dir.join("mrkrabs.sqlite")).unwrap();
    let sum = |kind: &str, date: &str| {
        format!(r#"[{{"kind":"{kind}","date":{date},"file_minor":1,"read_minor":2}}]"#)
    };
    for stored in [
        // A review of a PDF from before they were kept.
        None,
        Some(String::new()),
        Some("RESERVADO".to_owned()),
        Some(r#"[{"kind":"billed"}]"#.to_owned()),
        Some(sum("RESERVADO", "null")),
        Some(sum("day_balance", "\"RESERVADO\"")),
        Some(sum("day_balance", "null")),
    ] {
        let sql = "UPDATE import_batch_local SET checks_json = ?1";
        store.connection().execute(sql, [&stored]).unwrap();
        let read = dispatch(&mut env.app, "import_get", json!({ "id": id })).unwrap();
        assert_eq!(read.get("checks"), Some(&Value::Null), "{stored:?}");
        assert!(!read.to_string().contains("RESERVADO"), "{stored:?}");
        env.call("import_rows_update", skip.clone()).unwrap();
        for account in [&two, &one] {
            let moved = json!({ "batchId": id, "accountId": account });
            let moved = env.call("import_account_set", moved).unwrap();
            assert_eq!(moved.get("checks"), Some(&Value::Null), "{stored:?}");
        }
    }
    dispatch(&mut env.app, "import_discard", json!({ "id": id })).unwrap();
}

/// REQ-516 (DEC-559): a card's totals leave its payments out, and the review says so for every PDF
/// of a card: by its sums, its layout or, without either, its account.
#[test]
fn a_review_says_when_the_files_totals_leave_payments_out() {
    let mut env = Env::new("payments-out");
    let bank = env.account("Banco", "CLP");
    let card = json!({ "name": "Tarjeta", "kind": "credit_card", "currency": "CLP" });
    let card = env.call("account_create", card).unwrap()["id"].clone();
    let card = card.as_str().unwrap().to_owned();
    for layout in PdfLayout::ALL {
        let is_card = matches!(layout, PdfLayout::CardOne | PdfLayout::CardTwo);
        for has_no_totals in [false, true] {
            let options = PdfOptions {
                has_no_totals,
                ..PdfOptions::default()
            };
            let bytes = pdf_statement(layout, &options).bytes;
            let staged = env
                .stage(&bytes, &bank, json!({ "type": "built_in" }))
                .unwrap();
            let case = format!("{layout:?}, no totals: {has_no_totals}");
            assert_eq!(staged["totalsExcludePayments"], is_card, "{case}");
            let id = &staged["id"];
            let read = dispatch(&mut env.app, "import_get", json!({ "id": id })).unwrap();
            assert_eq!(read["totalsExcludePayments"], is_card, "{case}");

            let moved = json!({ "batchId": id, "accountId": card });
            let moved = env.call("import_account_set", moved).unwrap();
            let wanted = is_card || has_no_totals;
            assert_eq!(moved["totalsExcludePayments"], wanted, "{case}, on a card");
            dispatch(&mut env.app, "import_discard", json!({ "id": id })).unwrap();
        }
    }
}

/// F42: a card's PDF says so also after its format was deleted.
#[test]
fn totals_leave_payments_out_without_the_format_that_read_them() {
    let mut env = Env::new("payments-out-deleted");
    let bank = env.account("Banco", "CLP");
    let options = PdfOptions {
        has_no_totals: true,
        ..PdfOptions::default()
    };
    let bytes = pdf_statement(PdfLayout::CardOne, &options).bytes;
    let staged = env
        .stage(&bytes, &bank, json!({ "type": "built_in" }))
        .unwrap();
    assert_eq!(staged["totalsExcludePayments"], true);
    let list = dispatch(&mut env.app, "import_list", json!({})).unwrap();
    assert_eq!(list[0]["totalsExcludePayments"], false);
    let format = json!({ "id": staged["profileId"] });
    dispatch(&mut env.app, "import_profile_delete", format).unwrap();
    let read = dispatch(&mut env.app, "import_get", json!({ "id": staged["id"] })).unwrap();
    assert_eq!(read["totalsExcludePayments"], true);
    // Its lines read as in the review.
    let path = env.write("tarjeta.pdf", &bytes);
    let preview = env.call("import_preview", json!({ "path": path })).unwrap();
    for row in preview["rows"].as_array().unwrap() {
        let amount = &row["amount"];
        let is_charge = amount["minor"].as_str().unwrap().starts_with('-');
        let sign = if is_charge { '\u{2212}' } else { '+' };
        assert!(
            amount["display"].as_str().unwrap().starts_with(sign),
            "{amount}"
        );
    }
}
