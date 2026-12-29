//! Credit cards (DEC-102 Q4) and installment purchases (DEC-100 Q2, DEC-102 Q5): statement
//! cycles, billed and used amounts, and installment schedules. Derived only, nothing stored.

use mrk_money::{CurrencyCode, Money, MoneyError};

use crate::date::{days_in_month, validate_civil_date};
use crate::report::Month;

/// Days a statement or due day may take; a day past a month's end means its last day.
pub const DAYS: std::ops::RangeInclusive<u8> = 1..=31;
/// Installments a plan may have (schema CHECK).
pub const INSTALLMENTS: std::ops::RangeInclusive<u8> = 1..=72;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum CardError {
    #[error("day {0} is outside 1–31")]
    DayOutOfRange(u8),
    #[error("invalid date {0}")]
    InvalidDate(String),
    #[error("invalid month {0}")]
    InvalidMonth(String),
    #[error("{0} installments is outside 1–72")]
    InstallmentsOutOfRange(u8),
    #[error("the amount must be positive")]
    NotPositive,
    #[error("installments × installment amount is below the price")]
    BelowPrice,
    #[error("installments × installment amount overflows")]
    Overflow,
    #[error(transparent)]
    Money(#[from] MoneyError),
}

/// A civil date as `(year, month, day)`; compares in date order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Day {
    year: u32,
    month: u32,
    day: u32,
}

impl Day {
    fn parse(date: &str) -> Result<Self, CardError> {
        validate_civil_date(date).map_err(|_| CardError::InvalidDate(date.to_owned()))?;
        let n = |r: std::ops::Range<usize>| date[r].parse::<u32>().unwrap_or(0);
        Ok(Self {
            year: n(0..4),
            month: n(5..7),
            day: n(8..10),
        })
    }

    /// `day` of the month, clamped to its last day.
    fn clamped(year: u32, month: u32, day: u8) -> Self {
        let last = days_in_month(year, month).unwrap_or(28);
        Self {
            year,
            month,
            day: u32::from(day).min(last),
        }
    }

    fn next_month(self) -> (u32, u32) {
        if self.month == 12 {
            (self.year + 1, 1)
        } else {
            (self.year, self.month + 1)
        }
    }

    fn prev_month(self) -> (u32, u32) {
        if self.month == 1 {
            (self.year - 1, 12)
        } else {
            (self.year, self.month - 1)
        }
    }

    fn next_day(self) -> Self {
        let last = days_in_month(self.year, self.month).unwrap_or(28);
        if self.day < last {
            Self {
                day: self.day + 1,
                ..self
            }
        } else {
            let (year, month) = self.next_month();
            Self {
                year,
                month,
                day: 1,
            }
        }
    }

    fn month_key(self) -> String {
        format!("{:04}-{:02}", self.year, self.month)
    }
}

impl std::fmt::Display for Day {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// A card's statement and due days.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CardDays {
    pub statement_day: u8,
    pub due_day: u8,
}

impl CardDays {
    pub fn new(statement_day: u8, due_day: u8) -> Result<Self, CardError> {
        for d in [statement_day, due_day] {
            if !DAYS.contains(&d) {
                return Err(CardError::DayOutOfRange(d));
            }
        }
        Ok(Self {
            statement_day,
            due_day,
        })
    }

    /// The first statement date on or after `d`.
    fn statement_on_or_after(self, d: Day) -> Day {
        let this = Day::clamped(d.year, d.month, self.statement_day);
        if this >= d {
            this
        } else {
            let (y, m) = d.next_month();
            Day::clamped(y, m, self.statement_day)
        }
    }

    /// The statement date before the one closing in `to`'s month.
    fn statement_before(self, to: Day) -> Day {
        let (y, m) = to.prev_month();
        Day::clamped(y, m, self.statement_day)
    }

    /// The cycle closing on statement date `to`. It is due in `to`'s month when the due day is
    /// later than the statement day, else in the next one. The days are compared as configured,
    /// not clamped, so every month is the due month of exactly one cycle (X-115); in a month
    /// that clamps both to its last day, the statement is due the day it closes.
    fn cycle_ending(self, to: Day) -> Cycle {
        let (y, m) = if self.due_day > self.statement_day {
            (to.year, to.month)
        } else {
            to.next_month()
        };
        let due = Day::clamped(y, m, self.due_day);
        Cycle {
            from: self.statement_before(to).next_day().to_string(),
            to: to.to_string(),
            due: due.to_string(),
        }
    }

    /// The cycle `date` falls in (it closes on the first statement date on or after it).
    pub fn open_cycle(self, date: &str) -> Result<Cycle, CardError> {
        Ok(self.cycle_ending(self.statement_on_or_after(Day::parse(date)?)))
    }

    /// The last cycle closed before `date`.
    pub fn closed_cycle(self, date: &str) -> Result<Cycle, CardError> {
        let to = self.statement_on_or_after(Day::parse(date)?);
        Ok(self.cycle_ending(self.statement_before(to)))
    }

    /// The cycle whose due date is the next one on or after `date`: the last closed cycle
    /// while its due date has not passed, else the open one.
    pub fn next_due_cycle(self, date: &str) -> Result<Cycle, CardError> {
        let closed = self.closed_cycle(date)?;
        if closed.due.as_str() >= date {
            Ok(closed)
        } else {
            self.open_cycle(date)
        }
    }

    /// The card's due date in `month` (`YYYY-MM`), clamped to the month's end: when an
    /// installment due that month is paid.
    pub fn due_in(self, month: &str) -> Result<String, CardError> {
        let first = Day::parse(&format!("{month}-01"))
            .map_err(|_| CardError::InvalidMonth(month.to_owned()))?;
        Ok(Day::clamped(first.year, first.month, self.due_day).to_string())
    }

    /// The cycle due in `month` (`YYYY-MM`): the only one, as every month is one cycle's.
    fn cycle_due_in(self, month: &str) -> Result<Cycle, CardError> {
        let due = Day::parse(&format!("{month}-01"))
            .map_err(|_| CardError::InvalidMonth(month.to_owned()))?;
        let (y, m) = if self.due_day > self.statement_day {
            (due.year, due.month)
        } else {
            due.prev_month()
        };
        Ok(self.cycle_ending(Day::clamped(y, m, self.statement_day)))
    }

    /// The month the first installment of a purchase made on `date` is due: the due date's
    /// month of the cycle the purchase falls in.
    pub fn first_due_month(self, date: &str) -> Result<String, CardError> {
        let cycle = self.open_cycle(date)?;
        Ok(Day::parse(&cycle.due)?.month_key())
    }

    /// The month cuota `number` of a purchase made on `date` is due, one per month from the first.
    pub fn due_month(self, date: &str, number: u8) -> Result<String, CardError> {
        let first = self.first_due_month(date)?;
        let invalid = || CardError::InvalidMonth(first.clone());
        let mut month = Month::parse(&first).map_err(|_| invalid())?;
        for _ in 1..number {
            month = month.checked_next().ok_or_else(invalid)?;
        }
        Ok(month.to_string())
    }
}

/// One statement cycle: `from..=to` (the statement date), due on `due`. Civil dates.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cycle {
    pub from: String,
    pub to: String,
    pub due: String,
}

/// A live account leg on a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CardLeg {
    pub date: String,
    /// Signed as stored: a charge is negative, a payment positive.
    pub amount: Money,
    /// Whether the leg belongs to an installment purchase (billed through its installments).
    pub installment_purchase: bool,
}

/// One live installment of a plan on the card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DueInstallment {
    /// `YYYY-MM`.
    pub due_month: String,
    pub amount: Money,
}

/// What `cycle` asks for (DEC-102 Q4): its non-installment charges plus the installments due
/// in its due date's month, less what the payments up to its statement date (up to `as_of`
/// while it is open) leave for it. Older unpaid debt is not part of it, and a payment made
/// after the statement date does not change it: see [`left_to_pay`] and [`overdue`]. Positive =
/// owed. A closed cycle is never below 0, as what is left over belongs to the next one; the open
/// cycle is negative when the card holds a credit.
pub fn billed(
    cycle: &Cycle,
    legs: &[CardLeg],
    installments: &[DueInstallment],
    as_of: &str,
    currency: CurrencyCode,
) -> Result<Money, CardError> {
    let closed = cycle.to.as_str() < as_of;
    let paid_until = if closed { cycle.to.as_str() } else { as_of };
    let a = Statement::at(cycle, legs, installments, paid_until, currency)?;
    let reaches_cycle = floor_at_zero(a.paid.checked_sub(a.older)?);
    let owed = a.own.checked_sub(reaches_cycle)?;
    Ok(if closed { floor_at_zero(owed) } else { owed })
}

/// What is left to pay on `today` of `cycle` itself: its charges less what the payments up to
/// today leave for it, never below 0. Older unpaid debt is not part of it: see [`overdue`].
pub fn left_to_pay(
    cycle: &Cycle,
    legs: &[CardLeg],
    installments: &[DueInstallment],
    today: &str,
    currency: CurrencyCode,
) -> Result<Money, CardError> {
    let a = Statement::at(cycle, legs, installments, today, currency)?;
    let reaches_cycle = floor_at_zero(a.paid.checked_sub(a.older)?);
    Ok(floor_at_zero(a.own.checked_sub(reaches_cycle)?))
}

/// The unpaid debt of every statement past its due date.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Overdue {
    /// The oldest statement still unpaid.
    pub since: Cycle,
    pub amount: Money,
}

/// What the statements before `next`, the next one due on `today`, still owe (X-116): all of
/// them are past their due date. With [`left_to_pay`] of `next` it adds up to everything
/// unpaid up to `next`, so no debt counts twice.
pub fn overdue(
    days: CardDays,
    next: &Cycle,
    legs: &[CardLeg],
    installments: &[DueInstallment],
    today: &str,
    currency: CurrencyCode,
) -> Result<Option<Overdue>, CardError> {
    let a = Statement::at(next, legs, installments, today, currency)?;
    let amount = floor_at_zero(a.older.checked_sub(a.paid)?);
    if amount.is_zero() {
        return Ok(None);
    }
    let mut charges = Vec::new();
    for l in legs
        .iter()
        .filter(|l| !l.installment_purchase && l.amount.minor < 0 && l.date < next.from)
    {
        let charge = Money::zero(currency).checked_sub(l.amount)?;
        charges.push((days.open_cycle(&l.date)?, charge));
    }
    for i in installments
        .iter()
        .filter(|i| i.due_month.as_str() < &next.due[..7])
    {
        charges.push((days.cycle_due_in(&i.due_month)?, i.amount));
    }
    charges.sort_by(|(a, _), (b, _)| a.due.cmp(&b.due));
    // Payments pay the oldest first: the first charge they do not reach is the oldest unpaid.
    let mut charged = Money::zero(currency);
    for (since, charge) in charges {
        charged = charged.checked_add(charge)?;
        if charged.minor > a.paid.minor {
            return Ok(Some(Overdue { since, amount }));
        }
    }
    Ok(None)
}

/// A card's charges up to a cycle and the payments against them. A payment pays the oldest
/// statement first (DEC-132): `paid` covers `older`, then `own`, and the rest is the next
/// cycle's.
struct Statement {
    /// Charged by the statements before the cycle.
    older: Money,
    /// Charged by the cycle.
    own: Money,
    paid: Money,
}

impl Statement {
    /// Counts the legs dated up to `until`. Payments are the positive legs, refunds included;
    /// charges are the non-installment negative legs, by date, and the installments, by due
    /// month.
    fn at(
        cycle: &Cycle,
        legs: &[CardLeg],
        installments: &[DueInstallment],
        until: &str,
        currency: CurrencyCode,
    ) -> Result<Self, CardError> {
        let zero = Money::zero(currency);
        let (mut older, mut own, mut paid) = (zero, zero, zero);
        for l in legs
            .iter()
            .filter(|l| !l.installment_purchase && l.date.as_str() <= until)
        {
            if l.amount.minor > 0 {
                paid = paid.checked_add(l.amount)?;
            } else if l.date < cycle.from {
                older = older.checked_sub(l.amount)?;
            } else if l.date <= cycle.to {
                own = own.checked_sub(l.amount)?;
            }
        }
        let due_month = &cycle.due[..7];
        for i in installments {
            match i.due_month.as_str().cmp(due_month) {
                std::cmp::Ordering::Less => older = older.checked_add(i.amount)?,
                std::cmp::Ordering::Equal => own = own.checked_add(i.amount)?,
                std::cmp::Ordering::Greater => {}
            }
        }
        Ok(Self { older, own, paid })
    }
}

fn floor_at_zero(m: Money) -> Money {
    if m.minor > 0 {
        m
    } else {
        Money::zero(m.currency)
    }
}

/// What the card owes on `as_of` (DEC-102 Q4): every live leg up to that date, an installment
/// purchase owing its whole total from its date. Positive = owed.
pub fn used(legs: &[CardLeg], as_of: &str, currency: CurrencyCode) -> Result<Money, CardError> {
    let mut total = Money::zero(currency);
    for l in legs.iter().filter(|l| l.date.as_str() <= as_of) {
        total = total.checked_sub(l.amount)?;
    }
    Ok(total)
}

/// Whether an installment due in `due_month` is still to pay on `as_of`: its month is later,
/// or it is `as_of`'s month and the card's due date in it has not passed (without days, the
/// whole month counts as pending).
pub fn installment_pending(
    due_month: &str,
    as_of: &str,
    days: Option<CardDays>,
) -> Result<bool, CardError> {
    let today = Day::parse(as_of)?;
    let this = today.month_key();
    Ok(match due_month.cmp(this.as_str()) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => {
            days.is_none_or(|d| Day::clamped(today.year, today.month, d.due_day) >= today)
        }
    })
}

/// How close a card is to its limit (DEC-115, proposal #16).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LimitState {
    Ok,
    /// From 90 % of the limit up to the limit itself.
    Near,
    /// Past the limit: available < 0.
    Over,
}

/// The used share of a limit in basis points (rounded down; `None` for a zero limit) and the
/// limit state. Integer math only.
pub fn limit_use(used: Money, limit: Money) -> (Option<i32>, LimitState) {
    let (u, l) = (i128::from(used.minor), i128::from(limit.minor));
    let share = (l > 0).then(|| {
        i32::try_from((u * 10_000).div_euclid(l)).unwrap_or(if u > 0 { i32::MAX } else { i32::MIN })
    });
    let state = if u > l {
        LimitState::Over
    } else if l > 0 && u * 10 >= l * 9 {
        LimitState::Near
    } else {
        LimitState::Ok
    };
    (share, state)
}

/// An installment purchase's amounts and schedule (DEC-102 Q5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstallmentPlan {
    /// installments × installment amount: what the card owes.
    pub total: Money,
    /// total − price, never negative.
    pub interest: Money,
    pub schedule: Vec<ScheduledInstallment>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScheduledInstallment {
    /// 1-based.
    pub number: u8,
    /// `YYYY-MM`.
    pub due_month: String,
    pub amount: Money,
}

/// Builds the plan for `price` in `n` installments of `installment` (as the bank states it),
/// the first due in `first_due_month` and one per month after it; the schedule is
/// `Money::allocate` of the total, so it sums to it exactly.
pub fn installment_plan(
    price: Money,
    n: u8,
    installment: Money,
    first_due_month: &str,
) -> Result<InstallmentPlan, CardError> {
    if !INSTALLMENTS.contains(&n) {
        return Err(CardError::InstallmentsOutOfRange(n));
    }
    if price.minor <= 0 || installment.minor <= 0 {
        return Err(CardError::NotPositive);
    }
    let first = Month::parse(first_due_month)
        .map_err(|_| CardError::InvalidMonth(first_due_month.into()))?;
    let total_minor = installment
        .minor
        .checked_mul(i64::from(n))
        .ok_or(CardError::Overflow)?;
    let total = Money::new(total_minor, installment.currency);
    let interest = total.checked_sub(price)?;
    if interest.minor < 0 {
        return Err(CardError::BelowPrice);
    }
    let amounts = total.allocate(&vec![1; usize::from(n)])?;
    let mut month = first;
    let mut schedule = Vec::with_capacity(amounts.len());
    for (number, amount) in (1..=n).zip(amounts) {
        // Only an installment needs a month: the one after the last may not exist (X-108).
        if number > 1 {
            month = month
                .checked_next()
                .ok_or_else(|| CardError::InvalidMonth(first_due_month.into()))?;
        }
        schedule.push(ScheduledInstallment {
            number,
            due_month: month.to_string(),
            amount,
        });
    }
    Ok(InstallmentPlan {
        total,
        interest,
        schedule,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn clp(minor: i64) -> Money {
        Money::new(minor, CurrencyCode::new("CLP").unwrap())
    }

    fn cyc(from: &str, to: &str, due: &str) -> Cycle {
        Cycle {
            from: from.into(),
            to: to.into(),
            due: due.into(),
        }
    }

    #[test]
    fn statement_day_31_clamps_in_february_and_30_day_months() {
        let d = CardDays::new(31, 10).unwrap();
        assert_eq!(
            d.open_cycle("2027-02-10").unwrap(),
            cyc("2027-02-01", "2027-02-28", "2027-03-10")
        );
        assert_eq!(
            d.open_cycle("2028-02-29").unwrap(),
            cyc("2028-02-01", "2028-02-29", "2028-03-10")
        );
        assert_eq!(
            d.open_cycle("2027-04-30").unwrap(),
            cyc("2027-04-01", "2027-04-30", "2027-05-10")
        );
        assert_eq!(
            d.open_cycle("2027-03-01").unwrap(),
            cyc("2027-03-01", "2027-03-31", "2027-04-10")
        );
    }

    #[test]
    fn a_cycle_closes_on_its_statement_day_and_the_next_one_starts_the_day_after() {
        let d = CardDays::new(20, 5).unwrap();
        assert_eq!(
            d.open_cycle("2026-11-20").unwrap(),
            cyc("2026-10-21", "2026-11-20", "2026-12-05")
        );
        assert_eq!(
            d.open_cycle("2026-11-21").unwrap(),
            cyc("2026-11-21", "2026-12-20", "2027-01-05")
        );
        assert_eq!(
            d.closed_cycle("2026-11-21").unwrap(),
            cyc("2026-10-21", "2026-11-20", "2026-12-05")
        );
        assert_eq!(
            d.closed_cycle("2026-11-20").unwrap(),
            cyc("2026-09-21", "2026-10-20", "2026-11-05")
        );
        // A purchase on 2026-11-21 is first due in January.
        assert_eq!(d.first_due_month("2026-11-21").unwrap(), "2027-01");
        assert_eq!(d.first_due_month("2026-11-20").unwrap(), "2026-12");
    }

    #[test]
    fn each_cuota_is_due_a_month_after_the_one_before() {
        let d = CardDays::new(10, 25).unwrap();
        let due = |date, number| d.due_month(date, number);
        assert_eq!(due("2025-01-15", 1).unwrap(), "2025-02");
        assert_eq!(due("2025-01-15", 11).unwrap(), "2025-12");
        assert_eq!(due("2025-01-15", 20).unwrap(), "2026-09");
        assert_eq!(due("9999-12-01", 1).unwrap(), "9999-12");
        let past = CardError::InvalidMonth("9999-12".into());
        assert_eq!(due("9999-12-01", 2), Err(past));
    }

    #[test]
    fn the_next_due_cycle_is_the_closed_one_until_its_due_date_passes() {
        let d = CardDays::new(20, 5).unwrap();
        // Closed 20 Nov, due 5 Dec: still the next due on 5 Dec, the open one from 6 Dec.
        let closed = cyc("2026-10-21", "2026-11-20", "2026-12-05");
        let open = cyc("2026-11-21", "2026-12-20", "2027-01-05");
        assert_eq!(d.next_due_cycle("2026-11-21").unwrap(), closed);
        assert_eq!(d.next_due_cycle("2026-12-05").unwrap(), closed);
        assert_eq!(d.next_due_cycle("2026-12-06").unwrap(), open);
        // On its statement day the open cycle closes; the next due is still the open one.
        assert_eq!(d.next_due_cycle("2026-12-20").unwrap(), open);
        // Due after the statement day in the same month.
        let same_month = CardDays::new(1, 15).unwrap();
        assert_eq!(
            same_month.next_due_cycle("2026-12-10").unwrap(),
            cyc("2026-11-02", "2026-12-01", "2026-12-15")
        );
        assert_eq!(
            same_month.next_due_cycle("2026-12-16").unwrap().due,
            "2027-01-15"
        );
    }

    #[test]
    fn a_plan_may_end_in_the_last_month_a_date_can_have() {
        // X-108: the month after the last installment is never needed.
        let plan = installment_plan(clp(300), 3, clp(100), "9999-10").unwrap();
        let months: Vec<&str> = plan.schedule.iter().map(|s| s.due_month.as_str()).collect();
        assert_eq!(months, ["9999-10", "9999-11", "9999-12"]);
        let one = installment_plan(clp(100), 1, clp(100), "9999-12").unwrap();
        assert_eq!(one.schedule[0].due_month, "9999-12");
        // An installment past it is still refused.
        assert!(matches!(
            installment_plan(clp(300), 3, clp(100), "9999-11"),
            Err(CardError::InvalidMonth(_))
        ));
    }

    #[test]
    fn due_in_a_month_clamps_to_its_end() {
        let d = CardDays::new(20, 31).unwrap();
        assert_eq!(d.due_in("2027-02").unwrap(), "2027-02-28");
        assert_eq!(d.due_in("2028-02").unwrap(), "2028-02-29");
        assert_eq!(d.due_in("2027-03").unwrap(), "2027-03-31");
        assert_eq!(
            CardDays::new(20, 5).unwrap().due_in("2027-01").unwrap(),
            "2027-01-05"
        );
        for bad in ["2027-13", "2027-1", "2027-01-01", "x"] {
            assert!(
                matches!(d.due_in(bad), Err(CardError::InvalidMonth(_))),
                "{bad}"
            );
        }
    }

    #[test]
    fn due_day_after_the_statement_day_falls_in_the_same_month() {
        let d = CardDays::new(5, 25).unwrap();
        assert_eq!(
            d.open_cycle("2026-12-01").unwrap(),
            cyc("2026-11-06", "2026-12-05", "2026-12-25")
        );
        // Equal days: due a month later.
        let same = CardDays::new(15, 15).unwrap();
        assert_eq!(same.open_cycle("2026-12-15").unwrap().due, "2027-01-15");
    }

    /// Every statement/due day pair.
    fn all_days() -> impl Iterator<Item = CardDays> {
        DAYS.flat_map(|s| DAYS.map(move |d| CardDays::new(s, d).unwrap()))
    }

    /// The cycles of `days` closing in each month of 2026–2028 (2028 is a leap year).
    fn three_years(days: CardDays) -> Vec<Cycle> {
        (2026..=2028)
            .flat_map(|y| (1..=12).map(move |m| Day::clamped(y, m, days.statement_day)))
            .map(|to| days.open_cycle(&to.to_string()).unwrap())
            .collect()
    }

    #[test]
    fn consecutive_cycles_are_due_in_consecutive_months_for_every_day_pair() {
        for days in all_days() {
            let cycles = three_years(days);
            for y in &cycles {
                assert!(y.to <= y.due, "{days:?} {y:?}");
                assert_eq!(days.due_in(&y.due[..7]).unwrap(), y.due, "{days:?}");
            }
            for w in cycles.windows(2) {
                let next = Day::parse(&w[0].due).unwrap().next_month();
                let due = Day::parse(&w[1].due).unwrap();
                assert_eq!((due.year, due.month), next, "{days:?} {w:?}");
            }
        }
    }

    #[test]
    fn every_statement_before_the_next_due_one_is_past_its_due_date() {
        for days in all_days() {
            let cycles = three_years(days);
            for m in 1..=12 {
                for d in 1..=days_in_month(2027, m).unwrap() {
                    let today = format!("2027-{m:02}-{d:02}");
                    let next = days.next_due_cycle(&today).unwrap();
                    let at = cycles.iter().position(|y| *y == next).unwrap();
                    assert!(next.due >= today, "{days:?} {today}");
                    assert!(cycles[at - 1].due < today, "{days:?} {today}");
                }
            }
        }
    }

    #[test]
    fn the_cycle_due_in_a_month_is_the_one_whose_due_date_is_in_it() {
        for days in all_days() {
            for y in three_years(days) {
                assert_eq!(days.cycle_due_in(&y.due[..7]).unwrap(), y, "{days:?}");
            }
        }
    }

    #[test]
    fn every_installment_is_billed_by_the_one_cycle_listed_on_its_due_date() {
        let c = clp(0).currency;
        for days in all_days() {
            let cycles = three_years(days);
            for month in (1..=12).map(|m| format!("2027-{m:02}")) {
                let inst = [DueInstallment {
                    due_month: month.clone(),
                    amount: clp(1_000),
                }];
                let billing: Vec<&Cycle> = cycles
                    .iter()
                    .filter(|y| !billed(y, &[], &inst, "2029-12-31", c).unwrap().is_zero())
                    .collect();
                let due = days.due_in(&month).unwrap();
                assert_eq!(billing, [&days.next_due_cycle(&due).unwrap()], "{days:?}");
                assert_eq!(billing[0].due, due, "{days:?}");
                // A purchase in that cycle, first day to last, is first due with it.
                for date in [&billing[0].from, &billing[0].to] {
                    assert_eq!(days.first_due_month(date).unwrap(), month, "{days:?}");
                }
                // The day after, the next payment is the next month's.
                let after = Day::parse(&due).unwrap();
                let (y, m) = after.next_month();
                assert_eq!(
                    days.next_due_cycle(&after.next_day().to_string())
                        .unwrap()
                        .due,
                    Day::clamped(y, m, days.due_day).to_string(),
                    "{days:?}"
                );
            }
        }
    }

    /// Against the rule before X-115, which compared the clamped days: only the pairs and months
    /// that clamp together differ, and there the statement is due the day it closes.
    #[test]
    fn only_a_month_that_clamps_both_days_together_changes_its_due_date() {
        let mut changed: Vec<(u8, u8, String)> = Vec::new();
        for days in all_days() {
            for y in three_years(days) {
                let to = Day::parse(&y.to).unwrap();
                let here = Day::clamped(to.year, to.month, days.due_day);
                let old = if here > to {
                    here
                } else {
                    let (year, month) = to.next_month();
                    Day::clamped(year, month, days.due_day)
                };
                if old.to_string() != y.due {
                    assert_eq!(y.due, y.to, "{days:?}");
                    changed.push((days.statement_day, days.due_day, to.month_key()));
                }
            }
        }
        let mut expected = Vec::new();
        for (s, d, months) in [
            (28, 29, &["02"][..]),
            (28, 30, &["02"]),
            (28, 31, &["02"]),
            (29, 30, &["02"]),
            (29, 31, &["02"]),
            (30, 31, &["02", "04", "06", "09", "11"]),
        ] {
            for y in 2026..=2028 {
                for m in months {
                    // 29 February exists in 2028, so a 28th statement is not pushed there.
                    if !(y == 2028 && s == 28) {
                        expected.push((s, d, format!("{y}-{m}")));
                    }
                }
            }
        }
        assert_eq!(changed, expected);
    }

    #[test]
    fn a_cycle_crosses_the_year() {
        let d = CardDays::new(10, 1).unwrap();
        assert_eq!(
            d.open_cycle("2026-12-31").unwrap(),
            cyc("2026-12-11", "2027-01-10", "2027-02-01")
        );
        assert_eq!(
            d.closed_cycle("2027-01-05").unwrap(),
            cyc("2026-11-11", "2026-12-10", "2027-01-01")
        );
    }

    #[test]
    fn days_outside_1_to_31_and_bad_dates_are_refused() {
        assert_eq!(CardDays::new(0, 5), Err(CardError::DayOutOfRange(0)));
        assert_eq!(CardDays::new(5, 32), Err(CardError::DayOutOfRange(32)));
        let d = CardDays::new(5, 5).unwrap();
        assert!(matches!(
            d.open_cycle("2026-02-30"),
            Err(CardError::InvalidDate(_))
        ));
    }

    #[test]
    fn billed_counts_the_cycles_non_installment_legs_and_the_installments_due_that_month() {
        let cycle = cyc("2026-10-21", "2026-11-20", "2026-12-05");
        let legs = [
            CardLeg {
                date: "2026-10-21".into(),
                amount: clp(-10_000),
                installment_purchase: false,
            },
            CardLeg {
                date: "2026-11-20".into(),
                amount: clp(-5_000),
                installment_purchase: false,
            },
            // payment in the cycle
            CardLeg {
                date: "2026-11-01".into(),
                amount: clp(3_000),
                installment_purchase: false,
            },
            // outside the cycle
            CardLeg {
                date: "2026-11-21".into(),
                amount: clp(-99_000),
                installment_purchase: false,
            },
            // the purchase itself is billed through its installments
            CardLeg {
                date: "2026-11-02".into(),
                amount: clp(-60_000),
                installment_purchase: true,
            },
        ];
        let inst = [
            DueInstallment {
                due_month: "2026-12".into(),
                amount: clp(10_000),
            },
            DueInstallment {
                due_month: "2027-01".into(),
                amount: clp(10_000),
            },
        ];
        let c = clp(0).currency;
        assert_eq!(
            billed(&cycle, &legs, &inst, "2026-11-25", c).unwrap(),
            clp(22_000)
        );
        assert_eq!(used(&legs, "2026-11-20", c).unwrap(), clp(72_000));
        assert_eq!(used(&legs, "2026-12-31", c).unwrap(), clp(171_000));
    }

    fn leg(date: &str, minor: i64) -> CardLeg {
        CardLeg {
            date: date.into(),
            amount: clp(minor),
            installment_purchase: false,
        }
    }

    /// The cycles of a 20/5 card closed on 20 Nov and on 20 Dec.
    fn november() -> Cycle {
        cyc("2026-10-21", "2026-11-20", "2026-12-05")
    }
    fn december() -> Cycle {
        cyc("2026-11-21", "2026-12-20", "2027-01-05")
    }

    /// November's billed and left to pay, and December's billed, on `on`.
    fn on(legs: &[CardLeg], inst: &[DueInstallment], on: &str) -> (i64, i64, i64) {
        let c = clp(0).currency;
        (
            billed(&november(), legs, inst, on, c).unwrap().minor,
            left_to_pay(&november(), legs, inst, on, c).unwrap().minor,
            billed(&december(), legs, inst, on, c).unwrap().minor,
        )
    }

    #[test]
    fn a_payment_pays_the_closed_statement_before_the_open_cycle() {
        // 50.000 in November, 30.000 in December; one payment, seen on 10 December.
        let paid = |date: &str, minor| {
            on(
                &[
                    leg("2026-11-01", -50_000),
                    leg("2026-12-08", -30_000),
                    leg(date, minor),
                ],
                &[],
                "2026-12-10",
            )
        };
        // After the statement date: in full, in part, over, and past the open cycle's charges.
        assert_eq!(paid("2026-12-02", 50_000), (50_000, 0, 30_000));
        assert_eq!(paid("2026-12-02", 20_000), (50_000, 30_000, 30_000));
        assert_eq!(paid("2026-12-02", 60_000), (50_000, 0, 20_000));
        assert_eq!(paid("2026-12-02", 100_000), (50_000, 0, -20_000));
        // The first day after the statement date, and today.
        assert_eq!(paid("2026-11-21", 50_000), (50_000, 0, 30_000));
        assert_eq!(paid("2026-12-10", 50_000), (50_000, 0, 30_000));
        // Up to the statement date it is already in what the statement asks for.
        assert_eq!(paid("2026-11-20", 20_000), (30_000, 30_000, 30_000));
        assert_eq!(paid("2026-11-20", 60_000), (0, 0, 20_000));
        // After today: not paid yet.
        assert_eq!(paid("2026-12-11", 50_000), (50_000, 50_000, 30_000));
    }

    #[test]
    fn a_payment_pays_older_debt_first() {
        // October's 40.000 paid inside November's cycle is not November's.
        let mut legs = vec![
            leg("2026-10-20", -40_000),
            leg("2026-11-03", 40_000),
            leg("2026-11-05", -50_000),
        ];
        assert_eq!(on(&legs, &[], "2026-12-03"), (50_000, 50_000, 0));
        // Only what exceeds October reaches November, and what exceeds that, December.
        legs[1].amount = clp(45_000);
        assert_eq!(on(&legs, &[], "2026-12-03"), (45_000, 45_000, 0));
        // October's last 10.000 is overdue: neither billed by November nor left to pay of it.
        legs[1].amount = clp(30_000);
        assert_eq!(on(&legs, &[], "2026-12-03"), (50_000, 50_000, 0));
        let days = CardDays::new(20, 5).unwrap();
        let c = clp(0).currency;
        let late = |legs: &[CardLeg]| overdue(days, &november(), legs, &[], "2026-12-03", c);
        assert_eq!(
            late(&legs).unwrap(),
            Some(Overdue {
                since: cyc("2026-09-21", "2026-10-20", "2026-11-05"),
                amount: clp(10_000),
            })
        );
        legs.push(leg("2026-12-01", 65_000));
        assert_eq!(on(&legs, &[], "2026-12-03"), (50_000, 0, -5_000));
        assert_eq!(late(&legs).unwrap(), None);
    }

    #[test]
    fn installments_are_paid_with_the_statement_they_are_due_in() {
        let inst: Vec<_> = ["2026-11", "2026-12", "2027-01", "2027-02"]
            .iter()
            .map(|m| DueInstallment {
                due_month: (*m).into(),
                amount: clp(10_000),
            })
            .collect();
        // The purchase itself is never a charge: it is billed through its installments.
        let mut legs = vec![CardLeg {
            installment_purchase: true,
            ..leg("2026-10-10", -40_000)
        }];
        assert_eq!(on(&legs, &inst, "2026-12-03"), (10_000, 10_000, 10_000));
        // November's installment first, then the statement's, then the open cycle's.
        legs.push(leg("2026-12-01", 15_000));
        assert_eq!(on(&legs, &inst, "2026-12-03"), (10_000, 5_000, 10_000));
        legs.push(leg("2026-12-02", 9_000));
        assert_eq!(on(&legs, &inst, "2026-12-03"), (10_000, 0, 6_000));
    }

    #[test]
    fn a_cycle_is_open_through_its_statement_date() {
        let c = clp(0).currency;
        let legs = [leg("2026-11-20", 5_000)];
        let november = |as_of| billed(&november(), &legs, &[], as_of, c).unwrap();
        assert_eq!(november("2026-11-20"), clp(-5_000));
        assert_eq!(november("2026-11-21"), clp(0));
    }

    #[test]
    fn an_installment_is_pending_until_its_due_date_passes() {
        let d = Some(CardDays::new(20, 5).unwrap());
        assert!(installment_pending("2026-12", "2026-11-25", d).unwrap());
        assert!(installment_pending("2026-11", "2026-11-05", d).unwrap());
        assert!(!installment_pending("2026-11", "2026-11-06", d).unwrap());
        assert!(!installment_pending("2026-10", "2026-11-01", d).unwrap());
        assert!(installment_pending("2026-11", "2026-11-30", None).unwrap());
    }

    #[test]
    fn the_limit_is_near_from_90_percent_and_over_past_it() {
        let l = clp(1_000_000);
        assert_eq!(limit_use(clp(899_999), l), (Some(8_999), LimitState::Ok));
        assert_eq!(limit_use(clp(900_000), l), (Some(9_000), LimitState::Near));
        assert_eq!(
            limit_use(clp(1_000_000), l),
            (Some(10_000), LimitState::Near)
        );
        assert_eq!(
            limit_use(clp(1_000_001), l),
            (Some(10_000), LimitState::Over)
        );
        assert_eq!(limit_use(clp(-5_000), l), (Some(-50), LimitState::Ok));
        assert_eq!(limit_use(clp(0), clp(0)), (None, LimitState::Ok));
        assert_eq!(limit_use(clp(1), clp(0)), (None, LimitState::Over));
    }

    #[test]
    fn a_plan_owes_n_times_the_installment_and_interest_is_the_difference() {
        let p = installment_plan(clp(600_000), 6, clp(104_500), "2026-12").unwrap();
        assert_eq!(p.total, clp(627_000));
        assert_eq!(p.interest, clp(27_000));
        let months: Vec<_> = p.schedule.iter().map(|s| s.due_month.as_str()).collect();
        assert_eq!(
            months,
            [
                "2026-12", "2027-01", "2027-02", "2027-03", "2027-04", "2027-05"
            ]
        );
        assert!(p.schedule.iter().all(|s| s.amount == clp(104_500)));
        assert_eq!(p.schedule[5].number, 6);
    }

    #[test]
    fn a_plan_refuses_bad_counts_amounts_below_the_price_and_overflow() {
        let ok = |n, cuota| installment_plan(clp(100), n, clp(cuota), "2026-12");
        assert_eq!(ok(0, 100), Err(CardError::InstallmentsOutOfRange(0)));
        assert_eq!(ok(73, 100), Err(CardError::InstallmentsOutOfRange(73)));
        assert_eq!(ok(3, 33), Err(CardError::BelowPrice));
        assert_eq!(ok(3, 0), Err(CardError::NotPositive));
        assert_eq!(ok(2, i64::MAX), Err(CardError::Overflow));
        assert!(matches!(
            installment_plan(clp(100), 1, clp(100), "2026-13"),
            Err(CardError::InvalidMonth(_))
        ));
        assert_eq!(ok(1, 100).unwrap().interest, clp(0));
    }

    proptest! {
        #[test]
        fn the_schedule_sums_to_the_total_and_interest_is_never_negative(
            price in 1i64..10_000_000_000, n in 1u8..=72, extra in 0i64..1_000_000,
        ) {
            let cuota = (price + i64::from(n) - 1) / i64::from(n) + extra;
            let p = installment_plan(clp(price), n, clp(cuota), "2026-01").unwrap();
            let sum: i64 = p.schedule.iter().map(|s| s.amount.minor).sum();
            prop_assert_eq!(sum, p.total.minor);
            prop_assert_eq!(p.schedule.len(), usize::from(n));
            prop_assert!(p.interest.minor >= 0);
            // The entry balances: card −total = price + interest.
            prop_assert_eq!(price + p.interest.minor, p.total.minor);
        }

        /// Checked against paying charge by charge, oldest statement first (DEC-132): every
        /// closed statement's billed and left to pay (DEC-133), and the open cycle's billed, so
        /// no payment is counted twice and none is lost.
        #[test]
        fn payments_pay_the_oldest_statement_first_and_only_once(
            sd in 1u8..=31, dd in 1u8..=31,
            charges in prop::collection::vec((1u32..=12, 1u32..=28, 1i64..100_000), 0..12),
            payments in prop::collection::vec((1u32..=12, 1u32..=28, 1i64..200_000), 0..12),
            cuotas in prop::collection::vec((1u32..=12, 1i64..50_000), 0..6),
            (m, day) in (1u32..=12, 1u32..=28),
        ) {
            let c = clp(0).currency;
            let days = CardDays::new(sd, dd).unwrap();
            let date = |m: u32, d: u32| format!("2026-{m:02}-{d:02}");
            let today = date(m, day);
            let legs: Vec<CardLeg> = charges
                .iter()
                .map(|&(m, d, a)| leg(&date(m, d), -a))
                .chain(payments.iter().map(|&(m, d, a)| leg(&date(m, d), a)))
                .filter(|l| l.date <= today)
                .collect();
            let inst: Vec<DueInstallment> = cuotas
                .iter()
                .map(|&(m, a)| DueInstallment { due_month: format!("2026-{m:02}"), amount: clp(a) })
                .collect();
            // Every cycle from before the first charge to the open one, oldest first.
            let mut cycles = vec![days.open_cycle(&today).unwrap()];
            while cycles[cycles.len() - 1].due.as_str() >= "2025-12" {
                let to = cycles[cycles.len() - 1].to.clone();
                cycles.push(days.closed_cycle(&to).unwrap());
            }
            cycles.reverse();
            let charged = |y: &Cycle| -> i64 {
                legs.iter()
                    .filter(|l| l.amount.minor < 0 && l.date >= y.from && l.date <= y.to)
                    .map(|l| -l.amount.minor)
                    .chain(inst.iter().filter(|i| i.due_month == y.due[..7]).map(|i| i.amount.minor))
                    .sum()
            };
            // What the payments up to a date leave of each cycle, and what is left of them.
            let settle = |until: &str| -> (Vec<i64>, i64) {
                let mut purse: i64 = legs
                    .iter()
                    .filter(|l| l.amount.minor > 0 && l.date.as_str() <= until)
                    .map(|l| l.amount.minor)
                    .sum();
                let unpaid = cycles
                    .iter()
                    .map(|y| {
                        let owed = charged(y);
                        let pays = owed.min(purse);
                        purse -= pays;
                        owed - pays
                    })
                    .collect();
                (unpaid, purse)
            };
            let (unpaid, credit) = settle(&today);
            let last = cycles.len() - 1;
            for (k, y) in cycles.iter().enumerate() {
                let left = left_to_pay(y, &legs, &inst, &today, c).unwrap().minor;
                prop_assert_eq!(left, unpaid[k]);
                // The older statements' unpaid debt, since the oldest of them still unpaid.
                let late = overdue(days, y, &legs, &inst, &today, c).unwrap();
                let since = unpaid[..k].iter().position(|&u| u > 0).map(|i| cycles[i].clone());
                prop_assert_eq!(late.as_ref().map(|o| o.since.clone()), since);
                let late = late.map_or(0, |o| o.amount.minor);
                prop_assert_eq!(late, unpaid[..k].iter().sum::<i64>());
                let expected = if k == last { unpaid[k] - credit } else { settle(&y.to).0[k] };
                prop_assert_eq!(billed(y, &legs, &inst, &today, c).unwrap().minor, expected);
            }
        }

        #[test]
        fn cycles_tile_the_calendar(
            sd in 1u8..=31, dd in 1u8..=31, y in 2000u32..2100, m in 1u32..=12, day in 1u32..=28,
        ) {
            let d = CardDays::new(sd, dd).unwrap();
            let date = format!("{y:04}-{m:02}-{day:02}");
            let open = d.open_cycle(&date).unwrap();
            let closed = d.closed_cycle(&date).unwrap();
            prop_assert!(open.from <= date && date <= open.to && open.to <= open.due);
            prop_assert!(closed.to < date);
            prop_assert_eq!(Day::parse(&closed.to).unwrap().next_day().to_string(), open.from.clone());
            // The statement date is the day clamped to the month's end.
            let to = Day::parse(&open.to).unwrap();
            prop_assert_eq!(to.day, u32::from(sd).min(days_in_month(to.year, to.month).unwrap()));
        }
    }
}
