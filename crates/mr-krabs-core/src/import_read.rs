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
    self as read, HeadingAnswers, Misfit, MonthSheets, Password, PdfLayout, ReadError, Refusal,
    SourceFile, Spent, Statement, Workbook, WorkbookHeadings,
};
use mrk_money::Currency;
use mrk_store::{ImportProfileRow, Write};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::FieldReason;
use crate::api::{
    AmountColumns, ChargeSign, ColumnMapping, ColumnMappingDraft, DateFormat, DecimalSeparator,
    Delimiter, ImportFormat, ImportPassword, ImportProfileChoice, ShareScope, TextEncoding,
};
use crate::household::NAME_MAX;
use crate::support::{Fields, check_id, field_error, new_id, not_found_on, wire};
use crate::{ApiError, App, ErrorCode, ImportRun};

/// A format chosen for a file and checked against it, not kept yet.
pub(crate) struct ReadFormat {
    /// As stored, or as it will be.
    row: ImportProfileRow,
    is_saved: bool,
    has_changed: bool,
    /// Where this file has its columns; `None` for a PDF, whose layout says it.
    mapping: Option<read::Mapping>,
}

impl ReadFormat {
    pub(crate) fn id(&self) -> &str {
        &self.row.id
    }

    /// For `import_batch.extractor`.
    pub(crate) fn extractor(&self) -> &str {
        &self.row.parser_kind
    }
}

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
pub(crate) fn open_import_file(
    path: &str,
    password: Option<&ImportPassword>,
) -> Result<ImportFile, ApiError> {
    let password = password
        .map(|p| Password::new(p.0.clone()).ok_or_else(|| refused(Refusal::PasswordWrong)))
        .transpose()?;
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
    let source = read::open(
        &mut hashed,
        &text(path.extension()),
        password.as_ref(),
        &mut Spent::default(),
    )
    .map_err(refused)?;
    Ok(ImportFile {
        file_name: text(path.file_name()).into_owned(),
        sha256: format!("{:x}", hashed.hash.finalize()),
        source,
    })
}

/// Under `headings`: one of a workbook's has no answer.
pub(crate) const HEADINGS_MISSING: &str = "errors.import.headingsMissing";
/// Under `year`: the workbook has nothing in it.
pub(crate) const YEAR_EMPTY: &str = "errors.import.yearEmpty";

macro_rules! refusal_keys {
    ($($refusal:ident => $name:literal,)*) => {
        /// Every key that a file is refused with; each needs copy in both UI catalogues.
        pub const IMPORT_REFUSAL_KEYS: &[&str] = &[
            $(concat!("errors.import.", $name),)*
            HEADINGS_MISSING,
            YEAR_EMPTY,
        ];

        fn refusal_key(reason: Refusal) -> &'static str {
            match reason {
                $(Refusal::$refusal => concat!("errors.import.", $name),)*
            }
        }
    };
}

refusal_keys! {
    CannotOpen => "cannotOpen",
    TooLarge => "tooLarge",
    TooLargeUnpacked => "tooLargeUnpacked",
    TooManyRows => "tooManyRows",
    Damaged => "damaged",
    Password => "password",
    TypeMismatch => "typeMismatch",
    OldExcel => "oldExcel",
    NotATable => "notATable",
    NoDates => "noDates",
    NoRows => "noRows",
    PasswordNeeded => "passwordNeeded",
    PasswordWrong => "passwordWrong",
    LockUnsupported => "lockUnsupported",
    NoText => "noText",
    UnknownLayout => "unknownLayout",
    SheetsMissing => "sheetsMissing",
    DaysUnreadable => "daysUnreadable",
    HeadingsChanged => "headingsChanged",
}

pub(crate) fn refused(reason: Refusal) -> ApiError {
    ApiError::new(ErrorCode::ImportParse, reason.to_string())
        .with_detail("file", refusal_key(reason))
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

/// How the format of a PDF is stored: no bank is named.
const LAYOUTS: [(PdfLayout, &str, &str); 4] = [
    (PdfLayout::CardOne, "card_one", "card_statement"),
    (PdfLayout::CardTwo, "card_two", "card_statement"),
    (PdfLayout::AccountOne, "account_one", "account_statement"),
    (PdfLayout::AccountTwo, "account_two", "account_statement"),
];

/// The layout of a saved PDF format; `None` for any other, or one that only a later version knows.
pub(crate) fn stored_layout(row: &ImportProfileRow) -> Option<PdfLayout> {
    let key = row
        .bank
        .as_deref()
        .filter(|_| row.parser_kind == "builtin")?;
    let layout = LAYOUTS.iter().find(|(_, stored, _)| *stored == key);
    layout.map(|(layout, ..)| *layout)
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
            read::FileFormat::Pdf => ImportFormat::Pdf,
        }
    }

    /// A PDF's; `None` for another file.
    pub(crate) fn layout(&self) -> Option<PdfLayout> {
        self.source.layout()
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
            return refuse("mapping.format", FieldReason::NotAllowed);
        }
        if let Some(sheet) = &mapping.sheet
            && !self.sheets().contains(sheet)
        {
            return refuse("mapping.sheet", FieldReason::NotFound);
        }
        let (columns, spent) = (mapping_of(mapping), &mut Spent::default());
        // A movement's texts would be kept as titles, and shared with the format.
        let field_of = |column| {
            let mut fields = columns_of(mapping).into_iter();
            let field = fields.find(|(_, c)| *c == column).map(|(field, _)| field);
            field.unwrap_or("mapping")
        };
        match self.source.misfit(&columns, spent).map_err(refused)? {
            None => {}
            Some(Misfit::HeaderRow) => return refuse("mapping.headerRow", FieldReason::Invalid),
            Some(Misfit::Column(column)) => return refuse(field_of(column), FieldReason::NotFound),
            Some(Misfit::Unread(column)) => return refuse(field_of(column), FieldReason::Invalid),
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
            ImportFormat::Pdf => "pdf",
        }
        .to_owned();
        Ok(row)
    }

    /// Reads every row, telling `run` how many there are so far: a cancel ends it with
    /// `IMPORT_CANCELLED`. The caller begins the run and moves it on.
    pub(crate) fn read(
        &self,
        format: &ReadFormat,
        currency: Currency,
        run: &ImportRun,
    ) -> Result<Statement, ApiError> {
        self.read_rows(format.mapping.as_ref(), currency, &mut |rows| {
            run.advance(rows)
        })
    }

    /// Reads a PDF, whose amounts are pesos, telling `advance` how many rows there are so far.
    pub(crate) fn read_pdf(
        &self,
        advance: &mut dyn FnMut(u32) -> Result<(), ApiError>,
    ) -> Result<Statement, ApiError> {
        self.read_rows(None, Currency::CLP, advance)
    }

    fn read_rows(
        &self,
        mapping: Option<&read::Mapping>,
        currency: Currency,
        advance: &mut dyn FnMut(u32) -> Result<(), ApiError>,
    ) -> Result<Statement, ApiError> {
        let spent = &mut Spent::default();
        reading(advance, |on_row| match mapping {
            Some(mapping) => self.source.read(mapping, currency, spent, on_row),
            None => self.source.read_pdf(spent, on_row),
        })
    }

    /// `None` for a statement.
    pub(crate) fn month_sheets(&self) -> Result<Option<MonthSheets>, ApiError> {
        self.source.month_sheets().map_err(refused)
    }

    pub(crate) fn workbook_headings(
        &self,
        year: i16,
        currency: Currency,
        answers: &HeadingAnswers,
        run: &ImportRun,
    ) -> Result<WorkbookHeadings, ApiError> {
        let spent = &mut Spent::default();
        reading(&mut |rows| run.advance(rows), |on_sheet| {
            self.source
                .workbook_headings(year, currency, answers, spent, on_sheet)
        })
    }

    /// Reads every amount of a workbook's year, as `read` does.
    pub(crate) fn read_workbook(
        &self,
        year: i16,
        currency: Currency,
        answers: &HeadingAnswers,
        run: &ImportRun,
    ) -> Result<Workbook, ApiError> {
        let spent = &mut Spent::default();
        reading(&mut |rows| run.advance(rows), |on_row| {
            self.source
                .read_workbook(year, currency, answers, spent, on_row)
        })
    }
}

/// Reads while `advance` lets it, and gives its error when it doesn't.
fn reading<T>(
    advance: &mut dyn FnMut(u32) -> Result<(), ApiError>,
    read: impl FnOnce(&mut dyn FnMut(u32) -> ControlFlow<()>) -> Result<T, ReadError>,
) -> Result<T, ApiError> {
    let mut stopped = None;
    let done = read(&mut |rows| match advance(rows) {
        Ok(()) => ControlFlow::Continue(()),
        Err(e) => {
            stopped = Some(e);
            ControlFlow::Break(())
        }
    });
    done.map_err(|e| match e {
        ReadError::Refused(reason) => refused(reason),
        ReadError::Stopped => {
            stopped.unwrap_or_else(|| ApiError::internal("a reading stopped by nobody"))
        }
    })
}

/// A name for a format that no saved one has: with a number when it is taken.
pub(crate) fn free_name(saved: &[ImportProfileRow], start: &str, end: &str) -> Option<String> {
    let taken: Vec<String> = saved.iter().map(|p| normalize_name(&p.name)).collect();
    let mut names = (1..).map(|n: u32| {
        let end = match n {
            1 => end.to_owned(),
            _ => format!("{end} {n}"),
        };
        let start = start.chars().take(NAME_MAX - end.chars().count());
        start.collect::<String>() + &end
    });
    names.find(|name| !taken.contains(&normalize_name(name)))
}

pub(crate) fn no_format(id: &str) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("no format {id}"))
}

impl App {
    pub(crate) fn live_profile(&self, id: &str) -> Result<ImportProfileRow, ApiError> {
        check_id(id)?;
        let rows = self.store.import_profiles()?;
        rows.into_iter()
            .find(|p| p.id == id)
            .ok_or_else(|| no_format(id))
    }

    /// `saved`, or a new one, with this name and scope. No two live ones have the same name,
    /// whatever its case, accents and spaces, not even one that can't be read back: a later version
    /// of the app may have saved it.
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
            bank: None,
            doc_type: None,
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
            f.add("name", FieldReason::Duplicate);
        }
        row.name = name;
        row.scope = wire(scope);
        Ok(row)
    }

    /// The format of a PDF's layout: the one the app keeps, or a new one of this Mac, with the
    /// account's name (DEC-550).
    fn built_in_format(
        &self,
        layout: PdfLayout,
        account_name: &str,
    ) -> Result<ReadFormat, ApiError> {
        let saved = self.store.import_profiles()?;
        let kept = saved.iter().find(|p| stored_layout(p) == Some(layout));
        if let Some(row) = kept {
            return Ok(ReadFormat {
                row: row.clone(),
                is_saved: true,
                has_changed: false,
                mapping: None,
            });
        }
        let name = free_name(&saved, account_name, " (PDF)");
        let key = LAYOUTS.iter().find(|(known, ..)| *known == layout);
        let (Some(name), Some((_, key, doc_type))) = (name, key) else {
            return Err(ApiError::internal("a layout that can't be kept"));
        };
        Ok(ReadFormat {
            row: ImportProfileRow {
                id: new_id(),
                name,
                format: "pdf".into(),
                parser_kind: "builtin".into(),
                bank: Some((*key).into()),
                doc_type: Some((*doc_type).into()),
                mapping_json: None,
                scope: wire(ShareScope::Device),
            },
            is_saved: false,
            has_changed: true,
            mapping: None,
        })
    }

    /// A saved format, a saved one with other columns, or a new one, checked against the file.
    /// `account_name` names the one that a PDF gets by itself.
    pub(crate) fn import_format(
        &self,
        file: &ImportFile,
        choice: &ImportProfileChoice,
        account_name: &str,
    ) -> Result<ReadFormat, ApiError> {
        let refuse = |field, reason, message: &str| {
            Err(field_error(ErrorCode::Validation, field, reason, message))
        };
        let mut f = Fields::default();
        let (row, is_saved, mapping) = match choice {
            ImportProfileChoice::Saved { id, mapping } => {
                let row = self.live_profile(id).map_err(not_found_on("profile"))?;
                if let Some(layout) = stored_layout(&row) {
                    if mapping.is_some() {
                        return refuse(
                            "mapping",
                            FieldReason::NotAllowed,
                            "a PDF has no columns to choose",
                        );
                    }
                    if file.layout() != Some(layout) {
                        return refuse(
                            "profile",
                            FieldReason::Invalid,
                            "the file is not in this format",
                        );
                    }
                    return Ok(ReadFormat {
                        row,
                        is_saved: true,
                        has_changed: false,
                        mapping: None,
                    });
                }
                // A later version of the app may have saved it: it is never overwritten.
                if stored_mapping(&row).is_none() {
                    return Err(not_found_on("profile")(no_format(id)));
                }
                match mapping {
                    Some(mapping) => (row, true, mapping),
                    None => {
                        let mapping = file.recognise(&row).ok_or_else(|| {
                            let message = "the file is not in this format";
                            field_error(
                                ErrorCode::Validation,
                                "profile",
                                FieldReason::Invalid,
                                message,
                            )
                        })?;
                        return Ok(ReadFormat {
                            row,
                            is_saved: true,
                            has_changed: false,
                            mapping: Some(mapping_of(&mapping)),
                        });
                    }
                }
            }
            ImportProfileChoice::New {
                name,
                scope,
                mapping,
            } => (
                self.new_profile(&mut f, None, name, *scope)?,
                false,
                mapping,
            ),
            ImportProfileChoice::BuiltIn => {
                return match file.layout() {
                    Some(layout) => self.built_in_format(layout, account_name),
                    None => refuse(
                        "profile",
                        FieldReason::NotAllowed,
                        "the file needs its columns",
                    ),
                };
            }
        };
        check_mapping(&mut f, mapping);
        f.finish()?;
        Ok(ReadFormat {
            row: file.with_columns(row, mapping)?,
            is_saved,
            has_changed: true,
            mapping: Some(mapping_of(mapping)),
        })
    }

    /// Keeps a new or changed format inside the caller's transaction, and gives its id.
    pub(crate) fn keep_import_format(
        w: &Write<'_>,
        format: &ReadFormat,
    ) -> Result<String, ApiError> {
        match (format.is_saved, format.has_changed) {
            (false, _) => w.insert_import_profile(&format.row)?,
            (true, true) => w.update_import_profile(&format.row)?,
            (true, false) => {}
        }
        Ok(format.row.id.clone())
    }
}

/// That a mapping suits its format, and uses each column once.
pub(crate) fn check_mapping(f: &mut Fields, mapping: &ColumnMapping) {
    // A PDF has no columns to choose.
    if mapping.format == ImportFormat::Pdf {
        return f.add("mapping.format", FieldReason::NotAllowed);
    }
    let is_csv = mapping.format == ImportFormat::Csv;
    for (field, is_given, belongs) in [
        ("mapping.sheet", mapping.sheet.is_some(), !is_csv),
        ("mapping.encoding", mapping.encoding.is_some(), is_csv),
        ("mapping.delimiter", mapping.delimiter.is_some(), is_csv),
    ] {
        match (is_given, belongs) {
            (true, false) => f.add(field, FieldReason::NotAllowed),
            (false, true) => f.add(field, FieldReason::Required),
            _ => {}
        }
    }
    let mut used = Vec::new();
    for (field, column) in columns_of(mapping) {
        if used.contains(&column) {
            f.add(field, FieldReason::Duplicate);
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
        date_format: m.date_format.map(date_format_of),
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
        date_format: m.date_format.map(|f| match f {
            read::DateFormat::DayMonthYear => DateFormat::DayMonthYear,
            read::DateFormat::MonthDayYear => DateFormat::MonthDayYear,
            read::DateFormat::YearMonthDay => DateFormat::YearMonthDay,
        }),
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

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::api::ImportStep;

    const NOVEMBER: &str = "Fecha;Detalle;Monto\n\
                            01/11/2026;Tienda Ficticia;-990\n\
                            02/11/2026;Tienda Inventada;-1.500\n";
    /// The same columns one line further down.
    const DECEMBER: &str = "Banco Ficticio\nFecha;Detalle;Monto\n\
                            01/12/2026;Tienda Ficticia;-2.000\n";
    const OTHER_BANK: &str = "Día;Glosa;Valor\n01/11/2026;Tienda Ficticia;-990\n";

    fn file(content: &str) -> ImportFile {
        let source =
            read::open(&mut content.as_bytes(), "csv", None, &mut Spent::default()).unwrap();
        ImportFile {
            file_name: "nov.csv".into(),
            sha256: "0".into(),
            source,
        }
    }

    fn mapping(header_row: u32) -> ColumnMapping {
        ColumnMapping {
            format: ImportFormat::Csv,
            sheet: None,
            encoding: Some(TextEncoding::Utf8),
            delimiter: Some(Delimiter::Semicolon),
            header_row,
            date_column: 0,
            date_format: DateFormat::DayMonthYear,
            description_column: 1,
            amount: AmountColumns::Single {
                column: 2,
                charges: ChargeSign::Negative,
            },
            decimal_separator: DecimalSeparator::Comma,
            category_column: None,
            installment_column: None,
            balance_column: None,
        }
    }

    fn new(name: &str, mapping: ColumnMapping) -> ImportProfileChoice {
        ImportProfileChoice::New {
            name: name.into(),
            scope: ShareScope::Device,
            mapping,
        }
    }

    fn saved(id: &str, mapping: Option<ColumnMapping>) -> ImportProfileChoice {
        ImportProfileChoice::Saved {
            id: id.into(),
            mapping,
        }
    }

    fn keep(app: &mut App, format: &ReadFormat) -> String {
        app.store
            .write(|w| App::keep_import_format(w, format))
            .unwrap()
    }

    /// What the formats have written, one per write.
    fn logged(app: &App) -> i64 {
        let sql = "SELECT count(*) FROM change_log WHERE entity = 'import_profile'";
        let db = app.store.connection();
        db.query_row(sql, [], |r| r.get(0)).unwrap()
    }

    fn error(result: Result<ReadFormat, ApiError>) -> ApiError {
        result.err().expect("an error")
    }

    fn reason<'a>(error: &'a ApiError, field: &str) -> &'a str {
        &error.fields.as_ref().expect("its fields")[field]
    }

    fn amounts(app: &App, file: &ImportFile, format: &ReadFormat) -> Vec<i64> {
        let run = app.imports.begin(ImportStep::Reading, None);
        let statement = file.read(format, Currency::CLP, &run).unwrap();
        let rows = statement.rows.into_iter();
        rows.map(|r| r.amount.unwrap().minor).collect()
    }

    #[test]
    fn a_new_format_is_kept_only_when_told_and_reads_the_next_file_too() {
        let mut app = App::open_in_memory().unwrap();
        let november = file(NOVEMBER);
        let format = app
            .import_format(&november, &new("Banco", mapping(1)), "Cuenta")
            .unwrap();
        assert_eq!(amounts(&app, &november, &format), [-990, -1_500]);
        assert!(app.store.import_profiles().unwrap().is_empty());
        let id = keep(&mut app, &format);
        assert_eq!(logged(&app), 1);

        let december = file(DECEMBER);
        let format = app
            .import_format(&december, &saved(&id, None), "Cuenta")
            .unwrap();
        assert_eq!(amounts(&app, &december, &format), [-2_000]);
        assert_eq!(keep(&mut app, &format), id);
        assert_eq!(logged(&app), 1, "nothing changed in it");
    }

    #[test]
    fn a_saved_format_takes_other_columns_and_keeps_its_name() {
        let mut app = App::open_in_memory().unwrap();
        let first = app
            .import_format(&file(NOVEMBER), &new("Banco", mapping(1)), "Cuenta")
            .unwrap();
        let id = keep(&mut app, &first);
        let other = file(OTHER_BANK);
        let refused = error(app.import_format(&other, &saved(&id, None), "Cuenta"));
        assert_eq!(refused.code, ErrorCode::Validation);
        assert_eq!(reason(&refused, "profile"), "errors.field.invalid");

        let changed = app
            .import_format(&other, &saved(&id, Some(mapping(1))), "Cuenta")
            .unwrap();
        assert_eq!(keep(&mut app, &changed), id);
        let rows = app.store.import_profiles().unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].name, "Banco");
        assert!(
            app.import_format(&other, &saved(&id, None), "Cuenta")
                .is_ok()
        );
    }

    #[test]
    fn a_format_that_does_not_hold_is_refused_on_its_field() {
        let mut app = App::open_in_memory().unwrap();
        let november = file(NOVEMBER);
        let format = app
            .import_format(&november, &new("Banco", mapping(1)), "Cuenta")
            .unwrap();
        let id = keep(&mut app, &format);
        let mut twice = mapping(1);
        twice.description_column = 0;
        let refused = error(app.import_format(&november, &new("banco", twice), "Cuenta"));
        assert_eq!(reason(&refused, "name"), "errors.field.duplicate");
        assert_eq!(
            reason(&refused, "mapping.descriptionColumn"),
            "errors.field.duplicate"
        );
        let missing = saved(&new_id(), None);
        assert_eq!(
            error(app.import_format(&november, &missing, "Cuenta")).code,
            ErrorCode::NotFound
        );
        // One that can't be read back is not overwritten either.
        let broken = "UPDATE import_profile SET mapping_json = '{'";
        app.store.connection().execute(broken, []).unwrap();
        let over = saved(&id, Some(mapping(1)));
        assert_eq!(
            error(app.import_format(&november, &over, "Cuenta")).code,
            ErrorCode::NotFound
        );
    }

    #[test]
    fn a_cancel_stops_the_reading_and_a_refusal_says_why() {
        let app = App::open_in_memory().unwrap();
        let november = file(NOVEMBER);
        let format = app
            .import_format(&november, &new("Banco", mapping(1)), "Cuenta")
            .unwrap();
        let run = app.imports.begin(ImportStep::Reading, None);
        assert!(app.imports.cancel());
        let stopped = november.read(&format, Currency::CLP, &run).err().unwrap();
        assert_eq!(stopped.code, ErrorCode::ImportCancelled);
        drop(run);

        let run = app.imports.begin(ImportStep::Reading, None);
        let empty = file("Fecha;Detalle;Monto\n");
        let refused = empty.read(&format, Currency::CLP, &run).err().unwrap();
        assert_eq!(refused.code, ErrorCode::ImportParse);
        assert!(reason(&refused, "file").starts_with("errors.import."));
    }
}
