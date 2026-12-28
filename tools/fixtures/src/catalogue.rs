//! The list of named files.

use crate::layouts::{self, STATEMENTS, WORKBOOKS};
use crate::statement::Table;
use crate::{
    Currency, Expected, Fixture, Installment, Layout, Movement, StatementLayout, WorkbookLayout,
    household, invented, month, spoiled,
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

fn workbooks(seed: u64) -> Vec<Fixture> {
    let fixture = |(name, layout): &(&'static str, &'static WorkbookLayout)| {
        let content = household::content(seed, layout);
        Fixture {
            name,
            file_name: file_name(name),
            purpose: layouts::purpose(name),
            layout: Layout::Workbook(layout),
            content: Content::Ready(household::write(layout, &content)),
            expected: Expected::Workbook(content),
        }
    };
    WORKBOOKS.iter().map(fixture).collect()
}

/// `account-bom-csv` is `account-bom.csv`.
pub(crate) fn file_name(name: &str) -> String {
    let (stem, extension) = name.rsplit_once('-').expect("a name with its format");
    format!("{stem}.{extension}")
}
