//! Recurring rules (DEC-102 Q6, DEC-103 Q7–Q8): the RFC 5545 subset a rule repeats on, its
//! occurrences and payment windows, the FR-BU-06 flag and pattern detection. Pure integer
//! functions over civil dates; core stores the rules and P1 (`report_upcoming`) reuses these.
//!
//! The subset is `FREQ=WEEKLY|MONTHLY|YEARLY`, `INTERVAL` ≥ 1 and, for monthly and yearly
//! rules, `BYMONTHDAY` 1–31 or −1 (the last day), clamped to the month's end. A yearly rule
//! repeats in its anchor's month; a weekly one on its anchor's weekday. A rule is anchored at
//! one of its occurrences (its `next_date`), and every other occurrence is a whole number of
//! steps from it.

use std::collections::BTreeMap;
use std::fmt;
use std::str::FromStr;

use crate::category::normalize_name;
use crate::date::days_in_month;

/// The latest year a civil date may have (`YYYY-MM-DD`).
const MAX_YEAR: i64 = 9999;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum RecurrenceError {
    #[error("not a civil date: {0}")]
    InvalidDate(String),
    #[error("not a recurrence of the supported subset: {0}")]
    Unsupported(String),
    #[error("the interval must be at least 1")]
    Interval,
    #[error("the month day must be 1–31 or -1")]
    MonthDay,
    #[error("a weekly rule has no month day")]
    MonthDayOnWeekly,
    #[error("the window must be shorter than the period ({0} days)")]
    Window(u32),
    #[error("the tolerance must be 0–100 %")]
    Tolerance,
    #[error("an expected amount must be positive")]
    Amount,
    #[error("the range's minimum is above its maximum")]
    Range,
}

/// A civil date, `YYYY-MM-DD` (proleptic Gregorian, years 0000–9999). Ordered as dates.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Date {
    year: i64,
    month: u32,
    day: u32,
}

impl Date {
    /// `None` unless it is a real date in years 0000–9999.
    pub fn new(year: i64, month: u32, day: u32) -> Option<Self> {
        let y = u32::try_from(year)
            .ok()
            .filter(|y| i64::from(*y) <= MAX_YEAR)?;
        days_in_month(y, month)
            .is_some_and(|n| (1..=n).contains(&day))
            .then_some(Self { year, month, day })
    }

    pub fn year(self) -> i64 {
        self.year
    }

    pub fn month(self) -> u32 {
        self.month
    }

    pub fn day(self) -> u32 {
        self.day
    }

    /// The month's last day.
    pub fn month_len(self) -> u32 {
        month_len(self.year, self.month)
    }

    /// Days since 1970-01-01 (negative before), Hinnant's `days_from_civil`.
    pub fn day_number(self) -> i64 {
        let y = if self.month <= 2 {
            self.year - 1
        } else {
            self.year
        };
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let mp = if m > 2 { m - 3 } else { m + 9 };
        let doy = (153 * mp + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// The date `n` days since 1970-01-01, if it is in years 0000–9999.
    pub fn from_day_number(n: i64) -> Option<Self> {
        let z = n.checked_add(719_468)?;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = u32::try_from(doy - (153 * mp + 2) / 5 + 1).ok()?;
        let month = u32::try_from(if mp < 10 { mp + 3 } else { mp - 9 }).ok()?;
        let year = yoe + era * 400 + i64::from(month <= 2);
        Self::new(year, month, day)
    }

    /// `n` days later (earlier when negative), if still a valid date.
    pub fn add_days(self, n: i64) -> Option<Self> {
        Self::from_day_number(self.day_number().checked_add(n)?)
    }

    /// Days from `self` to `later` (negative when `later` is earlier).
    pub fn days_until(self, later: Self) -> i64 {
        later.day_number() - self.day_number()
    }
}

impl FromStr for Date {
    type Err = RecurrenceError;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        let bad = || RecurrenceError::InvalidDate(s.to_owned());
        crate::date::validate_civil_date(s).map_err(|_| bad())?;
        let num = |r: std::ops::Range<usize>| s[r].parse::<u32>().map_err(|_| bad());
        Self::new(i64::from(num(0..4)?), num(5..7)?, num(8..10)?).ok_or_else(bad)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

fn month_len(year: i64, month: u32) -> u32 {
    u32::try_from(year)
        .ok()
        .and_then(|y| days_in_month(y, month))
        .unwrap_or(31)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Freq {
    Weekly,
    Monthly,
    Yearly,
}

impl Freq {
    fn rrule(self) -> &'static str {
        match self {
            Self::Weekly => "WEEKLY",
            Self::Monthly => "MONTHLY",
            Self::Yearly => "YEARLY",
        }
    }
}

/// When a rule repeats. Build it with [`Recurrence::new`], which checks the subset.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Recurrence {
    freq: Freq,
    interval: u16,
    /// Monthly and yearly: 1–31 or −1; `None` = the anchor's own day.
    month_day: Option<i8>,
}

impl Recurrence {
    pub fn new(freq: Freq, interval: u16, month_day: Option<i8>) -> Result<Self, RecurrenceError> {
        if interval < 1 {
            return Err(RecurrenceError::Interval);
        }
        match (freq, month_day) {
            (Freq::Weekly, Some(_)) => Err(RecurrenceError::MonthDayOnWeekly),
            (_, Some(d)) if !(d == -1 || (1..=31).contains(&d)) => Err(RecurrenceError::MonthDay),
            _ => Ok(Self {
                freq,
                interval,
                month_day,
            }),
        }
    }

    pub fn freq(self) -> Freq {
        self.freq
    }

    pub fn interval(self) -> u16 {
        self.interval
    }

    pub fn month_day(self) -> Option<i8> {
        self.month_day
    }

    /// Fixes a monthly or yearly rule's missing month day to `start`'s day, so later
    /// occurrences never drift after a month-end clamp (31 → 28 Feb → 31 Mar).
    pub fn anchored(self, start: Date) -> Self {
        match (self.freq, self.month_day) {
            (Freq::Weekly, _) | (_, Some(_)) => self,
            (_, None) => Self {
                month_day: i8::try_from(start.day).ok(),
                ..self
            },
        }
    }

    /// The RFC 5545 text stored in `recurring_rule.rrule`.
    pub fn to_rrule(self) -> String {
        let mut s = format!("FREQ={};INTERVAL={}", self.freq.rrule(), self.interval);
        if let Some(d) = self.month_day {
            s.push_str(&format!(";BYMONTHDAY={d}"));
        }
        s
    }

    /// Parses the subset; any other part, value or a repeated part is refused.
    pub fn parse_rrule(text: &str) -> Result<Self, RecurrenceError> {
        let bad = || RecurrenceError::Unsupported(text.to_owned());
        let (mut freq, mut interval, mut month_day) = (None, None, None);
        for part in text.split(';') {
            let (key, value) = part.split_once('=').ok_or_else(bad)?;
            let fresh = match key {
                "FREQ" => freq
                    .replace(match value {
                        "WEEKLY" => Freq::Weekly,
                        "MONTHLY" => Freq::Monthly,
                        "YEARLY" => Freq::Yearly,
                        _ => return Err(bad()),
                    })
                    .is_none(),
                "INTERVAL" => interval
                    .replace(value.parse::<u16>().map_err(|_| bad())?)
                    .is_none(),
                "BYMONTHDAY" => month_day
                    .replace(value.parse::<i8>().map_err(|_| bad())?)
                    .is_none(),
                _ => return Err(bad()),
            };
            if !fresh {
                return Err(bad());
            }
        }
        Self::new(freq.ok_or_else(bad)?, interval.unwrap_or(1), month_day)
    }

    /// The shortest gap between two occurrences: 7·n, 28·n or 365·n days. A payment window
    /// must be shorter, so windows never overlap.
    pub fn min_period_days(self) -> u32 {
        let n = u32::from(self.interval);
        match self.freq {
            Freq::Weekly => 7 * n,
            Freq::Monthly => 28 * n,
            Freq::Yearly => 365 * n,
        }
    }

    /// Checks a payment window (`window_days` after each occurrence) against the period.
    pub fn check_window(self, window_days: u32) -> Result<(), RecurrenceError> {
        let period = self.min_period_days();
        if window_days < period {
            Ok(())
        } else {
            Err(RecurrenceError::Window(period))
        }
    }

    /// The day a monthly/yearly occurrence falls on in `year`-`month`, clamped.
    fn day_in(self, year: i64, month: u32, fallback: u32) -> Option<Date> {
        let len = month_len(year, month);
        let day = match self.month_day {
            Some(-1) => len,
            Some(d) => u32::try_from(d).ok()?.min(len),
            None => fallback.min(len),
        };
        Date::new(year, month, day)
    }

    /// The occurrence `k` steps from `anchor` (an occurrence), if within years 0000–9999.
    pub fn step(self, anchor: Date, k: i64) -> Option<Date> {
        let n = i64::from(self.interval).checked_mul(k)?;
        match self.freq {
            Freq::Weekly => anchor.add_days(n.checked_mul(7)?),
            Freq::Monthly => {
                let idx = (anchor.year * 12 + i64::from(anchor.month) - 1).checked_add(n)?;
                let month = u32::try_from(idx.rem_euclid(12) + 1).ok()?;
                self.day_in(idx.div_euclid(12), month, anchor.day)
            }
            Freq::Yearly => self.day_in(anchor.year.checked_add(n)?, anchor.month, anchor.day),
        }
    }

    /// The occurrence after `occurrence`.
    pub fn next_after(self, occurrence: Date) -> Option<Date> {
        self.step(occurrence, 1)
    }

    /// The first occurrence on or after `start` of a rule starting in `start`'s week, month
    /// or year: weekly = `start`; monthly/yearly = `start`'s month on the month day, one
    /// period later when that day is before `start`.
    pub fn first_on_or_after(self, start: Date) -> Option<Date> {
        if self.freq == Freq::Weekly {
            return Some(start);
        }
        let first = self.day_in(start.year, start.month, start.day)?;
        if first >= start {
            Some(first)
        } else {
            self.step(first, 1)
        }
    }

    /// Every occurrence from `from` (an occurrence) up to `to`, both inclusive.
    pub fn occurrences(self, from: Date, to: Date) -> Vec<Date> {
        self.occurrences_capped(from, to, usize::MAX)
    }

    /// The first `max` occurrences from `from` (an occurrence) up to `to`, both inclusive:
    /// the work is bounded by `max`, however far back `from` is.
    pub fn occurrences_capped(self, from: Date, to: Date, max: usize) -> Vec<Date> {
        let mut out = Vec::new();
        let mut k = 0;
        while out.len() < max {
            match self.step(from, k) {
                Some(d) if d <= to => out.push(d),
                _ => break,
            }
            k += 1;
        }
        out
    }

    /// The occurrence an entry dated `date` pays, for a rule with `window_days` anchored at
    /// `anchor`: the one whose window (occurrence … occurrence + window) holds the date, else
    /// the nearest one by days (the earlier on a tie). `None` only past the date range.
    pub fn occurrence_of(self, anchor: Date, window_days: u32, date: Date) -> Option<Date> {
        // Start from an estimate, then walk to the occurrence on or before `date`.
        let avg = match self.freq {
            Freq::Weekly => 7,
            Freq::Monthly => 30,
            Freq::Yearly => 365,
        } * i64::from(self.interval);
        let mut k = anchor.days_until(date).div_euclid(avg);
        while self.step(anchor, k).is_some_and(|d| d > date) {
            k -= 1;
        }
        while self.step(anchor, k + 1).is_some_and(|d| d <= date) {
            k += 1;
        }
        let prev = self.step(anchor, k);
        let next = self.step(anchor, k + 1);
        let late = |o: Date| (o.days_until(date) - i64::from(window_days)).max(0);
        match (prev, next) {
            (Some(p), Some(n)) if date.days_until(n) < late(p) => Some(n),
            (Some(p), _) => Some(p),
            (None, n) => n,
        }
    }
}

/// The last day an occurrence may be paid: `date` + `window_days`.
pub fn window_end(date: Date, window_days: u32) -> Option<Date> {
    date.add_days(i64::from(window_days))
}

/// What a rule expects to be paid (FR-BU-06), in minor units of its currency.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Expectation {
    Exact(i64),
    /// `amount` ± `tolerance_pct` % of it.
    Approximate {
        amount: i64,
        tolerance_pct: u8,
    },
    Range {
        min: i64,
        max: i64,
    },
}

/// FR-BU-06: whether a paid amount met its rule's expectation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Flag {
    InRange,
    OutOfRange,
}

impl Expectation {
    /// Positive amounts, a tolerance of 0–100 and min ≤ max.
    pub fn validate(self) -> Result<Self, RecurrenceError> {
        match self {
            Self::Exact(a) if a <= 0 => Err(RecurrenceError::Amount),
            Self::Approximate { amount, .. } if amount <= 0 => Err(RecurrenceError::Amount),
            Self::Approximate { tolerance_pct, .. } if tolerance_pct > 100 => {
                Err(RecurrenceError::Tolerance)
            }
            Self::Range { min, max } if min <= 0 || max <= 0 => Err(RecurrenceError::Amount),
            Self::Range { min, max } if min > max => Err(RecurrenceError::Range),
            ok => Ok(ok),
        }
    }

    /// The accepted band, both ends inclusive. Approximate: `amount` ± ⌊amount·pct/100⌋.
    pub fn bounds(self) -> (i128, i128) {
        match self {
            Self::Exact(a) => (i128::from(a), i128::from(a)),
            Self::Approximate {
                amount,
                tolerance_pct,
            } => {
                let a = i128::from(amount);
                let tol = (a * i128::from(tolerance_pct)).div_euclid(100);
                (a - tol, a + tol)
            }
            Self::Range { min, max } => (i128::from(min), i128::from(max)),
        }
    }

    /// The flag for a paid amount (positive minor units).
    pub fn flag(self, paid: i64) -> Flag {
        let (lo, hi) = self.bounds();
        if (lo..=hi).contains(&i128::from(paid)) {
            Flag::InRange
        } else {
            Flag::OutOfRange
        }
    }
}

/// One unlinked two-leg expense or income entry, as detection reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DetectEntry {
    pub account_id: String,
    pub category_id: String,
    pub description: String,
    pub date: Date,
    /// Positive minor units.
    pub amount: i64,
}

/// A recurring pattern found by [`detect`] (DEC-103 Q8).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Suggestion {
    /// `{account}|{category}|{normalized description}`: stable for the same group.
    pub key: String,
    pub account_id: String,
    pub category_id: String,
    /// The normalized description.
    pub description: String,
    pub recurrence: Recurrence,
    /// The next expected occurrence after the last entry.
    pub start: Date,
    pub window_days: u32,
    /// Exact when every amount is equal, else the range min–max.
    pub amount: Expectation,
    pub count: u32,
    pub last: Date,
}

/// The gap bands detection recognises, in days (inclusive).
const BANDS: [(Freq, i64, i64); 3] = [
    (Freq::Weekly, 6, 8),
    (Freq::Monthly, 25, 35),
    (Freq::Yearly, 350, 380),
];

/// Groups entries by account + category + normalized description and suggests a rule for
/// every group of at least 3 whose consecutive gaps all fall in one band. Sorted by key.
pub fn detect(entries: &[DetectEntry]) -> Vec<Suggestion> {
    let mut groups: BTreeMap<String, Vec<&DetectEntry>> = BTreeMap::new();
    for e in entries {
        let desc = normalize_name(&e.description);
        groups
            .entry(format!("{}|{}|{desc}", e.account_id, e.category_id))
            .or_default()
            .push(e);
    }
    groups
        .into_iter()
        .filter_map(|(key, mut group)| {
            group.sort_by_key(|e| e.date);
            suggest(key, &group)
        })
        .collect()
}

fn suggest(key: String, group: &[&DetectEntry]) -> Option<Suggestion> {
    let (first, last) = (group.first()?, group.last()?);
    if group.len() < 3 {
        return None;
    }
    let gaps: Vec<i64> = group
        .windows(2)
        .map(|w| w[0].date.days_until(w[1].date))
        .collect();
    let freq = BANDS
        .iter()
        .find(|(_, lo, hi)| gaps.iter().all(|g| (lo..=hi).contains(&g)))
        .map(|(f, ..)| *f)?;
    let (recurrence, window_days) = match freq {
        Freq::Weekly => (Recurrence::new(freq, 1, None).ok()?, 0),
        _ => {
            let days: Vec<u32> = group.iter().map(|e| e.date.day).collect();
            let all_last = group.iter().all(|e| e.date.day == e.date.month_len());
            let (lo, hi) = (*days.iter().min()?, *days.iter().max()?);
            let probe = Recurrence::new(freq, 1, None).ok()?;
            let (day, window) = if all_last {
                (-1, 0)
            } else if probe.check_window(hi - lo).is_ok() {
                (i8::try_from(lo).ok()?, hi - lo)
            } else {
                // Spread across a month end (30th … 2nd): the last entry's day, no window.
                (i8::try_from(last.date.day).ok()?, 0)
            };
            (Recurrence::new(freq, 1, Some(day)).ok()?, window)
        }
    };
    let start = match freq {
        Freq::Weekly => last.date.add_days(7)?,
        _ => recurrence.first_on_or_after(last.date.add_days(1)?)?,
    };
    let amounts = group.iter().map(|e| e.amount);
    let (min, max) = (amounts.clone().min()?, amounts.max()?);
    Some(Suggestion {
        account_id: first.account_id.clone(),
        category_id: first.category_id.clone(),
        description: key.rsplit('|').next().unwrap_or_default().to_owned(),
        key,
        recurrence,
        start,
        window_days,
        amount: if min == max {
            Expectation::Exact(min)
        } else {
            Expectation::Range { min, max }
        },
        count: u32::try_from(group.len()).ok()?,
        last: last.date,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    fn monthly(day: i8) -> Recurrence {
        Recurrence::new(Freq::Monthly, 1, Some(day)).unwrap()
    }

    fn texts(v: Vec<Date>) -> Vec<String> {
        v.into_iter().map(|d| d.to_string()).collect()
    }

    #[test]
    fn dates_round_trip_through_day_numbers() {
        assert_eq!(d("1970-01-01").day_number(), 0);
        assert_eq!(d("2000-03-01").day_number(), 11_017);
        assert_eq!(Date::from_day_number(11_017), Some(d("2000-03-01")));
        assert_eq!(d("2026-12-31").add_days(1), Some(d("2027-01-01")));
        assert_eq!(d("9999-12-31").add_days(1), None);
        assert!("2026-02-29".parse::<Date>().is_err());
    }

    #[test]
    fn monthly_on_31_clamps_to_february_and_returns_to_31() {
        let r = monthly(31);
        let got = r.occurrences(d("2027-01-31"), d("2027-04-30"));
        assert_eq!(
            texts(got),
            ["2027-01-31", "2027-02-28", "2027-03-31", "2027-04-30"]
        );
        let leap = r.occurrences(d("2028-01-31"), d("2028-02-29"));
        assert_eq!(texts(leap), ["2028-01-31", "2028-02-29"]);
    }

    #[test]
    fn capped_occurrences_stop_at_the_cap_or_the_end() {
        let w = Recurrence::new(Freq::Weekly, 1, None).unwrap();
        let got = w.occurrences_capped(d("0001-01-01"), d("2026-12-10"), 3);
        assert_eq!(texts(got), ["0001-01-01", "0001-01-08", "0001-01-15"]);
        let short = w.occurrences_capped(d("2026-12-01"), d("2026-12-10"), 100);
        assert_eq!(texts(short), ["2026-12-01", "2026-12-08"]);
        assert!(
            w.occurrences_capped(d("2026-12-01"), d("2026-12-10"), 0)
                .is_empty()
        );
        assert_eq!(
            w.occurrences(d("2026-12-01"), d("2026-12-10")),
            w.occurrences_capped(d("2026-12-01"), d("2026-12-10"), usize::MAX)
        );
    }

    #[test]
    fn last_day_rule_follows_each_month_end() {
        let r = monthly(-1);
        let got = r.occurrences(d("2027-01-31"), d("2027-03-31"));
        assert_eq!(texts(got), ["2027-01-31", "2027-02-28", "2027-03-31"]);
    }

    #[test]
    fn interval_steps_weeks_months_and_years() {
        let w = Recurrence::new(Freq::Weekly, 2, None).unwrap();
        assert_eq!(w.next_after(d("2026-12-01")), Some(d("2026-12-15")));
        let m = Recurrence::new(Freq::Monthly, 3, Some(15)).unwrap();
        assert_eq!(m.next_after(d("2026-11-15")), Some(d("2027-02-15")));
        let y = Recurrence::new(Freq::Yearly, 1, Some(29)).unwrap();
        assert_eq!(y.next_after(d("2028-02-29")), Some(d("2029-02-28")));
        assert_eq!(y.step(d("2029-02-28"), -1), Some(d("2028-02-29")));
    }

    #[test]
    fn first_occurrence_rolls_forward_from_the_start() {
        assert_eq!(
            monthly(20).first_on_or_after(d("2026-12-05")),
            Some(d("2026-12-20"))
        );
        assert_eq!(
            monthly(5).first_on_or_after(d("2026-12-20")),
            Some(d("2027-01-05"))
        );
        let y = Recurrence::new(Freq::Yearly, 1, Some(10)).unwrap();
        assert_eq!(y.first_on_or_after(d("2026-03-11")), Some(d("2027-03-10")));
        let anchored = Recurrence::new(Freq::Monthly, 1, None)
            .unwrap()
            .anchored(d("2027-01-31"));
        assert_eq!(anchored.month_day(), Some(31));
        assert_eq!(anchored.step(d("2027-01-31"), 2), Some(d("2027-03-31")));
    }

    #[test]
    fn the_subset_is_checked_on_build_and_parse() {
        assert_eq!(
            Recurrence::new(Freq::Monthly, 0, None),
            Err(RecurrenceError::Interval)
        );
        for bad in [0, 32, -2] {
            assert_eq!(
                Recurrence::new(Freq::Monthly, 1, Some(bad)),
                Err(RecurrenceError::MonthDay)
            );
        }
        assert_eq!(
            Recurrence::new(Freq::Weekly, 1, Some(3)),
            Err(RecurrenceError::MonthDayOnWeekly)
        );
        let r = monthly(-1);
        assert_eq!(r.to_rrule(), "FREQ=MONTHLY;INTERVAL=1;BYMONTHDAY=-1");
        assert_eq!(Recurrence::parse_rrule(&r.to_rrule()), Ok(r));
        for bad in [
            "FREQ=DAILY;INTERVAL=1",
            "FREQ=WEEKLY;BYDAY=MO",
            "FREQ=MONTHLY;COUNT=3",
            "FREQ=MONTHLY;UNTIL=20270101",
            "FREQ=MONTHLY;FREQ=MONTHLY",
            "INTERVAL=1",
            "",
            "FREQ=MONTHLY;INTERVAL=0",
        ] {
            assert!(Recurrence::parse_rrule(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_window_must_be_shorter_than_the_period() {
        let w = Recurrence::new(Freq::Weekly, 1, None).unwrap();
        assert_eq!(w.check_window(6), Ok(()));
        assert_eq!(w.check_window(7), Err(RecurrenceError::Window(7)));
        assert_eq!(monthly(20).check_window(27), Ok(()));
        assert!(monthly(20).check_window(28).is_err());
        assert_eq!(window_end(d("2026-12-20"), 5), Some(d("2026-12-25")));
    }

    #[test]
    fn the_flag_bounds_are_inclusive() {
        let approx = Expectation::Approximate {
            amount: 50_000,
            tolerance_pct: 10,
        };
        assert_eq!(approx.flag(55_000), Flag::InRange);
        assert_eq!(approx.flag(45_000), Flag::InRange);
        assert_eq!(approx.flag(55_001), Flag::OutOfRange);
        assert_eq!(approx.flag(44_999), Flag::OutOfRange);
        let range = Expectation::Range {
            min: 20_000,
            max: 30_000,
        };
        assert_eq!(range.flag(20_000), Flag::InRange);
        assert_eq!(range.flag(30_000), Flag::InRange);
        assert_eq!(range.flag(30_001), Flag::OutOfRange);
        assert_eq!(Expectation::Exact(9_990).flag(9_991), Flag::OutOfRange);
        assert_eq!(Expectation::Exact(9_990).flag(9_990), Flag::InRange);
    }

    #[test]
    fn expectations_are_validated() {
        assert!(Expectation::Exact(0).validate().is_err());
        assert_eq!(
            Expectation::Approximate {
                amount: 1,
                tolerance_pct: 101
            }
            .validate(),
            Err(RecurrenceError::Tolerance)
        );
        assert_eq!(
            Expectation::Range { min: 3, max: 2 }.validate(),
            Err(RecurrenceError::Range)
        );
    }

    #[test]
    fn an_entry_pays_the_occurrence_whose_window_holds_it_else_the_nearest() {
        let r = monthly(20);
        let anchor = d("2026-12-20");
        assert_eq!(
            r.occurrence_of(anchor, 5, d("2026-11-25")),
            Some(d("2026-11-20"))
        );
        assert_eq!(
            r.occurrence_of(anchor, 5, d("2026-12-18")),
            Some(d("2026-12-20"))
        );
        assert_eq!(
            r.occurrence_of(anchor, 0, d("2027-01-04")),
            Some(d("2026-12-20"))
        );
        assert_eq!(
            r.occurrence_of(anchor, 0, d("2027-01-06")),
            Some(d("2027-01-20"))
        );
        assert_eq!(
            r.occurrence_of(anchor, 0, d("2028-06-20")),
            Some(d("2028-06-20"))
        );
    }

    fn entry(desc: &str, date: &str, amount: i64) -> DetectEntry {
        DetectEntry {
            account_id: "acc".into(),
            category_id: "cat".into(),
            description: desc.into(),
            date: d(date),
            amount,
        }
    }

    #[test]
    fn four_monthly_rents_suggest_one_exact_monthly_rule() {
        let rents: Vec<_> = ["2026-08-05", "2026-09-05", "2026-10-06", "2026-11-05"]
            .iter()
            .map(|day| entry("Arriendo  DEPTO", day, 650_000))
            .collect();
        let s = detect(&rents);
        assert_eq!(s.len(), 1);
        let s = &s[0];
        assert_eq!(s.key, "acc|cat|arriendo depto");
        assert_eq!(s.recurrence, monthly(5));
        assert_eq!((s.window_days, s.count), (1, 4));
        assert_eq!(s.amount, Expectation::Exact(650_000));
        assert_eq!(s.start, d("2026-12-05"));
        assert_eq!(s.last, d("2026-11-05"));
    }

    #[test]
    fn varying_bills_suggest_a_range_and_irregular_ones_nothing() {
        let gas = [
            ("2026-09-12", 31_000),
            ("2026-10-11", 42_500),
            ("2026-11-12", 28_900),
        ]
        .iter()
        .map(|(day, a)| entry("Gas", day, *a))
        .collect::<Vec<_>>();
        let s = detect(&gas);
        assert_eq!(
            s[0].amount,
            Expectation::Range {
                min: 28_900,
                max: 42_500
            }
        );
        let two = &gas[..2];
        assert!(detect(two).is_empty());
        let irregular = ["2026-09-01", "2026-09-20", "2026-11-01"]
            .iter()
            .map(|day| entry("Cine", day, 9_000))
            .collect::<Vec<_>>();
        assert!(detect(&irregular).is_empty());
    }

    #[test]
    fn weekly_yearly_and_month_end_patterns() {
        let weekly: Vec<_> = ["2026-11-02", "2026-11-09", "2026-11-16"]
            .iter()
            .map(|day| entry("Feria", day, 20_000))
            .collect();
        let s = &detect(&weekly)[0];
        assert_eq!(s.recurrence.freq(), Freq::Weekly);
        assert_eq!(s.start, d("2026-11-23"));
        let yearly: Vec<_> = ["2024-03-10", "2025-03-10", "2026-03-12"]
            .iter()
            .map(|day| entry("Patente", day, 90_000))
            .collect();
        let s = &detect(&yearly)[0];
        assert_eq!(s.recurrence.freq(), Freq::Yearly);
        assert_eq!(s.start, d("2027-03-10"));
        let month_end: Vec<_> = ["2026-09-30", "2026-10-31", "2026-11-30"]
            .iter()
            .map(|day| entry("Sueldo", day, 1_000_000))
            .collect();
        let s = &detect(&month_end)[0];
        assert_eq!(s.recurrence.month_day(), Some(-1));
        assert_eq!(s.start, d("2026-12-31"));
    }

    fn any_date() -> impl Strategy<Value = Date> {
        (1900i64..2200, 1u32..=12, 1u32..=31)
            .prop_filter_map("real date", |(y, m, d)| Date::new(y, m, d))
    }

    proptest! {
        #[test]
        fn day_numbers_round_trip(date in any_date()) {
            prop_assert_eq!(Date::from_day_number(date.day_number()), Some(date));
        }

        #[test]
        fn monthly_occurrences_increase_and_land_on_the_clamped_day(
            start in any_date(), day in prop_oneof![1i8..=31, Just(-1i8)], interval in 1u16..=12
        ) {
            let r = Recurrence::new(Freq::Monthly, interval, Some(day)).unwrap();
            let first = r.first_on_or_after(start).unwrap();
            prop_assert!(first >= start);
            let occ = r.occurrences(first, first.add_days(3 * 366).unwrap());
            for w in occ.windows(2) {
                prop_assert!(w[0] < w[1]);
                prop_assert!(w[0].days_until(w[1]) >= i64::from(r.min_period_days()));
            }
            for o in occ {
                let want = if day == -1 { o.month_len() } else {
                    u32::try_from(day).unwrap().min(o.month_len())
                };
                prop_assert_eq!(o.day(), want);
            }
        }

        #[test]
        fn stepping_back_and_forth_returns_to_the_anchor(
            start in any_date(), k in -40i64..40, interval in 1u16..=5,
            freq in prop_oneof![Just(Freq::Weekly), Just(Freq::Monthly), Just(Freq::Yearly)]
        ) {
            let r = Recurrence::new(freq, interval, None).unwrap().anchored(start);
            let anchor = r.first_on_or_after(start).unwrap();
            let there = r.step(anchor, k).unwrap();
            prop_assert_eq!(r.step(there, -k), Some(anchor));
        }

        #[test]
        fn a_paid_date_inside_a_window_maps_to_its_occurrence(
            start in any_date(), k in -20i64..20, window in 0u32..28, offset in 0u32..28
        ) {
            let r = monthly(15).anchored(start);
            let anchor = r.first_on_or_after(start).unwrap();
            let occ = r.step(anchor, k).unwrap();
            let paid = occ.add_days(i64::from(offset.min(window))).unwrap();
            prop_assert_eq!(r.occurrence_of(anchor, window, paid), Some(occ));
        }

        #[test]
        fn the_approximate_band_is_inclusive(amount in 1i64..1_000_000_000, pct in 0u8..=100) {
            let e = Expectation::Approximate { amount, tolerance_pct: pct };
            let (lo, hi) = e.bounds();
            let lo = i64::try_from(lo).unwrap();
            let hi = i64::try_from(hi).unwrap();
            prop_assert_eq!(e.flag(lo), Flag::InRange);
            prop_assert_eq!(e.flag(hi), Flag::InRange);
            prop_assert_eq!(e.flag(hi + 1), Flag::OutOfRange);
            prop_assert_eq!(e.flag(lo - 1), Flag::OutOfRange);
        }

        #[test]
        fn detection_needs_three_entries_with_gaps_in_one_band(
            gaps in prop::collection::vec(1i64..400, 1..6)
        ) {
            let mut date = d("2020-01-15");
            let mut entries = vec![entry("x", "2020-01-15", 1)];
            for g in &gaps {
                date = date.add_days(*g).unwrap();
                entries.push(DetectEntry { date, ..entries[0].clone() });
            }
            let found = !detect(&entries).is_empty();
            let banded = BANDS.iter().any(|(_, lo, hi)| gaps.iter().all(|g| (lo..=hi).contains(&g)));
            prop_assert_eq!(found, entries.len() >= 3 && banded);
        }
    }
}
