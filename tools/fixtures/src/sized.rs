//! Files of an exact size, for testing just below and just above a limit.

use crate::archive::{self, Entry};
use crate::layouts::{ACCOUNT, ACCOUNT_XLS, ACCOUNT_XLSX};
use crate::statement::{Table, Value};
use crate::xlsx::{self, FIRST_SHEET};
use crate::{Currency, StatementFile, StatementLayout, movements, statement};

/// A CSV statement of exactly `bytes` bytes, about 1,000 a movement. At least 10,000 bytes.
pub fn csv_of_bytes(seed: u64, bytes: usize) -> Vec<u8> {
    let mut movements = movements(seed, (bytes / 1_000).max(5), Currency::CLP);
    let missing = bytes
        .checked_sub(statement(&ACCOUNT, &movements).bytes.len())
        .expect("at least 10,000 bytes");
    let count = movements.len();
    for (index, movement) in movements.iter_mut().enumerate() {
        let share = missing / count + usize::from(index < missing % count);
        movement.text.push_str(&"x".repeat(share));
    }
    statement(&ACCOUNT, &movements).bytes
}

/// A CSV statement of exactly `count` movements, laid out as `account-csv`.
pub fn csv_of_movements(seed: u64, count: usize) -> StatementFile {
    of_movements(seed, count, &ACCOUNT)
}

/// An XLSX statement of exactly `count` movements, laid out as `account-xlsx`.
pub fn xlsx_of_movements(seed: u64, count: usize) -> StatementFile {
    of_movements(seed, count, &ACCOUNT_XLSX)
}

/// An `.xls` statement of exactly `count` movements, laid out as `account-xls`.
pub fn xls_of_movements(seed: u64, count: usize) -> StatementFile {
    of_movements(seed, count, &ACCOUNT_XLS)
}

/// An `.xls` of `count` movements whose amounts are formulas of `bytes` bytes, with their results.
pub fn xls_with_formulas_of(seed: u64, count: usize, bytes: usize) -> StatementFile {
    let layout = &ACCOUNT_XLS;
    let mut table = Table::new(layout, &movements(seed, count, layout.currency));
    for value in table.lines.iter_mut().flatten() {
        if let Value::Amount(saved) = *value {
            *value = Value::LongFormula { bytes, saved };
        }
    }
    StatementFile {
        bytes: table.write(layout),
        rows: table.rows,
    }
}

fn of_movements(seed: u64, count: usize, layout: &StatementLayout) -> StatementFile {
    statement(layout, &movements(seed, count, layout.currency))
}

/// A small XLSX whose parts add up to exactly `bytes` bytes once unpacked: spaces after
/// the last row of its sheet. At least 10,000 bytes.
pub fn xlsx_unpacking_to(seed: u64, bytes: u64) -> Vec<u8> {
    archive::write(&entries_unpacking_to(seed, bytes))
}

pub(crate) fn entries_unpacking_to(seed: u64, bytes: u64) -> Vec<Entry> {
    const END: &str = "</sheetData>";
    let layout = &ACCOUNT_XLSX;
    let table = Table::new(layout, &movements(seed, 5, layout.currency));
    let parts = table.parts(layout, None);
    let size: usize = parts.iter().map(|p| p.xml.len()).sum();
    let spaces = bytes
        .checked_sub(size as u64)
        .expect("at least 10,000 bytes");
    let mut entries = xlsx::entries(&parts);
    for (part, entry) in parts.iter().zip(&mut entries) {
        if part.name == FIRST_SHEET {
            let (rows, rest) = part.xml.split_at(part.xml.find(END).expect("a sheet"));
            *entry = Entry::padded(&part.name, rows.as_bytes(), spaces, rest.as_bytes());
        }
    }
    entries
}
