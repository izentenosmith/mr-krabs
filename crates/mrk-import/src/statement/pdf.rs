//! PDF statements (REQ-521): the password that opens one, and the sums it is checked against.

use std::fmt;

use mrk_domain::recurring::Date;
use mrk_money::Money;

/// Opens a locked file. It is never kept, logged or shown.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(String);

impl Password {
    /// Longest one, in characters.
    pub const MAX: usize = 127;

    /// `None` when it is longer than any PDF's.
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
