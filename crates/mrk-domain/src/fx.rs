//! The rate a report converts with (DEC-100 Q3, ADR-0014): for an amount on a date, the
//! latest rate on or before that date for its pair, converted once and rounded half to even
//! (`mrk_money::convert`). Rates are loaded once per command and searched here.

use std::collections::BTreeMap;

use mrk_money::{CurrencyCode, FxRate, Money, MoneyError, RoundingMode, convert};

/// Every known rate by pair (base, quote), each pair's rates in date order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Rates {
    by_pair: BTreeMap<(CurrencyCode, CurrencyCode), Vec<(String, FxRate)>>,
}

impl Rates {
    /// The rates, each with its civil date (`YYYY-MM-DD`). Two rates of one pair on one date
    /// (which the store's unique index refuses) keep the later one given.
    pub fn new(rates: impl IntoIterator<Item = (String, FxRate)>) -> Self {
        let mut by_pair: BTreeMap<_, Vec<(String, FxRate)>> = BTreeMap::new();
        for (date, rate) in rates {
            by_pair
                .entry((rate.base().code, rate.quote().code))
                .or_default()
                .push((date, rate));
        }
        for list in by_pair.values_mut() {
            list.sort_by(|a, b| a.0.cmp(&b.0));
            list.reverse();
            list.dedup_by(|a, b| a.0 == b.0);
            list.reverse();
        }
        Self { by_pair }
    }

    /// The latest rate on or before `date` that converts `from` into `to`: the pair
    /// (`from`, `to`) when it has one, else the inverse pair (`to`, `from`) (ADR-0014: "the
    /// inverse pair if that is all there is").
    pub fn latest(&self, from: CurrencyCode, to: CurrencyCode, date: &str) -> Option<&FxRate> {
        let on_or_before = |pair| {
            let list: &Vec<(String, FxRate)> = self.by_pair.get(&pair)?;
            let after = list.partition_point(|(d, _)| d.as_str() <= date);
            after.checked_sub(1).map(|i| &list[i].1)
        };
        on_or_before((from, to)).or_else(|| on_or_before((to, from)))
    }

    /// `money` in `to` on `date`: unchanged when already in `to`, `None` when no rate on or
    /// before `date` exists, else converted once, half to even. Overflow is an error.
    pub fn convert(
        &self,
        money: Money,
        to: CurrencyCode,
        date: &str,
    ) -> Result<Option<Money>, MoneyError> {
        if money.currency == to {
            return Ok(Some(money));
        }
        let Some(rate) = self.latest(money.currency, to, date) else {
            return Ok(None);
        };
        let target = if rate.base().code == to {
            rate.base()
        } else {
            rate.quote()
        };
        convert(money, rate, target, RoundingMode::HalfEven).map(Some)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use mrk_money::{Currency, Decimal};

    fn rate(base: Currency, quote: Currency, value: &str) -> FxRate {
        FxRate::new(base, quote, value.parse::<Decimal>().unwrap()).unwrap()
    }

    fn usd(minor: i64) -> Money {
        Money::new(minor, Currency::USD.code)
    }

    fn book() -> Rates {
        Rates::new([
            (
                "2026-09-04".to_owned(),
                rate(Currency::USD, Currency::CLP, "950"),
            ),
            // Friday's rate covers the weekend.
            (
                "2026-09-11".to_owned(),
                rate(Currency::USD, Currency::CLP, "960"),
            ),
            (
                "2026-09-01".to_owned(),
                rate(Currency::CLP, Currency::USD, "0.001"),
            ),
        ])
    }

    #[test]
    fn latest_on_or_before_the_date() {
        let r = book();
        let clp = Currency::CLP.code;
        let at = |date| r.convert(usd(100), clp, date).unwrap().map(|m| m.minor);
        assert_eq!(at("2026-09-04"), Some(950), "the same day");
        assert_eq!(at("2026-09-10"), Some(950));
        assert_eq!(at("2026-09-13"), Some(960), "a Sunday takes Friday's");
        // Before the direct pair's first rate the inverse pair is all there is.
        assert_eq!(at("2026-09-02"), Some(1_000));
        assert_eq!(at("2026-08-31"), None, "before any rate");
    }

    #[test]
    fn the_direct_pair_wins_over_a_later_inverse() {
        let r = Rates::new([
            (
                "2026-09-01".to_owned(),
                rate(Currency::USD, Currency::CLP, "950"),
            ),
            (
                "2026-09-05".to_owned(),
                rate(Currency::CLP, Currency::USD, "0.001"),
            ),
        ]);
        let m = r
            .convert(usd(100), Currency::CLP.code, "2026-09-06")
            .unwrap();
        assert_eq!(m.map(|m| m.minor), Some(950));
    }

    #[test]
    fn same_currency_is_unchanged_and_other_pairs_have_no_rate() {
        let r = book();
        let clp = Money::new(5, Currency::CLP.code);
        assert_eq!(
            r.convert(clp, Currency::CLP.code, "1970-01-01"),
            Ok(Some(clp))
        );
        assert_eq!(
            r.convert(usd(1), Currency::EUR.code, "2026-12-31"),
            Ok(None)
        );
    }

    #[test]
    fn half_to_even_per_amount() {
        let r = book();
        let clp = Currency::CLP.code;
        // 0,03 × 950 = 28,5 → 28; 0,01 × 950 = 9,5 → 10.
        assert_eq!(
            r.convert(usd(3), clp, "2026-09-04").unwrap().unwrap().minor,
            28
        );
        assert_eq!(
            r.convert(usd(1), clp, "2026-09-04").unwrap().unwrap().minor,
            10
        );
        assert_eq!(
            r.convert(usd(-3), clp, "2026-09-04")
                .unwrap()
                .unwrap()
                .minor,
            -28
        );
    }

    #[test]
    fn a_duplicate_date_keeps_the_later_rate_given() {
        let r = Rates::new([
            (
                "2026-09-04".to_owned(),
                rate(Currency::USD, Currency::CLP, "950"),
            ),
            (
                "2026-09-04".to_owned(),
                rate(Currency::USD, Currency::CLP, "951"),
            ),
        ]);
        let m = r
            .convert(usd(100), Currency::CLP.code, "2026-09-04")
            .unwrap();
        assert_eq!(m.map(|m| m.minor), Some(951));
    }
}
