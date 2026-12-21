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

use super::flows::{account_legs, spread};
use super::{
    ReportAccount, ReportError, ReportPosting, ReportShare, Scope, ShareHolder, View, Viewer,
};

/// How much of an entry's category legs a viewer counts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Portion {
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
    /// Whether the viewer sees one entry, by the rule the reports count it with (DEC-200 Q2,
    /// DEC-207): `legs` are the entry's live postings, `accounts` the known accounts, `shares`
    /// the entry's live shares. Unshared, when one of its account legs is in view; shared, in
    /// Household and Combined always, and in Personal when I hold a member share.
    pub fn sees_entry(
        &self,
        legs: &[ReportPosting],
        accounts: &[ReportAccount],
        shares: &[ReportShare],
    ) -> bool {
        let accounts: BTreeMap<&str, &ReportAccount> =
            accounts.iter().map(|a| (a.id.as_str(), a)).collect();
        let legs: Vec<&ReportPosting> = legs.iter().collect();
        let shares: Vec<&ReportShare> = shares.iter().collect();
        self.portion(&account_legs(&legs, &accounts), &shares)
            .is_some()
    }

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
    /// For each part the members' pieces add up exactly to the part, so the members' Personal
    /// views add up to Household. With no negative part the split is joint: the total is
    /// allocated to the members by weight (largest remainder), then each member's amount is
    /// spread over the parts as installments are ([`spread`]), so my pieces add up exactly to
    /// my allocation (5 / 5 legs shared 5 / 5 give me 5, not 6). A refund leg falls back to
    /// allocating each part by weight. Every member weight zero: my pieces are zero.
    pub(crate) fn apply(&self, parts: &[Money]) -> Result<Vec<Money>, ReportError> {
        let Self::Members { weights, mine } = self else {
            return Ok(parts.to_vec());
        };
        let Some(first) = parts.first() else {
            return Ok(Vec::new());
        };
        if weights.iter().all(|w| *w == 0) {
            return Ok(parts.iter().map(|p| Money::zero(p.currency)).collect());
        }
        if parts.iter().all(|p| p.minor >= 0) {
            let total = parts
                .iter()
                .try_fold(Money::zero(first.currency), |s, p| s.checked_add(*p))?;
            let members = if total.minor == 0 {
                vec![total; weights.len()]
            } else {
                total.allocate(weights)?
            };
            if let Some(mut joint) = spread(&members, parts) {
                return Ok(joint.swap_remove(*mine));
            }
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

#[cfg(test)]
mod tests {
    use mrk_money::Currency;
    use proptest::prelude::*;

    use super::*;

    fn clp(minor: i64) -> Money {
        Money::new(minor, Currency::CLP.code)
    }
    fn pieces(weights: &[u64], mine: usize, parts: &[Money]) -> Vec<Money> {
        Portion::Members {
            weights: weights.to_vec(),
            mine,
        }
        .apply(parts)
        .unwrap()
    }
    fn sum(m: &[Money]) -> i64 {
        m.iter().map(|p| p.minor).sum()
    }

    /// Two legs 5 / 5 shared 5 / 5: each member's pieces add up to exactly 5.
    #[test]
    fn each_members_pieces_add_up_to_their_share() {
        let parts = [clp(5), clp(5)];
        let a = pieces(&[5, 5], 0, &parts);
        let b = pieces(&[5, 5], 1, &parts);
        assert_eq!((sum(&a), sum(&b)), (5, 5));
        assert_eq!(a[0].minor + b[0].minor, 5);
        assert_eq!(a[1].minor + b[1].minor, 5);
    }

    /// A list sees an entry as the reports count it: my unshared expense, and a partner-paid
    /// one I hold a member share of, are in Personal; their unshared one, and a shared one I
    /// hold no member share of, are not; Household sees every shared entry.
    #[test]
    fn sees_entry_follows_the_report_rule() {
        use crate::ledger::Leg;
        let personal = |id: &str, owner: &str| ReportAccount {
            id: id.into(),
            kind: super::super::AccountKind::Checking,
            scope: Scope::Personal {
                owner: owner.into(),
            },
        };
        let accounts = [personal("mine", "me"), personal("theirs", "them")];
        let legs = |account: &str| {
            [
                (Leg::Account(account.into()), -10),
                (Leg::Category("food".into()), 10),
            ]
            .map(|(leg, minor)| ReportPosting {
                entry_id: "e".into(),
                entry_date: "2026-12-01".into(),
                opening_balance: false,
                leg,
                amount: clp(minor),
            })
        };
        let share = |member: &str| ReportShare {
            entry_id: "e".into(),
            holder: ShareHolder::Member(member.into()),
            amount: clp(5),
        };
        let viewer = |view| Viewer {
            view,
            me: "me".into(),
        };
        let personal_view = viewer(View::Personal);
        assert!(personal_view.sees_entry(&legs("mine"), &accounts, &[]));
        assert!(!personal_view.sees_entry(&legs("theirs"), &accounts, &[]));
        let both = [share("them"), share("me")];
        assert!(personal_view.sees_entry(&legs("theirs"), &accounts, &both));
        assert!(!personal_view.sees_entry(&legs("mine"), &accounts, &[share("them")]));
        assert!(viewer(View::Household).sees_entry(&legs("theirs"), &accounts, &both));
    }

    proptest! {
        /// Every part's pieces add up to the part; with non-negative parts each member's
        /// pieces add up to the member's allocation of the total, never negative.
        #[test]
        fn pieces_add_up_per_part_and_per_member(
            parts in prop::collection::vec(-1_000_000i64..10_000_000, 1..5),
            weights in prop::collection::vec(0u64..5_000_000, 1..4),
        ) {
            prop_assume!(weights.iter().any(|w| *w > 0));
            let parts: Vec<Money> = parts.into_iter().map(clp).collect();
            let all: Vec<Vec<Money>> =
                (0..weights.len()).map(|i| pieces(&weights, i, &parts)).collect();
            for (j, part) in parts.iter().enumerate() {
                prop_assert_eq!(all.iter().map(|m| m[j].minor).sum::<i64>(), part.minor);
            }
            if parts.iter().all(|p| p.minor >= 0) {
                let total = clp(sum(&parts));
                let shares = if total.minor == 0 {
                    vec![clp(0); weights.len()]
                } else {
                    total.allocate(&weights).unwrap()
                };
                for (i, m) in all.iter().enumerate() {
                    prop_assert_eq!(sum(m), shares[i].minor);
                    prop_assert!(m.iter().all(|p| p.minor >= 0));
                }
            }
        }
    }
}
