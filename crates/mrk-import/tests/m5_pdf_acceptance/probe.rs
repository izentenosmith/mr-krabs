//! The probe, as whoever has a real file runs it.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use mrk_fixtures::{PdfLayout as Written, PdfOptions, pdf_statement};
use pretty_assertions::assert_eq;

use crate::support::*;

/// What it prints, on either output, and whether it went well.
fn probe(name: &str, options: &PdfOptions, more: &[&str], stdin: &str) -> (String, bool) {
    let test = std::env::current_exe().unwrap();
    let places = test.ancestors().map(|dir| dir.join("examples/pdf_probe"));
    let built = places.into_iter().find(|p| p.is_file());
    let built = built.expect("build it first: --example pdf_probe");
    let dir: PathBuf = std::env::temp_dir().join(format!("mrk-pdf-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("cartola-inventada.pdf");
    std::fs::write(&path, pdf_statement(Written::AccountTwo, options).bytes).unwrap();
    let mut child = Command::new(built)
        .arg(&path)
        .args(more)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // It may end without reading it.
    let _ = child.stdin.take().unwrap().write_all(stdin.as_bytes());
    let output = child.wait_with_output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();
    let said = [output.stdout, output.stderr].concat();
    (String::from_utf8(said).unwrap(), output.status.success())
}

#[test]
fn ac02_the_probe_tells_how_a_file_reads_and_nothing_it_says() {
    let whole = PdfOptions::default();
    let summary = "layout: AccountTwo\nrows: 11, bad: 0\nsums: 12 of 12 match\n";
    assert_eq!(probe("open", &whole, &[], ""), (summary.into(), true));

    let locked = locked(PdfOptions::default());
    let typed = format!("{PASSWORD}\n");
    let opened = probe("locked", &locked, &[], &typed);
    assert_eq!(opened, (summary.into(), true));
    let (said, is_ok) = probe("wrong", &locked, &[], "clave-mala\n");
    assert_eq!((said.contains("clave-mala"), is_ok), (false, false));
    assert!(said.contains("PasswordWrong"), "{said}");

    let missing = PdfOptions {
        without: Some(1),
        ..PdfOptions::default()
    };
    let wanted = "layout: AccountTwo\nrows: 10, bad: 0\nsums: 9 of 12 match\n\
                  differ: DayBalance, Charges, Closing\n";
    assert_eq!(probe("missing", &missing, &[], ""), (wanted.into(), true));

    let (said, is_ok) = probe("show", &whole, &["--show"], "");
    assert!(is_ok && said.starts_with(summary), "{said}");
    assert!(said.contains("2026-11-03") && said.contains("COMPRA ALMACEN FICTICIO"));
}
