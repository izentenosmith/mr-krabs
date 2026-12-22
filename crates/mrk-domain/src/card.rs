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

    /// The cycle closing on statement date `to`.
    fn cycle_ending(self, to: Day) -> Cycle {
        let due_here = Day::clamped(to.year, to.month, self.due_day);
        let due = if due_here > to {
            due_here
        } else {
            let (y, m) = to.next_month();
            Day::clamped(y, m, self.due_day)
        };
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

    /// The month the first installment of a purchase made on `date` is due: the due date's
    /// month of the cycle the purchase falls in.
    pub fn first_due_month(self, date: &str) -> Result<String, CardError> {
        let cycle = self.open_cycle(date)?;
        Ok(Day::parse(&cycle.due)?.month_key())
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

/// What a cycle bills (DEC-102 Q4): its non-installment card legs (charges less payments)
/// plus the installments due in its due date's month. Positive = owed.
pub fn billed(
    cycle: &Cycle,
    legs: &[CardLeg],
    installments: &[DueInstallment],
    currency: CurrencyCode,
) -> Result<Money, CardError> {
    let due_month = &cycle.due[..7];
    let mut total = Money::zero(currency);
    for l in legs.iter().filter(|l| {
        !l.installment_purchase && l.date.as_str() >= cycle.from.as_str() && l.date <= cycle.to
    }) {
        total = total.checked_sub(l.amount)?;
    }
    for i in installments.iter().filter(|i| i.due_month == due_month) {
        total = total.checked_add(i.amount)?;
    }
    Ok(total)
}

/// What is left to pay of a closed statement on `today` (DEC-126 item 1): its `billed`
/// amount less the payments to the card (positive legs, refunds included) dated after its
/// statement date (`cycle.to`) up to `today`, floored at 0. A payment on or before the
/// statement date is already inside `billed` (DEC-116); for a cycle not yet closed on `today`
/// nothing is after its statement date, so it is `billed`.
pub fn left_to_pay(
    billed: Money,
    cycle: &Cycle,
    legs: &[CardLeg],
    today: &str,
) -> Result<Money, CardError> {
    let mut left = billed;
    for l in legs.iter().filter(|l| {
        l.amount.minor > 0 && l.date.as_str() > cycle.to.as_str() && l.date.as_str() <= today
    }) {
        left = left.checked_sub(l.amount)?;
    }
    Ok(if left.minor > 0 {
        left
    } else {
        Money::zero(billed.currency)
    })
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
        schedule.push(ScheduledInstallment {
            number,
            due_month: month.to_string(),
            amount,
        });
        month = month
            .checked_next()
            .ok_or_else(|| CardError::InvalidMonth(first_due_month.into()))?;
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
        assert_eq!(billed(&cycle, &legs, &inst, c).unwrap(), clp(22_000));
        assert_eq!(used(&legs, "2026-11-20", c).unwrap(), clp(72_000));
        assert_eq!(used(&legs, "2026-12-31", c).unwrap(), clp(171_000));
    }

    #[test]
    fn left_to_pay_subtracts_the_payments_after_the_statement_date_up_to_today() {
        let cycle = cyc("2026-10-21", "2026-11-20", "2026-12-05");
        let leg = |date: &str, minor| CardLeg {
            date: date.into(),
            amount: clp(minor),
            installment_purchase: false,
        };
        let left = |legs: &[CardLeg], today| left_to_pay(clp(50_000), &cycle, legs, today).unwrap();
        // Before or on the statement date: already inside billed (DEC-116).
        assert_eq!(
            left(&[leg("2026-11-10", 50_000)], "2026-12-03"),
            clp(50_000)
        );
        assert_eq!(
            left(&[leg("2026-11-20", 50_000)], "2026-12-03"),
            clp(50_000)
        );
        // After it, up to today.
        assert_eq!(left(&[leg("2026-11-21", 50_000)], "2026-12-03"), clp(0));
        assert_eq!(left(&[leg("2026-12-03", 50_000)], "2026-12-03"), clp(0));
        // Partial.
        assert_eq!(
            left(&[leg("2026-12-02", 20_000)], "2026-12-03"),
            clp(30_000)
        );
        assert_eq!(
            left(
                &[leg("2026-11-25", 20_000), leg("2026-12-01", 5_000)],
                "2026-12-03"
            ),
            clp(25_000)
        );
        // Over-payment floors at 0.
        assert_eq!(left(&[leg("2026-12-02", 80_000)], "2026-12-03"), clp(0));
        // After today: not paid yet.
        assert_eq!(
            left(&[leg("2026-12-04", 50_000)], "2026-12-03"),
            clp(50_000)
        );
        // A charge after the statement date belongs to the next cycle.
        assert_eq!(
            left(&[leg("2026-12-01", -70_000)], "2026-12-03"),
            clp(50_000)
        );
        // A cycle not closed on today: nothing is after its statement date.
        let open = cyc("2026-11-21", "2026-12-20", "2027-01-05");
        assert_eq!(
            left_to_pay(clp(9_000), &open, &[leg("2026-12-10", 4_000)], "2026-12-15").unwrap(),
            clp(9_000)
        );
        // Billed at or below 0 is nothing to pay.
        assert_eq!(
            left_to_pay(clp(-3_000), &cycle, &[], "2026-12-03").unwrap(),
            clp(0)
        );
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

        #[test]
        fn cycles_tile_the_calendar(
            sd in 1u8..=31, dd in 1u8..=31, y in 2000u32..2100, m in 1u32..=12, day in 1u32..=28,
        ) {
            let d = CardDays::new(sd, dd).unwrap();
            let date = format!("{y:04}-{m:02}-{day:02}");
            let open = d.open_cycle(&date).unwrap();
            let closed = d.closed_cycle(&date).unwrap();
            prop_assert!(open.from <= date && date <= open.to && open.to < open.due);
            prop_assert!(closed.to < date);
            prop_assert_eq!(Day::parse(&closed.to).unwrap().next_day().to_string(), open.from.clone());
            // The statement date is the day clamped to the month's end.
            let to = Day::parse(&open.to).unwrap();
            prop_assert_eq!(to.day, u32::from(sd).min(days_in_month(to.year, to.month).unwrap()));
        }
    }
}
