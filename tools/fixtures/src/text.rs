//! How amounts, dates and cuotas are written.

use jiff::civil::Date;

use crate::{DateStyle, Installment, InstallmentStyle};

/// `-123456` with 2 decimals, `.` and `,` is `-1.234,56`.
pub(crate) fn amount(minor: i64, decimals: u8, decimal: char, thousands: Option<char>) -> String {
    let decimals = usize::from(decimals);
    let digits = format!("{:0>width$}", minor.unsigned_abs(), width = decimals + 1);
    let (whole, cents) = digits.split_at(digits.len() - decimals);
    let mut text = String::new();
    if minor < 0 {
        text.push('-');
    }
    for (index, digit) in whole.chars().enumerate() {
        if let Some(mark) = thousands
            && index > 0
            && (whole.len() - index).is_multiple_of(3)
        {
            text.push(mark);
        }
        text.push(digit);
    }
    if !cents.is_empty() {
        text.push(decimal);
        text.push_str(cents);
    }
    text
}

pub(crate) fn date(date: Date, style: DateStyle) -> String {
    let (year, month, day) = (date.year(), date.month(), date.day());
    match style {
        DateStyle::DayMonthYear => format!("{day:02}/{month:02}/{year}"),
        DateStyle::MonthDayYear => format!("{month:02}/{day:02}/{year}"),
        DateStyle::YearMonthDay => format!("{year}-{month:02}-{day:02}"),
    }
}

pub(crate) fn installment(value: Installment, style: InstallmentStyle) -> String {
    let Installment { number, of } = value;
    match style {
        InstallmentStyle::Short => format!("{number:02}/{of:02}"),
        InstallmentStyle::Long => format!("Cuota {number} de {of}"),
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::amount;

    #[test]
    fn writes_amounts_with_their_marks() {
        assert_eq!(amount(0, 0, ',', Some('.')), "0");
        assert_eq!(amount(-999, 0, ',', Some('.')), "-999");
        assert_eq!(amount(1_234_567, 0, ',', Some('.')), "1.234.567");
        assert_eq!(amount(-5, 2, ',', None), "-0,05");
        assert_eq!(amount(123_456, 2, '.', Some(',')), "1,234.56");
        assert_eq!(amount(i64::MIN, 0, ',', None), "-9223372036854775808");
    }

    proptest! {
        #[test]
        fn an_amount_without_its_marks_is_its_digits(minor in any::<i64>(), decimals in 0u8..=4) {
            let text = amount(minor, decimals, ',', Some('.'));
            let digits: String = text.chars().filter(|c| !matches!(c, '.' | ',')).collect();
            prop_assert_eq!(digits.parse::<i64>().unwrap(), minor);
        }
    }
}
