//! I1 acceptance (REQ-907, DEC-903 Q9): every i18n key the core can emit has copy in both
//! UI catalogues. The emitted set is the core's own (`FieldReason::ALL`, `ErrorCode::ALL`,
//! `IMPORT_REFUSAL_KEYS`);
//! the catalogues are read as text, each on its own (`apps/desktop/src/i18n/*.ts`).
//! One test per brief criterion (`.workflow/brief.md`, Acceptance tests).

use std::collections::BTreeSet;
use std::path::PathBuf;

use mr_krabs_core::commands::dispatch;
use mr_krabs_core::{ApiError, App, ErrorCode, FieldReason, IMPORT_REFUSAL_KEYS};
use serde_json::json;

fn catalogue(file: &str) -> String {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../apps/desktop/src/i18n")
        .join(file);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

/// The leaf keys of the `<section>: { … }` block nested under `errors: { … }`, as
/// `errors.<section>.<key>`. Panics when either block is missing, so a reformatted
/// catalogue fails the check instead of emptying it.
fn section_keys(source: &str, section: &str) -> BTreeSet<String> {
    let errors = block(source, "errors", 1).unwrap_or_else(|| panic!("no `errors` block"));
    let body = block(errors, section, 2).unwrap_or_else(|| panic!("no `errors.{section}` block"));
    let keys: BTreeSet<String> = body
        .lines()
        .filter_map(|l| {
            let l = l.trim_start();
            let end = l.find(':')?;
            let key = l[..end].trim_matches('"');
            // Copy, not a blank text or a nested block.
            let text = l[end + 1..].trim_start().strip_prefix('"');
            let has_copy =
                text.is_some_and(|t| t.split('"').next().is_some_and(|t| !t.trim().is_empty()));
            (has_copy
                && !key.is_empty()
                && key.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
            .then(|| format!("errors.{section}.{key}"))
        })
        .collect();
    assert!(!keys.is_empty(), "`errors.{section}` has no keys");
    keys
}

/// The text between `<name>: {` at `depth` (2 spaces per level) and its closing `},`.
fn block<'a>(source: &'a str, name: &str, depth: usize) -> Option<&'a str> {
    let indent = "  ".repeat(depth);
    let open = format!("{indent}{name}: {{\n");
    let at = source
        .match_indices(&open)
        .map(|(i, _)| i)
        .find(|&i| i == 0 || source[..i].ends_with('\n'))?;
    let start = at + open.len();
    let close = format!("\n{indent}}},");
    let end = start + source[start..].find(&close)?;
    Some(&source[start..end])
}

fn code_key(code: ErrorCode) -> String {
    let wire = serde_json::to_value(code).unwrap();
    format!("errors.code.{}", wire.as_str().unwrap())
}

/// The codes of the generated `ErrorCode` type, as `errors.code.<CODE>`.
fn declared_codes() -> BTreeSet<String> {
    let path =
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../packages/api-client/src/bindings.ts");
    let source = std::fs::read_to_string(path).unwrap();
    let start = source.find("export type ErrorCode = ").expect("ErrorCode");
    let body = &source[start..start + source[start..].find("\";").expect("its end") + 1];
    // Doc comments sit between the variants.
    let codes: BTreeSet<String> = body
        .split('"')
        .skip(1)
        .step_by(2)
        .map(|c| format!("errors.code.{c}"))
        .collect();
    assert!(codes.contains("errors.code.VALIDATION"));
    codes
}

fn emitted() -> BTreeSet<String> {
    FieldReason::ALL
        .iter()
        .map(|r| r.key())
        .chain(ErrorCode::ALL.iter().map(|c| code_key(*c)))
        .chain(IMPORT_REFUSAL_KEYS.iter().map(|k| (*k).to_owned()))
        .collect()
}

fn missing_in(source: &str) -> Vec<String> {
    let known: BTreeSet<String> = ["field", "code", "import"]
        .iter()
        .flat_map(|s| section_keys(source, s))
        .collect();
    emitted().difference(&known).cloned().collect()
}

#[test]
fn i1_c1_every_key_the_core_can_emit_has_copy_in_both_catalogues() {
    // Contrast: the emitted set is the core's real one, so a refusal it sends is in it.
    let dir = std::env::temp_dir().join(format!("mrk-i1-c1-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let mut app = App::open(&dir.join("mrkrabs.sqlite")).unwrap();
    let e = dispatch(
        &mut app,
        "category_create",
        json!({ "input": { "kind": "expense", "name": "   " } }),
    )
    .unwrap_err();
    let sent = e.fields.unwrap()["name"].clone();
    assert!(
        emitted().contains(&sent),
        "{sent} is not in the emitted set"
    );
    assert!(emitted().contains(&code_key(e.code)));

    assert_eq!(
        missing_in(&catalogue("es-CL.ts")),
        Vec::<String>::new(),
        "missing in es-CL.ts"
    );
    assert_eq!(
        missing_in(&catalogue("en.ts")),
        Vec::<String>::new(),
        "missing in en.ts"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn i1_c2_the_emitted_set_is_every_variant() {
    // Every `ErrorCode` is in `ALL`: the generated bindings name each variant (their own test
    // keeps them fresh), so a code left out of `ALL` fails here.
    let declared = declared_codes();
    let listed: BTreeSet<String> = ErrorCode::ALL.iter().map(|c| code_key(*c)).collect();
    assert_eq!(declared, listed);
    let distinct: BTreeSet<String> = ErrorCode::ALL.iter().map(|c| code_key(*c)).collect();
    assert_eq!(distinct.len(), ErrorCode::ALL.len());
    // Every reason has a distinct `errors.field.<reason>` key.
    let keys: BTreeSet<String> = FieldReason::ALL.iter().map(|r| r.key()).collect();
    assert_eq!(keys.len(), FieldReason::ALL.len());
    assert!(keys.iter().all(|k| k.starts_with("errors.field.")));
    assert!(keys.contains("errors.field.required"));
}

#[test]
fn i1_c7_each_catalogue_is_checked_on_its_own() {
    // A key gone from one catalogue, or left empty, is missing there; the other still has it.
    let required = vec!["errors.field.required".to_owned()];
    for (file, other) in [("en.ts", "es-CL.ts"), ("es-CL.ts", "en.ts")] {
        let source = catalogue(file);
        let at = source.find("\n      required: ").expect("the key") + 1;
        let line = &source[at..at + source[at..].find('\n').unwrap()];
        for broken in [
            "      requiredGone: \"x\",",
            "      required: \"\",",
            "      required: \" \",",
            "      required: \"\", // later",
        ] {
            assert_eq!(
                missing_in(&source.replacen(line, broken, 1)),
                required,
                "{file}"
            );
        }
        assert_eq!(missing_in(&catalogue(other)), Vec::<String>::new());
    }
}

#[test]
#[should_panic(expected = "no `errors.field` block")]
fn i1_c8_a_catalogue_without_the_section_fails_loudly() {
    let source = catalogue("es-CL.ts").replace("\n    field: {\n", "\n    fieldz: {\n");
    let _ = section_keys(&source, "field");
}

/// A key written by hand would skip the enum, and so the catalogue check.
#[test]
#[should_panic(expected = "use with_field")]
fn i1_a_field_key_cannot_go_in_as_a_detail() {
    let _ = ApiError::new(ErrorCode::Validation, "x").with_detail("name", "errors.field.nope");
}
