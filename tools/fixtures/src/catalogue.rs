//! The list of named files.

use crate::layouts::{self, STATEMENTS, WORKBOOKS};
use crate::statement::Table;
use crate::{
    Expected, Fixture, Layout, StatementLayout, WorkbookLayout, household, invented, month, spoiled,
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
        let movements = invented::movements(seed, 40, layout.currency);
        let table = Table::new(layout, &movements);
        Fixture::statement(name, layouts::purpose(name), layout, &table)
    };
    STATEMENTS.iter().map(fixture).collect()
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
