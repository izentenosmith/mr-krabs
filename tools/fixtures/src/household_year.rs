//! The household's yearly workbook as it really is (DEC-559), with invented content.

use crate::Part;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HouseholdYear {
    pub year: i16,
    /// Every amount: January to December, each from top to bottom and then by day.
    pub rows: Vec<HouseholdRow>,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HouseholdRow {
    pub month: i8,
    pub day: i8,
    pub part: Part,
    pub heading: &'static str,
    /// The same all year.
    pub label: &'static str,
    /// The label as this month's sheet writes it, which may say more.
    pub written: String,
    /// Whole pesos, positive, as the sheet shows them.
    pub amount_minor: i64,
    /// The lines of its cell's note, without the author's.
    pub note: Option<String>,
}

/// A year in use: eight headings, names that change, notes, a month without its row of days.
pub fn household_year(_seed: u64) -> HouseholdYear {
    HouseholdYear::default()
}

/// The empty template: the same, with a heading of income and no amounts.
pub fn household_template(_seed: u64) -> HouseholdYear {
    HouseholdYear::default()
}
