//! Budget lines (FR-BU-02, DEC-30 Q9): one live line per slot `(period, category, scope,
//! member)`, set by typed text in the household's base currency (DEC-29 Q8); zero or empty
//! deletes it. `budget_copy_month` fills the empty slots of a month from another, never
//! overwriting. This module decides what to write; `mrk-store` writes it.

use mrk_money::{Currency, Money, MoneyError, parse_new_amount};

use crate::category::BudgetLineRow;
use crate::report::period::Month;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BudgetError {
    #[error("invalid period {0:?}, expected YYYY-MM")]
    InvalidPeriod(String),
    #[error("invalid amount: {0}")]
    InvalidAmount(MoneyError),
    #[error("a budget cannot be negative")]
    Negative,
}

/// Checks a `YYYY-MM` period (a real month of 1970–9999).
pub fn validate_period(period: &str) -> Result<(), BudgetError> {
    Month::parse(period)
        .map(|_| ())
        .map_err(|_| BudgetError::InvalidPeriod(period.to_owned()))
}

/// The amount typed for a budget line: `None` when it is empty or zero (the line is deleted),
/// else a positive amount in `currency`. Parsed only by `parse_new_amount`, never rounded.
pub fn parse_budget_amount(text: &str, currency: Currency) -> Result<Option<Money>, BudgetError> {
    if text.trim().is_empty() {
        return Ok(None);
    }
    let minor = parse_new_amount(text, currency).map_err(BudgetError::InvalidAmount)?;
    match minor {
        m if m < 0 => Err(BudgetError::Negative),
        0 => Ok(None),
        m => Ok(Some(Money::new(m, currency.code))),
    }
}

/// What `budget_set` writes to a slot, given its live line (if any) and the new amount.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BudgetChange {
    /// No live line and nothing to delete, or the same amount again.
    Nothing,
    Insert(Money),
    Update {
        id: String,
        amount: Money,
    },
    Delete {
        id: String,
    },
}

pub fn plan_set(live: Option<&BudgetLineRow>, amount: Option<Money>) -> BudgetChange {
    match (live, amount) {
        (None, None) => BudgetChange::Nothing,
        (None, Some(a)) => BudgetChange::Insert(a),
        (Some(l), None) => BudgetChange::Delete { id: l.id.clone() },
        (Some(l), Some(a)) if l.amount == a => BudgetChange::Nothing,
        (Some(l), Some(a)) => BudgetChange::Update {
            id: l.id.clone(),
            amount: a,
        },
    }
}

/// The lines of the source month that `me` copies into the target month: household lines and
/// `me`'s own personal lines (DEC-30 Q9: personal means mine; another member's plan is theirs),
/// whose slot (category, scope, member) is empty in `target` and whose category is still
/// `budgetable` (live and not archived in effect — the rule `budget_set` applies). With a
/// `scope`, only that scope's lines: a lens copies its own (DEC-202 Q7). Never an existing
/// target line.
pub fn plan_copy<'a>(
    source: &'a [BudgetLineRow],
    target: &[BudgetLineRow],
    me: &str,
    scope: Option<&str>,
    budgetable: impl Fn(&str) -> bool,
) -> Vec<&'a BudgetLineRow> {
    let slot = |l: &BudgetLineRow| (l.category_id.clone(), l.scope.clone(), l.member_id.clone());
    let filled: std::collections::BTreeSet<_> = target.iter().map(slot).collect();
    let mine = |l: &BudgetLineRow| l.scope != "personal" || l.member_id.as_deref() == Some(me);
    let in_scope = |l: &BudgetLineRow| scope.is_none_or(|s| l.scope == s);
    source
        .iter()
        .filter(|l| {
            in_scope(l) && mine(l) && budgetable(&l.category_id) && !filled.contains(&slot(l))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use mrk_money::CurrencyCode;
    use proptest::prelude::*;

    fn clp() -> Currency {
        Currency::built_in("CLP").unwrap()
    }
    fn money(minor: i64) -> Money {
        Money::new(minor, CurrencyCode::new("CLP").unwrap())
    }
    fn line(id: &str, cat: &str, scope: &str, member: Option<&str>, minor: i64) -> BudgetLineRow {
        BudgetLineRow {
            id: id.into(),
            category_id: cat.into(),
            period: "2026-10".into(),
            scope: scope.into(),
            member_id: member.map(str::to_owned),
            amount: money(minor),
        }
    }

    #[test]
    fn periods_are_real_months() {
        for ok in ["1970-01", "2026-11", "9999-12"] {
            assert_eq!(validate_period(ok), Ok(()), "{ok}");
        }
        for bad in [
            "2026-13",
            "2026-00",
            "2026-1",
            "1969-12",
            "2026/11",
            "",
            "２０２６-11",
        ] {
            assert!(validate_period(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn amounts_empty_or_zero_delete_and_negative_is_refused() {
        assert_eq!(parse_budget_amount("", clp()), Ok(None));
        assert_eq!(parse_budget_amount("  ", clp()), Ok(None));
        assert_eq!(parse_budget_amount("0", clp()), Ok(None));
        assert_eq!(parse_budget_amount("$ 0", clp()), Ok(None));
        assert_eq!(
            parse_budget_amount("150.000", clp()),
            Ok(Some(money(150_000)))
        );
        assert_eq!(parse_budget_amount("-1", clp()), Err(BudgetError::Negative));
        assert_eq!(
            parse_budget_amount("1.000.000.000.000.001", clp()),
            Err(BudgetError::InvalidAmount(MoneyError::OverLimit))
        );
        assert!(matches!(
            parse_budget_amount("abc", clp()),
            Err(BudgetError::InvalidAmount(_))
        ));
        assert!(matches!(
            parse_budget_amount("12,5", clp()),
            Err(BudgetError::InvalidAmount(_))
        ));
    }

    #[test]
    fn set_upserts_the_one_live_line_and_deletes_on_none() {
        let live = line("b1", "food", "household", None, 100);
        assert_eq!(plan_set(None, None), BudgetChange::Nothing);
        assert_eq!(
            plan_set(None, Some(money(5))),
            BudgetChange::Insert(money(5))
        );
        assert_eq!(
            plan_set(Some(&live), Some(money(5))),
            BudgetChange::Update {
                id: "b1".into(),
                amount: money(5)
            }
        );
        assert_eq!(
            plan_set(Some(&live), Some(money(100))),
            BudgetChange::Nothing
        );
        assert_eq!(
            plan_set(Some(&live), None),
            BudgetChange::Delete { id: "b1".into() }
        );
    }

    #[test]
    fn copy_fills_only_empty_slots_of_budgetable_categories() {
        let source = vec![
            line("a", "food", "household", None, 1),
            line("b", "food", "personal", Some("me"), 2),
            line("c", "gas", "household", None, 3),
            line("d", "old", "household", None, 4),
            line("e", "gas", "personal", Some("other"), 5),
        ];
        let target = vec![line("t", "food", "household", None, 9)];
        let ids = |scope: Option<&str>| -> Vec<&str> {
            plan_copy(&source, &target, "me", scope, |c| c != "old")
                .iter()
                .map(|l| l.id.as_str())
                .collect()
        };
        assert_eq!(ids(None), ["b", "c"]);
        // A lens copies its own lines only (DEC-202 Q7); another member's are never mine.
        assert_eq!(ids(Some("personal")), ["b"]);
        assert_eq!(ids(Some("household")), ["c"]);
    }

    proptest! {
        /// Copying never targets a filled slot, and after it every budgetable source slot is
        /// filled exactly once.
        #[test]
        fn copy_never_overwrites(
            src in proptest::collection::btree_map((0u8..6, any::<bool>()), 1i64..1000, 0..12),
            dst in proptest::collection::btree_map((0u8..6, any::<bool>()), 1i64..1000, 0..12),
        ) {
            let lines = |m: &std::collections::BTreeMap<(u8, bool), i64>, p: &str| -> Vec<BudgetLineRow> {
                m.iter().map(|((c, personal), a)| {
                    let (scope, member) = if *personal { ("personal", Some("me")) } else { ("household", None) };
                    line(&format!("{p}{c}{personal}"), &format!("c{c}"), scope, member, *a)
                }).collect()
            };
            let (source, target) = (lines(&src, "s"), lines(&dst, "t"));
            let copied = plan_copy(&source, &target, "me", None, |c| c != "c0");
            for l in &copied {
                let key = (l.category_id[1..].parse::<u8>().unwrap(), l.scope == "personal");
                prop_assert!(!dst.contains_key(&key));
                prop_assert!(l.category_id != "c0");
            }
            let wanted = src.keys().filter(|k| k.0 != 0 && !dst.contains_key(k)).count();
            prop_assert_eq!(copied.len(), wanted);
        }
    }
}
