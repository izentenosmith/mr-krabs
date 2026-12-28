//! What matching reads and what it answers. Types that hold a file's text or an amount have no
//! `Debug`: neither may reach a log (DEC-504).

use std::ops::RangeInclusive;

use std::collections::BTreeMap;

use mrk_money::{CurrencyCode, Money};

use crate::card::CardDays;
use crate::category::CategoryKind;
use crate::recurring::{Date, Expectation};

/// A readable line of an open review.
#[derive(Clone)]
pub struct Line {
    pub row_id: String,
    pub batch_id: String,
    /// Unique in its batch.
    pub row_no: i64,
    pub account_id: String,
    pub date: Date,
    /// Signed: a charge is negative.
    pub amount: Money,
    /// The user turned the sign that the file gives it.
    pub is_flipped: bool,
    /// The file's text.
    pub text: String,
    /// A workbook row's.
    pub label: Option<SheetLabel>,
    /// Number and total.
    pub installment: Option<(u8, u8)>,
    /// From the file, a rule or the user; a suggestion doesn't count.
    pub has_category: bool,
    /// A workbook's savings row: its label already makes it a transfer, so all that matters is
    /// whether it is recorded (N-525).
    pub is_savings: bool,
    pub seen: Option<Seen>,
    /// Set once the user decided the row.
    pub held: Option<Held>,
}

/// The purchase that a line is a cuota of, when it was recorded as one expense.
pub struct WholeExpense {
    pub from: Date,
    /// `total` cuotas like the line, but for the rounding of each one.
    pub amounts: RangeInclusive<i64>,
}

/// A label of the workbook: one name can be in two parts of a sheet (DEC-511).
#[derive(Clone)]
pub struct SheetLabel {
    pub part: String,
    pub name: String,
}

/// Two records of the same movements: a recorded transaction can match one line of each
/// (DEC-526).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum FileKind {
    Statement,
    Workbook,
}

/// What an earlier import did with this same line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Seen {
    Imported,
    /// The user omitted it.
    Skipped,
}

/// What the user's choice for a row points to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Held {
    /// The user left the row out.
    Omitted,
    /// The user said that it is new.
    Nothing,
    /// The user brought back a line that the app had left out, and hasn't said what it is.
    Undecided,
    Entry(String),
    Row(String),
    Installment(String),
    /// A new transaction that pays this rule.
    Recurring(String),
}

/// A live recorded entry.
#[derive(Clone)]
pub struct RecordedEntry {
    pub id: String,
    pub date: Date,
    pub text: String,
    pub entry_type: EntryType,
    pub sides: Vec<RecordedSide>,
    pub categories: Vec<RecordedCategory>,
    pub is_shared: bool,
    pub is_reconciled: bool,
    /// The date of the recurring item that it paid, if it paid one.
    pub paid: Option<PaidItem>,
}

/// The date of a recurring item that a recorded entry covered.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PaidItem {
    pub occurrence_date: Date,
    pub window_days: u32,
}

/// `journal_entry.kind`, as far as matching tells them apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntryType {
    Regular,
    OpeningBalance,
    Adjustment,
    Settlement,
    InstallmentPurchase,
    FxExchange,
}

/// An account leg.
#[derive(Clone)]
pub struct RecordedSide {
    pub account_id: String,
    pub amount: Money,
    /// The rows of earlier imports that already account for it.
    pub used_by: Vec<EarlierUse>,
}

/// A row of an earlier import that wrote or joined a side of a recorded entry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarlierUse {
    pub kind: FileKind,
    /// The row's own day; `None` when it isn't known.
    pub date: Option<Date>,
}

/// A category leg.
#[derive(Clone)]
pub struct RecordedCategory {
    pub kind: CategoryKind,
    pub amount: Money,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AccountFacts {
    pub is_card: bool,
    /// When the card closes and is due, if known.
    pub card_days: Option<CardDays>,
    /// "Por cobrar": no file is about it.
    pub is_app_owned: bool,
}

/// A cuota of a live recorded purchase.
#[derive(Clone)]
pub struct RecordedCuota {
    pub installment_id: String,
    pub account_id: String,
    /// Positive.
    pub amount: Money,
    pub number: u8,
    /// Cuotas in its purchase, as recorded.
    pub total: u8,
    /// `YYYY-MM`.
    pub due_month: String,
    /// The purchase's text.
    pub text: String,
    /// A line of an earlier statement was already recognised as it, or created its purchase.
    pub is_used: bool,
}

/// A recurring expense or income, at its oldest unpaid date: a later one can't be paid first.
#[derive(Clone)]
pub struct UnpaidItem {
    pub rule_id: String,
    pub account_id: String,
    pub is_income: bool,
    pub currency: CurrencyCode,
    pub due: Date,
    pub window_days: u32,
    pub expected: Option<Expectation>,
    /// Its name and description.
    pub text: String,
}

/// Everything one call compares: every open review, the entries around their dates, the cuotas
/// of their cards and the recurring items.
#[derive(Clone)]
pub struct MatchInput {
    pub lines: Vec<Line>,
    pub entries: Vec<RecordedEntry>,
    pub cuotas: Vec<RecordedCuota>,
    pub items: Vec<UnpaidItem>,
    pub accounts: BTreeMap<String, AccountFacts>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LineMatch {
    pub batch_id: String,
    pub row_id: String,
    /// Best first.
    pub candidates: Vec<MatchCandidate>,
    /// `None` when the user already decided.
    pub proposal: Option<Proposal>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatchCandidate {
    pub target: MatchTarget,
    /// Out of 100; only for what is already recorded.
    pub score: Option<u8>,
    /// Why this row can't have it.
    pub taken: Option<TakenBy>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MatchTarget {
    Duplicate {
        entry_id: String,
    },
    RecordedTransfer {
        entry_id: String,
    },
    /// A saved expense or income that may be the other side of a transfer.
    Convertible {
        entry_id: String,
    },
    /// An expense that may be the whole purchase of which the line is a cuota (DEC-529,
    /// DEC-550). It is only shown.
    WholePurchase {
        entry_id: String,
    },
    /// One that would be, but can't be converted as it is (DEC-524).
    NotConvertible {
        entry_id: String,
        reason: NotConvertible,
    },
    /// The other side of a transfer, under review.
    StagedRow {
        row_id: String,
    },
    Installment {
        installment_id: String,
    },
    Recurring {
        rule_id: String,
        occurrence_date: Date,
    },
}

/// Why a saved expense or income can't become a transfer; with several reasons, the first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NotConvertible {
    Shared,
    /// Money back in an expense category (DEC-501).
    Refund,
    InstallmentPurchase,
    Reconciled,
    PaysRecurring,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TakenBy {
    Row(String),
    EarlierImport,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Proposal {
    Skip,
    Merge {
        entry_id: String,
    },
    /// With `row_id`'s account.
    Transfer {
        account_id: String,
        row_id: String,
    },
    /// The cuota of a recorded purchase: it writes nothing.
    InstallmentKnown {
        installment_id: String,
    },
    InstallmentPurchase,
    Create {
        /// The recurring item it pays.
        recurring_rule_id: Option<String>,
    },
    Pending(Pending),
}

/// What the user has to say.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    ChooseMatch,
    AccountMissing,
    ChooseInstallment,
    /// A charge on a card that may be its payment (DEC-549).
    MaybePayment,
}

/// What became of the same line in an earlier import that was not undone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EarlierLine {
    /// What it wrote, joined or recognised still exists.
    Kept,
    Gone,
    SkippedByUser,
    SkippedByApp,
}
