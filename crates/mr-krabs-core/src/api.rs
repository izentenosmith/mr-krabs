//! Serializable DTOs and errors that cross the shell boundary.
//! Field names are camelCase on the wire to match TypeScript conventions.
//!
//! Every type here derives `specta::Type`; `packages/api-client/src/bindings.ts` is generated
//! from them by the `bindings_are_fresh` test in `commands.rs` (docs/04, design Q4).
//! Ids are UUID strings and dates are civil `YYYY-MM-DD` strings; both are validated in core.
//! Optional *input* fields are `#[specta(optional)]` (`field?: T | null`): serde reads a
//! missing `Option` as `None`. Optional *output* fields are always present, as `null`.

use std::collections::BTreeMap;
use std::fmt::Display;

use mrk_money::{Money, format_en, format_es_cl};
use serde::{Deserialize, Serialize};
use specta::Type;

mod field_reason;
mod import;
mod sync;
pub use field_reason::FieldReason;
pub use import::*;
pub use sync::*;

// ───────────────────────────── errors ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ErrorCode {
    Validation,
    NotFound,
    UnknownCommand,
    /// The command is registered but its slice has not landed yet (a contract stub).
    NotImplemented,
    /// An amount's currency differs from its account's.
    CurrencyMismatch,
    /// The postings of an entry do not sum to zero per currency.
    UnbalancedEntry,
    /// The change collides with existing state (e.g. editing a reconciled leg).
    Conflict,
    Internal,
    /// A backup did not decrypt: a wrong passphrase or a damaged file, indistinguishable by
    /// design (DEC-903 Q7).
    BackupPassphrase,
    /// A backup from a newer app: a newer format or schema (DEC-903 Q7).
    BackupTooNew,
    /// Not a Mr Krabs backup, or its database failed a check (DEC-903 Q7).
    BackupInvalid,
    /// A file that can't be imported; the reason is in `fields.file`, never in the message
    /// (DEC-504 Q12).
    ImportParse,
    /// The user stopped the import: nothing was written.
    ImportCancelled,
}

impl ErrorCode {
    /// Every code the core can emit; each needs copy under `errors.code` in both catalogues.
    pub const ALL: &'static [ErrorCode] = &[
        ErrorCode::Validation,
        ErrorCode::NotFound,
        ErrorCode::UnknownCommand,
        ErrorCode::NotImplemented,
        ErrorCode::CurrencyMismatch,
        ErrorCode::UnbalancedEntry,
        ErrorCode::Conflict,
        ErrorCode::Internal,
        ErrorCode::BackupPassphrase,
        ErrorCode::BackupTooNew,
        ErrorCode::BackupInvalid,
        ErrorCode::ImportParse,
        ErrorCode::ImportCancelled,
    ];
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, thiserror::Error)]
#[error("{code:?}: {message}")]
pub struct ApiError {
    pub code: ErrorCode,
    /// Developer message (English); the UI shows i18n text, not this.
    pub message: String,
    /// Field → i18n key, for forms. `null` when the error is not about specific fields.
    pub fields: Option<BTreeMap<String, String>>,
}

impl ApiError {
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            fields: None,
        }
    }
    pub fn validation(e: impl Display) -> Self {
        Self::new(ErrorCode::Validation, e.to_string())
    }
    pub fn internal(e: impl Display) -> Self {
        Self::new(ErrorCode::Internal, e.to_string())
    }
    /// A catalogued command whose slice has not landed yet.
    pub fn not_implemented(command: &str) -> Self {
        Self::new(
            ErrorCode::NotImplemented,
            format!("{command} is not implemented yet"),
        )
    }
    /// Adds a field error: the field name as on the wire → the reason's `errors.field.*` key.
    pub fn with_field(self, field: impl Into<String>, reason: FieldReason) -> Self {
        self.insert(field.into(), reason.key().to_owned())
    }
    /// Adds a value under `fields` that is not a field error's i18n key: a code the page maps
    /// from its own typed list (the rates import's `file` reason, the export's `path`) or a
    /// line number. A field refusal uses `with_field`.
    pub fn with_detail(self, field: impl Into<String>, value: impl Into<String>) -> Self {
        let value = value.into();
        debug_assert!(
            !value.starts_with("errors.field."),
            "{value} is a field error's key: use with_field"
        );
        self.insert(field.into(), value)
    }
    fn insert(mut self, field: String, value: String) -> Self {
        self.fields
            .get_or_insert_with(BTreeMap::new)
            .insert(field, value);
        self
    }
}

// ───────────────────────────── app & money ─────────────────────────────

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HealthDto {
    pub status: String,
    pub version: String,
    pub schema_version: u32,
    pub latest_schema_version: u32,
    pub db_path: Option<String>,
}

/// Money on the wire: minor units as a **string** (no JS number precision issues)
/// plus a display string formatted in Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MoneyDto {
    pub minor: String,
    pub currency: String,
    pub display: String,
}

impl MoneyDto {
    pub fn from_money(m: Money) -> Self {
        Self {
            minor: m.minor.to_string(),
            currency: m.currency.to_string(),
            display: m.display_es_cl(),
        }
    }
}

/// User-typed money as text; parsed in Rust.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MoneyInput {
    pub amount: String,
    pub currency: String,
}

// ───────────────────────────── household ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub enum Locale {
    #[serde(rename = "es-CL")]
    EsCl,
    #[serde(rename = "en")]
    En,
}

/// How installment purchases count against budgets (docs/03).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BudgetMode {
    AtPurchase,
    PerInstallment,
}

/// What the app needs at start: `household` is `null` until onboarding creates it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BootstrapDto {
    pub household: Option<HouseholdDto>,
    pub members: Vec<MemberDto>,
    /// The member this device belongs to; `null` before onboarding.
    pub me: Option<MemberDto>,
    pub settings: Option<SettingsDto>,
    pub schema_version: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HouseholdDto {
    pub id: String,
    pub name: String,
    pub base_currency: String,
    pub locale: Locale,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MemberDto {
    pub id: String,
    pub display_name: String,
    /// A design-system token, never a raw colour (DEC-200 Q1); `null` until one is chosen.
    pub color: Option<MemberColor>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub base_currency: String,
    pub locale: Locale,
    pub budget_mode: BudgetMode,
}

/// Onboarding: creates the household, its first member (me) and the default categories.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct HouseholdInput {
    pub name: String,
    pub my_name: String,
    pub base_currency: String,
    /// Defaults to es-CL.
    #[specta(optional)]
    pub locale: Option<Locale>,
}

// ───────────────────────────── accounts ─────────────────────────────

/// Which accounts and entries a screen shows (Personal / Household / Combined tabs).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Personal,
    Household,
    Combined,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AccountKind {
    Checking,
    Savings,
    CuentaVista,
    Cash,
    CreditCard,
    Loan,
    Mortgage,
    Investment,
    OtherAsset,
    OtherLiability,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AccountScope {
    Personal,
    Household,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Visibility {
    Private,
    SharedSummary,
    SharedFull,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountDto {
    pub id: String,
    pub name: String,
    pub kind: AccountKind,
    pub currency: String,
    pub scope: AccountScope,
    /// Set for personal accounts only.
    pub owner_member_id: Option<String>,
    pub visibility: Visibility,
    pub institution: Option<String>,
    /// e.g. `•••• 4417`; never a full number.
    pub number_mask: Option<String>,
    pub is_archived: bool,
    pub sort_order: i32,
    /// Credit cards (DEC-102 Q4): the limit, in the account's currency; `null` when unset.
    pub credit_limit: Option<MoneyDto>,
    /// Day of the month the statement closes (1–31, clamped to the month's end).
    pub statement_day: Option<u8>,
    /// Day of the month after the statement the bill is due (1–31, clamped).
    pub due_day: Option<u8>,
    /// A card's other-currency section (e.g. its USD account), linked from the CLP account.
    pub linked_account_id: Option<String>,
    /// `receivable` on the "Por cobrar" account core creates per owner and currency
    /// (DEC-201 Q5); `null` on every account the user creates.
    pub system_role: Option<AccountSystemRole>,
    /// Only its owner corrects what is on it (DEC-759): new transactions still go in, and a
    /// workbook doesn't take it (DEC-589).
    /// Always sent; optional in TS only so accounts built by hand need not spell it.
    #[specta(optional)]
    pub owner_only: bool,
}

/// A sidebar row: the account and its balance, computed in Rust from its live legs.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountSummaryDto {
    pub account: AccountDto,
    pub balance: MoneyDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountDetailDto {
    pub account: AccountDto,
    pub balance: MoneyDto,
    /// The opening-balance entry, when the account has one.
    pub opening_balance: Option<OpeningBalanceDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OpeningBalanceDto {
    pub amount: MoneyDto,
    pub date: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountListQuery {
    pub view: View,
    /// Defaults to `false`.
    #[specta(optional)]
    pub include_archived: Option<bool>,
}

/// Create or edit an account. Defaults: scope `household` (visibility `shared_full`);
/// a personal account is owned by me (visibility `shared_summary`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct AccountInput {
    pub name: String,
    pub kind: AccountKind,
    pub currency: String,
    #[specta(optional)]
    pub scope: Option<AccountScope>,
    #[specta(optional)]
    pub visibility: Option<Visibility>,
    #[specta(optional)]
    pub institution: Option<String>,
    #[specta(optional)]
    pub number_mask: Option<String>,
    #[specta(optional)]
    pub opening_balance: Option<OpeningBalanceInput>,
    /// Card fields (DEC-102 Q4), `credit_card` accounts only (else `VALIDATION`). An update
    /// replaces them: an omitted field is cleared. The limit, in the account's currency (else
    /// `CURRENCY_MISMATCH`), ≥ 0.
    #[specta(optional)]
    pub credit_limit: Option<MoneyInput>,
    /// 1–31.
    #[specta(optional)]
    pub statement_day: Option<u8>,
    /// 1–31.
    #[specta(optional)]
    pub due_day: Option<u8>,
    /// The card's other-currency section: a live `credit_card` in another currency that is no
    /// other card's section and has none of its own.
    #[specta(optional)]
    pub linked_account_id: Option<String>,
    /// The member a personal account belongs to (DEC-201 Q4). Omitted on `account_create` = me;
    /// omitted on `account_update` = the owner is unchanged (never a silent reassignment, C0
    /// F8). Personal accounts only (else `VALIDATION`).
    #[specta(optional)]
    pub owner_member_id: Option<String>,
}

impl AccountInput {
    /// Whether the input sets any card field.
    pub fn has_card_fields(&self) -> bool {
        self.credit_limit.is_some()
            || self.statement_day.is_some()
            || self.due_day.is_some()
            || self.linked_account_id.is_some()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OpeningBalanceInput {
    /// In the account's currency, or `CURRENCY_MISMATCH`.
    pub amount: MoneyInput,
    pub date: String,
}

// ───────────────────────────── categories ─────────────────────────────

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum CategoryKind {
    Expense,
    Income,
}

/// `category_tree` filter: one kind's tree, or both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryTreeQuery {
    #[specta(optional)]
    pub kind: Option<CategoryKind>,
}

/// One node of the live category tree (any depth): seeded and user categories, archived
/// ones flagged, deleted and merged ones left out.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryNodeDto {
    pub id: String,
    /// `null` at a root.
    pub parent_id: Option<String>,
    pub kind: CategoryKind,
    pub name: String,
    pub icon: Option<String>,
    pub is_archived: bool,
    pub sort_order: i32,
    pub children: Vec<CategoryNodeDto>,
}

/// One category as written by `category_create`/`update`/`move`/`archive` (no children).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDto {
    pub id: String,
    /// `null` at a root.
    pub parent_id: Option<String>,
    pub kind: CategoryKind,
    pub name: String,
    pub icon: Option<String>,
    pub is_archived: bool,
    pub sort_order: i32,
}

/// `category_create`: a new category of `kind`, at the root or under `parentId` (same kind).
/// `name` is trimmed, 1–80 characters, unique among its live siblings (DEC-30 Q10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryInput {
    pub kind: CategoryKind,
    #[specta(optional)]
    pub parent_id: Option<String>,
    pub name: String,
    #[specta(optional)]
    pub icon: Option<String>,
}

/// `category_update`: rename and/or change the icon; kind is immutable. An omitted (or
/// `null`) field is left unchanged; an empty `icon` clears it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryUpdateInput {
    pub id: String,
    #[specta(optional)]
    pub name: Option<String>,
    #[specta(optional)]
    pub icon: Option<String>,
}

/// `category_move`: reparent (`parentId` omitted or `null` = root) and place at `index`
/// (0-based) among the new siblings. At the root, `index` counts only the roots of the
/// category's own kind (X-20); the other kind's roots are neither counted nor renumbered.
/// Cycles and a different kind are `VALIDATION`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryMoveInput {
    pub id: String,
    #[specta(optional)]
    pub parent_id: Option<String>,
    pub index: u32,
}

/// `category_archive`: archive (cascades to the subtree for pickers) or unarchive. History
/// and reports keep archived categories.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryArchiveInput {
    pub id: String,
    pub archived: bool,
}

/// `category_delete`: without `mergeIntoId` the category must be unused (else
/// `VALIDATION`); with it, its entries, budget lines and sub-categories move there first. A
/// `mergeIntoId` archived in effect (its own flag or an ancestor's) is refused with
/// `VALIDATION`, `fields.mergeIntoId = "errors.field.archived"` (X-29); errors found while
/// planning the merge (`NOT_FOUND`, the self, kind and descendant refusals, budget amounts that
/// can't be summed) answer first. Deleting a category archived in effect leaves its
/// sub-categories archived under the target (DEC-63).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryDeleteInput {
    pub id: String,
    #[specta(optional)]
    pub merge_into_id: Option<String>,
}

// ───────────────────────────── budgets ─────────────────────────────

/// Whose budget line: the household's, or my personal one (the member is always me).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum BudgetScope {
    Personal,
    Household,
}

/// `budget_set`: upserts the one live line for `(period, categoryId, scope, me)` (DEC-30
/// Q9). `amount` is typed text in the household's base currency; `""` or zero deletes the
/// line, also on a category archived since (archived in effect, X-19); a positive amount
/// needs a live category that is not archived in effect (`VALIDATION`, `archived`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetSetInput {
    /// `YYYY-MM`.
    pub period: String,
    pub category_id: String,
    pub scope: BudgetScope,
    pub amount: String,
}

/// A budget line as stored. `budget_set` answers `null` instead when it deleted the line
/// (or there was none to delete).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetCellDto {
    pub id: String,
    pub period: String,
    pub category_id: String,
    pub scope: BudgetScope,
    /// Set for personal lines only.
    pub member_id: Option<String>,
    pub amount: MoneyDto,
}

/// `budget_copy_month`: copies `from`'s live lines into `to` (both `YYYY-MM`), filling empty
/// slots only, never overwriting (DEC-30 Q9). Household lines and my own personal lines are
/// copied; lines of categories archived in effect or deleted are skipped. Answers the number
/// of lines written. No other key is accepted.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct BudgetCopyInput {
    pub from: String,
    pub to: String,
    /// The lens whose lines are copied (DEC-202 Q7): `personal` or `household` copies only
    /// that lens's lines; `combined` copies none (`VALIDATION` on `view`,
    /// Q-m3-contract-2-1). Omitted = household lines and my personal lines.
    #[specta(optional)]
    pub view: Option<View>,
    /// Only `false` (or omitted) is accepted in M2: copying fills empty slots only (DEC-30
    /// Q9). `true` answers `VALIDATION` with `overwrite: errors.field.notAllowed` and writes
    /// nothing (Q-budget-commands-1).
    #[specta(optional)]
    pub overwrite: Option<bool>,
}

// ───────────────────────────── reports ─────────────────────────────
//
// Every report totals the household's base currency. Postings in other currencies are
// converted with the latest rate on or before their date, half to even per posting, and
// counted in `converted`; with no such rate they are left out and counted in `excluded`
// (DEC-100 Q3, ADR-0014; M2's DEC-29 Q8 left them all out). Actuals are by entry date, net of refunds,
// and positive in the row's own direction (spent for expense, received for income); transfers
// are never income or expense (DEC-29 Q7). A group row's amounts are its own plus all its
// descendants' (roll-up, DEC-30 Q9). Rows are in category-tree order (depth-first, siblings
// by sort order, name, id; X-16), archived categories included, unless a report says
// otherwise. Everything the UI shows arrives ready from Rust (X-17, CLAUDE.md rule 5): money
// as `MoneyDto`, percentages as `PercentDto`, and chart coordinates as signed `plot` values.

/// A percentage: integer basis points (10000 = 100 %, never a float) and its text in every
/// UI language, always with one decimal (half away from zero). The language is the device's
/// choice, unknown here, so the UI picks one (DEC-953).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PercentDto {
    pub bp: i32,
    pub display: PercentTextDto,
}

/// One percentage's text per UI language, keyed by [`Locale`]'s wire names.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
pub struct PercentTextDto {
    /// `"12,7 %"`; the space before `%` is a no-break space, U+00A0.
    #[serde(rename = "es-CL")]
    pub es_cl: String,
    /// `"12.7%"`, with no space.
    pub en: String,
}

impl PercentDto {
    pub fn from_bp(bp: i32) -> Self {
        let bp_wide = i64::from(bp);
        let tenths = (bp_wide + bp_wide.signum() * 5) / 10;
        Self {
            bp,
            display: PercentTextDto {
                es_cl: format!("{}\u{a0}%", format_es_cl(tenths, 1, "")),
                en: format!("{}%", format_en(tenths, 1)),
            },
        }
    }
}

/// Postings left out of a report because they are not in the base currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExcludedDto {
    pub currency: String,
    pub count: u32,
}

/// Postings converted into the base currency with the latest rate on or before their date
/// (DEC-100 Q3), counted by their own currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ConvertedDto {
    pub currency: String,
    pub count: u32,
}

/// A category row of a report: where it sits in the tree.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReportCategoryDto {
    pub id: String,
    pub parent_id: Option<String>,
    /// 0 at a root.
    pub depth: u32,
    pub kind: CategoryKind,
    pub name: String,
    /// Effective: true when this category or any ancestor it is placed under is archived
    /// (archive cascades at read time, DEC-30 Q10 / X-19). Its money still counts.
    pub is_archived: bool,
    /// Has sub-categories: its amounts are roll-up subtotals.
    pub is_group: bool,
}

/// Planned vs actual for one period; `diff` = planned − actual.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PlanActualDto {
    pub planned: MoneyDto,
    pub actual: MoneyDto,
    pub diff: MoneyDto,
}

/// `budget_matrix`: one calendar year.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMatrixQuery {
    /// 1970–9999.
    pub year: u16,
    pub view: View,
}

/// One category row of the matrix: 12 months, January first, and the year's total.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMatrixRowDto {
    pub category: ReportCategoryDto,
    /// Planned (rolled up), actual (rolled up) and diff, per month.
    pub months: Vec<PlanActualDto>,
    /// The sum of `months`.
    pub year: PlanActualDto,
    /// This category's own planned line per month (no descendants), for in-cell editing.
    pub own_planned: Vec<MoneyDto>,
}

/// One summary row of the matrix: 12 months, January first, and the year's total.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetSummaryRowDto {
    pub months: Vec<PlanActualDto>,
    /// The sum of `months`.
    pub year: PlanActualDto,
}

/// The matrix's summary rows. The expense row's actual is the page's "Total gastos".
/// `saved` and `freeCashFlow` have no plan (budgets are per category, DEC-30 Q9): their
/// `planned` is always 0 and `diff` = −actual; the page shows "—" for both.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMatrixSummaryDto {
    pub income: BudgetSummaryRowDto,
    pub expense: BudgetSummaryRowDto,
    pub saved: BudgetSummaryRowDto,
    pub free_cash_flow: BudgetSummaryRowDto,
}

/// `budget_matrix`: a year of plan vs real (FR-BU-08).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BudgetMatrixDto {
    pub year: u16,
    pub view: View,
    pub base_currency: String,
    pub rows: Vec<BudgetMatrixRowDto>,
    pub summary: BudgetMatrixSummaryDto,
    pub excluded: Vec<ExcludedDto>,
    /// Postings converted into the base currency, by currency (DEC-100 Q3).
    pub converted: Vec<ConvertedDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct MonthCalendarQuery {
    /// `YYYY-MM`.
    pub month: String,
    pub view: View,
}

/// One category row of the calendar: an actual per day of the month.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarRowDto {
    pub category: ReportCategoryDto,
    /// `daysInMonth` entries, day 1 first.
    pub days: Vec<MoneyDto>,
    pub total: MoneyDto,
}

/// Per-day totals of the calendar's root rows, by kind (`daysInMonth` entries each).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDayTotalsDto {
    pub income: Vec<MoneyDto>,
    pub expense: Vec<MoneyDto>,
}

/// `report_month_calendar`: categories × days for one month.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CalendarDto {
    pub month: String,
    pub view: View,
    pub base_currency: String,
    pub days_in_month: u32,
    pub rows: Vec<CalendarRowDto>,
    pub day_totals: CalendarDayTotalsDto,
    pub excluded: Vec<ExcludedDto>,
    /// Postings converted into the base currency, by currency (DEC-100 Q3).
    pub converted: Vec<ConvertedDto>,
}

/// `report_cash_flow`: monthly, `from`..=`to` (both `YYYY-MM`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowQuery {
    pub from: String,
    pub to: String,
    pub view: View,
}

/// A month's cash-flow lines as chart coordinates: `expense` and `saved` are the display
/// amounts negated, `income` and `freeCashFlow` as they are, so bars below zero need no
/// arithmetic in the UI. A net-refunded expense or a net withdrawal from savings (negative
/// display amount) therefore plots above zero, as money coming in.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowPlotDto {
    pub income: MoneyDto,
    pub expense: MoneyDto,
    pub saved: MoneyDto,
    pub free_cash_flow: MoneyDto,
}

/// One month of cash flow: free cash flow = income − expense − saved (DEC-29 Q7). The
/// amounts are for display, each net and positive in its own direction: `expense` is
/// negative when refunds exceed spending, `saved` when more was withdrawn from savings than
/// put in, `income` when claw-backs exceed income. `plot` is for charts.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowMonthDto {
    /// `YYYY-MM`.
    pub month: String,
    pub income: MoneyDto,
    pub expense: MoneyDto,
    pub saved: MoneyDto,
    pub free_cash_flow: MoneyDto,
    pub plot: CashFlowPlotDto,
    /// saved ÷ income, rounded once in Rust; `null` when income is 0 or negative. Negative
    /// when `saved` is (a net withdrawal). `bp` is clamped to the `i32` range (an extreme
    /// ratio is reported at the bound, never wrapped).
    pub savings_rate: Option<PercentDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CashFlowDto {
    pub view: View,
    pub base_currency: String,
    /// One entry per month, `from` first.
    pub months: Vec<CashFlowMonthDto>,
    pub excluded: Vec<ExcludedDto>,
    /// Postings converted into the base currency, by currency (DEC-100 Q3).
    pub converted: Vec<ConvertedDto>,
}

/// `report_spending`: expense by category, `from`..=`to` (both `YYYY-MM`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SpendingQuery {
    pub from: String,
    pub to: String,
    pub view: View,
    /// Only expenses attributed to this member (DEC-201 Q6).
    #[specta(optional)]
    pub member_id: Option<String>,
}

/// One category's spending (rolled up) and its share of `total`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownRowDto {
    pub category: ReportCategoryDto,
    /// Spent, net of refunds, for display: positive, or negative when refunds exceed
    /// spending (a credit).
    pub amount: MoneyDto,
    /// `amount` as a chart coordinate: an outflow, so `-amount` (a credit plots above zero).
    pub plot: MoneyDto,
    /// Share of `total`, 0–10000 bp: the roots' shares sum to exactly 10000 and a group's own
    /// share plus its children's equal its share (largest remainder, rounded once in Rust). A
    /// row whose `amount` is ≤ 0 has share 0; every share is `null` when `total` is ≤ 0.
    pub share: Option<PercentDto>,
}

/// `report_spending`. Rows are depth-first, but siblings come **largest `amount` first**,
/// ties by the tree's sibling order (sort order, name, id; X-16).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BreakdownDto {
    pub view: View,
    pub base_currency: String,
    pub rows: Vec<BreakdownRowDto>,
    pub total: MoneyDto,
    pub excluded: Vec<ExcludedDto>,
    /// Postings converted into the base currency, by currency (DEC-100 Q3).
    pub converted: Vec<ConvertedDto>,
}

// ───────────────────────────── transactions ─────────────────────────────

/// A new two-leg transaction, or the replacement for an existing expense, income or transfer;
/// core expands it into balanced postings (design Q1). Installment purchases and FX exchanges
/// are create-only: once saved they are read-only (DEC-109).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum NewTxInput {
    Expense(CategoryTxInput),
    Income(CategoryTxInput),
    Transfer(TransferInput),
    /// A card purchase in *cuotas* (DEC-100 Q2, DEC-102 Q5). Create-only (DEC-109):
    /// `tx_update` refuses it, and any edit of a saved one, with `VALIDATION` (`type`).
    InstallmentPurchase(InstallmentPurchaseInput),
    /// A currency exchange between two accounts (DEC-104 Q10). Create-only (DEC-109):
    /// `tx_create` builds it; `tx_update` refuses it, and any edit of a saved one, with
    /// `VALIDATION`.
    FxExchange(FxExchangeInput),
    /// Money back into an account against an expense category (DEC-501 Q1).
    Refund(RefundInput),
}

impl std::fmt::Debug for RefundInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RefundInput { .. }")
    }
}

/// A refund: it lowers its category's spending. Never shared or attributed.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RefundInput {
    pub account_id: String,
    /// An expense category.
    pub category_id: String,
    /// Positive amount as typed.
    pub amount: MoneyInput,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
    #[specta(optional)]
    pub memo: Option<String>,
}

/// Sets or clears the recurring rule an entry pays (DEC-103 Q7). `recurringLink` omitted or
/// `null` on the input = the link is left as it is; `{ ruleId: "r" }` sets it and
/// `{ ruleId: null }` clears it. `ruleId` must be present and no other key is accepted, so a
/// typo or `{}` is `VALIDATION`, never a silent clear (C0 F2).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecurringLinkPatch {
    /// Required on the wire (`Option::deserialize` reads it present-or-error, never defaulted);
    /// the wire type is unchanged: `string | null`.
    #[serde(deserialize_with = "Option::deserialize")]
    #[specta(type = Option<String>)]
    pub rule_id: Option<String>,
}

/// `installment_purchase`: one entry — card −(installments × installmentAmount), purchase
/// category +price, interest category +(total − price) — and its schedule (DEC-102 Q5).
/// No other key is accepted (`attributedMemberId` is `VALIDATION`, C0 F1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct InstallmentPurchaseInput {
    /// A `credit_card` account.
    pub account_id: String,
    /// The purchase category.
    pub category_id: String,
    /// The cash price.
    pub price: MoneyInput,
    /// 1–72.
    pub installments: u8,
    /// Each installment as the bank states it; installments × it ≥ price.
    pub installment_amount: MoneyInput,
    /// Required when there is interest; the preview suggests the last one used.
    #[specta(optional)]
    pub interest_category_id: Option<String>,
    /// The bank's monthly rate as typed (es-CL), display only.
    #[specta(optional)]
    pub interest_rate: Option<String>,
    /// Defaults to the household's budget mode.
    #[specta(optional)]
    pub budget_mode: Option<BudgetMode>,
    /// `YYYY-MM`. Omitted: the due month of the card's cycle holding `date` (DEC-102 Q4);
    /// required when the card has no statement or due day (Q-cards-installments-1).
    #[specta(optional)]
    pub first_due_month: Option<String>,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
    #[specta(optional)]
    pub memo: Option<String>,
    /// Shares the purchase between members and friends (DEC-202 Q7), as on an expense. The
    /// shares sum to the entry's category-leg total: `price` plus interest (D0 Q-4).
    #[specta(optional)]
    pub split: Option<SplitInput>,
}

/// `fx_exchange`: `fromAmount` leaves `fromAccountId`, `toAmount` arrives in `toAccountId`
/// (different currencies); the four-leg entry of docs/03, a transfer (DEC-104 Q10).
/// No other key is accepted (`split`, `attributedMemberId` are `VALIDATION`, C0 F1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxExchangeInput {
    pub from_account_id: String,
    pub from_amount: MoneyInput,
    pub to_account_id: String,
    pub to_amount: MoneyInput,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
    #[specta(optional)]
    pub memo: Option<String>,
}

/// An expense or income: money out of / into `accountId`, against `categoryId`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CategoryTxInput {
    pub account_id: String,
    pub category_id: String,
    /// Positive amount as typed; the type gives the direction.
    pub amount: MoneyInput,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
    #[specta(optional)]
    pub memo: Option<String>,
    /// Links the entry to a rule (it pays the rule's next occurrence) or clears the link.
    #[specta(optional)]
    pub recurring_link: Option<RecurringLinkPatch>,
    /// Shares the expense between members and friends (DEC-200 Q3). On `tx_update` it
    /// replaces the split: omitted = not shared (DEC-203 Q11, "edit resends the split"). An
    /// edit that removes or changes a share a friend has reimbursed is `CONFLICT` (Q11 (3)).
    #[specta(optional)]
    pub split: Option<SplitInput>,
    /// Whose expense an unshared expense is (DEC-201 Q6); never with `split`. On `tx_update`
    /// omitted = not attributed.
    #[specta(optional)]
    pub attributed_member_id: Option<String>,
}

impl CategoryTxInput {
    /// Whether the input uses any M3 field (`split`, `attributedMemberId`).
    pub fn has_household_fields(&self) -> bool {
        self.split.is_some() || self.attributed_member_id.is_some()
    }
}

/// Money moved between two of the household's accounts in the same currency.
/// No other key is accepted: a transfer is never shared or attributed (DEC-203 Q11), so
/// `split` or `attributedMemberId` here is `VALIDATION`, never a silent drop (C0 F1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TransferInput {
    pub from_account_id: String,
    pub to_account_id: String,
    pub amount: MoneyInput,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
    #[specta(optional)]
    pub memo: Option<String>,
    /// Links the entry to a rule (it pays the rule's next occurrence) or clears the link.
    #[specta(optional)]
    pub recurring_link: Option<RecurringLinkPatch>,
}

/// What an entry is, derived in core from its legs. An installment purchase is an expense
/// and an FX exchange a transfer (`classify`, ADR-0009); `TxDetailDto.installment` and
/// `toAmount` tell them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum TxKind {
    Expense,
    Income,
    Transfer,
    OpeningBalance,
    /// Money back against an expense category (DEC-501 Q1).
    Refund,
}

/// Status of an account leg (ADR-0009); a reconciled leg can't be edited (`CONFLICT`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum LegStatus {
    Pending,
    Cleared,
    Reconciled,
}

/// One row of the transactions table.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TxRowDto {
    pub id: String,
    pub date: String,
    pub kind: TxKind,
    pub description: String,
    /// The account the row is seen from: the queried account, else the entry's first
    /// account leg (a transfer's source).
    pub account_id: String,
    pub account_name: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    /// A transfer's other account.
    pub counter_account_id: Option<String>,
    pub counter_account_name: Option<String>,
    /// Signed, as seen from `accountId` (an expense is negative). An installment purchase's
    /// row shows its card leg; filtered by a category, the leg that matched (the price or the
    /// interest), signed as an expense, still on the card (pages/transactions.md).
    pub amount: MoneyDto,
    pub status: LegStatus,
    /// The installment count of an installment purchase; `null` on every other row.
    pub installments: Option<u8>,
    /// An FX exchange's two amounts, unsigned, whichever account the row is seen from
    /// (Q-ui-cards-dialog-2 → A, M1/DEC-6); `null` on every other row. Always sent; optional
    /// in TS only so rows built by hand need not spell it.
    #[specta(optional)]
    pub fx_amounts: Option<FxAmountsDto>,
    /// The member who paid a shared expense (the paying account's owner, DEC-200 Q3).
    pub payer_member_id: Option<String>,
    /// Whose expense an unshared expense is (DEC-201 Q6).
    pub attributed_member_id: Option<String>,
    /// Whether the entry has shares (DEC-200 Q3).
    pub is_shared: bool,
    /// A settlement between members (DEC-201 Q4); its `kind` stays `transfer` (ADR-0009). A
    /// friend's reimbursement is not one: `false` (X-200 f).
    pub is_settlement: bool,
    /// My share of a shared row, computed in Rust (DEC-207); `null` on an unshared row.
    /// `amount` stays the entry's full amount.
    pub my_share: Option<MoneyDto>,
    /// The friend whose shares this reimbursement closed (DEC-242); `null` on every other
    /// entry, a settlement included, and once the reimbursement is deleted (its shares reopen,
    /// DEC-244). Always sent; optional in TS only so rows built by hand need not spell it.
    #[specta(optional)]
    pub reimbursed_participant_id: Option<String>,
    /// Whether `accountId` is an account this Mac doesn't have (REQ-704): its id and name are
    /// then empty.
    /// Always sent; optional in TS as above, like the next three.
    #[specta(optional)]
    pub is_account_hidden: bool,
    /// Whose account that is; `null` when it isn't hidden.
    #[specta(optional)]
    pub hidden_account_member_id: Option<String>,
    /// The same for a transfer's other account, whose fields are then `null`.
    #[specta(optional)]
    pub is_counter_account_hidden: bool,
    #[specta(optional)]
    pub hidden_counter_account_member_id: Option<String>,
}

/// What left the source account (`out`) and arrived in the other (`in`), both unsigned.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FxAmountsDto {
    pub out: MoneyDto,
    #[serde(rename = "in")]
    pub in_: MoneyDto,
}

/// A transaction shaped for the edit dialog (mirrors `NewTxInput`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TxDetailDto {
    pub id: String,
    pub kind: TxKind,
    pub date: String,
    pub description: String,
    pub memo: String,
    /// Expense/income/opening balance: the account; transfer: the source account.
    pub account_id: String,
    pub category_id: Option<String>,
    /// Transfer only: the destination account.
    pub to_account_id: Option<String>,
    /// Positive, as typed in the dialog.
    pub amount: MoneyDto,
    pub status: LegStatus,
    pub deleted: bool,
    /// The recurring rule this entry pays (DEC-103 Q7).
    pub recurring_rule_id: Option<String>,
    /// Set on an installment purchase: its plan and schedule (`amount` is the total owed).
    pub installment: Option<InstallmentPlanDto>,
    /// Set on an FX exchange: what arrived in `toAccountId` (`amount` is what left).
    pub to_amount: Option<MoneyDto>,
    /// The member who paid a shared expense (the paying account's owner, DEC-200 Q3).
    pub payer_member_id: Option<String>,
    /// Whose expense an unshared expense is (DEC-201 Q6).
    pub attributed_member_id: Option<String>,
    /// The shares of a shared expense; `null` when it is not shared.
    pub split: Option<SplitDto>,
    /// A settlement between members (its `kind` stays `transfer`, ADR-0009); a friend's
    /// reimbursement is `false` (X-200 f).
    pub is_settlement: bool,
    /// The friend whose shares this reimbursement closed (DEC-242); `null` on every other
    /// entry, a settlement included, and once the reimbursement is deleted (its shares reopen,
    /// DEC-244). Always sent; optional in TS only so rows built by hand need not spell it.
    #[specta(optional)]
    pub reimbursed_participant_id: Option<String>,
    /// Whether saving this expense as a refund makes the date it paid unpaid again (DEC-523);
    /// `false` when it pays an older date or nothing. Always sent; optional in TS as above.
    #[specta(optional)]
    pub refund_reopens_date: bool,
    /// Whether `accountId` is an account this Mac doesn't have (REQ-704): it is then empty.
    /// Always sent; optional in TS as above, like the next three.
    #[specta(optional)]
    pub is_account_hidden: bool,
    /// Whose account that is; `null` when it isn't hidden.
    #[specta(optional)]
    pub hidden_account_member_id: Option<String>,
    /// The same for `toAccountId`, whose fields are then `null`.
    #[specta(optional)]
    pub is_counter_account_hidden: bool,
    #[specta(optional)]
    pub hidden_counter_account_member_id: Option<String>,
    /// Whether the friends' part of a shared expense is on a "Por cobrar" this Mac doesn't have,
    /// `payerMemberId`'s: the entry is then changed with `tx_edit_details` also when `accountId`
    /// is here. Always sent; optional in TS as above.
    #[specta(optional)]
    pub is_receivable_hidden: bool,
}

/// `tx_edit_details` (REQ-705): all that can be changed of an entry whose account is hidden.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TxEditDetailsInput {
    pub id: String,
    pub date: String,
    pub description: String,
    pub memo: String,
    pub category_id: String,
}

/// `tx_list` filter, keyset-paginated on `(date DESC, id DESC)` (design Q8). Unknown keys are
/// refused (`VALIDATION`), so a misspelled filter never answers an unfiltered page (#37 F1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TxQuery {
    pub view: View,
    #[specta(optional)]
    pub account_id: Option<String>,
    /// Entries with a leg in this category or any of its descendants (drill-down).
    #[specta(optional)]
    pub category_id: Option<String>,
    /// Only entries attributed to this member (DEC-201 Q6).
    #[specta(optional)]
    pub member_id: Option<String>,
    /// Inclusive civil dates.
    #[specta(optional)]
    pub from: Option<String>,
    #[specta(optional)]
    pub to: Option<String>,
    /// Opaque: pass back a page's `nextCursor` unchanged.
    #[specta(optional)]
    pub cursor: Option<String>,
    /// 1–500, default 100.
    #[specta(optional)]
    pub limit: Option<u32>,
}

/// One page of a keyset-paginated list; `nextCursor` is `null` on the last page.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next_cursor: Option<String>,
}

// ───────────────────────────── M9: CSV export ─────────────────────────────

/// `tx_export_csv` (DEC-902 Q5): every `tx_list` row for `query` (the page's lens and
/// filters; no `cursor` or `limit`), written as an es-CL spreadsheet CSV to `path`, the file
/// the shell's save dialog returned. The path is untrusted input and is never logged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct TxExportCsvInput {
    pub query: TxQuery,
    pub path: String,
}

/// What `tx_export_csv` wrote: the number of data lines (rows), header excluded.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TxExportCsvDto {
    pub rows: u32,
}

// ───────────────────────────── M4: settings ─────────────────────────────

/// `settings_update` (docs/04 `SettingsPatch`): an omitted field is left unchanged. Unknown
/// keys are refused (`VALIDATION`), so a misspelled field never answers a silent no-op.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettingsUpdateInput {
    /// The default for new installment plans (DEC-100 Q2); existing plans keep their own.
    #[specta(optional)]
    pub budget_mode: Option<BudgetMode>,
}

// ───────────────────────────── M4: cards and installments ─────────────────────────────
//
// A card's cycles, billed amount and limit are derived from its postings and installments,
// never stored (DEC-102 Q4).

/// `card_summary`: a `credit_card` account as of a date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CardSummaryQuery {
    pub account_id: String,
    /// Defaults to today.
    #[specta(optional)]
    pub as_of: Option<String>,
}

/// One statement cycle: `from`..=`to` (the statement date), due on `dueDate`. `billed` = the
/// cycle's non-installment charges + installments due in `dueDate`'s month − what the payments
/// up to `to` leave for it once every older statement is paid (DEC-132). Never below 0 once
/// closed; negative while open when the card holds a credit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CardCycleDto {
    pub from: String,
    pub to: String,
    pub due_date: String,
    pub billed: MoneyDto,
}

/// How close a card is to its limit (DEC-115): `near` from 90 %, `over` past it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CardLimitState {
    Ok,
    Near,
    Over,
}

/// Whether a linked section counts in its card's `used` (cards.md): `included` when a rate on
/// or before today converts it (DEC-102 Q4), `noRate` when none does. `notIncluded` was the
/// answer before FX conversion (F2) and is no longer given.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub enum CardSectionState {
    NotIncluded,
    Included,
    NoRate,
}

/// A card's other-currency section (its linked `credit_card` account, e.g. USD). Its cycles
/// follow the card's statement and due days.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CardSectionDto {
    pub account_id: String,
    pub currency: String,
    pub state: CardSectionState,
    /// What the section owes in its own currency, future installments included.
    pub used: MoneyDto,
    pub closed: Option<CardCycleDto>,
    pub open: Option<CardCycleDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CardSummaryDto {
    pub account_id: String,
    pub currency: String,
    pub credit_limit: Option<MoneyDto>,
    pub statement_day: Option<u8>,
    pub due_day: Option<u8>,
    /// What the card owes in total, future installments included, in its own currency, plus
    /// the linked section's `used` converted at the latest rate on or before today when there
    /// is one (`linked.state`).
    pub used: MoneyDto,
    /// `creditLimit − used`; `null` without a limit.
    pub available: Option<MoneyDto>,
    /// `used / creditLimit` in basis points (may pass 100 %); `null` without a positive limit.
    pub used_share: Option<PercentDto>,
    /// Near from 90 % of the limit, over when `available` < 0 (DEC-115, proposal #16);
    /// `null` without a limit.
    pub limit_state: Option<CardLimitState>,
    /// The last closed cycle (what is due next); `null` until statement and due days are set.
    pub closed: Option<CardCycleDto>,
    /// The cycle in progress at `asOf`, billed so far; `null` until the days are set.
    pub open: Option<CardCycleDto>,
    pub linked: Option<CardSectionDto>,
    pub excluded: Vec<ExcludedDto>,
    pub converted: Vec<ConvertedDto>,
    /// Installment plans with installments due after `asOf`'s month, the linked section's
    /// included (X-102), next due first.
    pub plans: Vec<CardPlanDto>,
}

/// An installment plan still owing, as the card page lists it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct CardPlanDto {
    /// The purchase entry (opens it read-only, DEC-109).
    pub entry_id: String,
    /// The card or its linked section.
    pub account_id: String,
    pub description: String,
    pub purchase_date: String,
    pub category_id: Option<String>,
    /// The next installment due (1-based) and its month `YYYY-MM`.
    pub next_number: u8,
    pub next_due_month: String,
    pub installments: u8,
    pub installment_amount: MoneyDto,
    /// What is still due, the next installment included.
    pub remaining: MoneyDto,
}

/// One installment of a schedule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentDto {
    /// 1-based.
    pub number: u8,
    /// `YYYY-MM`.
    pub due_month: String,
    pub amount: MoneyDto,
}

/// `installment_plan_preview`: the schedule an `installment_purchase` would write.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentPreviewInput {
    pub account_id: String,
    pub price: MoneyInput,
    /// 1–72.
    pub installments: u8,
    pub installment_amount: MoneyInput,
    /// `YYYY-MM`. Omitted: derived from the card's cycle holding `date`, as on save.
    #[specta(optional)]
    pub first_due_month: Option<String>,
    /// The purchase date; required when `firstDueMonth` is omitted.
    #[specta(optional)]
    pub date: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentPreviewDto {
    pub schedule: Vec<InstallmentDto>,
    /// installments × installmentAmount.
    pub total: MoneyDto,
    /// total − price (≥ 0).
    pub interest: MoneyDto,
    /// The interest category of the household's last installment purchase, if any.
    pub default_interest_category_id: Option<String>,
}

/// An installment purchase's plan, as `TxDetailDto.installment`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct InstallmentPlanDto {
    pub id: String,
    pub price: MoneyDto,
    pub installments: u8,
    pub installment_amount: MoneyDto,
    pub total: MoneyDto,
    pub interest: MoneyDto,
    pub interest_category_id: Option<String>,
    /// As typed (es-CL), display only.
    pub interest_rate: Option<String>,
    pub budget_mode: BudgetMode,
    pub first_due_month: String,
    pub schedule: Vec<InstallmentDto>,
}

// ───────────────────────────── M4: recurring ─────────────────────────────
//
// Rules follow an RFC 5545 subset interpreted in Rust (DEC-102 Q6); on the wire the subset is
// structured (`RecurrenceDto`). Occurrences are derived, never stored; an occurrence is paid
// only by an entry carrying its rule's id (DEC-103 Q7).

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RecurringKind {
    Bill,
    Income,
    Subscription,
    Transfer,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum Frequency {
    Weekly,
    Monthly,
    Yearly,
}

/// Every `interval` weeks/months/years from the rule's start date. `monthDay` (monthly and
/// yearly): 1–31 or −1 = the last day, clamped to the month's end; `null` = the start
/// date's day.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurrenceDto {
    pub freq: Frequency,
    /// ≥ 1.
    pub interval: u16,
    pub month_day: Option<i8>,
}

/// The transaction a rule posts: an expense or income against a category, or a transfer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecurringTemplateInput {
    Expense(TemplateCategoryInput),
    Income(TemplateCategoryInput),
    Transfer(TemplateTransferInput),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TemplateCategoryInput {
    pub account_id: String,
    pub category_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TemplateTransferInput {
    pub from_account_id: String,
    pub to_account_id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum RecurringTemplateDto {
    Expense(TemplateCategoryDto),
    Income(TemplateCategoryDto),
    Transfer(TemplateTransferDto),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TemplateCategoryDto {
    pub account_id: String,
    pub account_name: String,
    pub category_id: String,
    pub category_name: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct TemplateTransferDto {
    pub from_account_id: String,
    pub from_account_name: String,
    pub to_account_id: String,
    pub to_account_name: String,
}

/// What a rule expects to be paid (FR-BU-06), in the template account's currency.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum AmountExpectationInput {
    Exact(ExactAmountInput),
    /// `amount` ± `tolerancePct` (0–100).
    Approximate(ApproximateAmountInput),
    /// `min` ≤ amount ≤ `max`.
    Range(RangeAmountInput),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExactAmountInput {
    pub amount: MoneyInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ApproximateAmountInput {
    pub amount: MoneyInput,
    pub tolerance_pct: u8,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RangeAmountInput {
    pub min: MoneyInput,
    pub max: MoneyInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum AmountExpectationDto {
    Exact(ExactAmountDto),
    Approximate(ApproximateAmountDto),
    Range(RangeAmountDto),
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ExactAmountDto {
    pub amount: MoneyDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ApproximateAmountDto {
    pub amount: MoneyDto,
    pub tolerance_pct: u8,
    /// `tolerancePct` as display text (`"10,0 %"`, `"10.0%"`), for the amount text (R1, U2).
    pub tolerance: PercentDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RangeAmountDto {
    pub min: MoneyDto,
    pub max: MoneyDto,
}

/// `recurring_upsert`: without `id` creates a rule, with it replaces that rule.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurringRuleInput {
    #[specta(optional)]
    pub id: Option<String>,
    pub name: String,
    pub kind: RecurringKind,
    pub template: RecurringTemplateInput,
    pub recurrence: RecurrenceDto,
    /// The first occurrence (the rule's `nextDate` when created).
    pub start_date: String,
    /// Days after each occurrence it may be paid (e.g. a salary "20th–25th" = day 20 + 5);
    /// 0 by default, less than the period.
    #[specta(optional)]
    pub window_days: Option<u16>,
    /// `null` or omitted: no expectation (no flag).
    #[specta(optional)]
    pub amount: Option<AmountExpectationInput>,
    /// The posted entry's description; defaults to `name`.
    #[specta(optional)]
    pub description: Option<String>,
    /// How each occurrence is shared (DEC-202 Q8): stored as basis-point weights, applied to
    /// the confirmed amount with `allocate`, never scaled from template legs (DEC-117).
    #[specta(optional)]
    pub split: Option<SplitInput>,
}

/// FR-BU-06: whether a paid amount met the rule's expectation (bounds inclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum OccurrenceFlag {
    InRange,
    OutOfRange,
}

/// The latest paid occurrence of a rule and how its amount compares.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PaidOccurrenceDto {
    /// The occurrence's scheduled date.
    pub date: String,
    pub entry_id: String,
    pub amount: MoneyDto,
    /// `null` when the rule has no expectation.
    pub flag: Option<OccurrenceFlag>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurringRuleDto {
    pub id: String,
    pub name: String,
    pub kind: RecurringKind,
    pub template: RecurringTemplateDto,
    pub recurrence: RecurrenceDto,
    /// The first occurrence not yet paid or skipped.
    pub next_date: String,
    pub window_days: u16,
    pub amount: Option<AmountExpectationDto>,
    pub currency: String,
    pub description: String,
    pub last_paid: Option<PaidOccurrenceDto>,
    /// The rule's share weights (DEC-202 Q8); `null` when occurrences are not shared.
    pub split: Option<RuleSplitDto>,
}

/// An unpaid occurrence of a rule: due on `date`, payable until `windowEnd`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceDto {
    pub rule_id: String,
    pub rule_name: String,
    pub kind: RecurringKind,
    pub date: String,
    pub window_end: String,
    /// The rule's currency: what `recurring_post`'s amount is typed in.
    pub currency: String,
    pub expected: Option<AmountExpectationDto>,
    /// `windowEnd` is before today.
    pub overdue: bool,
    /// This is its rule's oldest pending occurrence: the only one that can be posted, skipped
    /// or linked now (they move the rule's next date past it, in order).
    pub actionable: bool,
    /// The rule's oldest pending occurrence (its next date): what must be posted or skipped
    /// first when this one is not `actionable`.
    pub rule_next_date: String,
}

/// Names one occurrence of a rule by its scheduled date.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OccurrenceRef {
    pub rule_id: String,
    pub occurrence_date: String,
}

/// `recurring_post`: posts the occurrence from the rule's template with the confirmed amount
/// and moves the rule's `nextDate` past it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurringPostInput {
    pub rule_id: String,
    pub occurrence_date: String,
    pub amount: MoneyInput,
    /// The entry's date; defaults to `occurrenceDate`.
    #[specta(optional)]
    pub date: Option<String>,
}

/// `recurring_link`: marks an existing unlinked entry as the occurrence's payment.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurringLinkInput {
    pub rule_id: String,
    pub occurrence_date: String,
    pub entry_id: String,
}

/// `recurring_detect`: civil dates; defaults to the last 12 months up to today. Unknown keys
/// are refused, as `TxQuery`'s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct RecurringDetectQuery {
    #[specta(optional)]
    pub from: Option<String>,
    #[specta(optional)]
    pub to: Option<String>,
}

/// A pattern `recurring_detect` found in unlinked entries (DEC-103 Q8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurringSuggestionDto {
    /// Stable for the same group of entries; `recurring_dismiss` takes it.
    pub key: String,
    pub kind: RecurringKind,
    pub account_id: String,
    pub account_name: String,
    pub category_id: Option<String>,
    pub category_name: Option<String>,
    /// A transfer suggestion's destination account; `null` otherwise.
    pub to_account_id: Option<String>,
    pub to_account_name: Option<String>,
    pub description: String,
    pub recurrence: RecurrenceDto,
    /// The next expected occurrence.
    pub start_date: String,
    pub window_days: u16,
    pub amount: AmountExpectationDto,
    /// Entries in the pattern.
    pub count: u32,
    pub last_date: String,
}

/// `recurring_dismiss`: hides a suggestion on this device.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RecurringDismissInput {
    pub key: String,
}

// ───────────────────────────── M4: upcoming and net worth ─────────────────────────────

/// `report_upcoming`: what is due from today to today + `days` (DEC-103 Q7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingQuery {
    pub days: u16,
    /// Omitted = `combined` (today's result). Próximos filters by its account's scope per
    /// view (DEC-202 Q7).
    #[specta(optional)]
    pub view: Option<View>,
}

/// An installment due in the horizon.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingInstallmentDto {
    /// The card's due date in the installment's month.
    pub date: String,
    pub plan_id: String,
    pub entry_id: String,
    pub description: String,
    pub account_id: String,
    pub account_name: String,
    /// The card page it opens: the CLP card for a linked USD section (X-102), or the section
    /// itself while that card is archived (X-119).
    pub card_id: String,
    pub number: u8,
    pub installments: u8,
    pub amount: MoneyDto,
    /// Its card's payment is also listed (same account, same date), and that payment's
    /// billed amount includes it ("Incluida en el pago de {tarjeta}.", X-102).
    pub payment_listed: bool,
}

/// A card's payment: the next one due, or what is overdue. A card can have one of each; their
/// `leftToPay` add up to everything unpaid of the statements up to the next one (X-116).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingCardDueDto {
    /// The statement's due date; for an overdue payment, the oldest unpaid statement's.
    pub date: String,
    pub account_id: String,
    pub account_name: String,
    /// The card page it opens: the CLP card for a linked USD section (X-102), or the section
    /// itself while that card is archived (X-119).
    pub card_id: String,
    /// What the statement due on `date` bills, as in `CardCycleDto`.
    pub billed: MoneyDto,
    /// The item's amount after the payments up to today, always above 0. Next payment: what is
    /// left of that statement alone. Overdue: what is left of every statement past its due date.
    pub left_to_pay: MoneyDto,
    /// Its due date has passed. Listed whatever the horizon.
    pub overdue: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum UpcomingItemDto {
    /// An unpaid occurrence (bills, subscriptions, expected income with its window).
    Occurrence(OccurrenceDto),
    Installment(UpcomingInstallmentDto),
    CardDue(UpcomingCardDueDto),
}

/// Items overdue first, then by date. Amounts are in their own currency; `excluded` and
/// `converted` count the items in another currency than the base, as the reports do.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct UpcomingDto {
    pub items: Vec<UpcomingItemDto>,
    pub excluded: Vec<ExcludedDto>,
    pub converted: Vec<ConvertedDto>,
}

/// `report_net_worth`: one point per month end, `from`..=`to` (both `YYYY-MM`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetWorthQuery {
    pub from: String,
    pub to: String,
    pub view: View,
}

/// A point as chart coordinates: liabilities negative.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetWorthPlotDto {
    pub assets: MoneyDto,
    pub liabilities: MoneyDto,
    pub net_worth: MoneyDto,
}

/// Balances at `date` (the month's end, or today for the current month), in the base
/// currency; `liabilities` positive; `netWorth` = assets − liabilities (DEC-103 Q9).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetWorthPointDto {
    /// `YYYY-MM`.
    pub month: String,
    pub date: String,
    pub assets: MoneyDto,
    pub liabilities: MoneyDto,
    pub net_worth: MoneyDto,
    pub plot: NetWorthPlotDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct NetWorthDto {
    pub view: View,
    pub base_currency: String,
    pub points: Vec<NetWorthPointDto>,
    /// Accounts with no rate on or before a point's date, by currency.
    pub excluded: Vec<ExcludedDto>,
    /// Accounts whose balance was converted at some point, by currency.
    pub converted: Vec<ConvertedDto>,
    /// No account in view has a balance in the window (X-103): the page's empty state.
    /// Always sent; typed optional because X-103 reads an absent flag as `false`.
    #[specta(optional)]
    pub is_empty: bool,
}

// ───────────────────────────── M4: FX rates ─────────────────────────────
//
// A rate reads "1 base = rate quote" (DEC-104 Q10); built-in currencies only.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum FxRateSource {
    Manual,
    Import,
    Fetched,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FxRateDto {
    pub id: String,
    pub base: String,
    pub quote: String,
    pub date: String,
    /// es-CL text, e.g. `"950,12"`; what `fx_rate_upsert` takes back.
    pub rate: String,
    pub source: FxRateSource,
}

/// `fx_rate_list`: every filter optional; dates inclusive. Unknown keys are refused, as
/// `TxQuery`'s.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct FxRateQuery {
    #[specta(optional)]
    pub base: Option<String>,
    #[specta(optional)]
    pub quote: Option<String>,
    #[specta(optional)]
    pub from: Option<String>,
    #[specta(optional)]
    pub to: Option<String>,
}

/// `fx_rate_upsert`: one rate per (base, quote, date).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FxRateInput {
    pub base: String,
    pub quote: String,
    pub date: String,
    /// es-CL text, > 0.
    pub rate: String,
}

/// `fx_rate_import_csv`: `fecha;valor` rows from a file the shell's dialog picked;
/// all-or-nothing. Existing rates are kept unless `overwrite`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FxImportInput {
    pub path: String,
    pub base: String,
    pub quote: String,
    pub overwrite: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct FxImportResultDto {
    pub added: u32,
    pub replaced: u32,
    pub unchanged: u32,
}

// ───────────────────────────── M3: members and shares ─────────────────────────────

/// A member's colour: a design-system token (`--member-a`, `--member-b`), never a hex value
/// (DEC-200 Q1).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum MemberColor {
    MemberA,
    MemberB,
}

impl MemberColor {
    /// The stored token (`member.color`); anything else reads as no colour.
    pub fn from_stored(s: &str) -> Option<Self> {
        match s {
            "member_a" => Some(Self::MemberA),
            "member_b" => Some(Self::MemberB),
            _ => None,
        }
    }
}

/// What a system-created account is for (DEC-201 Q5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AccountSystemRole {
    /// "Por cobrar": what friends owe, one per owner and currency.
    Receivable,
}

/// `member_add`: the partner, added on this Mac (DEC-200 Q1); exactly two members. The
/// household's creator holds `member_a` (K1 writes it first where it is still null, Q-2 A).
/// `color` must be the colour no member holds; a held colour is `VALIDATION` on `color`,
/// never a swap or a silent change (X-200 b, Q-m3-contract-2-3 A). Only `member_update`
/// swaps, when it picks the colour the other member holds.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberInput {
    pub display_name: String,
    pub color: MemberColor,
}

/// `member_update`: an omitted field is left unchanged. Choosing the colour the other member
/// holds swaps both members' colours in one write (X-200 b).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct MemberUpdateInput {
    pub id: String,
    #[specta(optional)]
    pub display_name: Option<String>,
    #[specta(optional)]
    pub color: Option<MemberColor>,
}

/// How a split is typed (DEC-200 Q3). Read back, a split is `equal` when equal parts
/// reproduce its amounts, else `fixed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum ShareMode {
    Equal,
    Percent,
    Fixed,
}

/// A split as typed in the dialog; Rust computes the amounts (exact sum, `allocate`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SplitInput {
    pub mode: ShareMode,
    pub parts: Vec<SharePartInput>,
}

/// One person's part: exactly one of `memberId`, `participantId` or `newParticipantName`
/// (a friend created inline, matched by name ignoring case and accents, DEC-201 Q5).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SharePartInput {
    #[specta(optional)]
    pub member_id: Option<String>,
    #[specta(optional)]
    pub participant_id: Option<String>,
    #[specta(optional)]
    pub new_participant_name: Option<String>,
    /// es-CL text: a percentage for `percent` (e.g. `"33,33"`), an amount for `fixed`;
    /// omitted for `equal`.
    #[specta(optional)]
    pub value: Option<String>,
}

/// One stored share of an entry.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ShareDto {
    pub id: String,
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    pub participant_name: Option<String>,
    pub amount: MoneyDto,
    /// The reimbursement that closed a friend's share (DEC-201 Q5); always `null` for members.
    pub settled_entry_id: Option<String>,
}

/// A shared expense's split as read back (`mode` is `equal` or `fixed`, DEC-200 Q3).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SplitDto {
    pub mode: ShareMode,
    pub shares: Vec<ShareDto>,
}

/// `split_preview`: the dialog's live split, computed in Rust (DEC-203 Q10).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SplitPreviewInput {
    /// The paying account (personal, DEC-200 Q2).
    pub account_id: String,
    pub amount: MoneyInput,
    pub split: SplitInput,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SplitPreviewPartDto {
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    pub new_participant_name: Option<String>,
    pub amount: MoneyDto,
    /// The part's share of `total`.
    pub percent: PercentDto,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SplitPreviewDto {
    pub total: MoneyDto,
    pub parts: Vec<SplitPreviewPartDto>,
    /// |`total` − Σ parts|, unsigned; `remainderKind` says which way (CLAUDE.md rule 5).
    pub remainder: MoneyDto,
    /// `missing` when the parts fall short of `total` ("faltan $X"), `over` when they exceed
    /// it; `null` when exact (X-200 a).
    pub remainder_kind: Option<RemainderKind>,
    pub is_valid: bool,
}

/// Which way a split preview misses its total (X-200 a).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum RemainderKind {
    Missing,
    Over,
}

/// A friend outside the household (FR-HH-08).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ParticipantDto {
    pub id: String,
    pub name: String,
    /// Has shares; a participant in use cannot be deleted (DEC-201 Q5).
    pub in_use: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ParticipantRenameInput {
    pub id: String,
    pub name: String,
}

/// A recurring rule's share weights (DEC-202 Q8).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleSplitDto {
    /// Derived in Rust from the stored weights, never stored: `equal` when the weights
    /// reproduce an equal split, else `percent`; never `fixed` (D0 Q-4).
    pub mode: ShareMode,
    pub parts: Vec<RuleSharePartDto>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RuleSharePartDto {
    pub member_id: Option<String>,
    pub participant_id: Option<String>,
    pub participant_name: Option<String>,
    /// Basis points; the parts sum to 10000.
    pub weight: PercentDto,
    /// The stored weight as the es-CL text a `percent` part takes (`SharePartInput.value`,
    /// e.g. `"60"`, `"33,33"`), formatted in Rust from `weight` so editing the rule reopens
    /// Porcentaje with the stored value; it parses back to the same basis points (D0 Q-7).
    pub weight_text: String,
}

// ───────────────────────────── M3: settle-up ─────────────────────────────

/// `settle_up_summary`: who owes whom, per currency, never converted (DEC-202 Q7,
/// DEC-203 Q11). Every list is empty while there is one member and nothing is shared.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettleUpDto {
    pub balances: Vec<SettleBalanceDto>,
    /// The entries since each currency's balance was last zero, newest first.
    pub entries: Vec<SettleUpEntryDto>,
    pub receivables: Vec<ReceivableDto>,
}

/// The running net balance in one currency: `debtor` owes `creditor` `amount` (≥ 0; both
/// ids `null` when it is 0).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettleBalanceDto {
    pub currency: String,
    pub debtor_member_id: Option<String>,
    pub creditor_member_id: Option<String>,
    pub amount: MoneyDto,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum SettleUpEntryKind {
    Shared,
    Settlement,
}

/// A shared expense (`amount` = what the other member owes its payer) or a settlement
/// (`amount` = what was paid; `payerMemberId` = who paid it).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct SettleUpEntryDto {
    pub entry_id: String,
    pub date: String,
    pub description: String,
    pub currency: String,
    pub kind: SettleUpEntryKind,
    pub payer_member_id: String,
    pub amount: MoneyDto,
}

/// What one friend owes one member (the Por cobrar account's owner) in one currency, with the
/// open shares a reimbursement can close: one row per friend, owner and currency (X-200 e).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct ReceivableDto {
    /// Whose Por cobrar account holds these shares (DEC-201 Q5): the member who paid.
    pub owner_member_id: String,
    pub participant_id: String,
    pub participant_name: String,
    pub currency: String,
    pub amount: MoneyDto,
    pub shares: Vec<OpenShareDto>,
    /// Whether that account is one this Mac doesn't have (REQ-704): the reimbursement is
    /// recorded on its owner's Mac. Always sent; optional in TS only so rows built by hand need
    /// not spell it.
    #[specta(optional)]
    pub is_account_hidden: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct OpenShareDto {
    pub share_id: String,
    pub entry_id: String,
    pub date: String,
    pub description: String,
    pub amount: MoneyDto,
}

/// `settlement_create`: from the debtor's personal account to the creditor's, one currency,
/// amount > 0; partial and over-payment allowed (DEC-201 Q4, DEC-203 Q11).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SettlementInput {
    pub from_account_id: String,
    pub to_account_id: String,
    pub amount: MoneyInput,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
}

/// `reimbursement_create`: a friend pays back whole shares of one currency into
/// `toAccountId` (account +x · Por cobrar −x, DEC-201 Q5). The shares must sit in one Por
/// cobrar account (one owner, one `ReceivableDto`), else `VALIDATION` (X-200 e). The entry
/// has `isSettlement: false` (X-200 f).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ReimbursementInput {
    pub participant_id: String,
    pub share_ids: Vec<String>,
    pub to_account_id: String,
    pub date: String,
    #[specta(optional)]
    pub description: Option<String>,
}

// ───────────────────────────── M9: backup and restore ─────────────────────────────

/// `backup_create`: the folder the user picked and the passphrase typed twice (DEC-902 Q4,
/// DEC-907). `Debug` shows neither: they are never logged.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupCreateInput {
    pub folder: String,
    pub passphrase: String,
}

impl std::fmt::Debug for BackupCreateInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BackupCreateInput { .. }")
    }
}

/// A backup written into the folder: its file name only, never the folder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupDto {
    pub file_name: String,
    pub schema_version: u32,
    pub app_version: String,
}

/// `backup_status`: the day of the last backup recorded in this Mac's database (`YYYY-MM-DD`,
/// `null` when none is) and whether a reminder to make one is due (REQ-910).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupStatusDto {
    pub last_backup: Option<String>,
    pub reminder_due: bool,
}

/// `backup_restore`: the backup file the user picked and its passphrase. `Debug` shows
/// neither.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct BackupRestoreInput {
    pub path: String,
    pub passphrase: String,
}

impl std::fmt::Debug for BackupRestoreInput {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("BackupRestoreInput { .. }")
    }
}

/// A finished restore: the schema the backup had, the schema now, and the name of the copy of
/// the replaced data kept in the app's folder (DEC-903 Q7).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct RestoreDto {
    pub backup_schema_version: u32,
    pub schema_version: u32,
    pub pre_restore_file_name: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn money(minor: &str, display: &str) -> MoneyDto {
        MoneyDto {
            minor: minor.into(),
            currency: "CLP".into(),
            display: display.into(),
        }
    }

    fn account() -> AccountDto {
        AccountDto {
            id: "acc-1".into(),
            name: "Cuenta corriente".into(),
            kind: AccountKind::CuentaVista,
            currency: "CLP".into(),
            scope: AccountScope::Household,
            owner_member_id: None,
            visibility: Visibility::SharedFull,
            institution: None,
            number_mask: Some("•••• 0000".into()),
            is_archived: false,
            sort_order: 0,
            credit_limit: None,
            statement_day: None,
            due_day: None,
            linked_account_id: None,
            system_role: None,
            owner_only: false,
        }
    }

    #[test]
    fn account_summary_wire_shape() {
        let dto = AccountSummaryDto {
            account: account(),
            balance: money("-12500", "-$12.500"),
        };
        insta::assert_json_snapshot!(dto, @r#"
        {
          "account": {
            "id": "acc-1",
            "name": "Cuenta corriente",
            "kind": "cuenta_vista",
            "currency": "CLP",
            "scope": "household",
            "ownerMemberId": null,
            "visibility": "shared_full",
            "institution": null,
            "numberMask": "•••• 0000",
            "isArchived": false,
            "sortOrder": 0,
            "creditLimit": null,
            "statementDay": null,
            "dueDay": null,
            "linkedAccountId": null,
            "systemRole": null,
            "ownerOnly": false
          },
          "balance": {
            "minor": "-12500",
            "currency": "CLP",
            "display": "-$12.500"
          }
        }
        "#);
    }

    #[test]
    fn tx_page_wire_shape() {
        let page = Page {
            items: vec![TxRowDto {
                id: "tx-1".into(),
                date: "2026-11-21".into(),
                kind: TxKind::Transfer,
                description: "Ahorro".into(),
                account_id: "acc-1".into(),
                account_name: "Cuenta corriente".into(),
                category_id: None,
                category_name: None,
                counter_account_id: Some("acc-2".into()),
                counter_account_name: Some("Ahorro".into()),
                amount: money("-100000", "-$100.000"),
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
            }],
            next_cursor: Some("opaque".into()),
        };
        insta::assert_json_snapshot!(page, @r#"
        {
          "items": [
            {
              "id": "tx-1",
              "date": "2026-11-21",
              "kind": "transfer",
              "description": "Ahorro",
              "accountId": "acc-1",
              "accountName": "Cuenta corriente",
              "categoryId": null,
              "categoryName": null,
              "counterAccountId": "acc-2",
              "counterAccountName": "Ahorro",
              "amount": {
                "minor": "-100000",
                "currency": "CLP",
                "display": "-$100.000"
              },
              "status": "cleared",
              "installments": null,
              "fxAmounts": null,
              "payerMemberId": null,
              "attributedMemberId": null,
              "isShared": false,
              "isSettlement": false,
              "myShare": null,
              "reimbursedParticipantId": null,
              "isAccountHidden": false,
              "hiddenAccountMemberId": null,
              "isCounterAccountHidden": false,
              "hiddenCounterAccountMemberId": null
            }
          ],
          "nextCursor": "opaque"
        }
        "#);
    }

    #[test]
    fn bootstrap_before_onboarding_wire_shape() {
        let dto = BootstrapDto {
            household: None,
            members: vec![],
            me: None,
            settings: None,
            schema_version: 2,
        };
        insta::assert_json_snapshot!(dto, @r#"
        {
          "household": null,
          "members": [],
          "me": null,
          "settings": null,
          "schemaVersion": 2
        }
        "#);
    }

    #[test]
    fn bootstrap_after_onboarding_wire_shape() {
        let me = MemberDto {
            id: "mem-1".into(),
            display_name: "Yo".into(),
            color: None,
        };
        let dto = BootstrapDto {
            household: Some(HouseholdDto {
                id: "hh-1".into(),
                name: "Casa".into(),
                base_currency: "CLP".into(),
                locale: Locale::EsCl,
            }),
            members: vec![me.clone()],
            me: Some(me),
            settings: Some(SettingsDto {
                base_currency: "CLP".into(),
                locale: Locale::EsCl,
                budget_mode: BudgetMode::PerInstallment,
            }),
            schema_version: 2,
        };
        insta::assert_json_snapshot!(dto, @r#"
        {
          "household": {
            "id": "hh-1",
            "name": "Casa",
            "baseCurrency": "CLP",
            "locale": "es-CL"
          },
          "members": [
            {
              "id": "mem-1",
              "displayName": "Yo",
              "color": null
            }
          ],
          "me": {
            "id": "mem-1",
            "displayName": "Yo",
            "color": null
          },
          "settings": {
            "baseCurrency": "CLP",
            "locale": "es-CL",
            "budgetMode": "per_installment"
          },
          "schemaVersion": 2
        }
        "#);
    }

    #[test]
    fn tx_detail_wire_shape() {
        let dto = TxDetailDto {
            id: "tx-1".into(),
            kind: TxKind::Expense,
            date: "2026-11-21".into(),
            description: "Supermercado".into(),
            memo: String::new(),
            account_id: "acc-1".into(),
            category_id: Some("cat-1".into()),
            to_account_id: None,
            amount: money("27990", "$27.990"),
            status: LegStatus::Pending,
            deleted: false,
            recurring_rule_id: None,
            installment: None,
            to_amount: None,
            payer_member_id: None,
            attributed_member_id: None,
            split: None,
            is_settlement: false,
            reimbursed_participant_id: None,
            refund_reopens_date: false,
            is_account_hidden: false,
            hidden_account_member_id: None,
            is_counter_account_hidden: false,
            hidden_counter_account_member_id: None,
            is_receivable_hidden: false,
        };
        insta::assert_json_snapshot!(dto, @r#"
        {
          "id": "tx-1",
          "kind": "expense",
          "date": "2026-11-21",
          "description": "Supermercado",
          "memo": "",
          "accountId": "acc-1",
          "categoryId": "cat-1",
          "toAccountId": null,
          "amount": {
            "minor": "27990",
            "currency": "CLP",
            "display": "$27.990"
          },
          "status": "pending",
          "deleted": false,
          "recurringRuleId": null,
          "installment": null,
          "toAmount": null,
          "payerMemberId": null,
          "attributedMemberId": null,
          "split": null,
          "isSettlement": false,
          "reimbursedParticipantId": null,
          "refundReopensDate": false,
          "isAccountHidden": false,
          "hiddenAccountMemberId": null,
          "isCounterAccountHidden": false,
          "hiddenCounterAccountMemberId": null,
          "isReceivableHidden": false
        }
        "#);
    }

    #[test]
    fn new_tx_input_is_tagged_by_type() {
        let expense: NewTxInput = serde_json::from_value(json!({
            "type": "expense",
            "accountId": "acc-1",
            "categoryId": "cat-1",
            "amount": { "amount": "27.990", "currency": "CLP" },
            "date": "2026-11-21"
        }))
        .unwrap();
        assert_eq!(
            expense,
            NewTxInput::Expense(CategoryTxInput {
                account_id: "acc-1".into(),
                category_id: "cat-1".into(),
                amount: MoneyInput {
                    amount: "27.990".into(),
                    currency: "CLP".into()
                },
                date: "2026-11-21".into(),
                description: None,
                memo: None,
                recurring_link: None,
                split: None,
                attributed_member_id: None,
            })
        );
        let income: NewTxInput = serde_json::from_value(json!({
            "type": "income", "accountId": "a", "categoryId": "c",
            "amount": { "amount": "1", "currency": "CLP" }, "date": "2026-11-21",
            "description": "Sueldo", "memo": null
        }))
        .unwrap();
        assert!(
            matches!(income, NewTxInput::Income(ref i) if i.description.as_deref() == Some("Sueldo"))
        );
        let transfer: NewTxInput = serde_json::from_value(json!({
            "type": "transfer", "fromAccountId": "a", "toAccountId": "b",
            "amount": { "amount": "100.000", "currency": "CLP" }, "date": "2026-11-21"
        }))
        .unwrap();
        assert!(matches!(transfer, NewTxInput::Transfer(ref t) if t.to_account_id == "b"));
        // And it serializes back to the same tagged shape.
        assert_eq!(serde_json::to_value(&transfer).unwrap()["type"], "transfer");
    }

    #[test]
    fn new_tx_input_rejects_unknown_type_or_missing_fields() {
        for bad in [
            json!({ "type": "split", "accountId": "a" }),
            json!({ "accountId": "a", "categoryId": "c", "amount": { "amount": "1", "currency": "CLP" }, "date": "2026-11-21" }),
            json!({ "type": "transfer", "fromAccountId": "a", "date": "2026-11-21" }),
        ] {
            assert!(
                serde_json::from_value::<NewTxInput>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn optional_inputs_may_be_omitted() {
        let q: TxQuery = serde_json::from_value(json!({ "view": "combined" })).unwrap();
        assert_eq!(q.limit, None);
        assert_eq!(q.cursor, None);
        let a: AccountInput = serde_json::from_value(json!({
            "name": "Ahorro", "kind": "savings", "currency": "CLP"
        }))
        .unwrap();
        assert_eq!(a.opening_balance, None);
        let h: HouseholdInput = serde_json::from_value(json!({
            "name": "Casa", "myName": "Yo", "baseCurrency": "CLP"
        }))
        .unwrap();
        assert_eq!(h.locale, None);
    }

    fn category() -> ReportCategoryDto {
        ReportCategoryDto {
            id: "cat-1".into(),
            parent_id: None,
            depth: 0,
            kind: CategoryKind::Expense,
            name: "Alimentación".into(),
            is_archived: false,
            is_group: true,
        }
    }

    #[test]
    fn m2_inputs_parse_with_optionals_omitted() {
        let c: CategoryInput =
            serde_json::from_value(json!({ "kind": "income", "name": "Bono" })).unwrap();
        assert_eq!((c.parent_id, c.icon), (None, None));
        let u: CategoryUpdateInput = serde_json::from_value(json!({ "id": "c" })).unwrap();
        assert_eq!((u.name, u.icon), (None, None));
        let m: CategoryMoveInput =
            serde_json::from_value(json!({ "id": "c", "index": 2 })).unwrap();
        assert_eq!((m.parent_id, m.index), (None, 2));
        let d: CategoryDeleteInput = serde_json::from_value(json!({ "id": "c" })).unwrap();
        assert_eq!(d.merge_into_id, None);
        let b: BudgetCopyInput =
            serde_json::from_value(json!({ "from": "2026-10", "to": "2026-11" })).unwrap();
        assert_eq!(b.overwrite, None);
        let s: BudgetSetInput = serde_json::from_value(json!({
            "period": "2026-11", "categoryId": "c", "scope": "personal", "amount": ""
        }))
        .unwrap();
        assert_eq!(s.scope, BudgetScope::Personal);
        let q: TxQuery =
            serde_json::from_value(json!({ "view": "combined", "categoryId": "c" })).unwrap();
        assert_eq!(q.category_id.as_deref(), Some("c"));
        assert!(
            serde_json::from_value::<BudgetMatrixQuery>(
                json!({ "year": 70000, "view": "combined" })
            )
            .is_err()
        );
    }

    /// #37 F4: every M2 input field is read from its camelCase wire name (an optional field
    /// read under the wrong name would silently become `None`).
    #[test]
    fn m2_inputs_read_every_field_by_its_wire_name() {
        let c: CategoryInput = serde_json::from_value(json!({
            "kind": "expense", "parentId": "p", "name": "Cine", "icon": "film"
        }))
        .unwrap();
        assert_eq!(
            c,
            CategoryInput {
                kind: CategoryKind::Expense,
                parent_id: Some("p".into()),
                name: "Cine".into(),
                icon: Some("film".into()),
            }
        );
        let u: CategoryUpdateInput =
            serde_json::from_value(json!({ "id": "c", "name": "Cine", "icon": "" })).unwrap();
        assert_eq!(
            (u.name.as_deref(), u.icon.as_deref()),
            (Some("Cine"), Some(""))
        );
        let m: CategoryMoveInput =
            serde_json::from_value(json!({ "id": "c", "parentId": "p", "index": 1 })).unwrap();
        assert_eq!((m.parent_id.as_deref(), m.index), (Some("p"), 1));
        let a: CategoryArchiveInput =
            serde_json::from_value(json!({ "id": "c", "archived": true })).unwrap();
        assert!(a.archived);
        let d: CategoryDeleteInput =
            serde_json::from_value(json!({ "id": "c", "mergeIntoId": "d" })).unwrap();
        assert_eq!(d.merge_into_id.as_deref(), Some("d"));
        let s: BudgetSetInput = serde_json::from_value(json!({
            "period": "2026-11", "categoryId": "c", "scope": "household", "amount": "150.000"
        }))
        .unwrap();
        assert_eq!(
            (
                s.period.as_str(),
                s.category_id.as_str(),
                s.scope,
                s.amount.as_str()
            ),
            ("2026-11", "c", BudgetScope::Household, "150.000")
        );
        let b: BudgetCopyInput = serde_json::from_value(json!({
            "from": "2026-10", "to": "2026-11", "overwrite": true
        }))
        .unwrap();
        assert_eq!(b.overwrite, Some(true));
        let q: BudgetMatrixQuery =
            serde_json::from_value(json!({ "year": 2026, "view": "household" })).unwrap();
        assert_eq!((q.year, q.view), (2026, View::Household));
        let q: MonthCalendarQuery =
            serde_json::from_value(json!({ "month": "2026-02", "view": "personal" })).unwrap();
        assert_eq!(q.month, "2026-02");
        let q: CashFlowQuery = serde_json::from_value(
            json!({ "from": "2026-01", "to": "2026-03", "view": "combined" }),
        )
        .unwrap();
        assert_eq!((q.from.as_str(), q.to.as_str()), ("2026-01", "2026-03"));
        let q: SpendingQuery = serde_json::from_value(
            json!({ "from": "2026-01", "to": "2026-03", "view": "combined" }),
        )
        .unwrap();
        assert_eq!((q.from.as_str(), q.to.as_str()), ("2026-01", "2026-03"));
    }

    #[test]
    fn category_wire_shape() {
        let dto = CategoryDto {
            id: "cat-2".into(),
            parent_id: Some("cat-1".into()),
            kind: CategoryKind::Expense,
            name: "Supermercado".into(),
            icon: None,
            is_archived: false,
            sort_order: 3,
        };
        insta::assert_json_snapshot!(dto, @r#"
        {
          "id": "cat-2",
          "parentId": "cat-1",
          "kind": "expense",
          "name": "Supermercado",
          "icon": null,
          "isArchived": false,
          "sortOrder": 3
        }
        "#);
    }

    #[test]
    fn budget_cell_wire_shape() {
        let dto = BudgetCellDto {
            id: "bl-1".into(),
            period: "2026-11".into(),
            category_id: "cat-1".into(),
            scope: BudgetScope::Household,
            member_id: None,
            amount: money("150000", "$150.000"),
        };
        insta::assert_json_snapshot!(dto, @r#"
        {
          "id": "bl-1",
          "period": "2026-11",
          "categoryId": "cat-1",
          "scope": "household",
          "memberId": null,
          "amount": {
            "minor": "150000",
            "currency": "CLP",
            "display": "$150.000"
          }
        }
        "#);
    }

    fn m(minor: &str, display: &str) -> serde_json::Value {
        json!({ "minor": minor, "currency": "CLP", "display": display })
    }

    fn plan_actual() -> PlanActualDto {
        PlanActualDto {
            planned: money("150000", "$150.000"),
            actual: money("120000", "$120.000"),
            diff: money("30000", "$30.000"),
        }
    }

    fn plan_actual_json() -> serde_json::Value {
        json!({
            "planned": m("150000", "$150.000"),
            "actual": m("120000", "$120.000"),
            "diff": m("30000", "$30.000")
        })
    }

    fn category_json() -> serde_json::Value {
        json!({
            "id": "cat-1", "parentId": null, "depth": 0, "kind": "expense",
            "name": "Alimentación", "isArchived": false, "isGroup": true
        })
    }

    #[test]
    fn percent_display_has_one_decimal_in_each_language() {
        for (bp, es_cl, en) in [
            (1250, "12,5\u{a0}%", "12.5%"),
            (1270, "12,7\u{a0}%", "12.7%"),
            (1275, "12,8\u{a0}%", "12.8%"),
            (1274, "12,7\u{a0}%", "12.7%"),
            (1000, "10,0\u{a0}%", "10.0%"),
            (0, "0,0\u{a0}%", "0.0%"),
            (10000, "100,0\u{a0}%", "100.0%"),
            (5, "0,1\u{a0}%", "0.1%"),
            (-1275, "-12,8\u{a0}%", "-12.8%"),
            (-4, "0,0\u{a0}%", "0.0%"),
            (1_234_567, "12.345,7\u{a0}%", "12,345.7%"),
            (i32::MAX, "21.474.836,5\u{a0}%", "21,474,836.5%"),
            (i32::MIN, "-21.474.836,5\u{a0}%", "-21,474,836.5%"),
        ] {
            assert_eq!(
                serde_json::to_value(PercentDto::from_bp(bp)).unwrap(),
                json!({ "bp": bp, "display": { "es-CL": es_cl, "en": en } })
            );
        }
    }

    #[test]
    fn budget_matrix_wire_shape() {
        // One month instead of twelve keeps the expectation readable; the shape is the same.
        let row = || BudgetSummaryRowDto {
            months: vec![plan_actual()],
            year: plan_actual(),
        };
        let dto = BudgetMatrixDto {
            year: 2026,
            view: View::Combined,
            base_currency: "CLP".into(),
            rows: vec![BudgetMatrixRowDto {
                category: category(),
                months: vec![plan_actual()],
                year: plan_actual(),
                own_planned: vec![money("0", "$0")],
            }],
            summary: BudgetMatrixSummaryDto {
                income: row(),
                expense: row(),
                saved: row(),
                free_cash_flow: row(),
            },
            excluded: vec![ExcludedDto {
                currency: "USD".into(),
                count: 2,
            }],
            converted: vec![],
        };
        let summary_row = json!({ "months": [plan_actual_json()], "year": plan_actual_json() });
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "year": 2026,
                "view": "combined",
                "baseCurrency": "CLP",
                "rows": [{
                    "category": category_json(),
                    "months": [plan_actual_json()],
                    "year": plan_actual_json(),
                    "ownPlanned": [m("0", "$0")]
                }],
                "summary": {
                    "income": summary_row,
                    "expense": summary_row,
                    "saved": summary_row,
                    "freeCashFlow": summary_row
                },
                "excluded": [{ "currency": "USD", "count": 2 }],
                "converted": []
            })
        );
    }

    #[test]
    fn calendar_wire_shape() {
        let dto = CalendarDto {
            month: "2026-02".into(),
            view: View::Household,
            base_currency: "CLP".into(),
            days_in_month: 28,
            rows: vec![CalendarRowDto {
                category: category(),
                days: vec![money("5000", "$5.000")],
                total: money("5000", "$5.000"),
            }],
            day_totals: CalendarDayTotalsDto {
                income: vec![money("0", "$0")],
                expense: vec![money("5000", "$5.000")],
            },
            excluded: vec![],
            converted: vec![],
        };
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "month": "2026-02",
                "view": "household",
                "baseCurrency": "CLP",
                "daysInMonth": 28,
                "rows": [{
                    "category": category_json(),
                    "days": [m("5000", "$5.000")],
                    "total": m("5000", "$5.000")
                }],
                "dayTotals": {
                    "income": [m("0", "$0")],
                    "expense": [m("5000", "$5.000")]
                },
                "excluded": [],
                "converted": []
            })
        );
    }

    #[test]
    fn cash_flow_wire_shape() {
        let dto = CashFlowDto {
            view: View::Combined,
            base_currency: "CLP".into(),
            months: vec![
                CashFlowMonthDto {
                    month: "2026-11".into(),
                    income: money("2000000", "$2.000.000"),
                    expense: money("1500000", "$1.500.000"),
                    saved: money("300000", "$300.000"),
                    free_cash_flow: money("200000", "$200.000"),
                    plot: CashFlowPlotDto {
                        income: money("2000000", "$2.000.000"),
                        expense: money("-1500000", "-$1.500.000"),
                        saved: money("-300000", "-$300.000"),
                        free_cash_flow: money("200000", "$200.000"),
                    },
                    savings_rate: Some(PercentDto::from_bp(1500)),
                },
                CashFlowMonthDto {
                    month: "2026-12".into(),
                    income: money("0", "$0"),
                    expense: money("0", "$0"),
                    saved: money("0", "$0"),
                    free_cash_flow: money("0", "$0"),
                    plot: CashFlowPlotDto {
                        income: money("0", "$0"),
                        expense: money("0", "$0"),
                        saved: money("0", "$0"),
                        free_cash_flow: money("0", "$0"),
                    },
                    savings_rate: None,
                },
            ],
            excluded: vec![],
            converted: vec![],
        };
        let zero = m("0", "$0");
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "view": "combined",
                "baseCurrency": "CLP",
                "months": [
                    {
                        "month": "2026-11",
                        "income": m("2000000", "$2.000.000"),
                        "expense": m("1500000", "$1.500.000"),
                        "saved": m("300000", "$300.000"),
                        "freeCashFlow": m("200000", "$200.000"),
                        "plot": {
                            "income": m("2000000", "$2.000.000"),
                            "expense": m("-1500000", "-$1.500.000"),
                            "saved": m("-300000", "-$300.000"),
                            "freeCashFlow": m("200000", "$200.000")
                        },
                        "savingsRate": { "bp": 1500, "display": { "es-CL": "15,0\u{a0}%", "en": "15.0%" } }
                    },
                    {
                        "month": "2026-12",
                        "income": zero, "expense": zero, "saved": zero, "freeCashFlow": zero,
                        "plot": { "income": zero, "expense": zero, "saved": zero, "freeCashFlow": zero },
                        "savingsRate": null
                    }
                ],
                "excluded": [],
                "converted": []
            })
        );
    }

    #[test]
    fn breakdown_wire_shape() {
        let dto = BreakdownDto {
            view: View::Personal,
            base_currency: "CLP".into(),
            rows: vec![BreakdownRowDto {
                category: category(),
                amount: money("45000", "$45.000"),
                plot: money("-45000", "-$45.000"),
                share: Some(PercentDto::from_bp(10000)),
            }],
            total: money("45000", "$45.000"),
            excluded: vec![ExcludedDto {
                currency: "USD".into(),
                count: 1,
            }],
            converted: vec![],
        };
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "view": "personal",
                "baseCurrency": "CLP",
                "rows": [{
                    "category": category_json(),
                    "amount": m("45000", "$45.000"),
                    "plot": m("-45000", "-$45.000"),
                    "share": { "bp": 10000, "display": { "es-CL": "100,0\u{a0}%", "en": "100.0%" } }
                }],
                "total": m("45000", "$45.000"),
                "excluded": [{ "currency": "USD", "count": 1 }],
                "converted": []
            })
        );
        let empty = BreakdownRowDto {
            category: category(),
            amount: money("0", "$0"),
            plot: money("0", "$0"),
            share: None,
        };
        assert_eq!(serde_json::to_value(empty).unwrap()["share"], json!(null));
    }

    #[test]
    fn errors_carry_codes_and_fields() {
        let e = ApiError::new(ErrorCode::CurrencyMismatch, "USD amount on a CLP account")
            .with_field("amount", FieldReason::CurrencyMismatch);
        insta::assert_json_snapshot!(e, @r#"
        {
          "code": "CURRENCY_MISMATCH",
          "message": "USD amount on a CLP account",
          "fields": {
            "amount": "errors.field.currencyMismatch"
          }
        }
        "#);
        let codes: Vec<_> = [
            ErrorCode::NotImplemented,
            ErrorCode::UnbalancedEntry,
            ErrorCode::Conflict,
        ]
        .iter()
        .map(|c| serde_json::to_value(c).unwrap())
        .collect();
        assert_eq!(
            codes,
            vec![
                json!("NOT_IMPLEMENTED"),
                json!("UNBALANCED_ENTRY"),
                json!("CONFLICT")
            ]
        );
        assert_eq!(
            serde_json::to_value(ApiError::validation("x")).unwrap(),
            json!({ "code": "VALIDATION", "message": "x", "fields": null })
        );
        // A client that omits `fields` (M0 shape) still deserializes.
        let old: ApiError =
            serde_json::from_value(json!({ "code": "NOT_FOUND", "message": "nope" })).unwrap();
        assert_eq!(old.fields, None);
    }

    // ───── M4 wire contract (REQ-35) ─────

    fn clp(amount: &str) -> MoneyInput {
        MoneyInput {
            amount: amount.into(),
            currency: "CLP".into(),
        }
    }

    fn clp_json(amount: &str) -> serde_json::Value {
        json!({ "amount": amount, "currency": "CLP" })
    }

    /// Every M4 input field is read from its camelCase wire name (#37 F4).
    #[test]
    fn m4_inputs_read_every_field_by_its_wire_name() {
        let p: NewTxInput = serde_json::from_value(json!({
            "type": "installment_purchase", "accountId": "a", "categoryId": "c",
            "price": clp_json("300.000"), "installments": 3, "installmentAmount": clp_json("105.000"),
            "interestCategoryId": "i", "interestRate": "1,5", "budgetMode": "at_purchase",
            "firstDueMonth": "2027-01", "date": "2026-12-01", "description": "Notebook", "memo": "m"
        }))
        .unwrap();
        assert_eq!(
            p,
            NewTxInput::InstallmentPurchase(InstallmentPurchaseInput {
                account_id: "a".into(),
                category_id: "c".into(),
                price: clp("300.000"),
                installments: 3,
                installment_amount: clp("105.000"),
                interest_category_id: Some("i".into()),
                interest_rate: Some("1,5".into()),
                budget_mode: Some(BudgetMode::AtPurchase),
                first_due_month: Some("2027-01".into()),
                date: "2026-12-01".into(),
                description: Some("Notebook".into()),
                memo: Some("m".into()),
                split: None,
            })
        );
        let x: NewTxInput = serde_json::from_value(json!({
            "type": "fx_exchange", "fromAccountId": "a", "fromAmount": clp_json("950.000"),
            "toAccountId": "b", "toAmount": { "amount": "1.000", "currency": "USD" },
            "date": "2026-12-01", "description": "Dólares", "memo": "m"
        }))
        .unwrap();
        assert_eq!(
            x,
            NewTxInput::FxExchange(FxExchangeInput {
                from_account_id: "a".into(),
                from_amount: clp("950.000"),
                to_account_id: "b".into(),
                to_amount: MoneyInput {
                    amount: "1.000".into(),
                    currency: "USD".into()
                },
                date: "2026-12-01".into(),
                description: Some("Dólares".into()),
                memo: Some("m".into()),
            })
        );
        let linked: NewTxInput = serde_json::from_value(json!({
            "type": "expense", "accountId": "a", "categoryId": "c", "amount": clp_json("1"),
            "date": "2026-12-01", "recurringLink": { "ruleId": "r" }
        }))
        .unwrap();
        assert!(matches!(&linked, NewTxInput::Expense(c)
            if c.recurring_link == Some(RecurringLinkPatch { rule_id: Some("r".into()) })));
        let cleared: NewTxInput = serde_json::from_value(json!({
            "type": "transfer", "fromAccountId": "a", "toAccountId": "b", "amount": clp_json("1"),
            "date": "2026-12-01", "recurringLink": { "ruleId": null }
        }))
        .unwrap();
        assert!(matches!(&cleared, NewTxInput::Transfer(t)
            if t.recurring_link == Some(RecurringLinkPatch { rule_id: None })));
        let a: AccountInput = serde_json::from_value(json!({
            "name": "Visa", "kind": "credit_card", "currency": "CLP",
            "creditLimit": clp_json("2.000.000"), "statementDay": 25, "dueDay": 5,
            "linkedAccountId": "usd"
        }))
        .unwrap();
        assert_eq!(
            (
                a.credit_limit,
                a.statement_day,
                a.due_day,
                a.linked_account_id.as_deref()
            ),
            (Some(clp("2.000.000")), Some(25), Some(5), Some("usd"))
        );
        let r: RecurringRuleInput = serde_json::from_value(json!({
            "id": "r", "name": "Sueldo", "kind": "income",
            "template": { "type": "income", "accountId": "a", "categoryId": "c" },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 20 },
            "startDate": "2026-12-20", "windowDays": 5,
            "amount": { "mode": "range", "min": clp_json("1.900.000"), "max": clp_json("2.100.000") },
            "description": "Sueldo"
        }))
        .unwrap();
        assert_eq!(
            r,
            RecurringRuleInput {
                id: Some("r".into()),
                name: "Sueldo".into(),
                kind: RecurringKind::Income,
                template: RecurringTemplateInput::Income(TemplateCategoryInput {
                    account_id: "a".into(),
                    category_id: "c".into(),
                }),
                recurrence: RecurrenceDto {
                    freq: Frequency::Monthly,
                    interval: 1,
                    month_day: Some(20),
                },
                start_date: "2026-12-20".into(),
                window_days: Some(5),
                amount: Some(AmountExpectationInput::Range(RangeAmountInput {
                    min: clp("1.900.000"),
                    max: clp("2.100.000"),
                })),
                description: Some("Sueldo".into()),
                split: None,
            }
        );
        let t: RecurringTemplateInput = serde_json::from_value(
            json!({ "type": "transfer", "fromAccountId": "a", "toAccountId": "b" }),
        )
        .unwrap();
        assert!(matches!(t, RecurringTemplateInput::Transfer(ref t) if t.to_account_id == "b"));
        let e: AmountExpectationInput = serde_json::from_value(
            json!({ "mode": "approximate", "amount": clp_json("35.000"), "tolerancePct": 10 }),
        )
        .unwrap();
        assert!(matches!(e, AmountExpectationInput::Approximate(ref a) if a.tolerance_pct == 10));
        let e: AmountExpectationInput =
            serde_json::from_value(json!({ "mode": "exact", "amount": clp_json("9.990") }))
                .unwrap();
        assert!(matches!(e, AmountExpectationInput::Exact(_)));
        let post: RecurringPostInput = serde_json::from_value(json!({
            "ruleId": "r", "occurrenceDate": "2026-12-31", "amount": clp_json("1"), "date": "2027-01-02"
        }))
        .unwrap();
        assert_eq!(
            (
                post.rule_id.as_str(),
                post.occurrence_date.as_str(),
                post.date.as_deref()
            ),
            ("r", "2026-12-31", Some("2027-01-02"))
        );
        let link: RecurringLinkInput = serde_json::from_value(
            json!({ "ruleId": "r", "occurrenceDate": "2026-12-31", "entryId": "t" }),
        )
        .unwrap();
        assert_eq!(link.entry_id, "t");
        let q: CardSummaryQuery =
            serde_json::from_value(json!({ "accountId": "a", "asOf": "2026-12-06" })).unwrap();
        assert_eq!(q.as_of.as_deref(), Some("2026-12-06"));
        let pv: InstallmentPreviewInput = serde_json::from_value(json!({
            "accountId": "a", "price": clp_json("300.000"), "installments": 3,
            "installmentAmount": clp_json("105.000"), "firstDueMonth": "2027-01"
        }))
        .unwrap();
        assert_eq!(
            (pv.installments, pv.first_due_month.as_deref(), pv.date),
            (3, Some("2027-01"), None)
        );
        let d: RecurringDetectQuery =
            serde_json::from_value(json!({ "from": "2025-12-01", "to": "2026-11-30" })).unwrap();
        assert_eq!(
            (d.from.as_deref(), d.to.as_deref()),
            (Some("2025-12-01"), Some("2026-11-30"))
        );
        let u: UpcomingQuery = serde_json::from_value(json!({ "days": 30 })).unwrap();
        assert_eq!((u.days, u.view), (30, None));
        let n: NetWorthQuery = serde_json::from_value(
            json!({ "from": "2026-01", "to": "2026-12", "view": "household" }),
        )
        .unwrap();
        assert_eq!((n.from.as_str(), n.view), ("2026-01", View::Household));
        let s: SettingsUpdateInput =
            serde_json::from_value(json!({ "budgetMode": "per_installment" })).unwrap();
        assert_eq!(s.budget_mode, Some(BudgetMode::PerInstallment));
        let f: FxRateQuery = serde_json::from_value(
            json!({ "base": "USD", "quote": "CLP", "from": "2026-01-01", "to": "2026-12-31" }),
        )
        .unwrap();
        assert_eq!(
            (f.base.as_deref(), f.quote.as_deref(), f.to.as_deref()),
            (Some("USD"), Some("CLP"), Some("2026-12-31"))
        );
        let r: FxRateInput = serde_json::from_value(
            json!({ "base": "UF", "quote": "CLP", "date": "2026-12-05", "rate": "39.123,45" }),
        )
        .unwrap();
        assert_eq!(r.rate, "39.123,45");
        let i: FxImportInput = serde_json::from_value(
            json!({ "path": "/x.csv", "base": "USD", "quote": "CLP", "overwrite": true }),
        )
        .unwrap();
        assert!(i.overwrite);
        let k: RecurringDismissInput = serde_json::from_value(json!({ "key": "k" })).unwrap();
        assert_eq!(k.key, "k");
    }

    /// C0 F2: only `{ruleId}` (a string or null) is a link patch; `{}` or a misspelled key is
    /// refused rather than read as "clear"; an omitted or null `recurringLink` is no patch.
    #[test]
    fn recurring_link_patch_needs_exactly_rule_id() {
        let expense = |link: serde_json::Value| {
            let mut v = json!({
                "type": "expense", "accountId": "a", "categoryId": "c", "amount": clp_json("1"),
                "date": "2026-12-01"
            });
            v["recurringLink"] = link;
            serde_json::from_value::<NewTxInput>(v)
        };
        let link = |tx: NewTxInput| match tx {
            NewTxInput::Expense(c) => c.recurring_link,
            _ => unreachable!(),
        };
        assert_eq!(
            link(expense(json!({ "ruleId": "r" })).unwrap()),
            Some(RecurringLinkPatch {
                rule_id: Some("r".into())
            })
        );
        assert_eq!(
            link(expense(json!({ "ruleId": null })).unwrap()),
            Some(RecurringLinkPatch { rule_id: None })
        );
        assert_eq!(link(expense(json!(null)).unwrap()), None);
        for bad in [
            json!({}),
            json!({ "rule_id": "r" }),
            json!({ "ruleId": "r", "extra": 1 }),
        ] {
            assert!(expense(bad.clone()).is_err(), "{bad}");
        }
    }

    /// M4 optionals may be omitted; patches and filters refuse unknown keys; bounded integers
    /// refuse out-of-range values at the wire.
    #[test]
    fn m4_inputs_parse_with_optionals_omitted() {
        let a: AccountInput = serde_json::from_value(
            json!({ "name": "Visa", "kind": "credit_card", "currency": "CLP" }),
        )
        .unwrap();
        assert!(!a.has_card_fields());
        let tx: NewTxInput = serde_json::from_value(json!({
            "type": "expense", "accountId": "a", "categoryId": "c", "amount": clp_json("1"),
            "date": "2026-12-01"
        }))
        .unwrap();
        assert!(matches!(&tx, NewTxInput::Expense(c) if c.recurring_link.is_none()));
        let p: InstallmentPurchaseInput = serde_json::from_value(json!({
            "accountId": "a", "categoryId": "c", "price": clp_json("1"), "installments": 1,
            "installmentAmount": clp_json("1"), "firstDueMonth": "2027-01", "date": "2026-12-01"
        }))
        .unwrap();
        assert_eq!(
            (p.interest_category_id, p.interest_rate, p.budget_mode),
            (None, None, None)
        );
        let r: RecurringRuleInput = serde_json::from_value(json!({
            "name": "Netflix", "kind": "subscription",
            "template": { "type": "expense", "accountId": "a", "categoryId": "c" },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": null },
            "startDate": "2026-12-10"
        }))
        .unwrap();
        assert_eq!(
            (r.id, r.window_days, r.amount, r.description),
            (None, None, None, None)
        );
        let q: CardSummaryQuery = serde_json::from_value(json!({ "accountId": "a" })).unwrap();
        assert_eq!(q.as_of, None);
        let post: RecurringPostInput = serde_json::from_value(json!({
            "ruleId": "r", "occurrenceDate": "2026-12-31", "amount": clp_json("1")
        }))
        .unwrap();
        assert_eq!(post.date, None);
        assert_eq!(
            serde_json::from_value::<SettingsUpdateInput>(json!({})).unwrap(),
            SettingsUpdateInput { budget_mode: None }
        );
        assert_eq!(
            serde_json::from_value::<RecurringDetectQuery>(json!({})).unwrap(),
            RecurringDetectQuery {
                from: None,
                to: None
            }
        );
        serde_json::from_value::<FxRateQuery>(json!({})).unwrap();
        for bad in [
            serde_json::from_value::<SettingsUpdateInput>(json!({ "budgetmode": "at_purchase" }))
                .is_err(),
            serde_json::from_value::<FxRateQuery>(json!({ "currency": "USD" })).is_err(),
            serde_json::from_value::<RecurringDetectQuery>(json!({ "since": "2026-01-01" }))
                .is_err(),
            serde_json::from_value::<UpcomingQuery>(json!({ "days": -1 })).is_err(),
            serde_json::from_value::<AmountExpectationInput>(
                json!({ "mode": "approximate", "amount": clp_json("1"), "tolerancePct": 300 }),
            )
            .is_err(),
            serde_json::from_value::<RecurrenceDto>(
                json!({ "freq": "daily", "interval": 1, "monthDay": null }),
            )
            .is_err(),
            serde_json::from_value::<NewTxInput>(
                json!({ "type": "fx_exchange", "fromAccountId": "a", "date": "2026-12-01" }),
            )
            .is_err(),
        ] {
            assert!(bad);
        }
    }

    fn usd(minor: &str, display: &str) -> MoneyDto {
        MoneyDto {
            minor: minor.into(),
            currency: "USD".into(),
            display: display.into(),
        }
    }

    fn cycle() -> CardCycleDto {
        CardCycleDto {
            from: "2026-10-26".into(),
            to: "2026-11-25".into(),
            due_date: "2026-12-05".into(),
            billed: money("350000", "$350.000"),
        }
    }

    fn cycle_json() -> serde_json::Value {
        json!({
            "from": "2026-10-26", "to": "2026-11-25", "dueDate": "2026-12-05",
            "billed": m("350000", "$350.000")
        })
    }

    #[test]
    fn card_summary_wire_shape() {
        let dto = CardSummaryDto {
            account_id: "card".into(),
            currency: "CLP".into(),
            credit_limit: Some(money("2000000", "$2.000.000")),
            statement_day: Some(25),
            due_day: Some(5),
            used: money("800000", "$800.000"),
            available: Some(money("1200000", "$1.200.000")),
            used_share: Some(PercentDto::from_bp(4000)),
            limit_state: Some(CardLimitState::Ok),
            closed: Some(cycle()),
            open: None,
            linked: Some(CardSectionDto {
                account_id: "card-usd".into(),
                currency: "USD".into(),
                state: CardSectionState::NotIncluded,
                used: usd("4500", "US$45,00"),
                closed: None,
                open: None,
            }),
            excluded: vec![ExcludedDto {
                currency: "USD".into(),
                count: 1,
            }],
            converted: vec![],
            plans: vec![CardPlanDto {
                entry_id: "tx-1".into(),
                account_id: "card".into(),
                description: "Refrigerador".into(),
                purchase_date: "2026-11-12".into(),
                category_id: Some("cat-1".into()),
                next_number: 2,
                next_due_month: "2027-01".into(),
                installments: 6,
                installment_amount: money("104500", "$104.500"),
                remaining: money("522500", "$522.500"),
            }],
        };
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "accountId": "card", "currency": "CLP",
                "creditLimit": m("2000000", "$2.000.000"),
                "statementDay": 25, "dueDay": 5,
                "used": m("800000", "$800.000"),
                "available": m("1200000", "$1.200.000"),
                "usedShare": { "bp": 4000, "display": { "es-CL": "40,0\u{a0}%", "en": "40.0%" } },
                "limitState": "ok",
                "closed": cycle_json(),
                "open": null,
                "linked": {
                    "accountId": "card-usd", "currency": "USD", "state": "notIncluded",
                    "used": { "minor": "4500", "currency": "USD", "display": "US$45,00" },
                    "closed": null, "open": null
                },
                "excluded": [{ "currency": "USD", "count": 1 }],
                "converted": [],
                "plans": [{
                    "entryId": "tx-1", "accountId": "card", "description": "Refrigerador",
                    "purchaseDate": "2026-11-12", "categoryId": "cat-1",
                    "nextNumber": 2, "nextDueMonth": "2027-01", "installments": 6,
                    "installmentAmount": m("104500", "$104.500"),
                    "remaining": m("522500", "$522.500")
                }]
            })
        );
    }

    fn schedule() -> Vec<InstallmentDto> {
        vec![InstallmentDto {
            number: 1,
            due_month: "2027-01".into(),
            amount: money("105000", "$105.000"),
        }]
    }

    fn schedule_json() -> serde_json::Value {
        json!([{ "number": 1, "dueMonth": "2027-01", "amount": m("105000", "$105.000") }])
    }

    #[test]
    fn installment_wire_shapes() {
        let preview = InstallmentPreviewDto {
            schedule: schedule(),
            total: money("315000", "$315.000"),
            interest: money("15000", "$15.000"),
            default_interest_category_id: None,
        };
        assert_eq!(
            serde_json::to_value(&preview).unwrap(),
            json!({
                "schedule": schedule_json(),
                "total": m("315000", "$315.000"),
                "interest": m("15000", "$15.000"),
                "defaultInterestCategoryId": null
            })
        );
        let detail = TxDetailDto {
            id: "tx-1".into(),
            kind: TxKind::Expense,
            date: "2026-12-01".into(),
            description: "Notebook".into(),
            memo: String::new(),
            account_id: "card".into(),
            category_id: Some("cat-1".into()),
            to_account_id: None,
            amount: money("315000", "$315.000"),
            status: LegStatus::Pending,
            deleted: false,
            recurring_rule_id: None,
            installment: Some(InstallmentPlanDto {
                id: "plan-1".into(),
                price: money("300000", "$300.000"),
                installments: 3,
                installment_amount: money("105000", "$105.000"),
                total: money("315000", "$315.000"),
                interest: money("15000", "$15.000"),
                interest_category_id: Some("cat-int".into()),
                interest_rate: Some("1,5".into()),
                budget_mode: BudgetMode::PerInstallment,
                first_due_month: "2027-01".into(),
                schedule: schedule(),
            }),
            to_amount: None,
            payer_member_id: None,
            attributed_member_id: None,
            split: None,
            is_settlement: false,
            reimbursed_participant_id: None,
            refund_reopens_date: false,
            is_account_hidden: false,
            hidden_account_member_id: None,
            is_counter_account_hidden: false,
            hidden_counter_account_member_id: None,
            is_receivable_hidden: false,
        };
        assert_eq!(
            serde_json::to_value(&detail).unwrap()["installment"],
            json!({
                "id": "plan-1",
                "price": m("300000", "$300.000"),
                "installments": 3,
                "installmentAmount": m("105000", "$105.000"),
                "total": m("315000", "$315.000"),
                "interest": m("15000", "$15.000"),
                "interestCategoryId": "cat-int",
                "interestRate": "1,5",
                "budgetMode": "per_installment",
                "firstDueMonth": "2027-01",
                "schedule": schedule_json()
            })
        );
        let fx = TxDetailDto {
            kind: TxKind::Transfer,
            category_id: None,
            to_account_id: Some("usd".into()),
            installment: None,
            to_amount: Some(usd("100000", "US$1.000,00")),
            ..detail
        };
        let v = serde_json::to_value(&fx).unwrap();
        assert_eq!(
            (&v["kind"], &v["toAccountId"], &v["toAmount"]["currency"]),
            (&json!("transfer"), &json!("usd"), &json!("USD"))
        );
    }

    fn expectation() -> AmountExpectationDto {
        AmountExpectationDto::Approximate(ApproximateAmountDto {
            amount: money("35000", "$35.000"),
            tolerance_pct: 10,
            tolerance: PercentDto::from_bp(1000),
        })
    }

    fn expectation_json() -> serde_json::Value {
        json!({
            "mode": "approximate", "amount": m("35000", "$35.000"), "tolerancePct": 10,
            "tolerance": { "bp": 1000, "display": { "es-CL": "10,0\u{a0}%", "en": "10.0%" } }
        })
    }

    fn occurrence() -> OccurrenceDto {
        OccurrenceDto {
            rule_id: "r".into(),
            rule_name: "Luz".into(),
            kind: RecurringKind::Bill,
            date: "2026-11-30".into(),
            window_end: "2026-12-05".into(),
            currency: "CLP".into(),
            expected: Some(expectation()),
            overdue: true,
            actionable: true,
            rule_next_date: "2026-11-30".into(),
        }
    }

    fn occurrence_json() -> serde_json::Value {
        json!({
            "ruleId": "r", "ruleName": "Luz", "kind": "bill", "date": "2026-11-30",
            "windowEnd": "2026-12-05", "currency": "CLP", "expected": expectation_json(),
            "overdue": true, "actionable": true, "ruleNextDate": "2026-11-30"
        })
    }

    #[test]
    fn recurring_wire_shapes() {
        let rule = RecurringRuleDto {
            id: "r".into(),
            name: "Luz".into(),
            kind: RecurringKind::Bill,
            template: RecurringTemplateDto::Expense(TemplateCategoryDto {
                account_id: "acc-1".into(),
                account_name: "Cuenta corriente".into(),
                category_id: "cat-1".into(),
                category_name: "Electricidad".into(),
            }),
            recurrence: RecurrenceDto {
                freq: Frequency::Monthly,
                interval: 1,
                month_day: Some(-1),
            },
            next_date: "2026-12-31".into(),
            window_days: 5,
            amount: Some(expectation()),
            currency: "CLP".into(),
            description: "Enel".into(),
            last_paid: Some(PaidOccurrenceDto {
                date: "2026-11-30".into(),
                entry_id: "tx-9".into(),
                amount: money("41000", "$41.000"),
                flag: Some(OccurrenceFlag::OutOfRange),
            }),
            split: None,
        };
        assert_eq!(
            serde_json::to_value(&rule).unwrap(),
            json!({
                "id": "r", "name": "Luz", "kind": "bill",
                "template": {
                    "type": "expense", "accountId": "acc-1", "accountName": "Cuenta corriente",
                    "categoryId": "cat-1", "categoryName": "Electricidad"
                },
                "recurrence": { "freq": "monthly", "interval": 1, "monthDay": -1 },
                "nextDate": "2026-12-31", "windowDays": 5,
                "amount": expectation_json(),
                "currency": "CLP", "description": "Enel",
                "lastPaid": {
                    "date": "2026-11-30", "entryId": "tx-9",
                    "amount": m("41000", "$41.000"), "flag": "out_of_range"
                },
                "split": null
            })
        );
        let transfer = RecurringTemplateDto::Transfer(TemplateTransferDto {
            from_account_id: "a".into(),
            from_account_name: "Cuenta".into(),
            to_account_id: "b".into(),
            to_account_name: "Ahorro".into(),
        });
        assert_eq!(
            serde_json::to_value(transfer).unwrap(),
            json!({
                "type": "transfer", "fromAccountId": "a", "fromAccountName": "Cuenta",
                "toAccountId": "b", "toAccountName": "Ahorro"
            })
        );
        let exact = AmountExpectationDto::Exact(ExactAmountDto {
            amount: money("9990", "$9.990"),
        });
        assert_eq!(
            serde_json::to_value(exact).unwrap(),
            json!({ "mode": "exact", "amount": m("9990", "$9.990") })
        );
        let range = AmountExpectationDto::Range(RangeAmountDto {
            min: money("1900000", "$1.900.000"),
            max: money("2100000", "$2.100.000"),
        });
        assert_eq!(
            serde_json::to_value(range).unwrap(),
            json!({ "mode": "range", "min": m("1900000", "$1.900.000"), "max": m("2100000", "$2.100.000") })
        );
        assert_eq!(
            serde_json::to_value(occurrence()).unwrap(),
            occurrence_json()
        );
        let suggestion = RecurringSuggestionDto {
            key: "k".into(),
            kind: RecurringKind::Subscription,
            account_id: "acc-1".into(),
            account_name: "Cuenta corriente".into(),
            category_id: None,
            category_name: None,
            to_account_id: None,
            to_account_name: None,
            description: "Netflix".into(),
            recurrence: RecurrenceDto {
                freq: Frequency::Monthly,
                interval: 1,
                month_day: Some(10),
            },
            start_date: "2026-12-10".into(),
            window_days: 2,
            amount: AmountExpectationDto::Exact(ExactAmountDto {
                amount: money("9990", "$9.990"),
            }),
            count: 6,
            last_date: "2026-11-11".into(),
        };
        assert_eq!(
            serde_json::to_value(suggestion).unwrap(),
            json!({
                "key": "k", "kind": "subscription", "accountId": "acc-1",
                "accountName": "Cuenta corriente", "categoryId": null, "categoryName": null,
                "toAccountId": null, "toAccountName": null, "description": "Netflix",
                "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 10 },
                "startDate": "2026-12-10", "windowDays": 2,
                "amount": { "mode": "exact", "amount": m("9990", "$9.990") },
                "count": 6, "lastDate": "2026-11-11"
            })
        );
    }

    #[test]
    fn upcoming_wire_shape() {
        let dto = UpcomingDto {
            items: vec![
                UpcomingItemDto::Occurrence(occurrence()),
                UpcomingItemDto::Installment(UpcomingInstallmentDto {
                    date: "2026-12-05".into(),
                    plan_id: "plan-1".into(),
                    entry_id: "tx-1".into(),
                    description: "Notebook".into(),
                    account_id: "card".into(),
                    account_name: "Visa".into(),
                    card_id: "card".into(),
                    number: 2,
                    installments: 3,
                    amount: money("105000", "$105.000"),
                    payment_listed: true,
                }),
                UpcomingItemDto::CardDue(UpcomingCardDueDto {
                    date: "2026-12-05".into(),
                    account_id: "card".into(),
                    account_name: "Visa".into(),
                    card_id: "card".into(),
                    billed: money("350000", "$350.000"),
                    left_to_pay: money("300000", "$300.000"),
                    overdue: false,
                }),
            ],
            excluded: vec![ExcludedDto {
                currency: "USD".into(),
                count: 1,
            }],
            converted: vec![],
        };
        let mut occ = occurrence_json();
        occ["type"] = json!("occurrence");
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({ "items": [
                occ,
                {
                    "type": "installment", "date": "2026-12-05", "planId": "plan-1",
                    "entryId": "tx-1", "description": "Notebook", "accountId": "card",
                    "accountName": "Visa", "cardId": "card", "number": 2, "installments": 3,
                    "amount": m("105000", "$105.000"), "paymentListed": true
                },
                {
                    "type": "card_due", "date": "2026-12-05", "accountId": "card",
                    "accountName": "Visa", "cardId": "card", "billed": m("350000", "$350.000"),
                    "leftToPay": m("300000", "$300.000"), "overdue": false
                }
            ],
            "excluded": [{ "currency": "USD", "count": 1 }],
            "converted": [] })
        );
    }

    #[test]
    fn net_worth_wire_shape() {
        let dto = NetWorthDto {
            view: View::Combined,
            base_currency: "CLP".into(),
            points: vec![NetWorthPointDto {
                month: "2026-11".into(),
                date: "2026-11-30".into(),
                assets: money("5000000", "$5.000.000"),
                liabilities: money("800000", "$800.000"),
                net_worth: money("4200000", "$4.200.000"),
                plot: NetWorthPlotDto {
                    assets: money("5000000", "$5.000.000"),
                    liabilities: money("-800000", "-$800.000"),
                    net_worth: money("4200000", "$4.200.000"),
                },
            }],
            excluded: vec![],
            converted: vec![ConvertedDto {
                currency: "UF".into(),
                count: 1,
            }],
            is_empty: false,
        };
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "view": "combined", "baseCurrency": "CLP",
                "points": [{
                    "month": "2026-11", "date": "2026-11-30",
                    "assets": m("5000000", "$5.000.000"),
                    "liabilities": m("800000", "$800.000"),
                    "netWorth": m("4200000", "$4.200.000"),
                    "plot": {
                        "assets": m("5000000", "$5.000.000"),
                        "liabilities": m("-800000", "-$800.000"),
                        "netWorth": m("4200000", "$4.200.000")
                    }
                }],
                "excluded": [],
                "converted": [{ "currency": "UF", "count": 1 }],
                "isEmpty": false
            })
        );
    }

    #[test]
    fn fx_wire_shapes() {
        let rate = FxRateDto {
            id: "fx-1".into(),
            base: "USD".into(),
            quote: "CLP".into(),
            date: "2026-12-05".into(),
            rate: "950,12".into(),
            source: FxRateSource::Import,
        };
        assert_eq!(
            serde_json::to_value(&rate).unwrap(),
            json!({
                "id": "fx-1", "base": "USD", "quote": "CLP", "date": "2026-12-05",
                "rate": "950,12", "source": "import"
            })
        );
        let result = FxImportResultDto {
            added: 250,
            replaced: 0,
            unchanged: 3,
        };
        assert_eq!(
            serde_json::to_value(&result).unwrap(),
            json!({ "added": 250, "replaced": 0, "unchanged": 3 })
        );
        let settings = SettingsUpdateInput {
            budget_mode: Some(BudgetMode::AtPurchase),
        };
        assert_eq!(
            serde_json::to_value(&settings).unwrap(),
            json!({ "budgetMode": "at_purchase" })
        );
    }

    // ───────────────────────────── M3 (REQ-200) ─────────────────────────────

    fn clp_in(amount: &str) -> MoneyInput {
        MoneyInput {
            amount: amount.into(),
            currency: "CLP".into(),
        }
    }

    #[test]
    fn m3_inputs_read_every_field_by_its_wire_name() {
        let m: MemberInput =
            serde_json::from_value(json!({ "displayName": "Pareja", "color": "member_b" }))
                .unwrap();
        assert_eq!(
            m,
            MemberInput {
                display_name: "Pareja".into(),
                color: MemberColor::MemberB
            }
        );
        let u: MemberUpdateInput =
            serde_json::from_value(json!({ "id": "m", "displayName": "Yo", "color": "member_a" }))
                .unwrap();
        assert_eq!(
            u,
            MemberUpdateInput {
                id: "m".into(),
                display_name: Some("Yo".into()),
                color: Some(MemberColor::MemberA)
            }
        );
        let split = json!({ "mode": "fixed", "parts": [
            { "memberId": "m", "value": "10.000" },
            { "participantId": "p", "value": "2.500" },
            { "newParticipantName": "Ana", "value": "2.500" }
        ] });
        let expected_split = SplitInput {
            mode: ShareMode::Fixed,
            parts: vec![
                SharePartInput {
                    member_id: Some("m".into()),
                    participant_id: None,
                    new_participant_name: None,
                    value: Some("10.000".into()),
                },
                SharePartInput {
                    member_id: None,
                    participant_id: Some("p".into()),
                    new_participant_name: None,
                    value: Some("2.500".into()),
                },
                SharePartInput {
                    member_id: None,
                    participant_id: None,
                    new_participant_name: Some("Ana".into()),
                    value: Some("2.500".into()),
                },
            ],
        };
        let p: SplitPreviewInput = serde_json::from_value(json!({
            "accountId": "a", "amount": { "amount": "15.000", "currency": "CLP" }, "split": split
        }))
        .unwrap();
        assert_eq!(
            p,
            SplitPreviewInput {
                account_id: "a".into(),
                amount: clp_in("15.000"),
                split: expected_split.clone()
            }
        );
        let r: ParticipantRenameInput =
            serde_json::from_value(json!({ "id": "p", "name": "Ana María" })).unwrap();
        assert_eq!((r.id.as_str(), r.name.as_str()), ("p", "Ana María"));
        let s: SettlementInput = serde_json::from_value(json!({
            "fromAccountId": "a", "toAccountId": "b",
            "amount": { "amount": "7.500", "currency": "CLP" },
            "date": "2026-12-21", "description": "Liquidación"
        }))
        .unwrap();
        assert_eq!(
            s,
            SettlementInput {
                from_account_id: "a".into(),
                to_account_id: "b".into(),
                amount: clp_in("7.500"),
                date: "2026-12-21".into(),
                description: Some("Liquidación".into())
            }
        );
        let r: ReimbursementInput = serde_json::from_value(json!({
            "participantId": "p", "shareIds": ["s1", "s2"], "toAccountId": "a",
            "date": "2026-12-21", "description": "Ana"
        }))
        .unwrap();
        assert_eq!(
            r,
            ReimbursementInput {
                participant_id: "p".into(),
                share_ids: vec!["s1".into(), "s2".into()],
                to_account_id: "a".into(),
                date: "2026-12-21".into(),
                description: Some("Ana".into())
            }
        );
        // The additive fields on existing inputs.
        let tx: NewTxInput = serde_json::from_value(json!({
            "type": "expense", "accountId": "a", "categoryId": "c",
            "amount": { "amount": "15.000", "currency": "CLP" }, "date": "2026-12-21",
            "split": split, "attributedMemberId": "m"
        }))
        .unwrap();
        let NewTxInput::Expense(c) = tx else {
            panic!("expense")
        };
        assert_eq!(
            (c.split, c.attributed_member_id.as_deref()),
            (Some(expected_split.clone()), Some("m"))
        );
        let a: AccountInput = serde_json::from_value(json!({
            "name": "Mía", "kind": "checking", "currency": "CLP", "scope": "personal",
            "ownerMemberId": "m"
        }))
        .unwrap();
        assert_eq!(a.owner_member_id.as_deref(), Some("m"));
        let q: TxQuery =
            serde_json::from_value(json!({ "view": "personal", "memberId": "m" })).unwrap();
        assert_eq!(q.member_id.as_deref(), Some("m"));
        let q: SpendingQuery = serde_json::from_value(
            json!({ "from": "2026-12", "to": "2026-12", "view": "combined", "memberId": "m" }),
        )
        .unwrap();
        assert_eq!(q.member_id.as_deref(), Some("m"));
        let q: UpcomingQuery =
            serde_json::from_value(json!({ "days": 30, "view": "household" })).unwrap();
        assert_eq!(q.view, Some(View::Household));
        let rule: RecurringRuleInput = serde_json::from_value(json!({
            "name": "Arriendo", "kind": "bill",
            "template": { "type": "expense", "accountId": "a", "categoryId": "c" },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": "2027-01-05",
            "split": { "mode": "percent", "parts": [
                { "memberId": "m1", "value": "60" }, { "memberId": "m2", "value": "40" }
            ] }
        }))
        .unwrap();
        assert_eq!(rule.split.map(|s| s.parts.len()), Some(2));
    }

    #[test]
    fn m3_inputs_parse_with_optionals_omitted() {
        let u: MemberUpdateInput = serde_json::from_value(json!({ "id": "m" })).unwrap();
        assert_eq!((u.display_name, u.color), (None, None));
        let e: SplitInput = serde_json::from_value(
            json!({ "mode": "equal", "parts": [{ "memberId": "m1" }, { "memberId": "m2" }] }),
        )
        .unwrap();
        assert_eq!(e.parts[1].value, None);
        let s: SettlementInput = serde_json::from_value(json!({
            "fromAccountId": "a", "toAccountId": "b",
            "amount": { "amount": "1", "currency": "CLP" }, "date": "2026-12-21"
        }))
        .unwrap();
        assert_eq!(s.description, None);
        let c: CategoryTxInput = serde_json::from_value(json!({
            "accountId": "a", "categoryId": "c",
            "amount": { "amount": "1", "currency": "CLP" }, "date": "2026-12-21"
        }))
        .unwrap();
        assert!(!c.has_household_fields());
        let a: AccountInput = serde_json::from_value(json!({
            "name": "Ahorro", "kind": "savings", "currency": "CLP"
        }))
        .unwrap();
        assert_eq!(a.owner_member_id, None);
    }

    #[test]
    fn m3_inputs_refuse_unknown_keys_and_raw_colours() {
        for bad in [
            json!({ "displayName": "X", "color": "member_a", "colour": "x" }),
            json!({ "displayName": "X", "color": "#00ff00" }),
            json!({ "displayName": "X" }),
        ] {
            assert!(
                serde_json::from_value::<MemberInput>(bad.clone()).is_err(),
                "{bad}"
            );
        }
        for bad in [
            json!({ "mode": "halves", "parts": [] }),
            json!({ "mode": "equal", "parts": [{ "member": "m" }] }),
        ] {
            assert!(
                serde_json::from_value::<SplitInput>(bad.clone()).is_err(),
                "{bad}"
            );
        }
    }

    #[test]
    fn member_and_split_wire_shapes() {
        let member = MemberDto {
            id: "m2".into(),
            display_name: "Pareja".into(),
            color: Some(MemberColor::MemberB),
        };
        assert_eq!(
            serde_json::to_value(&member).unwrap(),
            json!({ "id": "m2", "displayName": "Pareja", "color": "member_b" })
        );
        assert_eq!(
            MemberColor::from_stored("member_a"),
            Some(MemberColor::MemberA)
        );
        assert_eq!(MemberColor::from_stored("#123456"), None);
        let split = SplitDto {
            mode: ShareMode::Equal,
            shares: vec![
                ShareDto {
                    id: "s1".into(),
                    member_id: Some("m1".into()),
                    participant_id: None,
                    participant_name: None,
                    amount: money("5000", "$5.000"),
                    settled_entry_id: None,
                },
                ShareDto {
                    id: "s3".into(),
                    member_id: None,
                    participant_id: Some("p".into()),
                    participant_name: Some("Ana".into()),
                    amount: money("5000", "$5.000"),
                    settled_entry_id: Some("tx-9".into()),
                },
            ],
        };
        assert_eq!(
            serde_json::to_value(&split).unwrap(),
            json!({ "mode": "equal", "shares": [
                { "id": "s1", "memberId": "m1", "participantId": null, "participantName": null,
                  "amount": m("5000", "$5.000"), "settledEntryId": null },
                { "id": "s3", "memberId": null, "participantId": "p", "participantName": "Ana",
                  "amount": m("5000", "$5.000"), "settledEntryId": "tx-9" }
            ] })
        );
        let preview = SplitPreviewDto {
            total: money("15000", "$15.000"),
            parts: vec![SplitPreviewPartDto {
                member_id: None,
                participant_id: None,
                new_participant_name: Some("Ana".into()),
                amount: money("5000", "$5.000"),
                percent: PercentDto::from_bp(3333),
            }],
            remainder: money("10000", "$10.000"),
            remainder_kind: Some(RemainderKind::Missing),
            is_valid: false,
        };
        assert_eq!(
            serde_json::to_value(&preview).unwrap(),
            json!({
                "total": m("15000", "$15.000"),
                "parts": [{
                    "memberId": null, "participantId": null, "newParticipantName": "Ana",
                    "amount": m("5000", "$5.000"),
                    "percent": { "bp": 3333, "display": { "es-CL": "33,3\u{a0}%", "en": "33.3%" } }
                }],
                "remainder": m("10000", "$10.000"),
                "remainderKind": "missing",
                "isValid": false
            })
        );
        let over = SplitPreviewDto {
            remainder_kind: Some(RemainderKind::Over),
            ..preview.clone()
        };
        assert_eq!(
            serde_json::to_value(&over).unwrap()["remainderKind"],
            "over"
        );
        let exact = SplitPreviewDto {
            remainder: money("0", "$0"),
            remainder_kind: None,
            is_valid: true,
            ..preview
        };
        let exact = serde_json::to_value(&exact).unwrap();
        assert_eq!(
            (&exact["remainder"], &exact["remainderKind"]),
            (&m("0", "$0"), &serde_json::Value::Null)
        );
        let participant = ParticipantDto {
            id: "p".into(),
            name: "Ana".into(),
            in_use: true,
        };
        assert_eq!(
            serde_json::to_value(&participant).unwrap(),
            json!({ "id": "p", "name": "Ana", "inUse": true })
        );
        let rule = RuleSplitDto {
            mode: ShareMode::Percent,
            parts: vec![RuleSharePartDto {
                member_id: Some("m1".into()),
                participant_id: None,
                participant_name: None,
                weight: PercentDto::from_bp(6000),
                weight_text: "60".into(),
            }],
        };
        assert_eq!(
            serde_json::to_value(&rule).unwrap(),
            json!({ "mode": "percent", "parts": [{
                "memberId": "m1", "participantId": null, "participantName": null,
                "weight": { "bp": 6000, "display": { "es-CL": "60,0\u{a0}%", "en": "60.0%" } },
                "weightText": "60"
            }] })
        );
        assert_eq!(
            serde_json::to_value(AccountSystemRole::Receivable).unwrap(),
            json!("receivable")
        );
    }

    #[test]
    fn settle_up_wire_shape() {
        let dto = SettleUpDto {
            balances: vec![SettleBalanceDto {
                currency: "CLP".into(),
                debtor_member_id: Some("m2".into()),
                creditor_member_id: Some("m1".into()),
                amount: money("7500", "$7.500"),
            }],
            entries: vec![
                SettleUpEntryDto {
                    entry_id: "tx-1".into(),
                    date: "2026-12-02".into(),
                    description: "Supermercado".into(),
                    currency: "CLP".into(),
                    kind: SettleUpEntryKind::Shared,
                    payer_member_id: "m1".into(),
                    amount: money("10000", "$10.000"),
                },
                SettleUpEntryDto {
                    entry_id: "tx-2".into(),
                    date: "2026-12-01".into(),
                    description: "Liquidación".into(),
                    currency: "CLP".into(),
                    kind: SettleUpEntryKind::Settlement,
                    payer_member_id: "m2".into(),
                    amount: money("2500", "$2.500"),
                },
            ],
            receivables: vec![ReceivableDto {
                owner_member_id: "m1".into(),
                participant_id: "p".into(),
                participant_name: "Ana".into(),
                currency: "CLP".into(),
                amount: money("5000", "$5.000"),
                shares: vec![OpenShareDto {
                    share_id: "s3".into(),
                    entry_id: "tx-1".into(),
                    date: "2026-12-02".into(),
                    description: "Supermercado".into(),
                    amount: money("5000", "$5.000"),
                }],
                is_account_hidden: false,
            }],
        };
        assert_eq!(
            serde_json::to_value(&dto).unwrap(),
            json!({
                "balances": [{
                    "currency": "CLP", "debtorMemberId": "m2", "creditorMemberId": "m1",
                    "amount": m("7500", "$7.500")
                }],
                "entries": [
                    { "entryId": "tx-1", "date": "2026-12-02", "description": "Supermercado",
                      "currency": "CLP", "kind": "shared", "payerMemberId": "m1",
                      "amount": m("10000", "$10.000") },
                    { "entryId": "tx-2", "date": "2026-12-01", "description": "Liquidación",
                      "currency": "CLP", "kind": "settlement", "payerMemberId": "m2",
                      "amount": m("2500", "$2.500") }
                ],
                "receivables": [{
                    "ownerMemberId": "m1", "participantId": "p", "participantName": "Ana", "currency": "CLP",
                    "amount": m("5000", "$5.000"),
                    "shares": [{ "shareId": "s3", "entryId": "tx-1", "date": "2026-12-02",
                                 "description": "Supermercado", "amount": m("5000", "$5.000") }],
                    "isAccountHidden": false
                }]
            })
        );
    }
}
