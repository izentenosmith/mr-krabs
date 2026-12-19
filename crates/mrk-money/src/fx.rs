//! Exchange rates and conversion (DEC-100 Q3, DEC-104 Q10, ADR-0003).
//!
//! * A rate means **1 base = rate quote**, an exact [`Decimal`] strictly greater than zero,
//!   between two different currencies.
//! * [`convert`] rounds exactly once, to the target currency's minor units: it forms the exact
//!   fraction from the rate's integer mantissa and scale in checked `i128`, so no intermediate
//!   step rounds (`Decimal`'s own `*` and `/` round at 28 significant digits).

use rust_decimal::Decimal;

use crate::{Currency, Money, MoneyError};

/// How [`convert`] rounds to the target's minor units. Only half-to-even exists in M4: the
/// parameter is the configurability the design deferred (FR-CU-03).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RoundingMode {
    /// Round to nearest; an exact half goes to the even neighbour (banker's rounding).
    HalfEven,
}

/// An exchange rate: 1 `base` = `value` `quote`. Valid by construction: `value > 0` and
/// `base ≠ quote`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FxRate {
    base: Currency,
    quote: Currency,
    value: Decimal,
}

impl FxRate {
    /// Builds a rate, refusing a value ≤ 0 (`InvalidRate`) and base = quote (`SameCurrencyPair`).
    pub fn new(base: Currency, quote: Currency, value: Decimal) -> Result<Self, MoneyError> {
        if base.code == quote.code {
            return Err(MoneyError::SameCurrencyPair(base.code));
        }
        if value <= Decimal::ZERO {
            return Err(MoneyError::InvalidRate(value.to_string()));
        }
        Ok(Self { base, quote, value })
    }

    /// A rate typed in es-CL (`"950,12"`, `"38.123,4567"`); see [`parse_rate_es_cl`].
    pub fn parse_es_cl(base: Currency, quote: Currency, text: &str) -> Result<Self, MoneyError> {
        Self::new(base, quote, parse_rate_es_cl(text)?)
    }

    /// A rate read back from its stored form (`fx_rate.rate`); see [`parse_rate_stored`].
    pub fn from_stored(base: Currency, quote: Currency, text: &str) -> Result<Self, MoneyError> {
        Self::new(base, quote, parse_rate_stored(text)?)
    }

    pub fn base(&self) -> Currency {
        self.base
    }

    pub fn quote(&self) -> Currency {
        self.quote
    }

    pub fn value(&self) -> Decimal {
        self.value
    }

    /// The stored form of the value; [`FxRate::from_stored`] reads it back unchanged.
    pub fn to_stored(&self) -> String {
        format_rate_stored(self.value)
    }
}

/// Parses a rate written in Chilean format: `.` groups thousands (first group 1–3 digits,
/// then groups of exactly 3, or one ungrouped run), `,` starts the decimals. Surrounding
/// whitespace is ignored. The scale typed is kept (`"950,10"` has two decimals). No sign,
/// no currency marker. A value that is unparsable, too precise for [`Decimal`] or ≤ 0 is
/// `InvalidRate`.
pub fn parse_rate_es_cl(text: &str) -> Result<Decimal, MoneyError> {
    let invalid = || MoneyError::InvalidRate(text.to_owned());
    let s = text.trim();
    let (int_part, frac_part) = match s.split_once(',') {
        Some((i, f)) => (i, Some(f)),
        None => (s, None),
    };
    let groups: Vec<&str> = int_part.split('.').collect();
    let grouping_ok = groups.iter().enumerate().all(|(i, g)| {
        let len_ok = if i == 0 {
            groups.len() == 1 || (1..=3).contains(&g.len())
        } else {
            g.len() == 3
        };
        len_ok && is_digits(g)
    });
    if !grouping_ok || frac_part.is_some_and(|f| !is_digits(f)) {
        return Err(invalid());
    }
    let mut canonical = groups.concat();
    if let Some(f) = frac_part {
        canonical.push('.');
        canonical.push_str(f);
    }
    positive(
        Decimal::from_str_exact(&canonical).map_err(|_| invalid())?,
        text,
    )
}

/// Parses the stored form of a rate: `0` or digits without a leading zero, then optionally
/// `.` and at least one digit (`"950.12"`, `"0.0012"`, `"1000"`). Nothing else — no sign,
/// exponent, whitespace or es-CL separators — so the column holds one canonical spelling.
pub fn parse_rate_stored(text: &str) -> Result<Decimal, MoneyError> {
    let invalid = || MoneyError::InvalidRate(text.to_owned());
    let (int_part, frac_part) = match text.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (text, None),
    };
    let int_ok = is_digits(int_part) && (int_part == "0" || !int_part.starts_with('0'));
    if !int_ok || frac_part.is_some_and(|f| !is_digits(f)) {
        return Err(invalid());
    }
    positive(Decimal::from_str_exact(text).map_err(|_| invalid())?, text)
}

/// The stored form of a rate value, keeping its scale (`950.10` stays `"950.10"`).
/// For a positive value it is exactly what [`parse_rate_stored`] accepts and reads back.
pub fn format_rate_stored(value: Decimal) -> String {
    value.to_string()
}

/// The es-CL text of a rate value, keeping its scale: `.` groups thousands, `,` starts the
/// decimals (`38123.4567` → `"38.123,4567"`, `950.10` → `"950,10"`). For a positive value it is
/// exactly what [`parse_rate_es_cl`] reads back, so a listed rate can be saved unchanged.
pub fn format_rate_es_cl(value: Decimal) -> String {
    let plain = value.to_string();
    let (int_part, frac_part) = match plain.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (plain.as_str(), None),
    };
    let (sign, digits) = match int_part.strip_prefix('-') {
        Some(d) => ("-", d),
        None => ("", int_part),
    };
    let mut out = String::from(sign);
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push('.');
        }
        out.push(c);
    }
    if let Some(f) = frac_part {
        out.push(',');
        out.push_str(f);
    }
    out
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn positive(value: Decimal, text: &str) -> Result<Decimal, MoneyError> {
    if value > Decimal::ZERO {
        Ok(value)
    } else {
        Err(MoneyError::InvalidRate(text.to_owned()))
    }
}

/// Converts `money` into `to` with `rate`, rounding once with `mode`.
///
/// * `money` already in `to`: returned unchanged, whatever the rate.
/// * base → quote multiplies by the rate; quote → base (the inverse pair) divides by it.
/// * Any other pair is `CurrencyMismatch`; a result (or exact intermediate) outside the
///   integer range is `Overflow`, never a panic.
pub fn convert(
    money: Money,
    rate: &FxRate,
    to: Currency,
    mode: RoundingMode,
) -> Result<Money, MoneyError> {
    if money.currency == to.code {
        return Ok(money);
    }
    let mantissa = rate.value.mantissa(); // > 0: FxRate::new refuses ≤ 0
    let scale = pow10(rate.value.scale())?;
    let amount = i128::from(money.minor);
    // amount is in `from` minor units; the result is in `to` minor units:
    //   result = amount / 10^from_u × rate × 10^to_u, with rate = mantissa / 10^scale.
    let (numerator, denominator) = if money.currency == rate.base.code && to.code == rate.quote.code
    {
        let n = checked_mul(amount, mantissa)?;
        let n = checked_mul(n, pow10(u32::from(rate.quote.minor_units))?)?;
        let d = checked_mul(scale, pow10(u32::from(rate.base.minor_units))?)?;
        (n, d)
    } else if money.currency == rate.quote.code && to.code == rate.base.code {
        let n = checked_mul(amount, scale)?;
        let n = checked_mul(n, pow10(u32::from(rate.base.minor_units))?)?;
        let d = checked_mul(mantissa, pow10(u32::from(rate.quote.minor_units))?)?;
        (n, d)
    } else {
        return Err(MoneyError::CurrencyMismatch {
            left: money.currency,
            right: to.code,
        });
    };
    let minor = match mode {
        RoundingMode::HalfEven => div_half_even(numerator, denominator),
    };
    let minor = i64::try_from(minor).map_err(|_| MoneyError::Overflow)?;
    Ok(Money::new(minor, to.code))
}

fn pow10(exp: u32) -> Result<i128, MoneyError> {
    10i128.checked_pow(exp).ok_or(MoneyError::Overflow)
}

fn checked_mul(a: i128, b: i128) -> Result<i128, MoneyError> {
    a.checked_mul(b).ok_or(MoneyError::Overflow)
}

/// `n / d` rounded half-to-even, for `d > 0`. Never overflows: `|q| ≤ |n|`, and the
/// rounding step adds at most one to a quotient that is below `i128::MAX` whenever `d > 1`.
fn div_half_even(n: i128, d: i128) -> i128 {
    let q = n / d; // truncates toward zero
    let r = (n % d).abs();
    // Compare r with d − r rather than 2r with d, which could overflow.
    let away = match r.cmp(&(d - r)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Equal => q % 2 != 0,
        std::cmp::Ordering::Less => false,
    };
    if away { q + n.signum() } else { q }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn div_half_even_table() {
        for (n, d, want) in [
            (5, 10, 0),
            (15, 10, 2),
            (25, 10, 2),
            (-5, 10, 0),
            (-15, 10, -2),
            (-25, 10, -2),
            (14, 10, 1),
            (16, 10, 2),
            (-16, 10, -2),
            (7, 1, 7),
            (0, 3, 0),
            (1, 3, 0),
            (2, 3, 1),
            (i128::MAX, 1, i128::MAX),
            (i128::MIN, 1, i128::MIN),
            (i128::MAX, i128::MAX, 1),
            (i128::MIN, i128::MAX, -1),
        ] {
            assert_eq!(div_half_even(n, d), want, "{n} / {d}");
        }
    }

    #[test]
    fn format_rate_es_cl_table() {
        for (stored, want) in [
            ("950.12", "950,12"),
            ("950.10", "950,10"),
            ("38123.4567", "38.123,4567"),
            ("1000", "1.000"),
            ("1234567.5", "1.234.567,5"),
            ("0.0012", "0,0012"),
            ("100", "100"),
        ] {
            let v = parse_rate_stored(stored).unwrap();
            assert_eq!(format_rate_es_cl(v), want, "{stored}");
            assert_eq!(
                parse_rate_es_cl(want).unwrap().to_string(),
                stored,
                "{want}"
            );
        }
    }

    #[test]
    fn pow10_overflows_to_an_error() {
        assert_eq!(pow10(38), Ok(10i128.pow(38)));
        assert_eq!(pow10(39), Err(MoneyError::Overflow));
    }

    #[test]
    fn exotic_minor_units_overflow_instead_of_panicking() {
        let wide = Currency {
            minor_units: u8::MAX,
            ..Currency::USD
        };
        let r = FxRate::new(wide, Currency::CLP, Decimal::ONE).unwrap();
        let m = Money::new(1, Currency::CLP.code);
        assert_eq!(
            convert(m, &r, wide, RoundingMode::HalfEven),
            Err(MoneyError::Overflow)
        );
    }
}
