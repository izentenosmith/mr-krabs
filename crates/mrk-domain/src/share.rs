//! Shared expenses (M3, DEC-200 Q3, DEC-201 Q5, DEC-202 Q8, DEC-203 Q11): exact splits of an
//! expense between household members and external participants, and the running settle-up
//! balance between the two members. Pure: core loads the rows and calls these.

use mrk_money::{CurrencyCode, Money, MoneyError};

use crate::ledger::EntryKind;
use crate::report::Scope;

/// Who carries part of a shared expense: a household member or an external participant (ids).
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Participant {
    Member(String),
    External(String),
}

/// How the user splits an expense (DEC-200 Q3). Percent parts are basis points (10 000 = 100 %).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplitInput {
    Equal(Vec<Participant>),
    Percent(Vec<(Participant, u32)>),
    Fixed(Vec<(Participant, Money)>),
}

/// One participant's part of a shared expense.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Share {
    pub participant: Participant,
    pub amount: Money,
}

/// A computed split: shares in input order, the members' part (the household expense) and the
/// external participants' part (the receivable leg, DEC-201 Q5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Split {
    pub shares: Vec<Share>,
    pub member_total: Money,
    pub external_total: Money,
}

/// What is not yet assigned in a partial split (the dialog's "faltan $X").
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Remaining {
    None,
    Fixed(Money),
    Percent { bp: i64, amount: Money },
}

/// The mode an edit dialog shows for stored shares (DEC-200 Q3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShownMode {
    Equal,
    Fixed,
}

/// A shared expense as settle-up needs it: who paid, and each participant's share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedEntry {
    pub id: String,
    pub date: String,
    pub payer: String,
    pub shares: Vec<Share>,
}

/// A settlement: `from` paid `to` (DEC-201 Q4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settlement {
    pub id: String,
    pub date: String,
    pub from: String,
    pub to: String,
    pub amount: Money,
}

/// The net position between the two members in one currency.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Net {
    Even,
    Owes {
        debtor: String,
        creditor: String,
        amount: Money,
    },
}

/// The settle-up balance in one currency, and what happened since it was last zero.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CurrencyBalance {
    pub currency: CurrencyCode,
    pub net: Net,
    pub open_entries: Vec<String>,
    pub open_settlements: Vec<String>,
}

/// Why a split or settlement is refused. Core maps these to `VALIDATION`.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum ShareError {
    #[error("only an expense can be shared")]
    NotAnExpense,
    #[error("an expense paid from a household account cannot be shared")]
    HouseholdAccount,
    #[error("the amount must be positive")]
    NotPositive,
    #[error("a split needs at least one participant")]
    EmptySplit,
    #[error("participant {0:?} appears twice")]
    DuplicateParticipant(Participant),
    #[error("unknown member {0}")]
    UnknownMember(String),
    #[error("participant {0:?} has a negative share")]
    NegativeShare(Participant),
    #[error("external participant {0} has a zero share")]
    ExternalZero(String),
    #[error("percentages add up to {sum_bp} basis points, not 10000")]
    PercentNotHundred { sum_bp: i64 },
    #[error("fixed shares leave {remainder:?} unassigned")]
    FixedMismatch { remainder: Money },
    #[error("currencies differ")]
    CurrencyMismatch,
    #[error("a settlement needs two different members")]
    SettlementSameMember,
    #[error("a settlement needs two personal accounts")]
    SettlementNotPersonal,
    #[error(transparent)]
    Money(#[from] MoneyError),
}

/// The payer of a shareable entry: the owner of the personal account it was paid from.
pub fn payer_of(kind: EntryKind, account: &Scope) -> Result<String, ShareError> {
    if kind != EntryKind::Expense {
        return Err(ShareError::NotAnExpense);
    }
    match account {
        Scope::Personal { owner } => Ok(owner.clone()),
        Scope::Household => Err(ShareError::HouseholdAccount),
    }
}

/// Splits an expense total exactly between the participants, the payer first in allocation order.
///
/// `members` are the household's member ids; `payer` is derived by [`payer_of`]. Shares come
/// back in input order and always sum to `total` (DEC-200 Q3).
pub fn split(
    total: Money,
    payer: &str,
    members: &[String],
    input: &SplitInput,
) -> Result<Split, ShareError> {
    if total.minor <= 0 {
        return Err(ShareError::NotPositive);
    }
    let people = input.participants();
    check_participants(payer, members, &people)?;
    let amounts = match input {
        SplitInput::Equal(people) => {
            allocate_payer_first(total, payer, people, &vec![1; people.len()])?
        }
        SplitInput::Percent(parts) => {
            let sum_bp: i64 = parts.iter().map(|(_, bp)| i64::from(*bp)).sum();
            if sum_bp != FULL_BP {
                return Err(ShareError::PercentNotHundred { sum_bp });
            }
            let weights: Vec<u64> = parts.iter().map(|(_, bp)| u64::from(*bp)).collect();
            allocate_payer_first(total, payer, &people_of(parts), &weights)?
        }
        SplitInput::Fixed(parts) => fixed_amounts(total, parts)?,
    };
    let shares: Vec<Share> = people
        .into_iter()
        .zip(amounts)
        .map(|(participant, amount)| Share {
            participant: participant.clone(),
            amount,
        })
        .collect();
    let mut member_total = Money::zero(total.currency);
    let mut external_total = Money::zero(total.currency);
    for share in &shares {
        match &share.participant {
            Participant::Member(_) => member_total = member_total.checked_add(share.amount)?,
            Participant::External(id) if share.amount.is_zero() => {
                return Err(ShareError::ExternalZero(id.clone()));
            }
            Participant::External(_) => {
                external_total = external_total.checked_add(share.amount)?
            }
        }
    }
    Ok(Split {
        shares,
        member_total,
        external_total,
    })
}

/// 100 % in basis points.
const FULL_BP: i64 = 10_000;

impl SplitInput {
    fn participants(&self) -> Vec<&Participant> {
        match self {
            SplitInput::Equal(people) => people.iter().collect(),
            SplitInput::Percent(parts) => parts.iter().map(|(p, _)| p).collect(),
            SplitInput::Fixed(parts) => parts.iter().map(|(p, _)| p).collect(),
        }
    }
}

fn people_of<T>(parts: &[(Participant, T)]) -> Vec<Participant> {
    parts.iter().map(|(p, _)| p.clone()).collect()
}

/// Refuses an empty list, a participant listed twice, and a payer or member outside the household.
fn check_participants(
    payer: &str,
    members: &[String],
    people: &[&Participant],
) -> Result<(), ShareError> {
    let known = |id: &str| members.iter().any(|m| m == id);
    if !known(payer) {
        return Err(ShareError::UnknownMember(payer.to_owned()));
    }
    if people.is_empty() {
        return Err(ShareError::EmptySplit);
    }
    for (i, person) in people.iter().enumerate() {
        if people[..i].contains(person) {
            return Err(ShareError::DuplicateParticipant((*person).clone()));
        }
        if let Participant::Member(id) = person
            && !known(id)
        {
            return Err(ShareError::UnknownMember(id.clone()));
        }
    }
    Ok(())
}

/// `total.allocate(weights)` with the payer moved to the front, so rounding favours the payer;
/// the parts come back in the participants' order.
fn allocate_payer_first(
    total: Money,
    payer: &str,
    people: &[Participant],
    weights: &[u64],
) -> Result<Vec<Money>, ShareError> {
    let is_payer = |p: &Participant| matches!(p, Participant::Member(id) if id == payer);
    let mut order: Vec<usize> = (0..people.len()).collect();
    order.sort_by_key(|&i| !is_payer(&people[i]));
    let ordered: Vec<u64> = order.iter().map(|&i| weights[i]).collect();
    let parts = total.allocate(&ordered)?;
    let mut out = vec![Money::zero(total.currency); people.len()];
    for (part, &i) in parts.into_iter().zip(&order) {
        out[i] = part;
    }
    Ok(out)
}

/// Fixed parts: one currency, none negative, summing exactly to `total`.
fn fixed_amounts(total: Money, parts: &[(Participant, Money)]) -> Result<Vec<Money>, ShareError> {
    let mut sum = Money::zero(total.currency);
    for (participant, amount) in parts {
        if amount.currency != total.currency {
            return Err(ShareError::CurrencyMismatch);
        }
        if amount.minor < 0 {
            return Err(ShareError::NegativeShare(participant.clone()));
        }
        sum = sum.checked_add(*amount)?;
    }
    if sum != total {
        return Err(ShareError::FixedMismatch {
            remainder: total.checked_sub(sum)?,
        });
    }
    Ok(parts.iter().map(|(_, amount)| *amount).collect())
}

/// What a partial split leaves unassigned.
///
/// A hint for the split dialog, never an error: sums that leave `i64` saturate.
pub fn remaining(total: Money, input: &SplitInput) -> Remaining {
    match input {
        SplitInput::Equal(_) => Remaining::None,
        SplitInput::Fixed(parts) => {
            let assigned = parts
                .iter()
                .fold(0i64, |sum, (_, amount)| sum.saturating_add(amount.minor));
            Remaining::Fixed(Money::new(
                total.minor.saturating_sub(assigned),
                total.currency,
            ))
        }
        SplitInput::Percent(parts) => {
            let bp = FULL_BP - parts.iter().map(|(_, bp)| i64::from(*bp)).sum::<i64>();
            let amount = i128::from(total.minor) * i128::from(bp) / i128::from(FULL_BP);
            let amount =
                i64::try_from(amount).unwrap_or(if amount < 0 { i64::MIN } else { i64::MAX });
            Remaining::Percent {
                bp,
                amount: Money::new(amount, total.currency),
            }
        }
    }
}

/// "Equal" when equal parts (payer first) reproduce the stored shares, else "fixed".
pub fn shown_mode(total: Money, payer: &str, shares: &[Share]) -> ShownMode {
    let people: Vec<Participant> = shares.iter().map(|s| s.participant.clone()).collect();
    let stored: Vec<Money> = shares.iter().map(|s| s.amount).collect();
    match allocate_payer_first(total, payer, &people, &vec![1; people.len()]) {
        Ok(equal) if equal == stored => ShownMode::Equal,
        _ => ShownMode::Fixed,
    }
}

/// The running net balance per currency between the two members.
pub fn settle_up(
    _members: [&str; 2],
    _entries: &[SharedEntry],
    _settlements: &[Settlement],
) -> Result<Vec<CurrencyBalance>, ShareError> {
    unimplemented!("S1: settle_up")
}

/// A settlement goes between personal accounts of two different members, in one currency,
/// for an amount > 0 (DEC-203 Q11 (6)).
pub fn validate_settlement(
    from: &Scope,
    to: &Scope,
    from_currency: CurrencyCode,
    to_currency: CurrencyCode,
    amount: Money,
) -> Result<(), ShareError> {
    let (Scope::Personal { owner: payer }, Scope::Personal { owner: payee }) = (from, to) else {
        return Err(ShareError::SettlementNotPersonal);
    };
    if payer == payee {
        return Err(ShareError::SettlementSameMember);
    }
    if from_currency != to_currency || amount.currency != from_currency {
        return Err(ShareError::CurrencyMismatch);
    }
    if amount.minor <= 0 {
        return Err(ShareError::NotPositive);
    }
    Ok(())
}
