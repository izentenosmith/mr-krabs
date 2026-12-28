//! M9 E1: CSV export of the transactions list (DEC-902 Q5, REQ-906): every `tx_list` row for
//! the page's lens and filters, as an es-CL spreadsheet reads it. The columns are DEC-911's;
//! text columns, member names included, are neutralised against formula injection in any
//! reader splitting on `,`, `;` or TAB (DEC-923); words are fixed es-CL (Q-csv-export-1 → A). The path is untrusted input: it is checked, never logged and never
//! put in a message.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use mrk_domain::CategoryTree;
use mrk_money::{Currency, format_plain_es_cl};

use crate::api::{
    LegStatus, MoneyDto, TxExportCsvDto, TxExportCsvInput, TxKind, TxQuery, TxRowDto,
};
use crate::categories::category_tree_of;
use crate::support::{command, new_id};
use crate::{ApiError, App, ErrorCode};

/// DEC-911: the header, in order. `Monto` is the full amount in every lens.
const HEADER: [&str; 16] = [
    "Fecha",
    "Tipo",
    "Descripción",
    "Cuenta",
    "Categoría",
    "Otra cuenta",
    "Monto",
    "Moneda",
    "Mi parte",
    "Estado",
    "Cuotas",
    "Compartido",
    "Pagó",
    "Atribuido a",
    "Monto en otra cuenta",
    "Moneda en otra cuenta",
];

/// Rows read per `tx_list` page (its maximum).
const PAGE: u32 = 500;

/// DEC-902 Q5: a category path's separator.
const PATH_SEP: &str = " › ";

impl App {
    pub fn tx_export_csv(&self, input: TxExportCsvInput) -> Result<TxExportCsvDto, ApiError> {
        command("tx_export_csv", || {
            self.export_file(input)?.write(write_replacing)
        })
    }

    /// `tx_export_csv` for a shell that shares the core behind a lock (the desktop app).
    pub fn tx_export_csv_shared(
        core: &Mutex<App>,
        input: TxExportCsvInput,
    ) -> Result<TxExportCsvDto, ApiError> {
        command("tx_export_csv", || {
            // The guard is a temporary of this statement: the lock is released before the write.
            let file = core
                .lock()
                .map_err(|_| ApiError::internal("core lock poisoned"))?
                .export_file(input)?;
            file.write(write_replacing)
        })
    }

    /// The file an export writes, read from the store and checked: everything but the write.
    fn export_file(&self, input: TxExportCsvInput) -> Result<ExportFile, ApiError> {
        let TxExportCsvInput { query, path } = input;
        if query.cursor.is_some() || query.limit.is_some() {
            return Err(ApiError::new(
                ErrorCode::Validation,
                "the export takes the whole list: no cursor or limit",
            )
            .with_detail("query", "invalid"));
        }
        let path = checked_path(&path)?.to_path_buf();
        let rows = self.all_rows(query)?;
        let tree = category_tree_of(&self.store.category_rows()?)?;
        let members: BTreeMap<String, String> = self
            .store
            .members()?
            .into_iter()
            .map(|m| (m.id, m.display_name))
            .collect();
        let csv = to_csv(&rows, &tree, &members)?;
        let rows = u32::try_from(rows.len()).map_err(ApiError::internal)?;
        Ok(ExportFile { path, csv, rows })
    }

    /// Every page of `tx_list` for `query`, in its order.
    fn all_rows(&self, mut query: TxQuery) -> Result<Vec<TxRowDto>, ApiError> {
        query.limit = Some(PAGE);
        let mut rows = Vec::new();
        loop {
            let page = self.list_page(&query)?;
            rows.extend(page.items);
            match page.next_cursor {
                Some(next) => query.cursor = Some(next),
                None => return Ok(rows),
            }
        }
    }
}

/// The save dialog's path, if it names a `.csv` file in a folder that exists: absolute, the
/// extension in any case, and not a folder itself. Anything else is `invalid` on `path`.
fn checked_path(path: &str) -> Result<&Path, ApiError> {
    let p = Path::new(path);
    let ok = p.is_absolute()
        && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("csv"))
        && p.parent().is_some_and(Path::is_dir)
        && !p.is_dir();
    if ok {
        Ok(p)
    } else {
        Err(ApiError::new(
            ErrorCode::Validation,
            "the export needs an absolute .csv file path in an existing folder",
        )
        .with_detail("path", "invalid"))
    }
}

/// Writes `bytes` to a new file beside `path`, then renames it over `path`, so a failed write
/// leaves `path` as it was and no partial file behind. Any IO failure is `unwritable`; the
/// message carries the error kind only, never the path.
fn write_replacing(path: &Path, bytes: &[u8]) -> Result<(), ApiError> {
    #[cfg(test)]
    tests::WHILE_WRITING.with_borrow_mut(|look| look.as_mut().map(|look| look()));
    replace_with(path, |f| f.write_all(bytes))
}

/// `write_replacing` with the write step given, so a test can fail it midway (F3).
fn replace_with(
    path: &Path,
    write: impl FnOnce(&mut fs::File) -> std::io::Result<()>,
) -> Result<(), ApiError> {
    let unwritable = |e: std::io::Error| {
        ApiError::new(
            ErrorCode::Validation,
            format!("the file could not be written ({:?})", e.kind()),
        )
        .with_detail("path", "unwritable")
    };
    let dir = path
        .parent()
        .ok_or_else(|| unwritable(std::io::ErrorKind::NotFound.into()))?;
    let temp = dir.join(format!(".mrk-export-{}.tmp", new_id()));
    let written = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)
        .and_then(|mut f| {
            // A file being replaced keeps its permission bits (F5), best effort: a volume that
            // refuses chmod still gets the file (F21). A new one gets the umask's.
            if let Ok(old) = fs::metadata(path) {
                let _ = keep_mode(&f, old.permissions());
            }
            write(&mut f)?;
            f.sync_all()
        })
        .and_then(|()| fs::rename(&temp, path));
    written.map_err(|e| {
        // The temp file may not exist (creating it failed); nothing else to undo.
        let _ = fs::remove_file(&temp);
        unwritable(e)
    })
}

/// Gives the new file the old one's mode bits; it fails where the volume refuses chmod.
fn keep_mode(f: &fs::File, old: fs::Permissions) -> std::io::Result<()> {
    #[cfg(test)]
    if tests::REFUSE_CHMOD.get() {
        return Err(std::io::ErrorKind::PermissionDenied.into());
    }
    f.set_permissions(kept(old))
}

/// The read and write bits of a file being replaced; never its setuid, setgid or sticky bit.
#[cfg(unix)]
fn kept(old: fs::Permissions) -> fs::Permissions {
    use std::os::unix::fs::PermissionsExt;
    fs::Permissions::from_mode(old.mode() & 0o777)
}

#[cfg(not(unix))]
fn kept(old: fs::Permissions) -> fs::Permissions {
    old
}

/// An export ready to write: where, what, and how many rows.
struct ExportFile {
    path: PathBuf,
    csv: String,
    rows: u32,
}

impl ExportFile {
    /// Writes the file and records the row count on the command's span (C13).
    fn write(
        self,
        write: impl FnOnce(&Path, &[u8]) -> Result<(), ApiError>,
    ) -> Result<TxExportCsvDto, ApiError> {
        write(&self.path, self.csv.as_bytes())?;
        tracing::Span::current().record("rows", self.rows);
        Ok(TxExportCsvDto { rows: self.rows })
    }
}

/// The whole file: a UTF-8 BOM, the header, one record per row, every record ended by CRLF.
fn to_csv(
    rows: &[TxRowDto],
    tree: &CategoryTree,
    members: &BTreeMap<String, String>,
) -> Result<String, ApiError> {
    let mut out = String::from("\u{FEFF}");
    push_record(&mut out, HEADER.map(|h| Field::Value(h.to_owned())));
    for r in rows {
        push_record(&mut out, record(r, tree, members)?);
    }
    Ok(out)
}

/// A field of the file: text a person wrote (a description or a name), neutralised against
/// formula injection (DEC-912, DEC-917) and quoted when it holds a comma (DEC-918); or a value
/// the app writes (a date, an amount, a code, a fixed word), written as it is.
enum Field {
    Text(String),
    Value(String),
}

impl Field {
    fn text(text: &str) -> Self {
        Self::Text(neutral(text))
    }
}

/// One row's sixteen fields, in `HEADER` order.
fn record(
    r: &TxRowDto,
    tree: &CategoryTree,
    members: &BTreeMap<String, String>,
) -> Result<[Field; 16], ApiError> {
    let category = match &r.category_id {
        Some(id) => tree
            .path(id)
            .map(|names| names.join(PATH_SEP))
            .or_else(|| r.category_name.clone())
            .unwrap_or_default(),
        None => String::new(),
    };
    let member = |id: &Option<String>| {
        id.as_ref()
            .and_then(|id| members.get(id))
            .cloned()
            .unwrap_or_default()
    };
    // A hidden account has no name here: the file says whose it is, as the list does (DEC-713).
    let account = |name: &str, hidden_member: &Option<String>| match hidden_member {
        Some(_) => Field::text(&format!("Cuenta de {}", member(hidden_member))),
        None => Field::text(name),
    };
    let (other_amount, other_currency) = match &r.fx_amounts {
        // Seen from the source (money out), the other side is what came in; seen from the
        // destination, it is what left the source, negative.
        Some(fx) if minor(&r.amount)? < 0 => (plain(&fx.in_)?, fx.in_.currency.clone()),
        Some(fx) => {
            let out = minor(&fx.out)?.checked_neg().ok_or_else(overflow)?;
            (
                format_plain_es_cl(out, units(&fx.out)),
                fx.out.currency.clone(),
            )
        }
        None => (String::new(), String::new()),
    };
    Ok([
        Field::Value(r.date.clone()),
        Field::Value(kind_word(r.kind).to_owned()),
        Field::text(&r.description),
        account(&r.account_name, &r.hidden_account_member_id),
        Field::text(&category),
        account(
            r.counter_account_name.as_deref().unwrap_or(""),
            &r.hidden_counter_account_member_id,
        ),
        Field::Value(plain(&r.amount)?),
        Field::Value(r.amount.currency.clone()),
        Field::Value(
            r.my_share
                .as_ref()
                .map(plain)
                .transpose()?
                .unwrap_or_default(),
        ),
        Field::Value(status_word(r.status).to_owned()),
        Field::Value(r.installments.map(|n| n.to_string()).unwrap_or_default()),
        Field::Value(if r.is_shared { "Sí" } else { "" }.to_owned()),
        Field::text(&member(&r.payer_member_id)),
        Field::text(&member(&r.attributed_member_id)),
        Field::Value(other_amount),
        Field::Value(other_currency),
    ])
}

fn kind_word(kind: TxKind) -> &'static str {
    match kind {
        TxKind::Expense => "Gasto",
        TxKind::Income => "Ingreso",
        TxKind::Transfer => "Transferencia",
        TxKind::OpeningBalance => "Saldo inicial",
        TxKind::Refund => "Devolución",
    }
}

fn status_word(status: LegStatus) -> &'static str {
    match status {
        LegStatus::Pending => "Pendiente",
        LegStatus::Cleared => "Liquidado",
        LegStatus::Reconciled => "Conciliado",
    }
}

/// DEC-923 (one rule for DEC-912, DEC-917, DEC-919 and DEC-921): wherever a reader might
/// start a cell inside a text field, a formula character there gets a `'`. A cell starts at
/// the field's start and after any separator a reader splits on, past the quotes and spaces
/// it would skip.
fn neutral(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 1);
    let mut cell_start = true;
    for c in text.chars() {
        if cell_start && TRIGGERS.contains(&c) {
            out.push('\'');
        }
        out.push(c);
        cell_start = CELL_BREAKS.contains(&c) || (cell_start && SKIPPED.contains(&c));
    }
    out
}

/// The characters a spreadsheet reads as the start of a formula (DEC-912).
const TRIGGERS: [char; 6] = ['=', '+', '-', '@', '\t', '\r'];

/// The separators a reader of this file might split on, whatever the field's own quotes say:
/// comma, semicolon, TAB and line breaks (DEC-923).
const CELL_BREAKS: [char; 5] = [',', ';', '\t', '\n', '\r'];

/// What a reader skips at a cell's start before its content: a quote, a space (DEC-923).
const SKIPPED: [char; 2] = ['"', ' '];

/// RFC 4180: a field holding `;`, `"`, CR or LF is quoted, its quotes doubled; so is a text
/// field holding `,` (DEC-918), which a reader splitting on commas would otherwise cut into
/// cells nothing neutralised. An amount's decimal comma stays bare.
fn push_record(out: &mut String, fields: impl IntoIterator<Item = Field>) {
    for (i, field) in fields.into_iter().enumerate() {
        if i > 0 {
            out.push(';');
        }
        let (f, quote) = match field {
            Field::Text(t) => {
                let q = t.contains(',');
                (t, q)
            }
            Field::Value(v) => (v, false),
        };
        if quote || f.contains([';', '"', '\r', '\n']) {
            out.push('"');
            out.push_str(&f.replace('"', "\"\""));
            out.push('"');
        } else {
            out.push_str(&f);
        }
    }
    out.push_str("\r\n");
}

/// A row's amount as the CSV writes it: signed, decimal comma, no grouping, no symbol.
fn plain(m: &MoneyDto) -> Result<String, ApiError> {
    Ok(format_plain_es_cl(minor(m)?, units(m)))
}

fn minor(m: &MoneyDto) -> Result<i64, ApiError> {
    m.minor.parse().map_err(ApiError::internal)
}

/// Digits after the comma for the amount's currency (built in; `tx_list` sends no other).
fn units(m: &MoneyDto) -> u8 {
    Currency::built_in(&m.currency).map_or(0, |c| c.minor_units)
}

fn overflow() -> ApiError {
    ApiError::internal("amount out of range")
}

#[cfg(test)]
mod tests {
    use super::*;

    thread_local! {
        /// What a test does while `write_replacing` writes, on the exporting thread (F25).
        pub(super) static WHILE_WRITING: std::cell::RefCell<Option<Box<dyn FnMut()>>> =
            const { std::cell::RefCell::new(None) };
        /// A volume that refuses chmod, for the exporting thread (F26).
        pub(super) static REFUSE_CHMOD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    /// F21, F26: a re-export onto a volume that refuses chmod still writes the file.
    #[test]
    fn re_exporting_where_chmod_is_refused_still_writes_the_file() {
        let (dir, target) = scratch_with_target();
        REFUSE_CHMOD.set(true);
        let written = write_replacing(&target, b"nuevo");
        REFUSE_CHMOD.set(false);
        assert!(written.is_ok(), "{written:?}");
        assert_eq!(fs::read(&target).unwrap(), b"nuevo");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// F19, F25: the desktop shell's export writes the file after releasing the core's lock,
    /// so another command does not wait on the write.
    #[test]
    fn the_shared_export_writes_with_the_core_unlocked() {
        let core = std::sync::Arc::new(Mutex::new(App::open_in_memory().unwrap()));
        {
            let mut app = core.lock().unwrap();
            crate::commands::dispatch(
                &mut app,
                "household_create",
                serde_json::json!({ "input": { "name": "Casa", "myName": "Yo",
                                               "baseCurrency": "CLP", "locale": "es-CL" } }),
            )
            .unwrap();
        }
        let dir = std::env::temp_dir().join(format!("mrk-e1-shared-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.csv");
        let input = TxExportCsvInput {
            query: serde_json::from_value(serde_json::json!({ "view": "combined" })).unwrap(),
            path: path.to_str().unwrap().to_owned(),
        };
        let seen = std::sync::Arc::new(Mutex::new(Vec::new()));
        let (looked_at, saw) = (std::sync::Arc::clone(&core), std::sync::Arc::clone(&seen));
        WHILE_WRITING.set(Some(Box::new(move || {
            saw.lock().unwrap().push(looked_at.try_lock().is_ok());
        })));
        let out = App::tx_export_csv_shared(&core, input);
        WHILE_WRITING.set(None);
        assert_eq!(
            *seen.lock().unwrap(),
            [true],
            "the core was locked during the write"
        );
        assert_eq!(out.unwrap().rows, 0);
        assert!(path.is_file());
        fs::remove_dir_all(&dir).unwrap();
    }

    /// A row of the transactions list, for the writer-seam tests.
    fn row() -> TxRowDto {
        TxRowDto {
            id: "t".into(),
            date: "2026-11-03".into(),
            kind: TxKind::Expense,
            description: "Feria".into(),
            account_id: "a".into(),
            account_name: "Cuenta".into(),
            category_id: None,
            category_name: None,
            counter_account_id: None,
            counter_account_name: None,
            amount: MoneyDto {
                minor: "-1000".into(),
                currency: "CLP".into(),
                display: "−$1.000".into(),
            },
            status: LegStatus::Cleared,
            installments: None,
            fx_amounts: None,
            payer_member_id: None,
            attributed_member_id: None,
            is_shared: false,
            is_settlement: false,
            my_share: None,
            reimbursed_participant_id: None,
            is_account_hidden: false,
            hidden_account_member_id: None,
            is_counter_account_hidden: false,
            hidden_counter_account_member_id: None,
        }
    }

    /// DEC-918 (F1): a text field holding a comma is quoted, so a reader splitting on commas
    /// keeps it in one cell; an amount's decimal comma stays bare.
    #[test]
    fn a_text_field_with_a_comma_is_quoted_and_amounts_stay_bare() {
        let r = TxRowDto {
            description: "Almuerzo,=1+1".into(),
            account_name: "Caja, chica".into(),
            amount: MoneyDto {
                minor: "-1250".into(),
                currency: "USD".into(),
                display: "−US$12,50".into(),
            },
            ..row()
        };
        let csv = to_csv(&[r], &CategoryTree::new(&[]), &BTreeMap::new()).unwrap();
        let line = csv.lines().nth(1).unwrap();
        assert!(
            line.contains(";\"Almuerzo,'=1+1\";\"Caja, chica\";"),
            "{line}"
        );
        assert!(line.contains(";-12,50;USD;"), "{line}");
    }

    /// DEC-923 (F17, F23, F24): wherever a reader splitting on `,`, `;`, TAB or a line break
    /// could start a cell inside a text field (its start, or after a separator, past any `"`
    /// and spaces), a formula character there gets a `'`; benign text is left as it is.
    #[test]
    fn a_trigger_where_any_reader_starts_a_cell_is_neutralised() {
        for (text, field) in [
            ("Almuerzo,=1+1", "\"Almuerzo,'=1+1\""),
            ("=a,+b,-c,@d", "\"'=a,'+b,'-c,'@d\""),
            ("a,\tb", "\"a,'\tb\""),
            ("a,\rb", "\"a,'\rb\""),
            ("nota\n=1+1", "\"nota\n'=1+1\""),
            ("nota\r\n@x", "\"nota\r\n'@x\""),
            ("nota\r-x", "\"nota\r'-x\""),
            ("Almuerzo,\"=1+1", "\"Almuerzo,\"\"'=1+1\""),
            ("nota\n \"=1+1", "\"nota\n \"\"'=1+1\""),
            ("x, +1", "\"x, '+1\""),
            ("Feria\t=1+1", "Feria\t'=1+1"),
            ("a;-1", "\"a;'-1\""),
            (" =1", " '=1"),
            ("\"=1", "\"\"\"'=1\""),
            ("1,5 kilos, a $2.000", "\"1,5 kilos, a $2.000\""),
            ("línea 1\nlínea 2", "\"línea 1\nlínea 2\""),
            ("pan; leche", "\"pan; leche\""),
            ("'=ya es texto", "'=ya es texto"),
        ] {
            let r = TxRowDto {
                description: text.into(),
                ..row()
            };
            let csv = to_csv(&[r], &CategoryTree::new(&[]), &BTreeMap::new()).unwrap();
            let (_, record) = csv.split_once("\r\n").unwrap();
            assert!(
                record.starts_with(&format!("2026-11-03;Gasto;{field};Cuenta;")),
                "{text:?} → {record:?}"
            );
        }
    }

    /// REQ-503: a refund's Tipo is the word the list shows for it.
    #[test]
    fn a_refund_reads_devolucion() {
        let r = TxRowDto {
            kind: TxKind::Refund,
            ..row()
        };
        let csv = to_csv(&[r], &CategoryTree::new(&[]), &BTreeMap::new()).unwrap();
        let (_, record) = csv.split_once("\r\n").unwrap();
        assert!(record.starts_with("2026-11-03;Devolución;"), "{record:?}");
    }

    /// DEC-912 (F11): a text field starting with TAB or CR also reads with a leading `'`.
    #[test]
    fn a_text_field_starting_with_tab_or_cr_is_neutralised() {
        for (description, field) in [("\tTab", "'\tTab"), ("\rCR", "\"'\rCR\"")] {
            let r = TxRowDto {
                description: description.into(),
                ..row()
            };
            let csv = to_csv(&[r], &CategoryTree::new(&[]), &BTreeMap::new()).unwrap();
            let record = csv.split("\r\n").nth(1).unwrap();
            assert!(
                record.starts_with(&format!("2026-11-03;Gasto;{field};Cuenta;")),
                "{record:?}"
            );
        }
    }

    /// DEC-917: `Pagó` and `Atribuido a` are neutralised as DEC-912's text columns. (On dev
    /// before M3 `tx_list` sent both ids as null, so this seam showed it first.)
    #[test]
    fn member_names_are_neutralised() {
        let r = TxRowDto {
            payer_member_id: Some("m1".into()),
            attributed_member_id: Some("m2".into()),
            is_shared: true,
            ..row()
        };
        let line = |members: BTreeMap<String, String>| {
            let csv = to_csv(std::slice::from_ref(&r), &CategoryTree::new(&[]), &members).unwrap();
            csv.lines().nth(1).unwrap().to_owned()
        };
        let hostile = line(BTreeMap::from([
            ("m1".to_owned(), "=Ana".to_owned()),
            ("m2".to_owned(), "@Beto".to_owned()),
        ]));
        assert!(hostile.ends_with(";Sí;'=Ana;'@Beto;;"), "{hostile}");
        let plain = line(BTreeMap::from([("m1".to_owned(), "Ana".to_owned())]));
        assert!(plain.ends_with(";Sí;Ana;;;"), "{plain}");
    }

    /// A scratch folder holding `existente.csv` with the old bytes.
    fn scratch_with_target() -> (std::path::PathBuf, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!("mrk-e1-writer-{}", new_id()));
        fs::create_dir_all(&dir).unwrap();
        let target = dir.join("existente.csv");
        fs::write(&target, b"viejo").unwrap();
        (dir, target)
    }

    /// C11 (F3): a write that fails once the new bytes have started going to disk leaves an
    /// existing file at `path` with its old bytes, and no temp file beside it.
    #[test]
    fn a_write_failing_while_writing_keeps_the_old_file() {
        let (dir, target) = scratch_with_target();
        let err = replace_with(&target, |f| {
            f.write_all(b"nu")?;
            Err(std::io::Error::other("disco lleno"))
        })
        .unwrap_err();
        assert_eq!(
            err.fields
                .as_ref()
                .and_then(|f| f.get("path"))
                .map(String::as_str),
            Some("unwritable")
        );
        assert_eq!(
            fs::read(&target).unwrap(),
            b"viejo",
            "the old file was changed"
        );
        let left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["existente.csv"], "a temp file was left beside it");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// F20: the file is replaced by rename, never rewritten in place: a hard link to the old
    /// file keeps the old bytes.
    #[test]
    fn re_exporting_replaces_the_file_instead_of_rewriting_it() {
        let (dir, target) = scratch_with_target();
        let link = dir.join("enlace.csv");
        fs::hard_link(&target, &link).unwrap();
        write_replacing(&target, b"nuevo").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"nuevo");
        assert_eq!(
            fs::read(&link).unwrap(),
            b"viejo",
            "the old file was rewritten in place"
        );
        fs::remove_dir_all(&dir).unwrap();
    }

    /// F21: the old mode is kept without its setuid, setgid and sticky bits.
    #[cfg(unix)]
    #[test]
    fn re_exporting_drops_special_permission_bits() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, target) = scratch_with_target();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o4640)).unwrap();
        write_replacing(&target, b"nuevo").unwrap();
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o7777;
        assert_eq!(mode, 0o640, "mode {mode:o}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// F5: exporting over an existing file keeps its permission bits.
    #[cfg(unix)]
    #[test]
    fn re_exporting_keeps_the_file_permissions() {
        use std::os::unix::fs::PermissionsExt;
        let (dir, target) = scratch_with_target();
        fs::set_permissions(&target, fs::Permissions::from_mode(0o600)).unwrap();
        write_replacing(&target, b"nuevo").unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"nuevo");
        let mode = fs::metadata(&target).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "mode {mode:o}");
        fs::remove_dir_all(&dir).unwrap();
    }

    /// C11, at the writer seam: a write that fails after the temp file is written (here the
    /// rename, onto a folder) is `unwritable`, leaves what was at `path` as it was, and leaves
    /// no temp file beside it.
    #[test]
    fn a_write_failing_midway_leaves_the_target_and_no_temp_file() {
        let dir = std::env::temp_dir().join(format!("mrk-e1-writer-{}", new_id()));
        let target = dir.join("existente.csv");
        fs::create_dir_all(target.join("dentro")).unwrap();
        let err = write_replacing(&target, b"nuevo").unwrap_err();
        assert_eq!(err.code, ErrorCode::Validation);
        assert_eq!(
            err.fields
                .as_ref()
                .and_then(|f| f.get("path"))
                .map(String::as_str),
            Some("unwritable")
        );
        let left: Vec<_> = fs::read_dir(&dir)
            .unwrap()
            .map(|e| e.unwrap().file_name())
            .collect();
        assert_eq!(left, ["existente.csv"], "a temp file was left beside it");
        assert!(target.join("dentro").is_dir(), "the target was changed");
        fs::remove_dir_all(&dir).unwrap();
    }
}
