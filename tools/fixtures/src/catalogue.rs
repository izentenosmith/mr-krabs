//! The list of named files.

use crate::layouts::{self, STATEMENTS};
use crate::statement::Table;
use crate::{
    Currency, Expected, Fixture, Installment, Layout, Movement, StatementLayout, household,
    invented, month, spoiled,
};

/// Small files are built with the catalogue; the large ones only when asked for.
#[derive(Clone, Debug)]
pub(crate) enum Content {
    Ready(Vec<u8>),
    Large { seed: u64, make: fn(u64) -> Vec<u8> },
}

pub(crate) fn all(seed: u64) -> Vec<Fixture> {
    let mut all = plain_statements(seed);
    all.extend(workbooks(seed));
    all.extend(month(seed).files.into_iter().map(|f| f.fixture));
    all.extend(spoiled::accepted(seed));
    all.extend(spoiled::refused(seed));
    all
}

fn plain_statements(seed: u64) -> Vec<Fixture> {
    let fixture = |(name, layout): &(&'static str, &'static StatementLayout)| {
        let movements = match *name {
            "card-sections-xls" => sections(seed),
            _ => invented::movements(seed, 40, layout.currency),
        };
        let table = Table::new(layout, &movements);
        Fixture::statement(name, layouts::purpose(name), layout, &table)
    };
    STATEMENTS.iter().map(fixture).collect()
}

/// 21 charges in no order of date. One not bought in cuotas says 01/01.
fn sections(seed: u64) -> Vec<Movement> {
    let charges = invented::movements(seed, 40, Currency::CLP)
        .into_iter()
        .filter(|m| m.amount_minor < 0);
    let mut movements: Vec<Movement> = charges.take(21).collect();
    for movement in &mut movements {
        let whole = Installment { number: 1, of: 1 };
        movement.installment.get_or_insert(whole);
    }
    // Every fifth one, then the ones after them, and so on.
    (0..5)
        .flat_map(|first| movements.iter().skip(first).step_by(5).cloned())
        .collect()
}

fn workbooks(seed: u64) -> [Fixture; 3] {
    let fixture = |name, purpose, make, rows| Fixture {
        name,
        file_name: file_name(name),
        purpose,
        layout: Layout::Workbook,
        expected: Expected::Workbook(rows),
        content: Content::Large { seed, make },
    };
    [
        fixture(
            "household-xlsx",
            "Household workbook: a sheet per month, eight headings, notes, names that change, \
             a month without its row of days",
            |seed| household::household_year(seed).bytes,
            household::rows(seed),
        ),
        fixture(
            "household-mixed-xlsx",
            "Household workbook with income, savings and expenses, one label in two parts and one \
             total that doesn't match",
            |seed| household::household_mixed(seed).bytes,
            household::mixed_rows(seed),
        ),
        fixture(
            "household-template-xlsx",
            "Household workbook not used yet, with a heading of income",
            |seed| household::household_template(seed).bytes,
            Vec::new(),
        ),
    ]
}

/// `account-bom-csv` is `account-bom.csv`.
pub(crate) fn file_name(name: &str) -> String {
    let (stem, extension) = name.rsplit_once('-').expect("a name with its format");
    format!("{stem}.{extension}")
}
