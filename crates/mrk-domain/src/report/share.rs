//! Shared entries in the views (DEC-200 Q2, DEC-201 Q5, DEC-202 Q7).
//!
//! An entry is shared when it has at least one live share. Household and Combined count a
//! shared entry's category legs at their full amount (Household although its account is
//! personal); Personal counts my piece of each, the members' share amounts being the weights
//! (payer first, DEC-200 Q3), and only when I hold a member share. External participants'
//! shares are never weights: their part sits on the receivable account leg, never on a
//! category leg. Balances are never scaled (net worth reads accounts, not this).

use std::collections::BTreeMap;

use mrk_money::Money;

use super::{ReportError, ReportShare, Scope, ShareHolder, View, Viewer};

/// How much of an entry's category legs a viewer counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Portion {
    /// Every category leg at its full amount.
    Full,
    /// The viewer's piece of each category leg: `weights` are the members' share amounts,
    /// payer first, then by member id; `mine` is the viewer's index among them.
    Members { weights: Vec<u64>, mine: usize },
}

/// One account leg of an entry, on a known account: its scope, and whether money left it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct AccountLeg<'a> {
    pub scope: &'a Scope,
    pub outflow: bool,
}

impl Viewer {
    /// Whether the viewer sees an entry that has category legs, and how much of it: `None`
    /// when out of view. `accounts` are its account legs on known accounts, in posting order
    /// (none: the entry is in no view); `shares` its live shares.
    pub(crate) fn portion(
        &self,
        accounts: &[AccountLeg<'_>],
        shares: &[&ReportShare],
    ) -> Option<Portion> {
        if accounts.is_empty() {
            return None;
        }
        if shares.is_empty() {
            return accounts
                .iter()
                .any(|a| self.sees(a.scope))
                .then_some(Portion::Full);
        }
        match self.view {
            View::Combined | View::Household => Some(Portion::Full),
            View::Personal => {
                let mut members: BTreeMap<&str, u64> = BTreeMap::new();
                for s in shares {
                    if let ShareHolder::Member(id) = &s.holder {
                        let w = u64::try_from(s.amount.minor).unwrap_or(0);
                        let sum = members.entry(id.as_str()).or_default();
                        *sum = sum.saturating_add(w);
                    }
                }
                let mut order: Vec<(&str, u64)> = members.into_iter().collect();
                if let Some(payer) = payer(accounts)
                    && let Some(i) = order.iter().position(|(id, _)| *id == payer)
                {
                    let first = order.remove(i);
                    order.insert(0, first);
                }
                let mine = order.iter().position(|(id, _)| *id == self.me)?;
                Some(Portion::Members {
                    weights: order.into_iter().map(|(_, w)| w).collect(),
                    mine,
                })
            }
        }
    }
}

/// The payer: the owner of the first personal account money left, else of the first
/// personal account (DEC-200 Q3: the paying account's owner).
fn payer<'a>(accounts: &[AccountLeg<'a>]) -> Option<&'a str> {
    accounts
        .iter()
        .filter_map(|a| match a.scope {
            Scope::Personal { owner } => Some((owner.as_str(), a.outflow)),
            Scope::Household => None,
        })
        .min_by_key(|(_, outflow)| !outflow)
        .map(|(owner, _)| owner)
}

impl Portion {
    /// The viewer's piece of each of an entry's category-leg `parts` (one currency).
    ///
    /// For each part the members' pieces add up exactly to the part (`Money::allocate`, largest
    /// remainder), so the members' Personal views add up to Household. When every member
    /// weight is zero the viewer's pieces are zero.
    pub(crate) fn apply(&self, parts: &[Money]) -> Result<Vec<Money>, ReportError> {
        let Self::Members { weights, mine } = self else {
            return Ok(parts.to_vec());
        };
        if weights.iter().all(|w| *w == 0) {
            return Ok(parts.iter().map(|p| Money::zero(p.currency)).collect());
        }
        parts
            .iter()
            .map(|p| {
                if p.minor == 0 {
                    Ok(*p)
                } else {
                    Ok(p.allocate(weights)?[*mine])
                }
            })
            .collect()
    }
}
