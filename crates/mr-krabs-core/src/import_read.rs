//! A bank's file and the format it is read with (DEC-501, DEC-504 Q12). Reading is
//! `mrk_import::statement`'s; here are the path, the hash, the saved formats and the wire types.
//!
//! No path, name or content of a file goes into a log or an error.

#![deny(clippy::print_stdout, clippy::print_stderr, clippy::dbg_macro)]

use std::borrow::Cow;
use std::ffi::OsStr;
use std::fs::File;
use std::io::Read;
use std::ops::ControlFlow;
use std::path::Path;

use mrk_domain::category::normalize_name;
use mrk_import::statement::{
    self as read, Misfit, ReadError, Refusal, SourceFile, Spent, Statement,
};
use mrk_money::Currency;
use mrk_store::ImportProfileRow;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::api::{
    AmountColumns, ChargeSign, ColumnMapping, ColumnMappingDraft, DateFormat, DecimalSeparator,
    Delimiter, ImportFormat, ShareScope, TextEncoding,
};
use crate::household::NAME_MAX;
use crate::support::{Fields, check_id, field_error, new_id, wire};
use crate::{ApiError, App, ErrorCode, ImportRun};

pub(crate) struct ImportFile {
    file_name: String,
    sha256: String,
    source: SourceFile,
}

/// Hashes what goes through it.
struct Hashed<R> {
    source: R,
    hash: Sha256,
}

impl<R: Read> Read for Hashed<R> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        let count = self.source.read(buffer)?;
        self.hash.update(&buffer[..count]);
        Ok(count)
    }
}

fn text(part: Option<&OsStr>) -> Cow<'_, str> {
    part.unwrap_or_default().to_string_lossy()
}

/// Checks size and type and hashes the file. Refused = `IMPORT_PARSE` with its reason in
/// `fields`.
pub(crate) fn open_import_file(path: &str) -> Result<ImportFile, ApiError> {
    let path = Path::new(path);
    // Opening a pipe would wait for someone to write to it.
    if !path.is_file() {
        return Err(refused(Refusal::CannotOpen));
    }
    let file = File::open(path).map_err(|_| refused(Refusal::CannotOpen))?;
    let mut hashed = Hashed {
        source: file,
        hash: Sha256::new(),
    };
    let source =
        read::open(&mut hashed, &text(path.extension()), &mut Spent::default()).map_err(refused)?;
    Ok(ImportFile {
        file_name: text(path.file_name()).into_owned(),
        sha256: format!("{:x}", hashed.hash.finalize()),
        source,
    })
}

pub(crate) fn refused(reason: Refusal) -> ApiError {
    let name = match reason {
        Refusal::CannotOpen => "cannotOpen",
        Refusal::TooLarge => "tooLarge",
        Refusal::TooLargeUnpacked => "tooLargeUnpacked",
        Refusal::TooManyRows => "tooManyRows",
        Refusal::Damaged => "damaged",
        Refusal::Password => "password",
        Refusal::TypeMismatch => "typeMismatch",
        Refusal::OldExcel => "oldExcel",
        Refusal::NotATable => "notATable",
        Refusal::NoDates => "noDates",
        Refusal::NoRows => "noRows",
    };
    ApiError::new(ErrorCode::ImportParse, reason.to_string())
        .with_field("file", format!("errors.import.{name}"))
}

/// What `import_profile.mapping_json` holds: the columns, and the titles that recognise a file.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Stored {
    mapping: ColumnMapping,
    titles: Vec<Option<String>>,
}

/// The columns of a saved format; `None` when they can't be read back, which only its id tells.
pub(crate) fn stored_mapping(row: &ImportProfileRow) -> Option<ColumnMapping> {
    stored(row).map(|s| s.mapping)
}

fn stored(row: &ImportProfileRow) -> Option<Stored> {
    let stored = serde_json::from_str(row.mapping_json.as_deref()?).ok();
    if stored.is_none() {
        tracing::warn!(profile = %row.id, "a saved format can't be read back");
    }
    stored
}

impl ImportFile {
    /// For `import_batch.file_name`; never logged.
    pub(crate) fn file_name(&self) -> &str {
        &self.file_name
    }

    /// In hexadecimal, for `import_batch.file_sha256`.
    pub(crate) fn sha256(&self) -> &str {
        &self.sha256
    }

    pub(crate) fn format(&self) -> ImportFormat {
        match self.source.format() {
            read::FileFormat::Csv => ImportFormat::Csv,
            read::FileFormat::Xlsx => ImportFormat::Xlsx,
            read::FileFormat::Xls => ImportFormat::Xls,
        }
    }

    pub(crate) fn sheets(&self) -> &[String] {
        self.source.sheets()
    }

    pub(crate) fn suggest(&self) -> Option<read::MappingDraft> {
        self.source.suggest()
    }

    pub(crate) fn without_dates(&self) -> ApiError {
        refused(self.source.without_dates())
    }

    /// Reports each row with `run.advance(rows)`, so a cancel ends it with `IMPORT_CANCELLED`.
    /// The caller begins the run and moves it on.
    pub(crate) fn read(
        &self,
        mapping: &read::Mapping,
        currency: Currency,
        run: &ImportRun,
    ) -> Result<Statement, ApiError> {
        let mut stopped = Ok(());
        let on_row = &mut |rows| {
            stopped = run.advance(rows);
            match stopped {
                Ok(()) => ControlFlow::Continue(()),
                Err(_) => ControlFlow::Break(()),
            }
        };
        let read = self
            .source
            .read(mapping, currency, &mut Spent::default(), on_row);
        stopped?;
        read.map_err(|e| match e {
            ReadError::Refused(reason) => refused(reason),
            ReadError::Stopped => ApiError::internal("a reading nobody stopped"),
        })
    }

    pub(crate) fn head(
        &self,
        mapping: &read::MappingDraft,
        currency: Currency,
        last: u32,
    ) -> Result<read::Head, ApiError> {
        self.source
            .head(mapping, currency, last, &mut Spent::default())
            .map_err(refused)
    }

    /// The columns of a saved format where this file has them, when it is in that format.
    pub(crate) fn recognise(&self, row: &ImportProfileRow) -> Option<ColumnMapping> {
        let stored = stored(row).filter(|s| s.mapping.format == self.format())?;
        let mapping = mapping_of(&stored.mapping);
        let found = self
            .source
            .locate(&mapping, &stored.titles, &mut Spent::default())?;
        Some(ColumnMapping {
            sheet: found.sheet,
            encoding: found.encoding.map(encoding_dto),
            header_row: found.header_row,
            ..stored.mapping
        })
    }

    /// `row` with these columns and this file's titles.
    pub(crate) fn with_columns(
        &self,
        mut row: ImportProfileRow,
        mapping: &ColumnMapping,
    ) -> Result<ImportProfileRow, ApiError> {
        let refuse = |field, reason| {
            let message = "the columns don't suit the file";
            Err(field_error(ErrorCode::Validation, field, reason, message))
        };
        if self.format() != mapping.format {
            return refuse("mapping.format", "notAllowed");
        }
        if let Some(sheet) = &mapping.sheet
            && !self.sheets().contains(sheet)
        {
            return refuse("mapping.sheet", "notFound");
        }
        let (columns, spent) = (mapping_of(mapping), &mut Spent::default());
        // A movement's texts would be kept as titles, and shared with the format.
        match self.source.misfit(&columns, spent).map_err(refused)? {
            None => {}
            Some(Misfit::HeaderRow) => return refuse("mapping.headerRow", "invalid"),
            Some(Misfit::Column(column)) => {
                let mut fields = columns_of(mapping).into_iter();
                let field = fields.find(|(_, c)| *c == column).map(|(field, _)| field);
                return refuse(field.unwrap_or("mapping"), "notFound");
            }
        }
        let titles = self.source.titles(&columns, spent).map_err(refused)?;
        let stored = Stored {
            mapping: mapping.clone(),
            titles,
        };
        row.mapping_json = Some(serde_json::to_string(&stored).map_err(ApiError::internal)?);
        // The column can't say `xls` without a migration; the columns do (N-533, Q-m5-reader-10).
        row.format = match mapping.format {
            ImportFormat::Csv => "csv",
            ImportFormat::Xlsx | ImportFormat::Xls => "xlsx",
        }
        .to_owned();
        Ok(row)
    }
}

impl App {
    pub(crate) fn live_profile(&self, id: &str) -> Result<ImportProfileRow, ApiError> {
        check_id(id)?;
        let rows = self.store.import_profiles()?;
        rows.into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("no format {id}")))
    }

    /// The format with this name that can't be read back. No list shows it, so a new one takes its
    /// place: two live ones can't have one name.
    pub(crate) fn unreadable_profile(
        &self,
        name: &str,
    ) -> Result<Option<ImportProfileRow>, ApiError> {
        let key = normalize_name(name);
        let rows = self.store.import_profiles()?;
        Ok(rows.into_iter().find(|p| {
            p.parser_kind == "mapping" && normalize_name(&p.name) == key && stored(p).is_none()
        }))
    }

    /// `saved`, or a new one, with this name and scope. No two live ones have the same name,
    /// whatever its case, accents and spaces.
    pub(crate) fn new_profile(
        &self,
        f: &mut Fields,
        saved: Option<ImportProfileRow>,
        name: &str,
        scope: ShareScope,
    ) -> Result<ImportProfileRow, ApiError> {
        let name = f.name("name", name, NAME_MAX);
        let mut row = saved.unwrap_or_else(|| ImportProfileRow {
            id: new_id(),
            name: String::new(),
            format: String::new(),
            parser_kind: "mapping".into(),
            mapping_json: None,
            scope: String::new(),
        });
        let key = normalize_name(&name);
        let others = self.store.import_profiles()?;
        if !key.is_empty()
            && others
                .iter()
                .any(|p| p.id != row.id && normalize_name(&p.name) == key)
        {
            f.add("name", "duplicate");
        }
        row.name = name;
        row.scope = wire(scope);
        Ok(row)
    }
}

/// That a mapping suits its format, and uses each column once.
pub(crate) fn check_mapping(f: &mut Fields, mapping: &ColumnMapping) {
    let is_csv = mapping.format == ImportFormat::Csv;
    for (field, is_given, belongs) in [
        ("mapping.sheet", mapping.sheet.is_some(), !is_csv),
        ("mapping.encoding", mapping.encoding.is_some(), is_csv),
        ("mapping.delimiter", mapping.delimiter.is_some(), is_csv),
    ] {
        match (is_given, belongs) {
            (true, false) => f.add(field, "notAllowed"),
            (false, true) => f.add(field, "required"),
            _ => {}
        }
    }
    let mut used = Vec::new();
    for (field, column) in columns_of(mapping) {
        if used.contains(&column) {
            f.add(field, "duplicate");
        }
        used.push(column);
    }
}

/// The columns a mapping uses, each with its field.
fn columns_of(mapping: &ColumnMapping) -> Vec<(&'static str, u32)> {
    let (first, second) = match mapping.amount {
        AmountColumns::Single { column, .. } => (("mapping.amount.column", Some(column)), None),
        AmountColumns::DebitCredit {
            debit_column,
            credit_column,
        } => (
            ("mapping.amount.debitColumn", Some(debit_column)),
            Some(credit_column),
        ),
    };
    let columns = [
        ("mapping.dateColumn", Some(mapping.date_column)),
        (
            "mapping.descriptionColumn",
            Some(mapping.description_column),
        ),
        first,
        ("mapping.amount.creditColumn", second),
        ("mapping.categoryColumn", mapping.category_column),
        ("mapping.installmentColumn", mapping.installment_column),
        ("mapping.balanceColumn", mapping.balance_column),
    ];
    let given = columns.into_iter();
    given.filter_map(|(field, c)| Some((field, c?))).collect()
}

// ───────────────────────── wire types ⇄ the reader's ─────────────────────────

pub(crate) fn mapping_of(m: &ColumnMapping) -> read::Mapping {
    read::Mapping {
        sheet: m.sheet.clone(),
        encoding: m.encoding.map(encoding_of),
        delimiter: m.delimiter.map(delimiter_of),
        header_row: m.header_row,
        date: m.date_column,
        date_format: date_format_of(m.date_format),
        description: m.description_column,
        amount: amount_of(m.amount),
        decimal: decimal_of(m.decimal_separator),
        category: m.category_column,
        installment: m.installment_column,
        balance: m.balance_column,
    }
}

pub(crate) fn draft_of(m: &ColumnMappingDraft) -> read::MappingDraft {
    read::MappingDraft {
        sheet: m.sheet.clone(),
        encoding: m.encoding.map(encoding_of),
        delimiter: m.delimiter.map(delimiter_of),
        header_row: m.header_row,
        date: m.date_column,
        date_format: date_format_of(m.date_format),
        description: m.description_column,
        amount: m.amount.map(amount_of),
        decimal: decimal_of(m.decimal_separator),
        category: m.category_column,
        installment: m.installment_column,
        balance: m.balance_column,
    }
}

pub(crate) fn draft_dto(format: ImportFormat, m: read::MappingDraft) -> ColumnMappingDraft {
    ColumnMappingDraft {
        format,
        sheet: m.sheet,
        encoding: m.encoding.map(encoding_dto),
        delimiter: m.delimiter.and_then(delimiter_dto),
        header_row: m.header_row,
        date_column: m.date,
        date_format: match m.date_format {
            read::DateFormat::DayMonthYear => DateFormat::DayMonthYear,
            read::DateFormat::MonthDayYear => DateFormat::MonthDayYear,
            read::DateFormat::YearMonthDay => DateFormat::YearMonthDay,
        },
        description_column: m.description,
        amount: m.amount.map(|a| match a {
            read::AmountColumns::DebitCredit { debit, credit } => AmountColumns::DebitCredit {
                debit_column: debit,
                credit_column: credit,
            },
            read::AmountColumns::Single { column, charges } => AmountColumns::Single {
                column,
                charges: match charges {
                    read::ChargeSign::Negative => ChargeSign::Negative,
                    read::ChargeSign::Positive => ChargeSign::Positive,
                },
            },
        }),
        decimal_separator: match m.decimal {
            '.' => DecimalSeparator::Point,
            _ => DecimalSeparator::Comma,
        },
        category_column: m.category,
        installment_column: m.installment,
        balance_column: m.balance,
    }
}

fn encoding_of(e: TextEncoding) -> read::TextEncoding {
    match e {
        TextEncoding::Utf8 => read::TextEncoding::Utf8,
        TextEncoding::Windows1252 => read::TextEncoding::Windows1252,
    }
}

fn encoding_dto(e: read::TextEncoding) -> TextEncoding {
    match e {
        read::TextEncoding::Utf8 => TextEncoding::Utf8,
        read::TextEncoding::Windows1252 => TextEncoding::Windows1252,
    }
}

fn delimiter_of(d: Delimiter) -> char {
    match d {
        Delimiter::Comma => ',',
        Delimiter::Semicolon => ';',
        Delimiter::Tab => '\t',
        Delimiter::Pipe => '|',
    }
}

fn delimiter_dto(d: char) -> Option<Delimiter> {
    [
        Delimiter::Comma,
        Delimiter::Semicolon,
        Delimiter::Tab,
        Delimiter::Pipe,
    ]
    .into_iter()
    .find(|wire| delimiter_of(*wire) == d)
}

fn date_format_of(f: DateFormat) -> read::DateFormat {
    match f {
        DateFormat::DayMonthYear => read::DateFormat::DayMonthYear,
        DateFormat::MonthDayYear => read::DateFormat::MonthDayYear,
        DateFormat::YearMonthDay => read::DateFormat::YearMonthDay,
    }
}

fn decimal_of(d: DecimalSeparator) -> char {
    match d {
        DecimalSeparator::Comma => ',',
        DecimalSeparator::Point => '.',
    }
}

fn amount_of(a: AmountColumns) -> read::AmountColumns {
    match a {
        AmountColumns::DebitCredit {
            debit_column,
            credit_column,
        } => read::AmountColumns::DebitCredit {
            debit: debit_column,
            credit: credit_column,
        },
        AmountColumns::Single { column, charges } => read::AmountColumns::Single {
            column,
            charges: match charges {
                ChargeSign::Negative => read::ChargeSign::Negative,
                ChargeSign::Positive => read::ChargeSign::Positive,
            },
        },
    }
}
