//! The list of named files.

use crate::layouts::{self, STATEMENTS};
use crate::{Expected, Fixture, Layout, StatementLayout, invented, statement};

/// Small files are built with the catalogue; the large ones only when asked for.
#[derive(Clone, Debug)]
pub(crate) enum Content {
    Ready(Vec<u8>),
}

pub(crate) fn all(seed: u64) -> Vec<Fixture> {
    plain_statements(seed)
}

fn plain_statements(seed: u64) -> Vec<Fixture> {
    let fixture = |(name, layout): &(&'static str, &'static StatementLayout)| {
        let movements = invented::movements(seed, 40, layout.currency);
        let file = statement::file(layout, &movements);
        Fixture {
            name,
            file_name: file_name(name),
            purpose: layouts::purpose(name),
            layout: Layout::Statement(layout),
            expected: Expected::Rows(file.rows),
            content: Content::Ready(file.bytes),
        }
    };
    STATEMENTS.iter().map(fixture).collect()
}

/// `account-bom-csv` is `account-bom.csv`.
fn file_name(name: &str) -> String {
    let (stem, extension) = name.rsplit_once('-').expect("a name with its format");
    format!("{stem}.{extension}")
}
