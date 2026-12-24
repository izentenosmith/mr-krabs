//! Files of an exact size, for testing just below and just above a limit.

use crate::StatementFile;

/// A CSV statement of exactly `bytes` bytes and few movements. At least 10,000 bytes.
pub fn csv_of_bytes(_seed: u64, _bytes: usize) -> Vec<u8> {
    todo!("G1")
}

/// A CSV statement of exactly `count` movements.
pub fn csv_of_movements(_seed: u64, _count: usize) -> StatementFile {
    todo!("G1")
}

/// An XLSX statement of exactly `count` movements.
pub fn xlsx_of_movements(_seed: u64, _count: usize) -> StatementFile {
    todo!("G1")
}

/// A small XLSX whose parts add up to exactly `bytes` bytes once unpacked. At least 10,000 bytes.
pub fn xlsx_unpacking_to(_seed: u64, _bytes: u64) -> Vec<u8> {
    todo!("G1")
}
