//! When a backup is overdue (M9 REQ-910, DEC-961).

use crate::recurring::Date;

/// Days after the last backup during which no reminder is due.
const DAYS_WITHOUT_REMINDER: i64 = 30;

/// Whether a reminder to make a backup is due `today`: more than 30 days after `since`, the last
/// backup's day. A day after today (the clock was moved back) is not overdue.
pub fn backup_reminder_due(since: Option<Date>, today: Date) -> bool {
    since.is_some_and(|day| day.days_until(today) > DAYS_WITHOUT_REMINDER)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reminder_is_due_from_day_31() {
        let due = |since: Option<&str>, today: &str| {
            backup_reminder_due(since.map(|d| d.parse().unwrap()), today.parse().unwrap())
        };
        assert!(!due(Some("2026-11-10"), "2026-11-10"));
        assert!(!due(Some("2026-11-10"), "2026-12-10"));
        assert!(due(Some("2026-11-10"), "2026-12-11"));
        assert!(!due(Some("2027-06-01"), "2026-12-11"));
        assert!(!due(None, "2026-12-11"));
    }
}
