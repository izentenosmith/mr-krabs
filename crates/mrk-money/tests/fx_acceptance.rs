//! Acceptance tests for X0 (`.workflow/brief.md`): FX rates and conversion, through the
//! public API of `mrk-money` only. All amounts and rates are synthetic.

use mrk_money::{
    Currency, Decimal, FxRate, Money, MoneyError, RoundingMode, convert, format_rate_stored,
    parse_rate_es_cl, parse_rate_stored,
};
use proptest::prelude::*;

const CLP: Currency = Currency::CLP;
const USD: Currency = Currency::USD;
const EUR: Currency = Currency::EUR;
const CLF: Currency = Currency::CLF;
const HE: RoundingMode = RoundingMode::HalfEven;

fn money(minor: i64, c: Currency) -> Money {
    Money::new(minor, c.code)
}

fn rate(base: Currency, quote: Currency, es_cl: &str) -> FxRate {
    FxRate::parse_es_cl(base, quote, es_cl).unwrap()
}

fn dec(s: &str) -> Decimal {
    parse_rate_stored(s).unwrap()
}

// AC1 — tracer bullet.
#[test]
fn ac1_usd_to_clp_with_a_typed_rate() {
    let usd_clp = rate(USD, CLP, "950,12");
    // 12,34 × 950,12 = 11.724,4808 → $11.724
    assert_eq!(
        convert(money(1_234, USD), &usd_clp, CLP, HE),
        Ok(money(11_724, CLP))
    );
}

// AC2 — same currency is exact, whatever the rate.
proptest! {
    #[test]
    fn ac2_same_currency_is_identity(minor in any::<i64>()) {
        let usd_clp = rate(USD, CLP, "950,12");
        prop_assert_eq!(convert(money(minor, CLP), &usd_clp, CLP, HE), Ok(money(minor, CLP)));
        prop_assert_eq!(convert(money(minor, USD), &usd_clp, USD, HE), Ok(money(minor, USD)));
    }
}

// AC3 — half-even at exact halves, both signs.
#[test]
fn ac3_half_even_at_exact_halves() {
    let one = rate(USD, CLP, "1");
    for (cents, pesos) in [
        (50, 0),
        (150, 2),
        (250, 2),
        (350, 4),
        (-50, 0),
        (-150, -2),
        (-250, -2),
        (-350, -4),
        (149, 1),
        (151, 2),
        (-151, -2),
    ] {
        assert_eq!(
            convert(money(cents, USD), &one, CLP, HE),
            Ok(money(pesos, CLP)),
            "US$ {cents} cents"
        );
    }
}

proptest! {
    /// The result is a nearest integer to the exact quotient; on a tie, the even one.
    #[test]
    fn ac3_result_is_nearest_with_ties_to_even(
        cents in -1_000_000_000_000i64..1_000_000_000_000,
        mantissa in 1i64..100_000_000,
        scale in 0u32..=6,
    ) {
        let value = Decimal::new(mantissa, scale);
        let r = FxRate::new(USD, CLP, value).unwrap();
        let got = convert(money(cents, USD), &r, CLP, HE).unwrap().minor;
        // Exact result = cents × mantissa / (10^scale × 100) = n / d.
        let n = i128::from(cents) * i128::from(mantissa);
        let d = 10i128.pow(scale) * 100;
        let twice_err = (2 * (n - i128::from(got) * d)).abs();
        prop_assert!(twice_err <= d, "not nearest: {got} for {n}/{d}");
        if twice_err == d {
            prop_assert_eq!(got % 2, 0, "tie not to even: {} for {}/{}", got, n, d);
        }
    }
}

proptest! {
    /// Ledger F1: the same rule for the inverse pair (quote → base divides by the rate).
    #[test]
    fn ac3_inverse_result_is_nearest_with_ties_to_even(
        pesos in -1_000_000_000_000i64..1_000_000_000_000,
        mantissa in 1i64..100_000_000,
        scale in 0u32..=6,
    ) {
        let r = FxRate::new(USD, CLP, Decimal::new(mantissa, scale)).unwrap();
        let got = convert(money(pesos, CLP), &r, USD, HE).unwrap().minor;
        // Exact result in cents = pesos × 10^scale × 100 / mantissa = n / d.
        let n = i128::from(pesos) * 10i128.pow(scale) * 100;
        let d = i128::from(mantissa);
        let twice_err = (2 * (n - i128::from(got) * d)).abs();
        prop_assert!(twice_err <= d, "not nearest: {got} for {n}/{d}");
        if twice_err == d {
            prop_assert_eq!(got % 2, 0, "tie not to even: {} for {}/{}", got, n, d);
        }
    }
}

#[test]
fn ac3_inverse_ties_go_to_even() {
    // 1 USD = 200 CLP: $1 = US$0,005 → 0,5 cent ties to 0; $3 = 1,5 cents → 2; $5 = 2,5 → 2.
    let r = rate(USD, CLP, "200");
    for (pesos, cents) in [(1, 0), (3, 2), (5, 2), (7, 4), (-1, 0), (-3, -2), (-5, -2)] {
        assert_eq!(
            convert(money(pesos, CLP), &r, USD, HE),
            Ok(money(cents, USD)),
            "${pesos}"
        );
    }
}

// AC4 — inverse pair: only quote→base is stored, base→quote… divides.
#[test]
fn ac4_inverse_pair_divides() {
    let usd_clp = rate(USD, CLP, "950,12");
    assert_eq!(
        convert(money(950_120, CLP), &usd_clp, USD, HE),
        Ok(money(100_000, USD))
    );
    // $1.000 / 950,12 = US$1,05250… → US$1,05
    assert_eq!(
        convert(money(1_000, CLP), &usd_clp, USD, HE),
        Ok(money(105, USD))
    );
}

#[test]
fn ac4_clf_with_four_decimal_rate_both_ways() {
    let uf = rate(CLF, CLP, "38.123,4567");
    // UF 2,5000 × 38.123,4567 = 95.308,64175 → $95.309
    assert_eq!(
        convert(money(25_000, CLF), &uf, CLP, HE),
        Ok(money(95_309, CLP))
    );
    // $95.309 / 38.123,4567 = UF 2,50000940… → UF 2,5000
    assert_eq!(
        convert(money(95_309, CLP), &uf, CLF, HE),
        Ok(money(25_000, CLF))
    );
}

// AC5 — inverse round trip within one minor unit.
proptest! {
    /// Precondition: one base minor unit is worth at least one quote minor unit
    /// (rate × 10^(quote units − base units) ≥ 1). Then the quote rounding (≤ ½ quote unit)
    /// is worth ≤ ½ base unit on the way back, plus ≤ ½ for the second rounding: ≤ 1.
    #[test]
    fn ac5_round_trip_within_one_minor_unit(
        cents in -1_000_000_000_000i64..1_000_000_000_000,
        rate_ten_thousandths in 1_000_000i64..1_000_000_000, // 100,0000 … 99.999,9999
    ) {
        let r = FxRate::new(USD, CLP, Decimal::new(rate_ten_thousandths, 4)).unwrap();
        let there = convert(money(cents, USD), &r, CLP, HE).unwrap();
        let back = convert(there, &r, USD, HE).unwrap();
        prop_assert!((back.minor - cents).abs() <= 1, "{} → {:?} → {:?}", cents, there, back);
    }

    #[test]
    fn ac5_round_trip_clf(
        uf in -1_000_000_000i64..1_000_000_000,
        rate_ten_thousandths in 100_000_000i64..1_000_000_000, // 10.000,0000 … 99.999,9999
    ) {
        let r = FxRate::new(CLF, CLP, Decimal::new(rate_ten_thousandths, 4)).unwrap();
        let there = convert(money(uf, CLF), &r, CLP, HE).unwrap();
        let back = convert(there, &r, CLF, HE).unwrap();
        prop_assert!((back.minor - uf).abs() <= 1, "{} → {:?} → {:?}", uf, there, back);
    }
}

// AC6 — es-CL rate text.
#[test]
fn ac6_es_cl_rate_text() {
    assert_eq!(parse_rate_es_cl("950,12"), Ok(dec("950.12")));
    assert_eq!(parse_rate_es_cl("38.123,4567"), Ok(dec("38123.4567")));
    assert_eq!(parse_rate_es_cl("1.000"), Ok(dec("1000")));
    assert_eq!(parse_rate_es_cl("0,0012"), Ok(dec("0.0012")));
    assert_eq!(parse_rate_es_cl(" 950,12 "), Ok(dec("950.12")));
    let kept = parse_rate_es_cl("950,10").unwrap();
    assert_eq!(format_rate_stored(kept), "950.10");
    assert_eq!(rate(USD, CLP, "950,10").to_stored(), "950.10");
}

// AC7 — stored string round trip.
#[test]
fn ac7_stored_round_trip_examples() {
    for s in ["950.12", "38123.4567", "1000", "0.0012", "950.10", "1"] {
        assert_eq!(format_rate_stored(parse_rate_stored(s).unwrap()), s);
    }
    let r = FxRate::from_stored(CLF, CLP, "38123.4567").unwrap();
    assert_eq!(r.base(), CLF);
    assert_eq!(r.quote(), CLP);
    assert_eq!(r.value(), dec("38123.4567"));
    assert_eq!(r.to_stored(), "38123.4567");
    assert_eq!(
        FxRate::parse_es_cl(CLF, CLP, "38.123,4567").unwrap(),
        FxRate::from_stored(CLF, CLP, &r.to_stored()).unwrap()
    );
}

proptest! {
    #[test]
    fn ac7_any_positive_decimal_round_trips_with_its_scale(
        mantissa in 1i128..10_000_000_000_000_000_000_000_000,
        scale in 0u32..=28,
    ) {
        let d = Decimal::from_i128_with_scale(mantissa, scale);
        let s = format_rate_stored(d);
        let back = parse_rate_stored(&s).unwrap();
        prop_assert_eq!(back, d);
        prop_assert_eq!(back.scale(), d.scale());
        prop_assert_eq!(format_rate_stored(back), s);
    }
}

// AC13 — rate ≤ 0 or unparsable.
#[test]
fn ac13_invalid_rates_are_refused_everywhere() {
    for text in ["0", "0,00", "-950,12", "abc", "", "950.12", "1,2,3", "+5"] {
        assert!(
            matches!(parse_rate_es_cl(text), Err(MoneyError::InvalidRate(_))),
            "es-CL {text:?}"
        );
        assert!(
            matches!(
                FxRate::parse_es_cl(USD, CLP, text),
                Err(MoneyError::InvalidRate(_))
            ),
            "FxRate es-CL {text:?}"
        );
    }
    for text in ["0", "0.00", "-950.12", "abc", ""] {
        assert!(
            matches!(
                FxRate::from_stored(USD, CLP, text),
                Err(MoneyError::InvalidRate(_))
            ),
            "stored {text:?}"
        );
    }
    for value in [Decimal::ZERO, Decimal::new(-95012, 2)] {
        assert!(matches!(
            FxRate::new(USD, CLP, value),
            Err(MoneyError::InvalidRate(_))
        ));
    }
}

// AC14 — base = quote.
#[test]
fn ac14_same_currency_pair_is_refused() {
    assert_eq!(
        FxRate::new(CLP, CLP, dec("1")),
        Err(MoneyError::SameCurrencyPair(CLP.code))
    );
    assert_eq!(
        FxRate::parse_es_cl(USD, USD, "1"),
        Err(MoneyError::SameCurrencyPair(USD.code))
    );
}

// AC15 — a pair the rate does not cover.
#[test]
fn ac15_uncovered_pair_is_a_mismatch() {
    let usd_clp = rate(USD, CLP, "950,12");
    assert!(matches!(
        convert(money(100, EUR), &usd_clp, CLP, HE),
        Err(MoneyError::CurrencyMismatch { .. })
    ));
    assert!(matches!(
        convert(money(100, USD), &usd_clp, EUR, HE),
        Err(MoneyError::CurrencyMismatch { .. })
    ));
    assert!(matches!(
        convert(money(100, CLF), &usd_clp, CLP, HE),
        Err(MoneyError::CurrencyMismatch { .. })
    ));
}

// AC16 — overflow is an error, never a panic.
#[test]
fn ac16_overflow_examples() {
    let one = rate(CLP, USD, "1");
    // i64::MAX pesos at 1 = i64::MAX × 100 cents: out of range.
    assert_eq!(
        convert(money(i64::MAX, CLP), &one, USD, HE),
        Err(MoneyError::Overflow)
    );
    let huge = FxRate::new(USD, CLP, Decimal::MAX).unwrap();
    assert_eq!(
        convert(money(i64::MAX, USD), &huge, CLP, HE),
        Err(MoneyError::Overflow)
    );
    assert_eq!(
        convert(money(i64::MIN, USD), &huge, CLP, HE),
        Err(MoneyError::Overflow)
    );
}

proptest! {
    #[test]
    fn ac16_any_amount_and_rate_is_ok_or_overflow(
        minor in any::<i64>(),
        mantissa in 1i128..79_228_162_514_264_337_593_543_950_335,
        scale in 0u32..=28,
        inverse in any::<bool>(),
        pair in 0usize..3,
    ) {
        let (base, quote) = [(USD, CLP), (CLF, CLP), (CLP, USD)][pair];
        let r = FxRate::new(base, quote, Decimal::from_i128_with_scale(mantissa, scale)).unwrap();
        let (from, to) = if inverse { (quote, base) } else { (base, quote) };
        match convert(money(minor, from), &r, to, HE) {
            Ok(m) => prop_assert_eq!(m.currency, to.code),
            Err(e) => prop_assert_eq!(e, MoneyError::Overflow),
        }
    }
}

// AC18 — stored-string strictness.
#[test]
fn ac18_stored_form_is_strict() {
    for s in [
        "950,12", "1.000,5", "+950.12", "-1", "1e3", "1E3", "0950.12", "00.5", "950.", ".5",
        " 950.12", "950.12 ", "9 50", "", "1.2.3",
    ] {
        assert!(
            matches!(parse_rate_stored(s), Err(MoneyError::InvalidRate(_))),
            "{s:?}"
        );
    }
    assert_eq!(parse_rate_stored("0.5"), Ok(Decimal::new(5, 1)));
}

// F1 (X-102): the listed es-CL text of a rate reads back to the same value and scale.
proptest! {
    #[test]
    fn f1_es_cl_text_round_trips(mantissa in 1u64..=u64::MAX, scale in 0u32..=10) {
        let value = Decimal::from_i128_with_scale(i128::from(mantissa), scale);
        let text = mrk_money::format_rate_es_cl(value);
        let back = parse_rate_es_cl(&text).unwrap();
        prop_assert_eq!(back, value);
        prop_assert_eq!(back.scale(), value.scale());
        prop_assert_eq!(format_rate_stored(back), format_rate_stored(value));
    }
}
