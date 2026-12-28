//! PDF statements (REQ-521): the password that opens one, and the sums it is checked against.

use std::fmt;
use std::ops::ControlFlow;

use mrk_domain::recurring::Date;
use mrk_money::Money;

use super::{MAX_BYTES, ReadError, Refusal, Spent, Statement};

mod file;
mod fonts;
mod layouts;
mod lock;
mod objects;
mod text;

/// Most pages.
pub const MAX_PAGES: u64 = 50;
/// Most objects, used or not, and streams, each time one is read.
pub const MAX_OBJECTS: u64 = 100_000;
/// Most numbers, names, texts and lists in all.
pub const MAX_VALUES: u64 = 1_000_000;
/// Most lists or dictionaries inside each other.
pub const MAX_DEPTH: u32 = 32;
/// Most bytes that all the streams read may unpack to, one read twice counted twice.
pub const MAX_PDF_UNPACKED_BYTES: u64 = 20 * 1024 * 1024;
/// Most letters drawn, spaces and codes without any included.
pub const MAX_LETTERS: u64 = 1_000_000;
/// Most bytes gone through to find objects and streams, those read twice counted twice.
const MAX_BYTES_READ: u64 = 5 * MAX_BYTES;

/// What tells how a PDF is read, found by its titles. A bank is never named.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PdfLayout {
    /// A card whose payments stand in the column of the original amount.
    CardOne,
    /// A card whose every line has its cuota.
    CardTwo,
    /// A current account with a summary of fees.
    AccountOne,
    /// A current account that lists its opening and closing balances.
    AccountTwo,
}

/// Opens a locked file. It is never kept, logged or shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// Longest one, in characters.
    pub const MAX: usize = 127;

    /// `None` when it is too long. The newest lock allows any length and looks at 127 bytes; a
    /// longer one is refused all the same.
    pub fn new(text: String) -> Option<Self> {
        (text.chars().count() <= Self::MAX).then_some(Self(text))
    }
}

/// What a file's own sums say of the rows read from it (DEC-548). A difference is a warning.
#[derive(Clone, PartialEq, Eq)]
pub enum Totals {
    /// Not a PDF: its sums are not looked for.
    Unchecked,
    /// The file's sums were not found.
    NotFound,
    /// In the file's order; never empty.
    Compared(Vec<Check>),
}

/// One sum of the file beside the one its rows give, both as the file prints them: on a card,
/// positive is owed.
#[derive(Clone, PartialEq, Eq)]
pub struct Check {
    pub kind: CheckKind,
    pub file: Money,
    pub read: Money,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CheckKind {
    /// A card's total billed, payments aside. What was left owing counts as read when it explains
    /// the whole difference.
    Billed,
    /// An account's money out.
    Charges,
    /// An account's money in.
    Credits,
    /// The opening balance and every movement.
    Closing,
    /// The balance printed on a day, from the one printed before it.
    DayBalance(Date),
}

/// Every page's text and where it is: all that is kept of a file.
pub(super) struct Document {
    pages: Vec<text::Page>,
    layout: PdfLayout,
}

impl Document {
    pub(super) fn open(
        bytes: &[u8],
        password: Option<&Password>,
        spent: &mut Spent,
    ) -> Result<Self, Refusal> {
        let mut budget = Budget {
            spent,
            bytes_read: 0,
        };
        let file = file::File::open(bytes, password, &mut budget)?;
        let pages = text::read(&file, &mut budget)?;
        if !pages.iter().any(text::Page::has_text) {
            return Err(Refusal::NoText);
        }
        let layout = layouts::recognise(&pages).ok_or(Refusal::UnknownLayout)?;
        Ok(Self { pages, layout })
    }

    pub(super) fn layout(&self) -> PdfLayout {
        self.layout
    }

    pub(super) fn read(
        &self,
        spent: &mut Spent,
        on_row: &mut dyn FnMut(u32) -> ControlFlow<()>,
    ) -> Result<Statement, ReadError> {
        layouts::read(self.layout, &self.pages, spent, on_row)
    }
}

/// Counts what a file asks for before it is given. Over a limit the count stays just past it.
struct Budget<'a> {
    spent: &'a mut Spent,
    bytes_read: u64,
}

fn count(total: &mut u64, more: usize, limit: u64) -> Result<(), Refusal> {
    *total = total.saturating_add(more as u64);
    if *total > limit {
        *total = limit + 1;
        return Err(Refusal::NotATable);
    }
    Ok(())
}

impl Budget<'_> {
    fn values(&mut self, more: usize) -> Result<(), Refusal> {
        count(&mut self.spent.values, more, MAX_VALUES)
    }

    fn object(&mut self) -> Result<(), Refusal> {
        count(&mut self.spent.objects, 1, MAX_OBJECTS)
    }

    fn page(&mut self) -> Result<(), Refusal> {
        count(&mut self.spent.pages, 1, MAX_PAGES)
    }

    fn letters(&mut self, more: usize) -> Result<(), Refusal> {
        count(&mut self.spent.letters, more, MAX_LETTERS)
    }

    fn gone_through(&mut self, more: usize) -> Result<(), Refusal> {
        count(&mut self.bytes_read, more, MAX_BYTES_READ)
    }

    fn unpacked(&mut self, more: usize) -> Result<(), Refusal> {
        count(&mut self.spent.unpacked_bytes, more, MAX_PDF_UNPACKED_BYTES)
    }

    fn unpacked_left(&self) -> u64 {
        MAX_PDF_UNPACKED_BYTES.saturating_sub(self.spent.unpacked_bytes)
    }
}

redacted!(Password, Totals, Check);

impl Check {
    pub fn matches(&self) -> bool {
        self.file == self.read
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_password_is_at_most_127_characters_and_is_not_shown() {
        let longest = Password::new("ñ".repeat(127)).expect("it fits");
        assert_eq!(format!("{longest:?}"), "Password { .. }");
        assert!(Password::new("ñ".repeat(128)).is_none());
    }
}
