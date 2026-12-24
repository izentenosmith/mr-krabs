//! What is coming (DEC-103 Q7, REQ-44): the horizon `report_upcoming` covers and the order
//! its items are listed in. Pure; core gathers the items from the recurring and card rules.

use crate::recurring::Date;

/// The horizon's length in days is 1–366.
pub const MAX_DAYS: u16 = 366;

/// The most occurrences one rule lists: a rule pending for decades does not enumerate its
/// whole past (Q-report-upcoming-2).
pub const MAX_PER_RULE: usize = 100;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum UpcomingError {
    #[error("days must be 1–{MAX_DAYS}, got {0}")]
    Days(u16),
}

/// The horizon's last day: `today` + `days`, both ends included.
pub fn horizon(today: Date, days: u16) -> Result<Date, UpcomingError> {
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(UpcomingError::Days(days));
    }
    today
        .add_days(i64::from(days))
        .ok_or(UpcomingError::Days(days))
}

/// The kinds of item, in their order on the same date: a card's payment before the cuotas
/// it includes (pages/dashboard.md "Próximos").
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Occurrence,
    CardDue,
    Installment,
}

/// An item's place in the list: overdue first, then by date, kind, name and id.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Rank {
    not_overdue: bool,
    date: String,
    kind: Kind,
    name: String,
    id: String,
}

impl Rank {
    pub fn new(overdue: bool, date: &str, kind: Kind, name: &str, id: &str) -> Self {
        Self {
            not_overdue: !overdue,
            date: date.to_owned(),
            kind,
            name: name.to_owned(),
            id: id.to_owned(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn the_horizon_is_1_to_366_days_with_its_last_day_included() {
        assert_eq!(horizon(d("2026-12-10"), 1), Ok(d("2026-12-11")));
        assert_eq!(horizon(d("2026-12-10"), 366), Ok(d("2027-12-11")));
        assert_eq!(horizon(d("2026-12-10"), 0), Err(UpcomingError::Days(0)));
        assert_eq!(horizon(d("2026-12-10"), 367), Err(UpcomingError::Days(367)));
        assert_eq!(horizon(d("9999-12-31"), 1), Err(UpcomingError::Days(1)));
    }

    #[test]
    fn overdue_comes_first_then_date_kind_name_and_id() {
        let mut ranks = [
            Rank::new(false, "2026-12-03", Kind::Occurrence, "Sueldo", "s"),
            Rank::new(false, "2027-01-05", Kind::Installment, "Refrigerador", "i"),
            Rank::new(false, "2027-01-05", Kind::CardDue, "Visa", "c"),
            Rank::new(true, "2026-12-05", Kind::Occurrence, "Arriendo", "a"),
            Rank::new(false, "2027-01-05", Kind::Occurrence, "Arriendo", "a"),
            Rank::new(true, "2026-11-05", Kind::Occurrence, "Arriendo", "a"),
            Rank::new(false, "2027-01-05", Kind::Installment, "Lavadora", "j"),
        ];
        ranks.sort();
        let got: Vec<(&str, &str)> = ranks
            .iter()
            .map(|r| (r.date.as_str(), r.name.as_str()))
            .collect();
        assert_eq!(
            got,
            [
                ("2026-11-05", "Arriendo"),
                ("2026-12-05", "Arriendo"),
                ("2026-12-03", "Sueldo"),
                ("2027-01-05", "Arriendo"),
                ("2027-01-05", "Visa"),
                ("2027-01-05", "Lavadora"),
                ("2027-01-05", "Refrigerador"),
            ]
        );
    }
}
