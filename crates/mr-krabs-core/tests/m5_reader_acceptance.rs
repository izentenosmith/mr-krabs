//! Acceptance tests for the five commands that read a bank's file and keep its format (REQ-504,
//! REQ-505), through `commands::dispatch`. What a file's rows are is proved in `mrk-import`.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_fixtures::{self as files, Fixture, Layout};
use mrk_store::Store;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

const SEED: u64 = 20_261_224;

struct Env {
    dir: PathBuf,
    app: Option<App>,
}

impl Env {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("mrk-p1-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let mut env = Self { dir, app: None };
        env.reopen();
        env.ok(
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        );
        env
    }
    fn reopen(&mut self) {
        self.app = None;
        self.app = Some(App::open(&self.dir.join("mrkrabs.sqlite")).unwrap());
    }
    fn call(&mut self, name: &str, args: Value) -> Result<Value, ApiError> {
        dispatch(self.app.as_mut().unwrap(), name, args)
    }
    fn ok(&mut self, name: &str, args: Value) -> Value {
        self.call(name, args)
            .unwrap_or_else(|e| panic!("{name}: {e:?}"))
    }
    fn detect(&mut self, path: &str) -> Value {
        self.ok("import_detect", json!({ "input": { "path": path } }))
    }
    fn save(&mut self, input: Value) -> Result<Value, ApiError> {
        self.call("import_profile_save", json!({ "input": input }))
    }
    /// A format named `name` for the file at `path`, read as Rust suggests, with the amount of
    /// [`answered`]; gives its id.
    fn saved(&mut self, name: &str, scope: &str, path: &str) -> String {
        let mapping = answered(&self.detect(path)["mapping"]);
        let input = json!({ "name": name, "scope": scope, "mapping": mapping, "path": path });
        text(&self.save(input).unwrap()["id"])
    }
    fn account(&mut self, name: &str, currency: &str) -> String {
        let input = json!({ "name": name, "kind": "checking", "currency": currency });
        text(&self.ok("account_create", json!({ "input": input }))["id"])
    }
    fn write(&self, name: &str, content: &[u8]) -> String {
        let path = self.dir.join(name);
        std::fs::write(&path, content).unwrap();
        path.to_str().unwrap().to_owned()
    }
    fn fixture(&self, name: &str) -> String {
        let fixture = fixture(name);
        self.write(&fixture.file_name, &fixture.bytes())
    }
    fn raw(&self) -> Store {
        Store::open(&self.dir.join("mrkrabs.sqlite")).unwrap()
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
    /// Every write is logged, so this changes with any of them.
    fn writes(&self) -> Vec<String> {
        self.lines(
            "SELECT 'log' || count(*) FROM change_log UNION ALL
             SELECT 'format' || count(*) FROM import_profile UNION ALL
             SELECT 'import' || count(*) FROM import_batch",
        )
    }
}

impl Drop for Env {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn text(v: &Value) -> String {
    v.as_str()
        .unwrap_or_else(|| panic!("{v} is no text"))
        .to_owned()
}

fn fixture(name: &str) -> Fixture {
    files::catalogue(SEED)
        .into_iter()
        .find(|f| f.name == name)
        .unwrap_or_else(|| panic!("no {name} in the catalogue"))
}

const SMALL: &str = "Fecha;Detalle;Monto\n\
                     01/11/2026;Tienda Ficticia;-990\n\
                     02/11/2026;Tienda Inventada;-1.500\n";
/// `shasum -a 256` of [`SMALL`].
const SMALL_SHA256: &str = "dd302d6e4b59228f658c6bed8b106fa0c8326d97047135261e6ba0e62cd6c047";

fn small_mapping() -> Value {
    json!({
        "format": "csv", "sheet": null, "encoding": "utf8", "delimiter": ";", "headerRow": 1,
        "dateColumn": 0, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 1,
        "amount": { "type": "single", "column": 2, "charges": "negative" },
        "decimalSeparator": ",",
        "categoryColumn": null, "installmentColumn": null, "balanceColumn": null
    })
}

/// What the user adds to a suggestion: the amount, and the date's format when it is in doubt.
fn answered(suggested: &Value) -> Value {
    let mut mapping = suggested.clone();
    assert_eq!(mapping["amount"], Value::Null);
    // Where the titles are tells `card-xlsx` and `card-sections-xls` from the accounts.
    let (column, charges) = match mapping["headerRow"].as_u64().unwrap() {
        3 => (4, "positive"),
        18 => (7, "positive"),
        _ => (2, "negative"),
    };
    mapping["amount"] = json!({ "type": "single", "column": column, "charges": charges });
    if mapping["dateFormat"].is_null() {
        mapping["dateFormat"] = json!("dd/mm/yyyy");
    }
    mapping
}

/// The ids of the formats that fit, in order.
fn formats(detected: &Value) -> Vec<String> {
    let formats = detected["profiles"].as_array().unwrap();
    formats.iter().map(|p| text(&p["id"])).collect()
}

#[test]
fn ac08_the_preview_shows_the_lines_and_how_they_are_read() {
    let mut env = Env::new("preview");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let dollars = env.account("Dólares", "USD");
    let mut preview = |mapping: &Value, account: Option<&str>| {
        let mut input = json!({ "path": path, "mapping": mapping });
        if let Some(id) = account {
            input["accountId"] = json!(id);
        }
        env.ok("import_preview", json!({ "input": input }))
    };
    let lines = json!([
        { "line": 1, "cells": ["Fecha", "Detalle", "Monto"] },
        { "line": 2, "cells": ["01/11/2026", "Tienda Ficticia", "-990"] },
        { "line": 3, "cells": ["02/11/2026", "Tienda Inventada", "-1.500"] },
    ]);
    let full = preview(&small_mapping(), None);
    assert_eq!(full["columns"], json!(["Fecha", "Detalle", "Monto"]));
    assert_eq!(full["lines"], lines);
    let read = |preview: &Value| -> Vec<Value> {
        let rows = preview["rows"].as_array().unwrap().iter();
        rows.map(|r| {
            let amount = &r["amount"];
            json!([
                r["line"],
                r["date"],
                r["description"],
                amount["minor"],
                amount["currency"]
            ])
        })
        .collect()
    };
    assert_eq!(
        read(&full),
        [
            json!([2, "2026-11-01", "Tienda Ficticia", "-990", "CLP"]),
            json!([3, "2026-11-02", "Tienda Inventada", "-1500", "CLP"]),
        ]
    );
    // The account's currency, not the household's.
    assert_eq!(
        read(&preview(&small_mapping(), Some(&dollars))),
        [
            json!([2, "2026-11-01", "Tienda Ficticia", "-99000", "USD"]),
            json!([3, "2026-11-02", "Tienda Inventada", "-150000", "USD"]),
        ]
    );
    for missing in ["dateColumn", "dateFormat", "descriptionColumn", "amount"] {
        let mut mapping = small_mapping();
        mapping[missing] = Value::Null;
        let without = preview(&mapping, None);
        assert_eq!(without["lines"], lines, "{missing}");
        assert_eq!(without["rows"], json!([]), "{missing}");
    }

    // Which rows will arrive omitted: a dated amount above the titles, one of 0, and a closing line.
    let around = format!("30/11/2026;Cupo;500.000\n{SMALL}03/11/2026;Comision;0\nTotal;;-2.490\n");
    let path = env.write("entorno.csv", around.as_bytes());
    let mut mapping = small_mapping();
    mapping["headerRow"] = json!(2);
    let input = json!({ "path": path, "mapping": mapping });
    let shown = env.ok("import_preview", json!({ "input": input }));
    let skipped: Vec<Value> = (shown["rows"].as_array().unwrap().iter())
        .map(|r| json!([r["line"], r["isSkipped"]]))
        .collect();
    assert_eq!(
        json!(skipped),
        json!([[1, true], [3, false], [4, false], [5, true], [6, true]])
    );

    // Each kind of issue, with the cell it is about.
    let bad = "Fecha;Detalle;Cargo;Abono;Cuota\n03-nov-2026;Uno;10;;\n;Dos;10;;\n\
               03/11/2026;Tres;diez;;\n04/11/2026;Cuatro;;once;\n05/11/2026;Cinco;;;\n\
               06/11/2026;Seis;10;20;\n07/11/2026;Siete;10;;tres\n";
    let path = env.write("malas.csv", bad.as_bytes());
    let mut mapping = small_mapping();
    mapping["amount"] = json!({ "type": "debit_credit", "debitColumn": 2, "creditColumn": 3 });
    mapping["installmentColumn"] = json!(4);
    let issue = |code: &str, field: &str, cell: Value, is_charge: Value| {
        json!({ "code": code, "field": field, "cell": cell, "isCharge": is_charge,
                "isCorrected": false })
    };
    let none = Value::Null;
    let input = json!({ "path": path, "mapping": mapping });
    let shown = env.ok("import_preview", json!({ "input": input }));
    let issues: Vec<Value> = (shown["rows"].as_array().unwrap().iter())
        .map(|r| r["issues"].clone())
        .collect();
    assert_eq!(
        issues,
        [
            json!([issue(
                "date_unreadable",
                "date",
                json!("03-nov-2026"),
                none.clone()
            )]),
            json!([issue("date_missing", "date", none.clone(), none.clone())]),
            json!([issue(
                "amount_unreadable",
                "amount",
                json!("diez"),
                json!(true)
            )]),
            json!([issue(
                "amount_unreadable",
                "amount",
                json!("once"),
                json!(false)
            )]),
            json!([issue(
                "amount_missing",
                "amount",
                none.clone(),
                none.clone()
            )]),
            json!([
                issue("both_amounts", "amount", json!("10"), json!(true)),
                issue("both_amounts", "amount", json!("20"), json!(false))
            ]),
            json!([issue(
                "installment_unreadable",
                "installment",
                json!("tres"),
                none
            )]),
        ]
    );
    // From line 1 to 20 lines after the titles.
    let row = "01/11/2026;Tienda Ficticia;-990\n";
    let long = format!("Cuenta;000-1\n\n\nFecha;Detalle;Monto\n{}", row.repeat(40));
    let path = env.write("largo.csv", long.as_bytes());
    let mut mapping = small_mapping();
    mapping["headerRow"] = json!(4);
    let input = json!({ "path": path, "mapping": mapping });
    let shown = env.ok("import_preview", json!({ "input": input }));
    let detected = env.detect(&path);
    // Detected, it has no rows yet: the user chooses the amount first (DEC-541).
    assert_eq!(detected["mapping"]["amount"], Value::Null);
    for (preview, rows) in [(&shown, 20), (&detected["preview"], 0)] {
        let lines = preview["lines"].as_array().unwrap();
        assert_eq!((&lines[0]["line"], lines.len()), (&json!(1), 24));
        assert_eq!(preview["rows"].as_array().unwrap().len(), rows);
    }
}

#[test]
fn ac27_a_saved_format_is_recognised_by_its_titles() {
    let mut env = Env::new("recognised");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let detected = env.detect(&path);
    assert_eq!(
        (
            &detected["kind"],
            &detected["format"],
            &detected["fileName"]
        ),
        (&json!("statement"), &json!("csv"), &json!("nov.csv"))
    );
    assert_eq!(formats(&detected), [""; 0]);
    let id = env.saved("Cuenta Ficticia", "device", &path);

    let next_month = "Banco Ficticio\n\nFÉCHA; detalle ;MONTO\n03/12/2026;Tienda Imaginaria;-700\n04/12/2026;Abono Ficticio;1200\n";
    let path = env.write("dic.csv", next_month.as_bytes());
    let detected = env.detect(&path);
    assert_eq!(formats(&detected), [id]);
    // Its columns, with the titles where this file has them.
    let mapping = &detected["profiles"][0]["mapping"];
    assert_eq!(mapping["headerRow"], 3);
    let input = json!({ "path": path, "mapping": mapping });
    let preview = env.ok("import_preview", json!({ "input": input }));
    assert_eq!(preview["rows"][0]["amount"]["minor"], "-700");
    // Signed as MASTER §2 writes it (design/DEC-1002).
    assert_eq!(preview["rows"][0]["amount"]["display"], "\u{2212}$700");
    assert_eq!(preview["rows"][1]["amount"]["display"], "+$1.200");

    for (name, titles) in [
        ("other-title.csv", "Fecha;Glosa;Monto"),
        ("one-more.csv", "Fecha;Detalle;Monto;Saldo"),
        ("other-order.csv", "Fecha;Monto;Detalle"),
    ] {
        let other = SMALL.replace("Fecha;Detalle;Monto", titles);
        let path = env.write(name, other.as_bytes());
        assert_eq!(formats(&env.detect(&path)), [""; 0], "{name}");
    }
}

#[test]
fn ac28_the_formats_that_fit_come_with_their_last_use() {
    let mut env = Env::new("last-used");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let [never, old, new] =
        ["Nunca", "Antes", "Ahora"].map(|name| env.saved(name, "device", &path));
    let [first, second, archived] =
        ["Primera", "Segunda", "Archivada"].map(|name| env.account(name, "CLP"));
    let batch = |env: &Env,
                 id: &str,
                 profile: &str,
                 account: &str,
                 status: &str,
                 at: &str,
                 sha: &str| {
        env.run(&format!(
            "INSERT INTO import_batch (id,profile_id,account_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
             VALUES ('{id}','{profile}','{account}','x.csv','{sha}','mapping','{status}','{at}',0,'')"
        ));
    };
    batch(
        &env,
        "b1",
        &old,
        &first,
        "committed",
        "2026-10-01T10:00:00Z",
        "01",
    );
    batch(
        &env,
        "b2",
        &new,
        &first,
        "committed",
        "2026-10-02T10:00:00Z",
        "02",
    );
    batch(
        &env,
        "b3",
        &new,
        &second,
        "reverted",
        "2026-11-02T10:00:00Z",
        "03",
    );
    // Discarded: it was never used.
    batch(
        &env,
        "b4",
        &old,
        &second,
        "discarded",
        "2026-12-02T10:00:00Z",
        "04",
    );
    let used = |detected: &Value| -> Vec<(String, Value)> {
        let formats = detected["profiles"].as_array().unwrap().iter();
        formats
            .map(|p| (text(&p["id"]), p["lastAccountId"].clone()))
            .collect()
    };
    let detected = env.detect(&path);
    assert_eq!(
        used(&detected),
        [
            (new.clone(), json!(second)),
            (old.clone(), json!(first)),
            (never.clone(), Value::Null),
        ]
    );
    assert_eq!(detected["openBatchId"], Value::Null);

    batch(
        &env,
        "b5",
        &old,
        &archived,
        "committed",
        "2026-12-03T10:00:00Z",
        "05",
    );
    env.ok("account_archive", json!({ "id": archived }));
    batch(
        &env,
        "b6",
        &new,
        &second,
        "discarded",
        "2026-12-04T10:00:00Z",
        SMALL_SHA256,
    );
    // A review of another file.
    batch(
        &env,
        "b0",
        &old,
        &first,
        "staged",
        "2026-09-04T10:00:00Z",
        "06",
    );
    let detected = env.detect(&path);
    assert_eq!(
        used(&detected),
        [
            (old, Value::Null),
            (new.clone(), json!(second)),
            (never, Value::Null)
        ]
    );
    assert_eq!(
        detected["openBatchId"],
        Value::Null,
        "that one was discarded"
    );
    batch(
        &env,
        "b7",
        &new,
        &second,
        "staged",
        "2026-12-05T10:00:00Z",
        SMALL_SHA256,
    );
    assert_eq!(env.detect(&path)["openBatchId"], "b7");
}

#[test]
fn ac29_a_format_is_created_edited_and_kept() {
    let mut env = Env::new("kept");
    let csv = env.write("nov.csv", SMALL.as_bytes());
    let xls = env.fixture("card-sections-xls");
    let account = env.saved("Cuenta", "device", &csv);
    let card = env.saved("Tarjeta", "household", &xls);
    let listed = |env: &mut Env| {
        let mut all = env
            .ok("import_profile_list", json!({}))
            .as_array()
            .unwrap()
            .clone();
        all.sort_by_key(|p| text(&p["name"]));
        all
    };
    let before = listed(&mut env);
    let card_mapping = json!({
        "format": "xls", "sheet": "Hoja1", "encoding": null, "delimiter": null, "headerRow": 18,
        "dateColumn": 2, "dateFormat": "dd/mm/yyyy", "descriptionColumn": 3,
        "amount": { "type": "single", "column": 7, "charges": "positive" },
        "decimalSeparator": before[1]["mapping"]["decimalSeparator"],
        "categoryColumn": null, "installmentColumn": 6, "balanceColumn": null
    });
    assert_eq!(
        before,
        [
            json!({ "id": account, "name": "Cuenta", "scope": "device", "kind": "statement",
                    "mapping": small_mapping(), "lastAccountId": null }),
            json!({ "id": card, "name": "Tarjeta", "scope": "household", "kind": "statement",
                    "mapping": card_mapping, "lastAccountId": null }),
        ]
    );
    env.reopen();
    assert_eq!(listed(&mut env), before);
    assert_eq!(formats(&env.detect(&xls)), std::slice::from_ref(&card));

    // Its name and scope alone need no file, and leave its columns and titles.
    let input = json!({ "id": card, "name": "Tarjeta nueva", "scope": "device" });
    assert_eq!(text(&env.save(input).unwrap()["id"]), card);
    let after = listed(&mut env);
    assert_eq!(after.len(), 2);
    assert_eq!(
        (&after[1]["name"], &after[1]["scope"], &after[1]["mapping"]),
        (&json!("Tarjeta nueva"), &json!("device"), &card_mapping)
    );
    assert_eq!(formats(&env.detect(&xls)), [card]);

    // Other columns, with the file they are for.
    let other = env.write("otro.csv", SMALL.replace("Detalle", "Glosa").as_bytes());
    let mut mapping = small_mapping();
    mapping["amount"]["charges"] = json!("positive");
    let input = json!({ "id": account, "name": "Cuenta", "scope": "device",
                        "mapping": mapping, "path": other });
    env.save(input).unwrap();
    assert_eq!(listed(&mut env)[0]["mapping"], mapping);
    assert_eq!(formats(&env.detect(&other)), [account]);
    assert_eq!(formats(&env.detect(&csv)), [""; 0]);
}

/// Such as one that a later version of the app saved on the other Mac.
#[test]
fn ac29_a_format_that_cannot_be_read_back_is_left_as_it_is() {
    let mut env = Env::new("unreadable");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let id = env.saved("Tarjeta", "device", &path);
    let category =
        env.lines("SELECT id FROM category WHERE deleted = 0 ORDER BY id LIMIT 1")[0].clone();
    env.run(&format!(
        "UPDATE import_profile SET mapping_json =
             json_set(mapping_json, '$.mapping.newerColumn', 7) WHERE id = '{id}';
         INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device)
             VALUES ('m','{id}','super','Súper','{category}',1,'a')"
    ));
    assert_eq!(env.ok("import_profile_list", json!({})), json!([]));
    assert_eq!(formats(&env.detect(&path)), [""; 0]);
    let row = "SELECT id || scope || mapping_json || deleted FROM import_profile UNION ALL
               SELECT id || profile_id || deleted FROM import_category_mapping";
    let before = (env.lines(row), env.writes());
    let input = json!({ "name": "TARJETA", "scope": "household",
                        "mapping": small_mapping(), "path": path });
    let e = env.save(input.clone()).unwrap_err();
    assert_eq!(e.fields.unwrap()["name"], "errors.field.duplicate");
    // Nor with its id, which no command gives out.
    let mut with_id = input;
    with_id["id"] = json!(id);
    let only_its_name = json!({ "id": id, "name": "Otra", "scope": "device" });
    for input in [with_id, only_its_name] {
        assert_eq!(env.save(input).unwrap_err().code, ErrorCode::NotFound);
    }
    assert_eq!((env.lines(row), env.writes()), before);
    env.saved("Otra", "household", &path);
}

#[test]
fn ac30_a_format_that_does_not_hold_is_refused_on_its_field() {
    let mut env = Env::new("refused");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let id = env.saved("Cuenta", "device", &path);
    let writes = env.writes();
    let good =
        json!({ "name": "Otra", "scope": "device", "mapping": small_mapping(), "path": path });
    let with = |field: &str, value: Value| {
        let mut input = good.clone();
        *input.pointer_mut(field).unwrap() = value;
        input
    };
    let xls = env.fixture("card-sections-xls");
    let xls_mapping = answered(&env.detect(&xls)["mapping"]);
    let mut no_sheet = xls_mapping.clone();
    no_sheet["sheet"] = json!("Hoja9");
    let for_xls = |mapping: Value| {
        let mut input = good.clone();
        input["path"] = json!(xls);
        input["mapping"] = mapping;
        input
    };
    let mut no_file = good.clone();
    no_file.as_object_mut().unwrap().remove("path");
    let mut no_columns = good.clone();
    no_columns.as_object_mut().unwrap().remove("mapping");
    let mut edit_without_file = no_file.clone();
    edit_without_file["id"] = json!(id);
    let long = "n".repeat(300);
    for (input, field, reason) in [
        (with("/name", json!("  ")), "name", "required"),
        (with("/name", json!(long)), "name", "tooLong"),
        (with("/name", json!(" CUENTA ")), "name", "duplicate"),
        (
            with("/mapping/descriptionColumn", json!(0)),
            "mapping.descriptionColumn",
            "duplicate",
        ),
        (
            with("/mapping/balanceColumn", json!(2)),
            "mapping.balanceColumn",
            "duplicate",
        ),
        (
            with("/mapping/sheet", json!("Hoja1")),
            "mapping.sheet",
            "notAllowed",
        ),
        (
            with("/mapping/delimiter", Value::Null),
            "mapping.delimiter",
            "required",
        ),
        (
            with("/mapping/headerRow", json!(2)),
            "mapping.headerRow",
            "invalid",
        ),
        (
            with("/mapping/headerRow", json!(9)),
            "mapping.headerRow",
            "invalid",
        ),
        (
            with("/mapping/headerRow", json!(0)),
            "mapping.headerRow",
            "invalid",
        ),
        // Nothing in them is a date, or an amount.
        (
            with("/mapping/dateFormat", json!("yyyy-mm-dd")),
            "mapping.dateColumn",
            "invalid",
        ),
        (
            with("/mapping/amount/column", json!(3)),
            "mapping.amount.column",
            "notFound",
        ),
        (
            with("/mapping/balanceColumn", json!(99)),
            "mapping.balanceColumn",
            "notFound",
        ),
        (for_xls(small_mapping()), "mapping.format", "notAllowed"),
        (for_xls(no_sheet), "mapping.sheet", "notFound"),
        (
            json!({ "id": id, "name": "Cuenta", "scope": "device", "path": path }),
            "mapping",
            "required",
        ),
        (no_file, "path", "required"),
        (edit_without_file, "path", "required"),
        (no_columns, "mapping", "required"),
    ] {
        let e = env.save(input).expect_err(field);
        assert_eq!(e.code, ErrorCode::Validation, "{field} {reason}: {e}");
        let fields: Vec<_> = e.fields.unwrap().into_iter().collect();
        assert_eq!(
            fields,
            [(field.to_owned(), format!("errors.field.{reason}"))]
        );
    }
    let unknown = "00000000-0000-7000-8000-000000000000";
    let input = json!({ "id": unknown, "name": "Otra", "scope": "device" });
    assert_eq!(env.save(input).unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(env.writes(), writes, "a refused one wrote something");
    // The household workbook's has no columns.
    env.run(&format!(
        "UPDATE import_profile SET parser_kind = 'workbook', format = 'xlsx' WHERE id = '{id}'"
    ));
    let mut workbook = good.clone();
    workbook["id"] = json!(id);
    let e = env.save(workbook).unwrap_err();
    assert_eq!(e.fields.unwrap()["mapping"], "errors.field.notAllowed");
    // The one they all start from is good.
    env.save(good).unwrap();
}

#[test]
fn ac31_deleting_a_format_takes_its_names_and_leaves_its_imports() {
    let mut env = Env::new("deleted");
    let path = env.write("nov.csv", SMALL.as_bytes());
    let mac = env.saved("Mac", "device", &path);
    let home = env.saved("Casa", "household", &path);
    let logged = |env: &Env, after: usize| {
        env.lines(&format!(
            "SELECT entity || '|' || entity_id || '|' || op || '|' || visibility FROM change_log
             WHERE entity IN ('import_profile','import_category_mapping') ORDER BY seq LIMIT -1 OFFSET {after}"
        ))
    };
    assert_eq!(
        logged(&env, 0),
        [
            format!("import_profile|{mac}|upsert|private"),
            format!("import_profile|{home}|upsert|household"),
        ]
    );
    let category =
        env.lines("SELECT id FROM category WHERE deleted = 0 ORDER BY id LIMIT 1")[0].clone();
    env.run(&format!(
        "INSERT INTO import_category_mapping (id,profile_id,source_name_key,source_name,category_id,hlc,hlc_device) VALUES
             ('mm','{mac}','super','Súper','{category}',1,'a'), ('mh','{home}','super','Súper','{category}',1,'a');
         INSERT INTO import_batch (id,profile_id,file_name,file_sha256,extractor,status,created_at,hlc,hlc_device)
             VALUES ('b','{mac}','x.csv','00','mapping','committed','2026-12-01T10:00:00Z',0,'');"
    ));
    // All of it or nothing: the names go first, and then the format can't.
    let names = "SELECT id FROM import_category_mapping WHERE deleted = 0 ORDER BY id";
    let before = env.writes();
    env.run(&format!(
        "CREATE UNIQUE INDEX stuck ON import_profile (deleted) WHERE id = '{mac}' OR id = 'x';
         INSERT INTO import_profile (id,name,format,parser_kind,mapping_json,scope,deleted,hlc,hlc_device)
             VALUES ('x','x','csv','mapping','{{}}','device',1,0,'')"
    ));
    env.call("import_profile_delete", json!({ "id": mac }))
        .unwrap_err();
    env.run("DROP INDEX stuck; DELETE FROM import_profile WHERE id = 'x'");
    assert_eq!(env.writes(), before);
    assert_eq!(env.lines(names), ["mh", "mm"]);
    assert_eq!(formats(&env.detect(&path)).len(), 2);
    env.ok("import_profile_delete", json!({ "id": mac }));
    // Everything that is written to the log, and nothing else.
    let sorted = |mut entries: Vec<String>| {
        entries.sort();
        entries
    };
    assert_eq!(
        sorted(logged(&env, 2)),
        sorted(vec![
            "import_category_mapping|mm|delete|private".to_owned(),
            format!("import_profile|{mac}|delete|private"),
        ])
    );
    let left = env.ok("import_profile_list", json!({}));
    assert_eq!(
        formats(&json!({ "profiles": left })),
        std::slice::from_ref(&home)
    );
    assert_eq!(formats(&env.detect(&path)), std::slice::from_ref(&home));
    assert_eq!(env.lines(names), ["mh"]);
    assert_eq!(
        env.lines("SELECT id || status || deleted FROM import_batch"),
        ["bcommitted0"]
    );
    // An edit is logged as the scope it leaves.
    for (scope, visibility) in [("device", "private"), ("household", "household")] {
        let input = json!({ "id": home, "name": "Casa", "scope": scope });
        let before = logged(&env, 0).len();
        env.save(input).unwrap();
        assert_eq!(
            logged(&env, before),
            [format!("import_profile|{home}|upsert|{visibility}")]
        );
    }
    let before = logged(&env, 0).len();
    env.ok("import_profile_delete", json!({ "id": home }));
    assert_eq!(env.lines(names), [""; 0]);
    assert_eq!(
        sorted(logged(&env, before)),
        sorted(vec![
            "import_category_mapping|mh|delete|household".to_owned(),
            format!("import_profile|{home}|delete|household"),
        ])
    );

    let again = env.call("import_profile_delete", json!({ "id": mac }));
    assert_eq!(again.unwrap_err().code, ErrorCode::NotFound);
}

#[test]
fn ac32_a_refused_file_says_its_reason_on_the_wire() {
    let mut env = Env::new("reasons");
    let missing = env.dir.join("no-existe.csv").to_str().unwrap().to_owned();
    let folder = env.dir.to_str().unwrap().to_owned();
    let mut cases = vec![(missing, "cannotOpen"), (folder, "cannotOpen")];
    for (name, reason) in [
        ("over-10mb-csv", "tooLarge"),
        ("over-100mb-unpacked-xlsx", "tooLargeUnpacked"),
        ("truncated-xlsx", "damaged"),
        ("truncated-xls", "damaged"),
        ("password-xlsx", "password"),
        ("password-xls", "password"),
        ("text-named-xls", "typeMismatch"),
        ("xls-named-csv", "typeMismatch"),
        ("page-named-xls", "typeMismatch"),
    ] {
        cases.push((env.fixture(name), reason));
    }
    let wide = format!("{SMALL}03/11/2026;Tienda Ficticia;-1{}x\n", ";".repeat(300));
    for (name, content, reason) in [
        (
            "viejo.xls",
            &b"\x09\x04\x06\x00\x00\x00\x10\x00\x00\x00"[..],
            "oldExcel",
        ),
        ("ancho.csv", wide.as_bytes(), "notATable"),
    ] {
        cases.push((env.write(name, content), reason));
    }
    let writes = env.writes();
    for (path, reason) in cases {
        for (name, input) in [
            ("import_detect", json!({ "path": path })),
            (
                "import_preview",
                json!({ "path": path, "mapping": small_mapping() }),
            ),
        ] {
            let e = env.call(name, json!({ "input": input })).unwrap_err();
            assert_eq!(e.code, ErrorCode::ImportParse, "{name} {reason}: {e}");
            let said = format!("{e} {e:?}");
            assert!(!said.contains(&path), "{name} {reason}");
            let fields: Vec<_> = e.fields.unwrap().into_iter().collect();
            assert_eq!(
                fields,
                [("file".to_owned(), format!("errors.import.{reason}"))]
            );
        }
    }
    // Without a date nor a title for it, no column can be suggested.
    let path = env.write("fechas.csv", b"03-nov-2026;Tienda Ficticia;-990\n");
    let detected = env.call("import_detect", json!({ "input": { "path": path } }));
    let fields = detected.unwrap_err().fields.unwrap();
    assert_eq!(fields["file"], "errors.import.noDates");
    assert_eq!(env.writes(), writes);
}

#[test]
fn ac33_a_cancelled_detection_writes_nothing() {
    let mut env = Env::new("cancelled");
    let path = env.fixture("account-csv");
    let control = env.app.as_ref().unwrap().import_control();
    let heard = Arc::new(Mutex::new(Vec::new()));
    let hear = Arc::clone(&heard);
    control.on_progress(move |p| hear.lock().unwrap().push(p.map(|p| json!(p.step))));
    env.detect(&path);
    {
        let heard = heard.lock().unwrap();
        assert_eq!(heard.first(), Some(&Some(json!("reading"))));
        assert_eq!(heard.last(), Some(&None), "it still runs");
    }
    assert!(control.progress().is_none());

    let writes = env.writes();
    let stop = control.clone();
    control.on_progress(move |p| {
        if p.is_some() {
            stop.cancel();
        }
    });
    let stopped = env.call("import_detect", json!({ "input": { "path": path } }));
    assert_eq!(stopped.unwrap_err().code, ErrorCode::ImportCancelled);
    assert!(control.progress().is_none());
    assert_eq!(env.writes(), writes);
    // Whatever the file is.
    let damaged = env.fixture("truncated-xls");
    let stop = control.clone();
    control.on_progress(move |p| {
        if p.is_some() {
            stop.cancel();
        }
    });
    let stopped = env.call("import_detect", json!({ "input": { "path": damaged } }));
    assert_eq!(stopped.unwrap_err().code, ErrorCode::ImportCancelled);
    // The next one doesn't inherit it.
    control.on_progress(|_| ());
    env.detect(&path);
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
fn ac23_the_commands_log_nothing_of_a_file() {
    let mut env = Env::new("silent");
    let log = Sink::default();
    let writer = log.clone();
    let mut broken = String::new();
    // Neither its time nor an id: their digits could be those of an amount.
    let subscriber = tracing_subscriber::fmt()
        .without_time()
        .with_max_level(tracing::Level::TRACE)
        .with_ansi(false)
        .with_writer(move || writer.clone())
        .finish();
    tracing::subscriber::with_default(subscriber, || {
        for name in ["account-csv", "card-xlsx", "card-sections-xls"] {
            let path = env.fixture(name);
            let id = env.saved(&format!("Formato {name}"), "household", &path);
            let mapping = env.detect(&path)["profiles"][0]["mapping"].clone();
            let input = json!({ "path": path, "mapping": mapping });
            env.ok("import_preview", json!({ "input": input }));
            env.ok("import_profile_list", json!({}));
            let same = json!({ "id": id, "name": "Formato otro", "scope": "device" });
            env.save(same).unwrap();
            env.ok("import_profile_delete", json!({ "id": id }));
        }
        // Refused: a movement is no title. And one that can't be read back.
        let path = env.write("nov.csv", SMALL.as_bytes());
        let mut mapping = small_mapping();
        mapping["headerRow"] = json!(2);
        let input = json!({ "name": "Formato malo", "scope": "device",
                            "mapping": mapping, "path": path });
        env.save(input).unwrap_err();
        broken = env.saved("Formato roto", "device", &path);
        env.run("UPDATE import_profile SET mapping_json = '{' WHERE name = 'Formato roto'");
        env.detect(&path);
        let path = env.fixture("bad-rows-csv");
        env.detect(&path);
        let path = env.fixture("truncated-xls");
        env.call("import_detect", json!({ "input": { "path": path } }))
            .unwrap_err();
    });
    let log = String::from_utf8(log.0.lock().unwrap().clone()).unwrap();
    assert!(log.contains(&broken));
    let log = log.replace(&broken, "");
    for command in [
        "import_detect",
        "import_preview",
        "import_profile_list",
        "import_profile_save",
        "import_profile_delete",
    ] {
        assert!(log.contains(command), "{command} logged nothing");
    }
    let folder = env.dir.to_str().unwrap();
    for word in [
        folder,
        ".csv",
        ".xls",
        "Formato",
        "fictici",
        "Ficticia",
        "Hoja1",
        "Movimientos",
        "Fecha",
        "Detalle",
        "Descrip",
        "Monto",
        "01/11/2026",
        "2026-11-01",
        "-990",
        "1500",
        "1.500",
    ] {
        assert!(!log.contains(word), "{word}");
    }
}

/// Criterion 34. A debug time says nothing. `import_detect` opens, hashes and suggests; the rows
/// are read once the user has chosen the amount, from the file opened again.
#[test]
#[cfg_attr(debug_assertions, ignore = "a time counts only with --release")]
fn ac34_a_file_is_read_within_a_quarter_of_the_time_budget() {
    use mrk_fixtures::sized;
    use mrk_import::statement::{self as read, MappingDraft, Spent};
    use mrk_money::Currency;
    use std::ops::ControlFlow;
    use std::time::Instant;

    let mut env = Env::new("time");
    for (rows, most) in [(500, 250), (20_000, 2_500)] {
        for (name, file) in [
            ("nov.csv", sized::csv_of_movements(SEED, rows)),
            ("nov.xlsx", sized::xlsx_of_movements(SEED, rows)),
            ("nov.xls", sized::xls_of_movements(SEED, rows)),
        ] {
            let path = env.write(name, &file.bytes);
            let start = Instant::now();
            let mapping = env.detect(&path)["mapping"].clone();
            let mut spent = Spent::default();
            let extension = name.rsplit_once('.').unwrap().1;
            let source = read::open(&mut &file.bytes[..], extension, None, &mut spent).unwrap();
            let charges = read::ChargeSign::Negative;
            let chosen = MappingDraft {
                amount: Some(read::AmountColumns::Single { column: 2, charges }),
                ..source.suggest().unwrap()
            };
            assert_eq!(mapping["dateColumn"], json!(chosen.date));
            let chosen = chosen.complete().unwrap();
            let go_on = &mut |_| ControlFlow::Continue(());
            let read = source.read(&chosen, Currency::CLP, &mut spent, go_on);
            assert_eq!(read.unwrap().rows.len(), rows);
            let took = start.elapsed().as_millis();
            println!("{name}, {rows} rows: {took} ms");
            assert!(took <= most, "{name}, {rows} rows: {took} ms");
        }
    }
}

/// A new bank's `.xls` is matched and saved, and next month's is recognised and read.
#[test]
fn journey_a_new_bank_is_mapped_once_and_recognised_the_next_month() {
    let mut env = Env::new("journey");
    let first = fixture("card-sections-xls");
    let Layout::Statement(layout) = first.layout else {
        panic!("not a statement");
    };
    let path = env.fixture("card-sections-xls");
    let detected = env.detect(&path);
    assert_eq!(detected["sheets"], json!(["Hoja1", "Hoja2", "Hoja3"]));
    assert_eq!(formats(&detected), [""; 0]);
    let id = env.saved("Tarjeta de papel", "household", &path);

    let movements = files::movements(SEED + 1, 15, layout.currency);
    let next = files::statement(layout, &movements);
    let path = env.write("dic.xls", &next.bytes);
    env.reopen();
    let detected = env.detect(&path);
    assert_eq!(formats(&detected), [id]);
    let input = json!({ "path": path, "mapping": detected["profiles"][0]["mapping"] });
    let preview = env.ok("import_preview", json!({ "input": input }));
    let rows = preview["rows"].as_array().unwrap();
    // Its closing lines too.
    assert_eq!(rows.len(), next.rows.len());
    for (row, wanted) in rows.iter().zip(&next.rows) {
        assert_eq!(row["line"], wanted.row);
        assert_eq!(row["description"], wanted.text);
        let minor = wanted.amount_minor.map(|m| m.to_string());
        assert_eq!(row["amount"]["minor"], json!(minor));
    }
}
