//! What one cell means: a date, an amount or a cuota.

use mrk_domain::recurring::Date;
use mrk_money::{Currency, Decimal, Money, parse_es_cl};
use rust_decimal::RoundingStrategy;

use super::DateFormat;
use super::grid::Cell;

/// What a spreadsheet shows of a number; the rest is noise of its calculations (DEC-516).
const SIGNIFICANT_DIGITS: u32 = 15;

pub(super) fn date(cell: &Cell, format: DateFormat) -> Option<Date> {
    match cell {
        Cell::Date(date) => Some(*date),
        Cell::Text(text) => text_date(text, format),
        Cell::Number(_) | Cell::NoResult => None,
    }
}

/// No cell with a date is longer, and one long text may be in many cells.
const LONGEST_DATE: usize = 100;

/// With `/`, `-` or `.` between its parts; a time after it is ignored, and another date makes it
/// a period, not a date (DEC-545). Two digits of a year are of this century.
pub(super) fn text_date(text: &str, format: DateFormat) -> Option<Date> {
    let (day, rest) = first_day(text)?;
    let mut others = rest.split(char::is_whitespace);
    day_of(day, format).filter(|_| !others.any(is_like_day))
}

/// Whether it begins with a date, though another may follow.
pub(super) fn begins_with_date(text: &str, format: DateFormat) -> bool {
    first_day(text).is_some_and(|(day, _)| day_of(day, format).is_some())
}

/// The text up to its first space or `T`, and what follows.
fn first_day(text: &str) -> Option<(&str, &str)> {
    let text = text.trim();
    let end = || text.find([' ', '\u{A0}', 'T']).unwrap_or(text.len());
    (text.len() <= LONGEST_DATE).then(|| text.split_at(end()))
}

/// `31/12`, `31-12-2026` or `31.12.2026`, whatever is around it; `10.30` is a time.
fn is_like_day(text: &str) -> bool {
    let text = text.trim_matches(|c: char| !c.is_ascii_digit());
    let is_number = |text: &str| !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit());
    let mut parts = text.split(['/', '-']);
    let is_pair = parts.next().is_some_and(is_number) && parts.next().is_some_and(is_number);
    let has_year = |(days, year): (&str, &str)| year.len() == 4 && days.split('.').all(is_number);
    is_pair || text.rsplit_once('.').is_some_and(has_year)
}

fn day_of(day: &str, format: DateFormat) -> Option<Date> {
    let mut parts = day.split(['/', '-', '.']);
    let [a, b, c] = [parts.next()?, parts.next()?, parts.next()?];
    if parts.next().is_some() {
        return None;
    }
    let (year, month, day) = match format {
        DateFormat::DayMonthYear => (c, b, a),
        DateFormat::MonthDayYear => (c, a, b),
        DateFormat::YearMonthDay => (a, b, c),
    };
    let number = |text: &str, lengths: &[usize]| {
        let is_number = lengths.contains(&text.len()) && text.bytes().all(|b| b.is_ascii_digit());
        is_number.then(|| text.parse::<u32>().ok()).flatten()
    };
    let century = if year.len() == 2 { 2_000 } else { 0 };
    let year = number(year, &[2, 4])? + century;
    Date::new(year.into(), number(month, &[1, 2])?, number(day, &[1, 2])?)
}

/// A number cell is rounded to the currency; an amount in words of digits never is.
pub(super) fn amount(cell: &Cell, decimal: char, currency: Currency) -> Option<Money> {
    let minor = match cell {
        Cell::Number(digits) => rounded(digits, currency)?,
        Cell::Text(text) => text_amount(text, decimal, currency)?,
        Cell::Date(_) | Cell::NoResult => return None,
    };
    Some(Money::new(minor, currency.code))
}

/// Whether an amount lost decimals that its currency doesn't have.
pub(super) fn is_rounded(cell: &Cell, currency: Currency) -> bool {
    let Cell::Number(digits) = cell else {
        return false;
    };
    let decimals = u32::from(currency.minor_units);
    shown(digits).is_some_and(|number| number.normalize().scale() > decimals)
}

fn shown(digits: &str) -> Option<Decimal> {
    let half_away = RoundingStrategy::MidpointAwayFromZero;
    let number = digits.parse::<Decimal>().ok()?;
    number.round_sf_with_strategy(SIGNIFICANT_DIGITS, half_away)
}

fn rounded(digits: &str, currency: Currency) -> Option<i64> {
    let half_away = RoundingStrategy::MidpointAwayFromZero;
    let shown = shown(digits)?;
    let decimals = u32::from(currency.minor_units);
    let mut rounded = shown.round_dp_with_strategy(decimals, half_away);
    rounded.rescale(decimals);
    i64::try_from(rounded.mantissa()).ok()
}

/// Its sign may come before or after the mark of its currency, or after its digits; one with two
/// signs is no amount.
fn text_amount(text: &str, decimal: char, currency: Currency) -> Option<i64> {
    if text.trim().contains(['\n', '\r']) {
        return None;
    }
    let text = text.replace('\u{2212}', "-");
    let is_digit = |c: char| c.is_ascii_digit();
    let (start, end) = (text.find(is_digit)?, text.rfind(is_digit)? + 1);
    let is_sign = |c: char| "+-()".contains(c);
    if !are_grouped(&text[start..end]) {
        return None;
    }
    let around = [&text[..start], &text[end..]];
    let signs: String = around.concat().chars().filter(|c| is_sign(*c)).collect();
    let is_negative = match signs.as_str() {
        "" | "+" => false,
        "-" | "()" => true,
        _ => return None,
    };
    let [before, after] = around.map(|part| part.replace(is_sign, ""));
    // In an account in dollars, `$` is theirs.
    let before = match before.trim() {
        "$" if currency == Currency::USD => "",
        mark => mark,
    };
    let mut digits = text[start..end].to_owned();
    if decimal == '.' {
        let swap = |c| match c {
            '.' => ',',
            ',' => '.',
            other => other,
        };
        digits = digits.chars().map(swap).collect();
    }
    // Pesos with `,00`: nothing is lost without it.
    let digits = match digits.strip_suffix(",00") {
        Some(whole) if currency.minor_units == 0 => whole,
        _ => &digits,
    };
    let minor = parse_es_cl(&format!("{before}{digits}{after}"), currency).ok()?;
    if is_negative {
        minor.checked_neg()
    } else {
        Some(minor)
    }
}

/// Digits and their marks, with spaces only between thousands.
pub(super) fn are_grouped(digits: &str) -> bool {
    let is_mark = |c: char| matches!(c, '.' | ',');
    let is_group = |group: &str| {
        let letters = group.chars();
        letters.take(3).filter(char::is_ascii_digit).count() == 3
            && group.chars().nth(3).is_none_or(is_mark)
    };
    digits.split(char::is_whitespace).skip(1).all(is_group)
}

/// What some files write for nothing: a minus or a longer dash, alone.
pub(super) fn is_dash(cell: &Cell) -> bool {
    let text = cell.text();
    !text.is_empty()
        && text
            .chars()
            .all(|c| "-\u{2013}\u{2014}\u{2212}".contains(c))
}

/// `3/12`, `03/12`, `Cuota 3/12` or `3 de 12`: which one, and of how many.
pub fn installment(text: &str) -> Option<(u8, u8)> {
    let text = text.trim().to_lowercase();
    let text = text.strip_prefix("cuotas").unwrap_or(&text);
    let text = text.strip_prefix("cuota").unwrap_or(text);
    let (number, of) = text.split_once('/').or_else(|| text.split_once(" de "))?;
    let count = |text: &str| text.trim().parse::<u8>().ok();
    let (number, of) = (count(number)?, count(of)?);
    (1..=of).contains(&number).then_some((number, of))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_in_each_order_and_with_each_mark() {
        use DateFormat::*;
        let wanted = Date::new(2026, 12, 3);
        for (text, format) in [
            ("03/12/2026", DayMonthYear),
            ("3-12-26", DayMonthYear),
            (" 03.12.2026 10:15 ", DayMonthYear),
            ("12/03/2026", MonthDayYear),
            ("2026-12-03T10:15:00", YearMonthDay),
        ] {
            assert_eq!(text_date(text, format), wanted, "{text}");
        }
        for text in [
            "",
            "2026-12-03",
            "31/02/2026",
            "3/12",
            "3/12/2026/1",
            "+3/12/2026",
            "a/b/c",
        ] {
            assert_eq!(text_date(text, DayMonthYear), None, "{text}");
        }
    }

    #[test]
    fn a_number_too_large_or_too_small_is_not_an_amount_or_is_zero() {
        let pesos = |digits: &str| rounded(digits, Currency::CLP);
        assert_eq!(pesos(&format!("1{}", "0".repeat(300))), None);
        assert_eq!(pesos("9223372036854775808000"), None);
        assert_eq!(pesos("inf"), None);
        assert_eq!(pesos("NaN"), None);
        assert_eq!(pesos(&format!("0.{}1", "0".repeat(300))), Some(0));
    }

    #[test]
    fn a_text_amount_keeps_its_sign() {
        let dollars = |text: &str| text_amount(text, '.', Currency::USD);
        assert_eq!(dollars("-1,234.56"), Some(-123_456));
        assert_eq!(dollars("\u{2212}US$ 0.05"), Some(-5));
        assert_eq!(dollars("+7"), Some(700));
        assert_eq!(dollars("1.234,56"), None);
    }
}
