//! Acceptance tests for a PDF statement through the commands (REQ-521). What its rows are is proved
//! in `mrk-import`.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::{ApiError, App, ErrorCode};
use mrk_fixtures::{PdfFile, PdfLayout, PdfLock, PdfOptions, pdf_statement};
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
    let path = env.write("cartola.pdf", &statement(PdfLayout::CardOne, true).bytes);
    let mut said = String::new();
    tracing::subscriber::with_default(log, || {
        for command in ["import_detect", "import_preview"] {
            let mut errors = Vec::new();
            for password in [
                json!(null),
                json!("clave-mala-352"),
                json!([PASSWORD]),
                json!({ "text": PASSWORD }),
                json!(PASSWORD.repeat(8)),
            ] {
                let input = json!({ "path": path, "password": password });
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
                    // No PDF has one so long.
                    (ErrorCode::ImportParse, reason("passwordWrong")),
                ],
                "{command}"
            );
            let right = json!({ "path": path, "password": PASSWORD });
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
    for word in [PASSWORD, "clave-mala"] {
        assert!(!said.contains(word), "{word}");
    }
}
