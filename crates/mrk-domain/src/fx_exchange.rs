//! The FX exchange (DEC-104 Q10, docs/03): money leaves one account in one currency and
//! arrives in another account in another currency, as one entry of four legs that balances
//! per currency through a pair of FX-trading legs. Both amounts are recorded; the rate is
//! implied. FX legs are never income or expense, so the entry classifies as a transfer.

use mrk_money::Money;

use crate::entry::{LedgerContext, StoredLeg, check_account_legs, positive};
use crate::ledger::{DomainError, EntryKind, Leg, Posting, classify, validate_balanced};

/// An exchange as the user enters it; both amounts positive, in different currencies.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FxExchange {
    pub from: String,
    pub from_amount: Money,
    pub to: String,
    pub to_amount: Money,
}

impl FxExchange {
    /// The four legs, in this order: `from −a` · `fx +a` (a's currency) · `fx −b` · `to +b`.
    pub fn postings(&self) -> Result<[Posting; 4], DomainError> {
        let a = positive(self.from_amount)?;
        let b = positive(self.to_amount)?;
        if a.currency == b.currency {
            return Err(DomainError::SameCurrencyExchange);
        }
        if self.from == self.to {
            return Err(DomainError::SameAccountTransfer);
        }
        Ok([
            Posting::account(&self.from, a.checked_neg()?),
            Posting::fx(a),
            Posting::fx(b.checked_neg()?),
            Posting::account(&self.to, b),
        ])
    }

    /// The legs, checked against the accounts they post to: both exist, are live and hold
    /// the leg's currency; the entry balances per currency and is a transfer.
    pub fn validate(&self, ctx: &LedgerContext) -> Result<[Posting; 4], DomainError> {
        let postings = self.postings()?;
        check_account_legs(&postings, ctx)?;
        validate_balanced(&postings)?;
        match classify(&postings) {
            EntryKind::Transfer => Ok(postings),
            derived => Err(DomainError::TypeMismatch {
                declared: crate::entry::TxType::Transfer,
                derived,
            }),
        }
    }

    /// The exchange a stored entry records, from its legs.
    pub fn of_legs(legs: &[StoredLeg]) -> Result<Self, DomainError> {
        let (from, to) = fx_exchange_legs(legs)?;
        let target = |l: &StoredLeg| match &l.posting.leg {
            Leg::Account(id) => id.clone(),
            _ => String::new(),
        };
        Ok(Self {
            from: target(from),
            from_amount: from.posting.amount.checked_neg()?,
            to: target(to),
            to_amount: to.posting.amount,
        })
    }
}

/// The (from, to) account legs of a stored FX exchange: exactly two account legs, one of
/// them perhaps hidden, the negative one first, two FX legs and nothing else.
pub fn fx_exchange_legs(legs: &[StoredLeg]) -> Result<(&StoredLeg, &StoredLeg), DomainError> {
    let accounts: Vec<&StoredLeg> = legs
        .iter()
        .filter(|l| matches!(l.posting.leg, Leg::Account(_) | Leg::Hidden))
        .collect();
    let fx = legs
        .iter()
        .filter(|l| l.posting.leg == Leg::FxTrading)
        .count();
    match accounts[..] {
        [a, b] if fx == 2 && legs.len() == 4 => {
            if a.posting.amount.minor < 0 && b.posting.amount.minor > 0 {
                Ok((a, b))
            } else if b.posting.amount.minor < 0 && a.posting.amount.minor > 0 {
                Ok((b, a))
            } else {
                Err(DomainError::UnsupportedEntryShape)
            }
        }
        _ => Err(DomainError::UnsupportedEntryShape),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{AccountInfo, LegStatus};
    use mrk_money::Currency;

    fn clp(v: i64) -> Money {
        Money::new(v, Currency::CLP.code)
    }
    fn usd(v: i64) -> Money {
        Money::new(v, Currency::USD.code)
    }

    fn exchange(a: Money, b: Money) -> FxExchange {
        FxExchange {
            from: "checking".into(),
            from_amount: a,
            to: "card".into(),
            to_amount: b,
        }
    }

    fn ctx() -> LedgerContext {
        let mut ctx = LedgerContext::default();
        for (id, c) in [("checking", Currency::CLP), ("card", Currency::USD)] {
            ctx.accounts.insert(
                id.into(),
                AccountInfo {
                    currency: c.code,
                    archived: false,
                    app_owned: false,
                },
            );
        }
        ctx
    }

    #[test]
    fn four_balanced_legs_that_classify_as_a_transfer() {
        let legs = exchange(clp(23_750), usd(2_500)).validate(&ctx()).unwrap();
        assert_eq!(
            legs,
            [
                Posting::account("checking", clp(-23_750)),
                Posting::fx(clp(23_750)),
                Posting::fx(usd(-2_500)),
                Posting::account("card", usd(2_500)),
            ]
        );
        assert_eq!(classify(&legs), EntryKind::Transfer);
    }

    #[test]
    fn refusals() {
        assert_eq!(
            exchange(clp(1), clp(1)).postings(),
            Err(DomainError::SameCurrencyExchange)
        );
        assert_eq!(
            exchange(clp(0), usd(1)).postings(),
            Err(DomainError::NonPositiveAmount)
        );
        assert_eq!(
            exchange(clp(1), usd(-1)).postings(),
            Err(DomainError::NonPositiveAmount)
        );
        assert!(matches!(
            exchange(usd(1), clp(1)).validate(&ctx()),
            Err(DomainError::CurrencyMismatch { account, .. }) if account == "checking"
        ));
    }

    #[test]
    fn stored_legs_read_back_in_any_order() {
        let x = exchange(clp(23_750), usd(2_500));
        let mut legs: Vec<StoredLeg> = x
            .postings()
            .unwrap()
            .into_iter()
            .enumerate()
            .map(|(i, posting)| StoredLeg {
                id: i.to_string(),
                status: matches!(posting.leg, Leg::Account(_)).then_some(LegStatus::Cleared),
                posting,
            })
            .collect();
        legs.reverse();
        assert_eq!(FxExchange::of_legs(&legs).unwrap(), x);
        assert_eq!(
            fx_exchange_legs(&legs[..2]),
            Err(DomainError::UnsupportedEntryShape)
        );
    }
}
