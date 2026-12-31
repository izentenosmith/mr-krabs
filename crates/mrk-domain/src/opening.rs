//! What importing old movements does to an account's opening balance (DEC-503 Q8, X-503): it takes
//! them out of it, so that today's balance stays the same, and undoing the import gives them back.

use mrk_money::{Money, MoneyError};

use crate::recurring::Date;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningBalance {
    pub amount: Money,
    pub date: Date,
}

/// The opening balance once `movements`, by date and with money out negative, are in the account.
/// Its date is no later than the first of them. `None` without movements.
pub fn opening_after(
    before: Option<OpeningBalance>,
    movements: &[(Date, Money)],
) -> Result<Option<OpeningBalance>, MoneyError> {
    let Some((first, any)) = movements.iter().min_by_key(|(date, _)| *date) else {
        return Ok(None);
    };
    let start = before.map_or(Money::zero(any.currency), |b| b.amount);
    let amount = movements
        .iter()
        .try_fold(start, |left, (_, amount)| left.checked_sub(*amount))?;
    let date = before.map_or(*first, |b| b.date.min(*first));
    Ok(Some(OpeningBalance { amount, date }))
}

/// What an import did to an opening balance.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OpeningMove {
    /// Its amount after less before, where none is 0.
    pub moved: Money,
    /// Its date before; `None` when there was none.
    pub date_before: Option<Date>,
    /// The first movement that the import brought to the account.
    pub first: Date,
    /// When it was recorded and, once it was, undone: any two of these can be compared.
    pub recorded_at: i64,
    pub undone_at: Option<i64>,
}

impl OpeningMove {
    fn was_there_at(&self, when: i64) -> bool {
        self.recorded_at < when && self.undone_at.is_none_or(|undone| undone > when)
    }
}

/// The opening balance once `undone` goes back (DEC-509, DEC-510); `None` when nothing is left of it.
/// `others` are the other imports that moved it, those already undone too. The amount goes back
/// whatever changed since. The date goes back to the one before all of them, but not past the first
/// movement of one that stays; one that somebody moved later still isn't touched.
pub fn opening_without(
    now: Option<OpeningBalance>,
    undone: &OpeningMove,
    others: &[OpeningMove],
) -> Result<Option<OpeningBalance>, MoneyError> {
    let start = now.map_or(Money::zero(undone.moved.currency), |now| now.amount);
    let amount = start.checked_sub(undone.moved)?;
    if amount.is_zero() {
        return Ok(None);
    }
    // The date an import found was the original one, unless another had moved it by then.
    let mut found = undone;
    let before = |found: &OpeningMove| {
        let there = others.iter().filter(|o| o.was_there_at(found.recorded_at));
        there.min_by_key(|o| o.recorded_at)
    };
    while let Some(earlier) = before(found) {
        found = earlier;
    }
    let staying = others.iter().filter(|o| o.undone_at.is_none());
    let target = found
        .date_before
        .into_iter()
        .chain(staying.map(|o| o.first));
    let target = target.min();
    let date = match (now, target) {
        (Some(now), Some(target)) => now.date.max(target),
        (Some(now), None) => now.date,
        (None, target) => target.unwrap_or(undone.first),
    };
    Ok(Some(OpeningBalance { amount, date }))
}

#[cfg(test)]
mod tests {
    use mrk_money::CurrencyCode;
    use proptest::prelude::*;

    use super::*;

    fn clp(minor: i64) -> Money {
        Money::new(minor, CurrencyCode::new("CLP").unwrap())
    }
    fn on(date: &str, minor: i64) -> (Date, Money) {
        (date.parse().unwrap(), clp(minor))
    }
    fn opening(date: &str, minor: i64) -> OpeningBalance {
        let (date, amount) = on(date, minor);
        OpeningBalance { amount, date }
    }

    #[test]
    fn an_account_without_one_gets_what_makes_its_movements_add_up_to_nothing() {
        let movements = [on("2026-02-03", -4_000), on("2026-01-05", 1_000)];
        let after = opening_after(None, &movements).unwrap();
        assert_eq!(after, Some(opening("2026-01-05", 3_000)));
    }

    #[test]
    fn the_date_only_moves_back() {
        let movements = [on("2026-02-03", -4_000)];
        for (before, date) in [
            ("2026-06-01", "2026-02-03"),
            ("2026-02-03", "2026-02-03"),
            ("2025-12-31", "2025-12-31"),
        ] {
            let after = opening_after(Some(opening(before, 500)), &movements).unwrap();
            assert_eq!(after, Some(opening(date, 4_500)));
        }
    }

    #[test]
    fn no_movements_leave_it_alone_and_too_much_is_an_error() {
        assert_eq!(opening_after(Some(opening("2026-01-01", 5)), &[]), Ok(None));
        let movements = [on("2026-01-01", -1)];
        assert!(opening_after(Some(opening("2026-01-01", i64::MAX)), &movements).is_err());
    }

    /// An account that imports are recorded in and undone from, as the app does it.
    struct Account {
        opening: Option<OpeningBalance>,
        moves: Vec<(OpeningMove, i64)>,
        clock: i64,
    }

    impl Account {
        fn new(opening: Option<OpeningBalance>) -> Self {
            Self {
                opening,
                moves: Vec::new(),
                clock: 0,
            }
        }
        fn record(&mut self, movements: &[(Date, Money)]) {
            self.clock += 1;
            let after = opening_after(self.opening, movements).unwrap().unwrap();
            let amount = |o: Option<OpeningBalance>| o.map_or(0, |o| o.amount.minor);
            let after = (!after.amount.is_zero()).then_some(after);
            let moved = OpeningMove {
                moved: clp(amount(after) - amount(self.opening)),
                date_before: self.opening.map(|o| o.date),
                first: movements.iter().map(|(date, _)| *date).min().unwrap(),
                recorded_at: self.clock,
                undone_at: None,
            };
            let total = movements.iter().map(|(_, m)| m.minor).sum();
            self.moves.push((moved, total));
            self.opening = after;
        }
        fn undo(&mut self, at: usize) {
            self.clock += 1;
            let others = self.moves.iter().enumerate().filter(|(i, _)| *i != at);
            let others: Vec<OpeningMove> = others.map(|(_, (m, _))| *m).collect();
            self.opening = opening_without(self.opening, &self.moves[at].0, &others).unwrap();
            self.moves[at].0.undone_at = Some(self.clock);
        }
        fn today(&self) -> i64 {
            let staying = self.moves.iter().filter(|(m, _)| m.undone_at.is_none());
            let brought: i64 = staying.map(|(_, total)| total).sum();
            self.opening.map_or(0, |o| o.amount.minor) + brought
        }
    }

    #[test]
    fn undoing_the_only_import_leaves_the_opening_balance_as_it_was() {
        for before in [None, Some(opening("2026-06-01", 500))] {
            let mut account = Account::new(before);
            account.record(&[on("2026-01-05", -4_000)]);
            assert_eq!(account.today(), before.map_or(0, |o| o.amount.minor));
            account.undo(0);
            assert_eq!(account.opening, before);
        }
    }

    #[test]
    fn the_date_goes_back_no_further_than_what_an_import_that_stays_brought() {
        let before = opening("2026-06-01", 500);
        for order in [[0, 1], [1, 0]] {
            let mut account = Account::new(Some(before));
            account.record(&[on("2026-01-05", -10)]);
            account.record(&[on("2026-03-07", -20)]);
            account.undo(order[0]);
            let (stays, amount) = [("2026-03-07", 520), ("2026-01-05", 510)][order[0]];
            assert_eq!(account.opening, Some(opening(stays, amount)));
            account.undo(order[1]);
            assert_eq!(account.opening, Some(before));
        }
    }

    #[test]
    fn a_date_set_between_two_imports_is_the_original_one_of_the_second() {
        let mut account = Account::new(Some(opening("2026-06-01", 500)));
        account.record(&[on("2026-01-05", -10)]);
        account.undo(0);
        account.opening = Some(opening("2026-04-01", 500));
        account.record(&[on("2026-02-05", -10)]);
        account.undo(1);
        assert_eq!(account.opening, Some(opening("2026-04-01", 500)));
    }

    #[test]
    fn a_correction_by_hand_stays() {
        let mut account = Account::new(Some(opening("2026-06-01", 500)));
        account.record(&[on("2026-01-05", -10)]);
        account.opening = Some(opening("2026-07-01", 710));
        account.undo(0);
        assert_eq!(account.opening, Some(opening("2026-07-01", 700)));

        // Taken out by hand, what it had moved is still given back.
        let mut account = Account::new(None);
        account.record(&[on("2026-01-05", -10)]);
        account.opening = None;
        account.undo(0);
        assert_eq!(account.opening, Some(opening("2026-01-05", -10)));
    }

    #[test]
    fn too_much_to_give_back_is_an_error() {
        let mut account = Account::new(None);
        account.record(&[on("2026-01-05", 10)]);
        let now = Some(opening("2026-01-05", i64::MAX));
        assert!(opening_without(now, &account.moves[0].0, &[]).is_err());
    }

    /// Records the files and undoes them in turns, as the steps say, then undoes what is left.
    /// `check` sees the account after each step.
    fn in_any_order(
        before: Option<OpeningBalance>,
        files: Vec<Vec<(Date, Money)>>,
        steps: &[prop::sample::Index],
        check: impl Fn(&Account) -> Result<(), TestCaseError>,
    ) -> Result<Option<OpeningBalance>, TestCaseError> {
        let mut account = Account::new(before);
        let mut files = files.into_iter();
        let is_live = |account: &Account, i: &usize| account.moves[*i].0.undone_at.is_none();
        for step in steps {
            let live = (0..account.moves.len()).filter(|i| is_live(&account, i));
            let live: Vec<usize> = live.collect();
            match step.index(live.len() + 1) {
                0 => match files.next() {
                    Some(file) => account.record(&file),
                    None => continue,
                },
                n => account.undo(live[n - 1]),
            }
            check(&account)?;
        }
        for at in 0..account.moves.len() {
            if is_live(&account, &at) {
                account.undo(at);
            }
        }
        Ok(account.opening)
    }

    fn files(amounts: std::ops::Range<i64>) -> impl Strategy<Value = Vec<Vec<(Date, Money)>>> {
        let movement = (1_i64..28, amounts).prop_map(|(d, m)| on(&format!("2026-02-{d:02}"), m));
        let file = proptest::collection::vec(movement, 1..4);
        proptest::collection::vec(file, 1..5)
    }

    fn openings(amounts: std::ops::Range<i64>) -> impl Strategy<Value = Option<OpeningBalance>> {
        let some = (1_i64..28, amounts).prop_filter("none has 0", |(_, m)| *m != 0);
        let some = some.prop_map(|(d, m)| opening(&format!("2026-02-{d:02}"), m));
        proptest::option::of(some)
    }

    proptest! {
        #[test]
        fn todays_balance_never_moves(
            before in openings(-50..50),
            files in files(-9..9),
            steps in proptest::collection::vec(any::<prop::sample::Index>(), 0..12),
        ) {
            let today = before.map_or(0, |o| o.amount.minor);
            let last = in_any_order(before, files, &steps, |account| {
                prop_assert_eq!(account.today(), today);
                Ok(())
            })?;
            prop_assert_eq!(last.map(|o| o.amount), before.map(|o| o.amount));
        }

        /// While the amounts never add up to nothing, which leaves no date to go back to.
        #[test]
        fn the_date_is_before_what_stays_and_at_last_the_original(
            before in openings(1..50),
            files in files(-9..0),
            steps in proptest::collection::vec(any::<prop::sample::Index>(), 0..12),
        ) {
            let last = in_any_order(before, files, &steps, |account| {
                let staying = account.moves.iter().filter(|(m, _)| m.undone_at.is_none());
                let first = staying.map(|(m, _)| m.first).min();
                let expected = before.map(|o| o.date).into_iter().chain(first).min();
                prop_assert_eq!(account.opening.map(|o| o.date), expected);
                Ok(())
            })?;
            prop_assert_eq!(last, before);
        }
    }
}
