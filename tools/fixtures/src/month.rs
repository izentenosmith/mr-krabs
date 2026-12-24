//! One invented household month across several files, with a case for each matching rule.

use crate::{Currency, Date, Fixture};

/// The files are in the catalogue too, under the same names.
#[derive(Clone, Debug)]
pub struct HouseholdMonth {
    pub files: Vec<MonthFile>,
    /// What the test should record before importing.
    pub recorded: Vec<Recorded>,
}

#[derive(Clone, Debug)]
pub struct MonthFile {
    pub account: &'static str,
    pub fixture: Fixture,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recorded {
    pub id: &'static str,
    pub account: &'static str,
    pub kind: RecordedKind,
    pub date: Date,
    pub text: String,
    /// On `account`, money out negative. For a purchase in cuotas, the whole purchase.
    pub amount_minor: i64,
    pub currency: Currency,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordedKind {
    Movement,
    /// `to` receives the opposite amount.
    Transfer {
        to: &'static str,
    },
    Purchase {
        installments: u8,
    },
    /// A recurring item due on `date`, not paid yet.
    UnpaidRecurring,
}

/// Why a row is in the month (DEC-501, DEC-502, DEC-504). A file and row name another line.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Case {
    /// Already recorded.
    Duplicate {
        recorded: &'static str,
    },
    /// Two recorded movements fit.
    Ambiguous {
        recorded: [&'static str; 2],
    },
    /// The other side is in another account's file.
    Transfer {
        file: &'static str,
        row: u32,
    },
    /// Seen on the card; `None` when the payment is not recorded.
    CardPayment {
        recorded: Option<&'static str>,
    },
    /// Money back for an earlier charge of the same file.
    Refund,
    /// Cuota 1 of a purchase that is not recorded.
    FirstInstallment,
    /// A later cuota of a purchase that is not recorded.
    LaterInstallment,
    RecordedInstallment {
        recorded: &'static str,
    },
    Recurring {
        recorded: &'static str,
    },
    /// The same line is in an earlier file of the same account.
    AlreadyImported {
        file: &'static str,
        row: u32,
    },
}

pub fn month(_seed: u64) -> HouseholdMonth {
    todo!("G1")
}
