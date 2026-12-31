//! What importing old movements does to an account's opening balance (DEC-503 Q8, X-503): it takes
//! them out of it, so that today's balance stays the same.

use mrk_money::{Money, MoneyError};

use crate::recurring::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningBalance {
    pub amount: Money,
    pub date: Date,
}

/// The opening balance once `movements`, by date and with money out negative, are in the account.
/// Its date is no later than the first of them. `None` without movements.
pub fn opening_after(
    before: Option<OpeningBalance>,
    movements: &[(Date, Money)],
) -> Result<Option<OpeningBalance>, MoneyError> {
    let Some((first, any)) = movements.iter().min_by_key(|(date, _)| *date) else {
        return Ok(None);
    };
    let start = before.map_or(Money::zero(any.currency), |b| b.amount);
    let amount = movements
        .iter()
        .try_fold(start, |left, (_, amount)| left.checked_sub(*amount))?;
    let date = before.map_or(*first, |b| b.date.min(*first));
    Ok(Some(OpeningBalance { amount, date }))
}

#[cfg(test)]
mod tests {
    use mrk_money::CurrencyCode;

    use super::*;

    fn clp(minor: i64) -> Money {
        Money::new(minor, CurrencyCode::new("CLP").unwrap())
    }
    fn on(date: &str, minor: i64) -> (Date, Money) {
        (date.parse().unwrap(), clp(minor))
    }
    fn opening(date: &str, minor: i64) -> OpeningBalance {
        let (date, amount) = on(date, minor);
        OpeningBalance { amount, date }
    }

    #[test]
    fn an_account_without_one_gets_what_makes_its_movements_add_up_to_nothing() {
        let movements = [on("2026-02-03", -4_000), on("2026-01-05", 1_000)];
        let after = opening_after(None, &movements).unwrap();
        assert_eq!(after, Some(opening("2026-01-05", 3_000)));
    }

    #[test]
    fn the_date_only_moves_back() {
        let movements = [on("2026-02-03", -4_000)];
        for (before, date) in [
            ("2026-06-01", "2026-02-03"),
            ("2026-02-03", "2026-02-03"),
            ("2025-12-31", "2025-12-31"),
        ] {
            let after = opening_after(Some(opening(before, 500)), &movements).unwrap();
            assert_eq!(after, Some(opening(date, 4_500)));
        }
    }

    #[test]
    fn no_movements_leave_it_alone_and_too_much_is_an_error() {
        assert_eq!(opening_after(Some(opening("2026-01-01", 5)), &[]), Ok(None));
        let movements = [on("2026-01-01", -1)];
        assert!(opening_after(Some(opening("2026-01-01", i64::MAX)), &movements).is_err());
    }
}
