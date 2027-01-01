//! M5: importing files, rules and learned categories (REQ-500; docs/04, DEC-500 to DEC-508).
//!
//! A file is untrusted (DEC-504): its content reaches the screen through these types and never a
//! log or an error message, so types holding a path or its text print as `Name { .. }`.

use serde::{Deserialize, Deserializer, Serialize};
use specta::Type;

use super::{CategoryKind, LegStatus, Locale, MoneyDto, MoneyInput, SplitInput};

/// `Debug` that shows only the type's name.
macro_rules! redacted {
    ($($t:ident),+ $(,)?) => {$(
        impl std::fmt::Debug for $t {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(concat!(stringify!($t), " { .. }"))
            }
        }
    )+};
}

redacted!(
    ColumnMapping,
    ColumnMappingDraft,
    ImportPassword,
    ImportDetectInput,
    ImportPreviewInput,
    ImportProfileSaveInput,
    ImportProfileChoice,
    ImportStageInput,
    ImportWorkbookHeadingsInput,
    ImportHeadingAnswerInput,
    ImportWorkbookStageInput,
    ImportRowPatch,
    ImportRowsUpdateInput,
    ImportRowsShareInput,
    ImportCategoryResolveInput,
    ImportLabelInput,
    ImportWorkbookUpdateInput,
    RuleConditionInput,
    RuleActionInput,
    RuleInput,
    SuggestionIgnoreInput,
    ImportDetectDto,
    ImportPreviewDto,
    ImportPreviewLineDto,
    ImportPreviewRowDto,
    ImportCheckDto,
    ImportIssueDto,
    ImportProfileDto,
    ImportBatchDto,
    ImportRowDto,
    ImportCandidateDto,
    UnknownCategoryDto,
    LaterMergeDto,
    UndoBlockerDto,
    ImportLabelDto,
    ImportWorkbookHeadingsDto,
    ImportHeadingDto,
    ImportUnusedNameDto,
    RuleConditionDto,
    RuleActionDto,
    RuleDto,
    RuleApplyRowDto,
    MemoChangeDto,
    RuleProposalDto,
    ImportMappingDto,
    IgnoredSuggestionDto,
    ImportClosingDto,
    ImportMonthDto,
    ImportBalanceDto,
    UnpaidRecurringDto,
);

/// A field that may be left out but not sent as `null`.
fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(d: D) -> Result<Option<T>, D::Error> {
    T::deserialize(d).map(Some)
}

// ───────────────────────────── the file and its columns ─────────────────────────────

/// Whether a rule or a saved format syncs to the household or stays on this Mac (DEC-504 Q11).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShareScope {
    Household,
    Device,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportFormat {
    Csv,
    Xlsx,
    Xls,
    Pdf,
}

/// One account's statement, or the household's workbook of a whole year.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportKind {
    Statement,
    Workbook,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TextEncoding {
    Utf8,
    Windows1252,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Delimiter {
    #[serde(rename = ",")]
    Comma,
    #[serde(rename = ";")]
    Semicolon,
    #[serde(rename = "\t")]
    Tab,
    #[serde(rename = "|")]
    Pipe,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DateFormat {
    #[serde(rename = "dd/mm/yyyy")]
    DayMonthYear,
    #[serde(rename = "mm/dd/yyyy")]
    MonthDayYear,
    #[serde(rename = "yyyy-mm-dd")]
    YearMonthDay,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum DecimalSeparator {
    #[serde(rename = ",")]
    Comma,
    #[serde(rename = ".")]
    Point,
}

/// How charges are written in a single amount column.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ChargeSign {
    Negative,
    Positive,
}

/// Where the amounts are. Columns count from 0.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum AmountColumns {
    DebitCredit {
        debit_column: u32,
        credit_column: u32,
    },
    Single {
        column: u32,
        charges: ChargeSign,
    },
}

/// How a statement is read. Columns count from 0; `null` = the file does not bring it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColumnMapping {
    pub format: ImportFormat,
    /// Of a spreadsheet only.
    pub sheet: Option<String>,
    /// CSV only.
    pub encoding: Option<TextEncoding>,
    /// CSV only.
    pub delimiter: Option<Delimiter>,
    /// 1-based line of the titles; what is above is ignored. 0 = the file has none.
    pub header_row: u32,
    pub date_column: u32,
    pub date_format: DateFormat,
    pub description_column: u32,
    pub amount: AmountColumns,
    pub decimal_separator: DecimalSeparator,
    pub category_column: Option<u32>,
    pub installment_column: Option<u32>,
    pub balance_column: Option<u32>,
}

/// A [`ColumnMapping`] still being chosen: its date, its date's format, description or amounts may
/// be missing. `import_detect` suggests one and only `import_preview` takes one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ColumnMappingDraft {
    pub format: ImportFormat,
    /// Of a spreadsheet only.
    pub sheet: Option<String>,
    /// CSV only.
    pub encoding: Option<TextEncoding>,
    /// CSV only.
    pub delimiter: Option<Delimiter>,
    /// 1-based line of the titles; what is above is ignored. 0 = the file has none.
    pub header_row: u32,
    #[specta(optional)]
    pub date_column: Option<u32>,
    /// `null` when the file's dates fit more than one format: the user chooses it (DEC-541).
    #[specta(optional)]
    pub date_format: Option<DateFormat>,
    #[specta(optional)]
    pub description_column: Option<u32>,
    /// Never suggested, nor its sign: the user chooses them once, and the format keeps them.
    #[specta(optional)]
    pub amount: Option<AmountColumns>,
    pub decimal_separator: DecimalSeparator,
    pub category_column: Option<u32>,
    pub installment_column: Option<u32>,
    pub balance_column: Option<u32>,
}

/// Opens a locked PDF (DEC-548). It only comes in: it is never kept, sent back, logged or shown.
#[derive(Clone, PartialEq, Eq, Type)]
pub struct ImportPassword(pub(crate) String);

/// Of another type, it isn't repeated: serde's own error would, and the desktop shell answers it.
impl<'de> Deserialize<'de> for ImportPassword {
    fn deserialize<D: serde::Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        let text = String::deserialize(from);
        text.map(Self)
            .map_err(|_| serde::de::Error::custom("the password is not a text"))
    }
}

#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportDetectInput {
    pub path: String,
    /// Only a locked PDF needs it.
    #[specta(optional)]
    pub password: Option<ImportPassword>,
}

/// What Rust makes of a file before anything is kept. A refused file is `IMPORT_PARSE`, with
/// its reason in `fields` as `file: errors.import.<reason>`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportDetectDto {
    pub file_name: String,
    pub kind: ImportKind,
    pub format: ImportFormat,
    /// The sheets in the file's order; empty for a CSV.
    pub sheets: Vec<String>,
    /// Rust's suggestion, `null` in the columns it could not tell; `null` itself for a workbook or
    /// a PDF.
    pub mapping: Option<ColumnMappingDraft>,
    pub preview: ImportPreviewDto,
    /// The saved formats that fit, the last one used first.
    pub profiles: Vec<ImportProfileDto>,
    /// The year a workbook is about, when the file says so.
    pub year: Option<u16>,
    /// The review this same file already has open.
    pub open_batch_id: Option<String>,
}

/// `import_preview`: the file read again with a changed mapping. Without all of its date,
/// description and amounts it answers the lines with no `rows`.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportPreviewInput {
    pub path: String,
    /// Only a locked PDF needs it.
    #[specta(optional)]
    pub password: Option<ImportPassword>,
    /// Every file but a PDF needs it.
    #[specta(optional)]
    pub mapping: Option<ColumnMappingDraft>,
    /// Gives the amounts their currency; omitted = the household's.
    #[specta(optional)]
    pub account_id: Option<String>,
}

/// The first lines of a file, as they come and as they are read.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewDto {
    /// The title of each column; `null` where it has none. A PDF has no columns to choose, so it
    /// brings neither these nor `lines`.
    pub columns: Vec<Option<String>>,
    pub lines: Vec<ImportPreviewLineDto>,
    /// Empty while the mapping lacks its date, description or amounts.
    pub rows: Vec<ImportPreviewRowDto>,
    /// A PDF's own sums beside those of its rows: `null` when they were not found, empty for
    /// another file.
    pub checks: Option<Vec<ImportCheckDto>>,
}

/// A difference is a warning and never blocks (DEC-548).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportCheckDto {
    pub kind: ImportCheckKind,
    /// Of `day_balance` only.
    pub date: Option<String>,
    /// Both as the file prints them: on a card, positive is owed.
    pub file: MoneyDto,
    pub read: MoneyDto,
    pub matches: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportCheckKind {
    /// A card's total billed.
    Billed,
    Charges,
    Credits,
    Closing,
    /// A day's balance, from the one printed before it.
    DayBalance,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewLineDto {
    pub line: u32,
    pub cells: Vec<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportPreviewRowDto {
    pub line: u32,
    pub date: Option<String>,
    pub description: String,
    /// Signed: a charge is negative.
    pub amount: Option<MoneyDto>,
    pub category: Option<String>,
    pub issues: Vec<ImportIssueDto>,
    /// It will arrive set to be omitted: a closing line, one above the titles, or one of 0
    /// (DEC-519, DEC-543, DEC-553).
    pub is_skipped: bool,
}

/// Why a cell could not be read (DEC-504 Q12).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportIssueCode {
    DateUnreadable,
    DateMissing,
    AmountUnreadable,
    AmountMissing,
    BothAmounts,
    FormulaNoResult,
    InstallmentUnreadable,
    /// The row comes after other titles than the file's, so its amount isn't read (DEC-541).
    OtherTable,
}

/// The field a failed cell was for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportField {
    Date,
    Description,
    Amount,
    Installment,
    /// Only a formula without a result.
    Category,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportIssueDto {
    pub code: ImportIssueCode,
    pub field: ImportField,
    /// Only the cell that failed, as the file has it; `null` when it is empty. `both_amounts` is
    /// two issues, one for each cell.
    pub cell: Option<String>,
    /// For an amount: whether its column holds charges (`true`) or credits; `null` when the
    /// file doesn't say.
    pub is_charge: Option<bool>,
    /// The user already corrected it: it no longer holds the row back and stays editable.
    pub is_corrected: bool,
}

// ───────────────────────────── saved formats ─────────────────────────────

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportProfileDto {
    pub id: String,
    pub name: String,
    pub scope: ShareScope,
    pub kind: ImportKind,
    /// `null` for a workbook or a PDF, whose layout is fixed.
    pub mapping: Option<ColumnMapping>,
    /// The live account it was last used with (DEC-508); `null` when there is none.
    pub last_account_id: Option<String>,
}

/// Creates a format, or edits one when `id` is given; an omitted `mapping` is left as it is.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportProfileSaveInput {
    #[specta(optional)]
    pub id: Option<String>,
    pub name: String,
    pub scope: ShareScope,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = ColumnMapping)]
    pub mapping: Option<ColumnMapping>,
    /// A file in this format, whose titles recognise the next one. Required with a `mapping`.
    #[specta(optional)]
    pub path: Option<String>,
}

/// The format a file is read with. A new one, or a change to a saved one, is kept only once the
/// review is ready.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ImportProfileChoice {
    Saved {
        id: String,
        /// Replaces the format's columns; omitted = as saved.
        #[serde(default, deserialize_with = "present")]
        #[specta(optional, type = ColumnMapping)]
        mapping: Option<ColumnMapping>,
    },
    New {
        name: String,
        scope: ShareScope,
        mapping: ColumnMapping,
    },
    /// A PDF's own layout. The app keeps one format for each by itself, on this Mac, so that the
    /// next file goes straight to its last account (DEC-550).
    BuiltIn,
}

// ───────────────────────────── the review ─────────────────────────────

/// Reads a statement into a review. A read that fails or is cancelled keeps nothing, and leaves
/// the review it was going to replace as it was.
#[derive(Clone, PartialEq, Eq, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportStageInput {
    pub path: String,
    /// Only a locked PDF needs it.
    #[specta(optional)]
    pub password: Option<ImportPassword>,
    pub account_id: String,
    pub profile: ImportProfileChoice,
    /// The review of this same file it takes the place of.
    #[specta(optional)]
    pub replaces_batch_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportWorkbookStageInput {
    pub path: String,
    pub year: u16,
    pub account_id: String,
    /// One for each heading that `import_workbook_headings` lists.
    pub answers: Vec<ImportHeadingAnswerInput>,
    /// Of the list that was answered.
    pub fingerprint: String,
    #[specta(optional)]
    pub replaces_batch_id: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportStatus {
    Staged,
    Committed,
    Discarded,
    Reverted,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportFilter {
    Unresolved,
    Duplicates,
    Transfers,
    Errors,
    All,
}

/// Rows under each filter; one row can be in several.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportCountsDto {
    pub unresolved: u32,
    pub duplicates: u32,
    pub transfers: u32,
    pub errors: u32,
    pub all: u32,
}

/// An import: a review, or a committed or undone one.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportBatchDto {
    pub id: String,
    pub kind: ImportKind,
    pub status: ImportStatus,
    pub file_name: String,
    /// The statement's account, or the workbook's default one.
    pub account_id: Option<String>,
    pub profile_id: Option<String>,
    /// The workbook's year.
    pub year: Option<u16>,
    pub period_start: Option<String>,
    pub period_end: Option<String>,
    pub created_at: String,
    pub committed_at: Option<String>,
    pub reverted_at: Option<String>,
    /// Whether this Mac made it, so it is undone here (DEC-504 Q11).
    pub can_undo: bool,
    /// The workbook's page was left for the review.
    pub is_prepared: bool,
    /// The user chose or edited something in the review, which preparing it again would lose.
    pub has_choices: bool,
    /// How the purchases of an open review arrived shared (DEC-550); `null` when they didn't.
    pub arrived_split: Option<SplitInput>,
    /// The account's setting now: its next imported purchases arrive shared, while it still holds.
    pub has_usual_split: bool,
    pub counts: ImportCountsDto,
    /// Rows whose category is a learned suggestion (DEC-508).
    pub suggested_count: u32,
    /// Every row is resolved. The three counts of what Commit writes may still be zero.
    pub can_commit: bool,
    /// Transactions Commit creates or changes, merges and conversions included.
    pub transaction_count: u32,
    /// A workbook's; 0 in `import_list`.
    pub opening_balance_count: u32,
    /// What a committed import did.
    pub created_count: u32,
    pub merged_count: u32,
    pub skipped_count: u32,
    /// `null` when the file has no closing balance; always `null` in `import_list`.
    pub closing: Option<ImportClosingDto>,
    /// A PDF's own sums beside those of the rows read from it, whatever the user changed since:
    /// `null` when they were not found, empty for another file. Always empty in `import_list` and
    /// once it is no longer under review.
    pub checks: Option<Vec<ImportCheckDto>>,
    /// A card's totals leave its payments out (DEC-559): the rows of a payment were compared with
    /// nothing. Always `false` in `import_list` and once it is no longer under review.
    pub totals_exclude_payments: bool,
    /// Always empty in `import_list`.
    pub warnings: Vec<ImportWarningDto>,
}

/// The file's closing balance beside the app's that day, this import counted (DEC-503 Q7).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportClosingDto {
    /// The period's last day.
    pub date: String,
    pub file: MoneyDto,
    pub app: MoneyDto,
    pub agrees: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportWarningCode {
    /// `months` already came from a workbook.
    WorkbookMonths,
    /// `rowIds` are from before the opening balance of `accountIds`, dated `date`.
    BeforeOpeningBalance,
    /// The account of `accountIds` was archived meanwhile; Commit waits for it. One for each:
    /// `rowIds` are the transfers that go there, none for the review's own.
    AccountArchived,
    /// The same for an account that a workbook doesn't take any more, because only its owner
    /// corrects it (DEC-593). `accountIds` is empty when this Mac doesn't have it now: one
    /// warning for all of those, so that it doesn't say how many they are.
    AccountOwnerOnly,
    /// `rowIds` convert transactions of such an account: another account on those rows doesn't
    /// help, another choice does. Its `accountIds` are as above.
    ConvertsOwnerOnly,
    /// A workbook moves the opening balances of `accountIds`.
    OpeningBalanceChanges,
}

/// Something to know before Commit. Fields that don't apply are empty or `null`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportWarningDto {
    pub code: ImportWarningCode,
    pub row_count: u32,
    pub row_ids: Vec<String>,
    pub account_ids: Vec<String>,
    /// `YYYY-MM`.
    pub months: Vec<String>,
    pub date: Option<String>,
}

/// Changes a review's account: its rows are prepared again and the choices are lost.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportAccountSetInput {
    pub batch_id: String,
    pub account_id: String,
}

/// A review's rows, in the file's order.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRowsQuery {
    pub batch_id: String,
    pub filter: ImportFilter,
    /// Opaque: pass back a page's `nextCursor` unchanged.
    #[specta(optional)]
    pub cursor: Option<String>,
    /// 1–500, default 100.
    #[specta(optional)]
    pub limit: Option<u32>,
}

/// What Commit does with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportDecision {
    /// The user has to choose.
    Pending,
    Create,
    Skip,
    Merge,
    /// A recorded expense or income becomes a transfer.
    Convert,
    Transfer,
    /// An installment of a recorded purchase: nothing is written.
    InstallmentKnown,
    InstallmentPurchase,
    /// The installments that are left of an unknown purchase.
    InstallmentRest,
    /// Nothing is written.
    InOpeningBalance,
}

/// What an unresolved row lacks. A row with a failed cell says so in `issues`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportPendingReason {
    CategoryMissing,
    ChooseMatch,
    AccountMissing,
    ChooseInstallment,
    FirstDueMissing,
    /// A charge on a card that may be its payment.
    MaybePayment,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CategorySource {
    File,
    Rule,
    Suggested,
    User,
}

/// What an earlier import of this same line did with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportSeenBefore {
    /// Recorded, merged or recognised.
    Imported,
    Skipped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentRefDto {
    pub number: u8,
    pub total: u8,
}

/// Money that changes place and is neither spent nor earned. Shown without a sign (MASTER §2).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportTransferKind {
    OwnAccounts,
    /// A settlement between members, or what a friend paid back (DEC-242).
    BetweenPeople,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportRowDto {
    pub id: String,
    /// The line of the file.
    pub line: u32,
    pub date: Option<String>,
    /// The file's text.
    pub file_description: String,
    /// What is recorded: the file's text unless the user edited it.
    pub description: String,
    /// Signed: a charge is negative. A transfer's `display` has no sign (MASTER §2).
    pub amount: Option<MoneyDto>,
    /// `null` for an expense, an income or a row still to decide.
    pub transfer: Option<ImportTransferKind>,
    pub account_id: Option<String>,
    pub category_id: Option<String>,
    pub category_source: Option<CategorySource>,
    /// The rule that gave the category.
    pub rule_id: Option<String>,
    pub memo: String,
    pub status: LegStatus,
    pub installment: Option<InstallmentRefDto>,
    /// `YYYY-MM`.
    pub first_due_month: Option<String>,
    /// The card has no statement or due day, so the user says the first month.
    pub needs_first_due_month: bool,
    /// As typed; until then, the installments added up.
    pub cash_price: Option<MoneyDto>,
    /// What the purchase that the line would create adds up to: what is shared of it.
    pub purchase_total: Option<MoneyDto>,
    /// The installments add up to more than the cash price.
    pub has_interest: bool,
    pub interest_category_id: Option<String>,
    pub decision: ImportDecision,
    pub pending_reason: Option<ImportPendingReason>,
    /// What the user may choose for this row, in order.
    pub options: Vec<ImportDecision>,
    /// A charge on a card that reads like its payment, whatever was chosen for it (DEC-549).
    pub may_be_payment: bool,
    /// It is omitted and `restore` brings it back: never one of 0 (DEC-553).
    pub can_restore: bool,
    /// It is omitted because it moves no money: a total, a heading or a line of 0.
    pub is_not_movement: bool,
    /// How many installments `installment_rest` creates, this one included; `null` when the line
    /// isn't a later one.
    pub rest_count: Option<u8>,
    /// Money coming in with an expense category (DEC-501 Q1).
    pub is_refund: bool,
    pub seen_before: Option<ImportSeenBefore>,
    /// A new expense from a personal account (DEC-502 Q5).
    pub can_share: bool,
    /// The split as typed; `null` when it is not shared. A row that pays a shared recurring item
    /// starts with that item's (DEC-513). One the user set is kept when the row's choice changes,
    /// `null` while the row can't use it; one the user removed stays removed. A correction drops
    /// both, and so does preparing the review again.
    pub split: Option<SplitInput>,
    /// The entry a merge or a conversion uses.
    pub matched_entry_id: Option<String>,
    pub installment_id: Option<String>,
    /// The recurring item this row pays.
    pub recurring_rule_id: Option<String>,
    pub transfer_account_id: Option<String>,
    /// The other side of a transfer, a row of this or another review.
    pub paired_row_id: Option<String>,
    /// Best first.
    pub candidates: Vec<ImportCandidateDto>,
    pub issues: Vec<ImportIssueDto>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportCandidateKind {
    Duplicate,
    RecordedTransfer,
    /// A recorded expense or income that is the other side of a transfer.
    Convertible,
    /// One that would be, but can't be converted as it is: `notConvertibleReason` says why.
    NotConvertible,
    /// An expense that may be the whole purchase of which the line is the first installment.
    WholePurchase,
    /// A row under review that is the other side of a transfer.
    StagedRow,
    Installment,
    Recurring,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportNotConvertible {
    Shared,
    /// Money back in an expense category.
    Refund,
    InstallmentPurchase,
    Reconciled,
    PaysRecurring,
    /// Of a workbook: it is in an account that only its owner corrects (DEC-593).
    OwnerOnly,
}

/// Something a row may already be. Only its kind's id is set.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportCandidateDto {
    pub kind: ImportCandidateKind,
    pub entry_id: Option<String>,
    pub row_id: Option<String>,
    pub installment_id: Option<String>,
    pub recurring_rule_id: Option<String>,
    /// Out of 100; `null` where none is worked out.
    pub score: Option<u8>,
    pub date: String,
    pub description: String,
    pub account_id: Option<String>,
    pub category_id: Option<String>,
    pub amount: Option<MoneyDto>,
    pub installment: Option<InstallmentRefDto>,
    /// The other review's file, for a row that is not in this one.
    pub file_name: Option<String>,
    /// The date of the row of this review that already uses it.
    pub taken_by_date: Option<String>,
    /// A line of an earlier import already uses it.
    pub is_used_by_earlier_import: bool,
    /// A row of another review already uses it.
    pub is_used_by_another_review: bool,
    /// Only for `not_convertible`.
    pub not_convertible_reason: Option<ImportNotConvertible>,
}

/// Rows by id, or every row of a filter, loaded or not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ImportRowSelection {
    Ids {
        ids: Vec<String>,
    },
    Filter {
        filter: ImportFilter,
        except_ids: Vec<String>,
    },
}

/// What the user decided for a row; must be one of its `options`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ImportRowChoice {
    Create {
        /// Also marks this recurring item as paid.
        #[specta(optional)]
        recurring_rule_id: Option<String>,
    },
    Skip {},
    /// Back to what Rust proposed first ("No omitir"). Refused on a line of 0 (DEC-553).
    Restore {},
    Merge {
        entry_id: String,
    },
    Convert {
        entry_id: String,
    },
    Transfer {
        account_id: String,
        /// The other side, when it is a row under review.
        #[specta(optional)]
        row_id: Option<String>,
    },
    InstallmentKnown {
        installment_id: String,
    },
    InstallmentPurchase {},
    InstallmentRest {},
    InOpeningBalance {},
}

/// Which way a line's money goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportDirection {
    Charge,
    Credit,
}

/// Omitted fields are left as they are; `null` is refused. Empty text clears `memo` and
/// `cashPrice`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRowPatch {
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = ImportRowChoice)]
    pub choice: Option<ImportRowChoice>,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub category_id: Option<String>,
    /// Empty = the file's text.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub description: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub memo: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = RuleStatus)]
    pub status: Option<RuleStatus>,
    /// Another account for this row alone (a workbook's).
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub account_id: Option<String>,
    /// Only for a cell that could not be read.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub date: Option<String>,
    /// Only for a cell that could not be read; es-CL text, a charge with a minus sign.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub amount: Option<String>,
    /// Only for a cell that could not be read; as in "3/12", empty = not an installment.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub installment: Option<String>,
    /// What the line is, whatever sign the file gives it: sending the same one twice changes
    /// nothing. The row starts again when it changes.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = ImportDirection)]
    pub direction: Option<ImportDirection>,
    /// `YYYY-MM`.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub first_due_month: Option<String>,
    /// es-CL text, in the row's currency.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub cash_price: Option<String>,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub interest_category_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRowsUpdateInput {
    pub batch_id: String,
    pub rows: ImportRowSelection,
    pub patch: ImportRowPatch,
}

/// Shares each of the rows on its own (DEC-502 Q5); `split: null` stops sharing them.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportRowsShareInput {
    pub batch_id: String,
    pub rows: ImportRowSelection,
    /// Required on the wire, so leaving it out is never a silent "stop sharing".
    #[serde(deserialize_with = "Option::deserialize")]
    #[specta(type = Option<SplitInput>)]
    pub split: Option<SplitInput>,
    /// Whether the account's next imported purchases arrive shared like this (DEC-550). Omitted,
    /// it stays as it is.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = bool)]
    pub is_usual: Option<bool>,
}

/// The review after a change to its rows. A change that doesn't fit a row leaves it as it was.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportRowsChangeDto {
    pub batch: ImportBatchDto,
    pub changed: u32,
    pub skipped: u32,
    /// Rows to look at again after a corrected date, amount or installment: they need a decision,
    /// came out as something other than what was marked, lost something the user had entered, or
    /// keep a cash price to check.
    pub asked_again: Vec<ImportAskedAgainDto>,
}

/// A corrected row starts again as if the file had said so all along (DEC-511, DEC-512).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportAskedAgainDto {
    /// The row as it is now; it may no longer fit the filter in use.
    pub row: ImportRowDto,
    /// What the user had entered, earlier or in the same save, that no longer holds.
    pub dropped: Vec<ImportDroppedField>,
    /// The amount or the number of installments changed and a cash price typed in an earlier save
    /// stays: the user checks it again (DEC-513). `false` when this save sent one.
    pub check_cash_price: bool,
}

/// What a correction can drop, listed in this order. The choice and the split always go, and count
/// as dropped when the row does not end up with them; a split the user removed stays removed. The
/// same choice of another transaction, recurring item or number of installments is not the same choice. The others stay, and are not
/// listed, while any of the row's new options can use them and they are still valid. The
/// description, note, status and cells corrected before always stay.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportDroppedField {
    Choice,
    Split,
    /// The row's own account, in a workbook.
    Account,
    Category,
    CashPrice,
    InterestCategory,
    FirstDueMonth,
}

/// A category name in a statement that means nothing yet, for the sides that still need one. A
/// workbook's labels are in [`ImportWorkbookDto`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnknownCategoryDto {
    pub name: String,
    pub charge_count: u32,
    pub credit_count: u32,
    /// The kind a category created for it starts with.
    pub suggested_kind: CategoryKind,
    /// What it is resolved to is remembered with the format, not only for this import.
    pub is_remembered: bool,
}

/// The rows a file's category name is resolved for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportSides {
    Charges,
    Credits,
    Both,
}

/// What a name in a file means: a category, or the account of a workbook's savings.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum ImportTarget {
    Category { category_id: String },
    Account { account_id: String },
}

/// A statement's category name; a workbook's label goes through [`ImportWorkbookUpdateInput`].
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportCategoryResolveInput {
    pub batch_id: String,
    pub name: String,
    pub applies_to: ImportSides,
    pub target: ImportTarget,
}

// ───────────────────────────── commit and undo ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ImportCommitDto {
    Committed {
        batch: Box<ImportBatchDto>,
    },
    /// Recorded data changed since the review was prepared: nothing was written.
    NeedsReview {
        /// Rows that went back to unresolved; may be empty.
        row_ids: Vec<String>,
    },
}

/// Recurring items that go back to unpaid.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UnpaidRecurringDto {
    pub count: u32,
    pub names: Vec<String>,
}

/// Transactions this import created that a later one merged with; they are deleted anyway.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct LaterMergeDto {
    pub count: u32,
    pub file_name: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum UndoBlockReason {
    Reconciled,
    /// `participantName` already paid back their share.
    Reimbursed,
    /// It uses an account this Mac doesn't have now (REQ-705).
    AccountHidden,
    /// Only its owner corrects what is on its account, `accountId` (DEC-759). Not said beside
    /// `account_hidden`.
    OwnerOnly,
}

/// A transaction that keeps the import from being undone (DEC-502 Q4).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UndoBlockerDto {
    pub entry_id: String,
    pub date: String,
    pub description: String,
    pub reason: UndoBlockReason,
    pub participant_name: Option<String>,
    /// Of `owner_only`, while this Mac has the account; else `null`.
    /// Always sent; optional in TS only so rows built by hand need not spell it.
    #[specta(optional)]
    pub account_id: Option<String>,
}

/// What undoing an import does. With `blockers` it can't be undone.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportUndoPreviewDto {
    pub batch_id: String,
    /// Opaque: what this preview was made from; `import_undo` takes it back.
    pub token: String,
    pub deleted_count: u32,
    /// Of the deleted ones, those edited since.
    pub edited_count: u32,
    /// Transactions that stay and go back to how they were.
    pub restored_count: u32,
    pub opening_balance_count: u32,
    pub unpaid_recurring: UnpaidRecurringDto,
    pub later_merges: Vec<LaterMergeDto>,
    /// A later settlement counted these transactions: who owes whom changes.
    pub changes_settlement: bool,
    pub blockers: Vec<UndoBlockerDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportUndoInput {
    pub batch_id: String,
    pub token: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum ImportUndoDto {
    Undone {
        batch: Box<ImportBatchDto>,
    },
    /// Something changed since the preview: nothing was written.
    PreviewChanged {
        preview: ImportUndoPreviewDto,
    },
}

// ───────────────────────────── the workbook ─────────────────────────────

/// `import_workbook_headings`: what is under each heading of the year, to be confirmed before anything
/// is prepared (DEC-576).
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportWorkbookHeadingsInput {
    pub path: String,
    pub year: u16,
    /// Those given so far: they change what is under the others.
    pub answers: Vec<ImportHeadingAnswerInput>,
}

/// What the user says is under a heading.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportHeadingAnswer {
    Income,
    Expense,
    Savings,
    NotHeading,
    /// Each label under it is asked about.
    DependsOnRow,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportHeadingAnswerInput {
    /// The heading's, or the one of a name without amounts.
    pub key: String,
    /// `null`: it is a heading, and nobody has said of what yet.
    #[serde(deserialize_with = "Option::deserialize")]
    #[specta(type = Option<ImportHeadingAnswer>)]
    pub answer: Option<ImportHeadingAnswer>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportWorkbookHeadingsDto {
    /// Opaque: which file this list is of; `import_workbook_stage` takes it back.
    pub fingerprint: String,
    /// In the file's order.
    pub headings: Vec<ImportHeadingDto>,
    /// Names without amounts all year, that the user can say are headings.
    pub unused: Vec<ImportUnusedNameDto>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportHeadingDto {
    pub key: String,
    /// `null` for the rows without a heading.
    pub name: Option<String>,
    /// The first names under it.
    pub rows: Vec<String>,
    pub more_row_count: u32,
    pub amount_count: u32,
    pub month_count: u32,
    /// As its cells say, since its direction is what is being asked; `null` when it is too large.
    pub total: Option<MoneyDto>,
    /// `null` when the user must choose.
    pub proposed: Option<ImportHeadingAnswer>,
    /// `depends_on_row` is offered.
    pub may_depend: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportUnusedNameDto {
    pub key: String,
    pub name: String,
}

/// Everything the workbook's page shows (`pages/importar-planilla.md`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportWorkbookDto {
    pub batch: ImportBatchDto,
    /// Labels that still need a type or a category; the review waits for them.
    pub missing_count: u32,
    /// Rows that only add others up, which were left out (DEC-571).
    pub sums_left_out_count: u32,
    /// Those that are missing first, then the file's order.
    pub labels: Vec<ImportLabelDto>,
    pub months: Vec<ImportMonthDto>,
    pub balances: Vec<ImportBalanceDto>,
}

/// The part of the workbook's sheet a label is in. With its name, it tells labels apart
/// (DEC-511); it never changes, whatever kind the user picks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportSheetPart {
    Income,
    Expense,
    Savings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportLabelKind {
    Expense,
    Income,
    /// Not imported.
    Skip,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportLabelDto {
    pub name: String,
    /// `null` when it depends on the row (DEC-581).
    pub part: Option<ImportSheetPart>,
    /// `null` until the user says it, when the sheet doesn't (DEC-577).
    pub kind: Option<ImportLabelKind>,
    pub category_id: Option<String>,
    /// `null` = the default account.
    pub account_id: Option<String>,
    pub row_count: u32,
    /// It still needs a type or a target, and has rows in a ticked month: the review waits for it.
    pub is_missing: bool,
    /// What it means is remembered with the format, not only for this import.
    pub is_remembered: bool,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportMonthDto {
    pub period: String,
    pub is_included: bool,
    /// 0 = the file has no movements in it.
    pub row_count: u32,
    /// Transactions already recorded in it, in any account.
    pub existing_count: u32,
    pub rows_total: MoneyDto,
    /// The total the sheet states; `null` when it has none to compare.
    pub sheet_total: Option<MoneyDto>,
    pub agrees: bool,
}

/// What the import does to an account that receives rows.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportBalanceDto {
    pub account_id: String,
    /// `null` when the account has no opening balance.
    pub opening_before: Option<MoneyDto>,
    pub opening_before_date: Option<String>,
    pub opening_after: MoneyDto,
    pub opening_after_date: String,
    /// The same before and after.
    pub today: MoneyDto,
}

/// Omitted fields, labels and months are left as they are.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportWorkbookUpdateInput {
    pub batch_id: String,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = String)]
    pub account_id: Option<String>,
    /// `true` once the user goes on to the review.
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = bool)]
    pub is_prepared: Option<bool>,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = Vec<ImportLabelInput>)]
    pub labels: Option<Vec<ImportLabelInput>>,
    #[serde(default, deserialize_with = "present")]
    #[specta(optional, type = Vec<ImportMonthInput>)]
    pub months: Option<Vec<ImportMonthInput>>,
}

/// One label as the page now shows it: a target left out is one not chosen yet.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportLabelInput {
    pub name: String,
    /// With its name, which label it is: `null` for one without a part.
    #[serde(deserialize_with = "Option::deserialize")]
    #[specta(type = Option<ImportSheetPart>)]
    pub part: Option<ImportSheetPart>,
    /// `null` while nobody has said it.
    #[serde(deserialize_with = "Option::deserialize")]
    #[specta(type = Option<ImportLabelKind>)]
    pub kind: Option<ImportLabelKind>,
    #[specta(optional)]
    pub category_id: Option<String>,
    #[specta(optional)]
    pub account_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportMonthInput {
    pub period: String,
    pub is_included: bool,
}

// ───────────────────────────── rules ─────────────────────────────

/// How a rule compares text, ignoring case and accents except in `matches` (a regular expression).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuleTextOp {
    Contains,
    StartsWith,
    Is,
    Matches,
}

/// The two states a rule or a row can set; reconciling is not one of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RuleStatus {
    Pending,
    Cleared,
}

/// A condition; all of a rule's must hold. Ranges include both ends; equal ends mean "is".
/// Amounts have no sign.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RuleConditionInput {
    Description { op: RuleTextOp, text: String },
    DescriptionOneOf { texts: Vec<String> },
    Amount { from: MoneyInput, to: MoneyInput },
    Account { account_id: String },
    AccountOneOf { account_ids: Vec<String> },
    Date { from: String, to: String },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RuleActionInput {
    Category { category_id: String },
    Memo { text: String },
    Status { status: RuleStatus },
}

/// Creates a rule, first in the order, or edits one in its place when `id` is given.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleInput {
    #[specta(optional)]
    pub id: Option<String>,
    /// Empty or omitted: Rust names it from its first condition, or from all its "contiene" ones
    /// when the first is one (DEC-538).
    #[specta(optional)]
    pub name: Option<String>,
    /// The language Rust names it in: the app's now, which only this device knows. Omitted: the
    /// household's.
    #[specta(optional)]
    pub language: Option<Locale>,
    pub is_enabled: bool,
    pub scope: ShareScope,
    pub conditions: Vec<RuleConditionInput>,
    pub actions: Vec<RuleActionInput>,
    /// The open review it is used on at once: the category where there is none or a suggested
    /// one, and the note and status where neither a rule nor the user set them.
    #[specta(optional)]
    pub review_id: Option<String>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RuleConditionDto {
    Description { op: RuleTextOp, text: String },
    DescriptionOneOf { texts: Vec<String> },
    Amount { from: MoneyDto, to: MoneyDto },
    Account { account_id: String },
    AccountOneOf { account_ids: Vec<String> },
    Date { from: String, to: String },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase"
)]
pub enum RuleActionDto {
    Category { category_id: String },
    Memo { text: String },
    Status { status: RuleStatus },
}

/// A rule. They come in order: for each of category, note and status the first match wins.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleDto {
    pub id: String,
    pub name: String,
    pub is_enabled: bool,
    pub scope: ShareScope,
    pub conditions: Vec<RuleConditionDto>,
    pub actions: Vec<RuleActionDto>,
    /// Kept from an older version and never applied (N-500).
    pub payee_name: Option<String>,
    /// A category or account it names is archived, so it isn't applied.
    pub is_suspended: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleSaveDto {
    pub rule: RuleDto,
    /// Rows of the review it was used on; `null` when none was given.
    pub review_rows_changed: Option<u32>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleMoveInput {
    pub id: String,
    /// Its new place in the list, from 0.
    pub index: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleApplyPreviewInput {
    pub rule_id: String,
}

/// The transactions a rule would change (REQ-509).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleApplyPreviewDto {
    /// Opaque: what this list was made from; `rule_apply` takes it back.
    pub token: String,
    pub rows: Vec<RuleApplyRowDto>,
    /// Matching ones left out because they are reconciled.
    pub reconciled_count: u32,
    /// Matching ones left out because they are purchases in installments.
    pub installment_count: u32,
    /// Matching ones whose category the rule leaves alone: they pay a recurring item, or income
    /// would become a refund or a refund income. One can still be in `rows` for its note or status.
    pub category_kept_count: u32,
}

/// `null` = that field does not change.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleApplyRowDto {
    pub entry_id: String,
    pub date: String,
    pub description: String,
    pub amount: MoneyDto,
    pub category: Option<CategoryChangeDto>,
    pub memo: Option<MemoChangeDto>,
    pub status: Option<StatusChangeDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryChangeDto {
    pub before_id: Option<String>,
    pub after_id: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemoChangeDto {
    pub before: String,
    pub after: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct StatusChangeDto {
    pub before: RuleStatus,
    pub after: RuleStatus,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RuleApplyInput {
    pub rule_id: String,
    pub entry_ids: Vec<String>,
    pub token: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RuleApplyDto {
    /// `skipped`: listed ones that changed since the preview, left as they are.
    Applied { changed: u32, skipped: u32 },
    /// The rule itself changed since the preview: nothing was written.
    RuleChanged {},
}

/// What "Crear regla" starts from: a row under review or a transaction (N-506).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(
    tag = "type",
    rename_all = "snake_case",
    rename_all_fields = "camelCase",
    deny_unknown_fields
)]
pub enum RuleProposeInput {
    Row { row_id: String },
    Entry { entry_id: String },
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleProposalDto {
    /// One "contains" condition each, all of which must hold (DEC-537).
    pub texts: Vec<String>,
    pub category_id: Option<String>,
    pub scope: ShareScope,
    /// A rule already gives that category to that row or transaction.
    pub is_covered: bool,
}

// ───────────────────────────── learned categories ─────────────────────────────

/// What a saved format remembers a name in its files means.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportMappingDto {
    pub id: String,
    pub profile_id: String,
    pub name: String,
    pub applies_to: ImportSides,
    /// A workbook's label; `null` for a statement's category.
    pub part: Option<ImportSheetPart>,
    pub target: ImportTarget,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ImportMappingUpdateInput {
    pub id: String,
    pub target: ImportTarget,
}

/// Turns off a learned suggestion, also on the rows under review that have it.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SuggestionIgnoreInput {
    pub description: String,
    pub category_id: String,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct IgnoredSuggestionDto {
    pub id: String,
    pub text: String,
    pub category_id: String,
}

// ───────────────────────────── while one runs ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ImportStep {
    Reading,
    Matching,
    Preparing,
    Saving,
    Undoing,
}

/// Where the running import is: a step and numbers, nothing from its file (N-502, N-506).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ImportProgressDto {
    pub step: ImportStep,
    pub done: u32,
    /// `null` while it is not known.
    pub total: Option<u32>,
    pub cancellable: bool,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    /// `Debug` of a type read from `v`, whose every text is "SECRETO".
    fn debug<T: serde::de::DeserializeOwned + std::fmt::Debug>(v: Value) -> String {
        format!("{:?}", serde_json::from_value::<T>(v).unwrap())
    }

    /// The desktop shell answers what serde says, before any of our code runs.
    #[test]
    fn a_password_of_another_type_is_never_repeated() {
        for password in [
            "481352",
            "4813.52",
            "true",
            "[481352]",
            r#"{"a":481352}"#,
            "-481352",
        ] {
            let more = r#""accountId":"a","profile":{"type":"built_in"}"#;
            let short = format!(r#"{{"path":"a.pdf","password":{password}}}"#);
            let long = format!(r#"{{"path":"a.pdf","password":{password},{more}}}"#);
            let said = [
                serde_json::from_str::<ImportDetectInput>(&short).err(),
                serde_json::from_str::<ImportPreviewInput>(&short).err(),
                serde_json::from_str::<ImportStageInput>(&long).err(),
            ];
            for error in said {
                let error = error.expect("it is no text").to_string();
                assert!(error.starts_with("the password is not a text"), "{error}");
            }
        }
    }

    /// DEC-504 Q12: what a user's file says, or where it is, can't reach a log through `{:?}`.
    #[test]
    fn debug_of_a_type_with_a_path_or_bank_text_shows_none_of_it() {
        let s = "SECRETO";
        let mapping = json!({
            "format": "xlsx", "sheet": s, "headerRow": 1, "dateColumn": 0, "dateFormat": "yyyy-mm-dd",
            "descriptionColumn": 1, "amount": { "type": "single", "column": 2, "charges": "negative" },
            "decimalSeparator": "."
        });
        let new = json!({ "type": "new", "name": s, "scope": "device", "mapping": mapping });
        let rows = json!({ "type": "ids", "ids": ["r"] });
        let patch = json!({ "description": s, "memo": s, "amount": s, "installment": s });
        let label = json!({ "name": s, "part": "expense", "kind": "skip" });
        let answer = json!({ "key": s, "answer": "expense" });
        let split = json!({ "mode": "equal", "parts": [{ "newParticipantName": s }] });
        let condition = json!({ "type": "description", "op": "is", "text": s });
        let action = json!({ "type": "memo", "text": s });
        let shown = [
            debug::<ColumnMapping>(mapping.clone()),
            debug::<ColumnMappingDraft>(mapping.clone()),
            debug::<ImportDetectInput>(json!({ "path": s })),
            debug::<ImportPreviewInput>(json!({ "path": s, "mapping": mapping })),
            debug::<ImportProfileSaveInput>(json!({ "name": s, "scope": "device" })),
            debug::<ImportProfileChoice>(new.clone()),
            debug::<ImportStageInput>(json!({ "path": s, "accountId": "a", "profile": new })),
            debug::<ImportHeadingAnswerInput>(answer.clone()),
            debug::<ImportWorkbookHeadingsInput>(
                json!({ "path": s, "year": 2026, "answers": [answer] }),
            ),
            debug::<ImportWorkbookStageInput>(json!({ "path": s, "year": 2026, "accountId": "a",
                "answers": [answer], "fingerprint": s })),
            debug::<ImportRowPatch>(patch.clone()),
            debug::<ImportRowsUpdateInput>(json!({ "batchId": "b", "rows": rows, "patch": patch })),
            debug::<ImportRowsShareInput>(json!({ "batchId": "b", "rows": rows, "split": split })),
            debug::<ImportCategoryResolveInput>(
                json!({ "batchId": "b", "name": s, "appliesTo": "both",
                "target": { "type": "category", "categoryId": "c" } }),
            ),
            debug::<ImportLabelInput>(label.clone()),
            debug::<ImportWorkbookUpdateInput>(json!({ "batchId": "b", "labels": [label] })),
            debug::<RuleConditionInput>(condition.clone()),
            debug::<RuleActionInput>(action.clone()),
            debug::<RuleInput>(json!({ "name": s, "isEnabled": true, "scope": "device",
                "conditions": [condition], "actions": [action] })),
            debug::<SuggestionIgnoreInput>(json!({ "description": s, "categoryId": "c" })),
            debug::<ImportPreviewLineDto>(json!({ "line": 1, "cells": [s] })),
            debug::<ImportIssueDto>(
                json!({ "code": "date_unreadable", "field": "date", "cell": s,
                "isCharge": null, "isCorrected": false }),
            ),
            debug::<LaterMergeDto>(json!({ "count": 1, "fileName": s })),
            debug::<RuleConditionDto>(json!({ "type": "description", "op": "is", "text": s })),
            debug::<RuleActionDto>(json!({ "type": "memo", "text": s })),
            debug::<MemoChangeDto>(json!({ "before": s, "after": s })),
            debug::<IgnoredSuggestionDto>(json!({ "id": "i", "text": s, "categoryId": "c" })),
        ];
        for text in shown {
            assert!(text.ends_with(" { .. }") && !text.contains(s), "{text}");
        }
    }

    /// How many types of `source` derive `Debug`, and their fields that can hold text or money.
    /// A text field is safe by its name (an id, a date, a token); money never is.
    fn printed(source: &str) -> (usize, Vec<String>) {
        let (mut seen, mut bad) = (0, Vec::new());
        for item in source.split("#[derive(").skip(1) {
            let (derives, body) = item.split_once(")]").unwrap();
            if !derives.contains("Debug") {
                continue;
            }
            seen += 1;
            let body: Vec<_> = body
                .split("\n}")
                .next()
                .unwrap()
                .lines()
                .map(str::trim)
                .filter(|l| !l.starts_with("//") && !l.starts_with("#["))
                .collect();
            let owner = body.iter().find(|l| l.starts_with("pub ")).unwrap();
            let body = body.join("\n");
            for field in body.split([',', '{', '}', '(', ')', ';', '\n']) {
                let (name, ty) = field.split_once(": ").unwrap_or(("", field));
                let name = name.trim().trim_start_matches("pub ");
                let money = ["MoneyDto", "MoneyInput", "SplitInput", "SharePartInput"]
                    .iter()
                    .any(|t| ty.contains(t));
                let safe = [
                    "id", "ids", "token", "date", "from", "to", "period", "months", "month",
                    "cursor",
                ]
                .iter()
                .any(|n| name == *n || name.ends_with(&format!("_{n}")));
                if money || ty.contains("String") && !safe {
                    bad.push(format!("{owner} {name}"));
                }
            }
        }
        (seen, bad)
    }

    /// Every type that can hold a file's text or an amount prints through `redacted!`, one added
    /// later too.
    #[test]
    fn no_type_with_text_or_money_derives_debug() {
        let source = include_str!("import.rs");
        let (seen, bad) = printed(source.split("#[cfg(test)]").next().unwrap());
        assert_eq!(bad, Vec::<String>::new());
        assert!(seen > 40, "{seen} types read");
        for leak in [
            "pub enum X {\n    Row { row_id: String, text: String },\n}",
            "pub enum X {\n    Text(String),\n}",
            "pub struct X(pub String);\n",
            "pub struct X {\n    pub from: MoneyDto,\n}",
            "pub struct X {\n    pub month: Option<MoneyInput>,\n}",
        ] {
            let (_, bad) = printed(&format!("#[derive(Clone, Debug)]\n{leak}"));
            assert_eq!(bad.len(), 1, "{leak}");
        }
        let refund = json!({ "accountId": "a", "categoryId": "c", "date": "2026-12-01",
            "amount": { "amount": "SECRETO", "currency": "CLP" }, "description": "SECRETO", "memo": "SECRETO" });
        assert_eq!(
            debug::<crate::api::RefundInput>(refund),
            "RefundInput { .. }"
        );
    }

    /// N-512: the page shows the file's lines while its columns are being chosen, and nothing is
    /// staged or saved with some of them missing.
    #[test]
    fn only_the_preview_takes_a_mapping_without_its_columns() {
        let mapping = json!({ "format": "csv", "headerRow": 1, "dateFormat": "dd/mm/yyyy", "decimalSeparator": "," });
        let input = json!({ "path": "/x.csv", "mapping": mapping });
        let preview: ImportPreviewInput = serde_json::from_value(input).unwrap();
        let mapping = preview.mapping.unwrap();
        assert!(mapping.date_column.is_none() && mapping.amount.is_none());
        let profile = json!({ "type": "new", "name": "X", "scope": "device", "mapping": mapping });
        assert!(serde_json::from_value::<ImportProfileChoice>(profile).is_err());
        let save = json!({ "name": "X", "scope": "device", "mapping": mapping });
        assert!(serde_json::from_value::<ImportProfileSaveInput>(save).is_err());
    }

    #[test]
    fn leaving_out_the_split_is_refused_and_null_stops_sharing() {
        let input = json!({ "batchId": "b", "rows": { "type": "ids", "ids": ["r"] } });
        assert!(serde_json::from_value::<ImportRowsShareInput>(input.clone()).is_err());
        let mut stop = input;
        stop["split"] = Value::Null;
        let parsed: ImportRowsShareInput = serde_json::from_value(stop).unwrap();
        assert!(parsed.split.is_none());
    }
}
