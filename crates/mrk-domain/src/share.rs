//! Shared expenses (M3, DEC-200 Q3, DEC-201 Q5, DEC-202 Q8, DEC-203 Q11): exact splits of an
//! expense between household members and external participants, and the running settle-up
//! balance between the two members. Pure: core loads the rows and calls these.

use std::collections::BTreeMap;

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
    #[error("a split needs a second person")]
    NoSecondPerson,
    #[error("a split needs a household member")]
    NoMember,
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
    #[error("a recurring rule is split by weights, not fixed amounts")]
    FixedWeights,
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
        SplitInput::Equal(_) => {
            allocate_payer_first(total, payer, &people, &vec![1; people.len()])?
        }
        SplitInput::Percent(parts) => {
            let sum_bp: i64 = parts.iter().map(|(_, bp)| i64::from(*bp)).sum();
            if sum_bp != FULL_BP {
                return Err(ShareError::PercentNotHundred { sum_bp });
            }
            let weights: Vec<u64> = parts.iter().map(|(_, bp)| u64::from(*bp)).collect();
            allocate_payer_first(total, payer, &people, &weights)?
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

/// A recurring rule's weights (DEC-202 Q8): 10 000 basis points split the way `input` splits an
/// expense — Partes iguales with `allocate`, the payer first (3 334 / 3 333 / 3 333), Porcentaje
/// as typed — so they always sum to exactly 10 000 (DEC-234). Every rule of [`split`] applies;
/// Montos fijos has no weights (a rule's amount varies, N-204).
pub fn rule_weights(
    payer: &str,
    members: &[String],
    input: &SplitInput,
) -> Result<Vec<(Participant, u32)>, ShareError> {
    if matches!(input, SplitInput::Fixed(_)) {
        return Err(ShareError::FixedWeights);
    }
    // Basis points carried as minor units only to reuse `split`'s allocation; no money here.
    let points = Money::new(FULL_BP, mrk_money::Currency::CLP.code);
    split(points, payer, members, input)?
        .shares
        .into_iter()
        .map(|s| {
            let bp = u32::try_from(s.amount.minor).map_err(|_| ShareError::NotPositive)?;
            Ok((s.participant, bp))
        })
        .collect()
}

/// Weights that are what Partes iguales makes of 10 000 basis points when `payer` pays, in any
/// order: each person holds ⌊10 000 / n⌋ or one point more, the extra points number the
/// remainder, and the payer holds one of them (3 334 / 3 333 / 3 333 with the payer's extra
/// point). Such a rule reads back as Partes iguales and posts as one (DEC-264); the same points
/// with the payer's extra on someone else are a typed Porcentaje. The order rows are stored in
/// never matters (R1 F7). With no payer (the account no longer has an owner) nothing is equal.
pub fn is_equal_weights(payer: Option<&str>, weights: &[(Participant, u32)]) -> bool {
    let Some(payer) = payer else {
        return false;
    };
    let Ok(n) = i64::try_from(weights.len()) else {
        return false;
    };
    if n == 0 {
        return false;
    }
    let (base, extra) = (FULL_BP / n, FULL_BP % n);
    let holds_extra = |w: u32| i64::from(w) == base + 1;
    let all_even = weights
        .iter()
        .all(|(_, w)| i64::from(*w) == base || holds_extra(*w));
    let extras = weights.iter().filter(|(_, w)| holds_extra(*w)).count();
    let payer_extra = weights
        .iter()
        .any(|(p, w)| matches!(p, Participant::Member(id) if id == payer) && holds_extra(*w));
    all_even && i64::try_from(extras).is_ok_and(|e| e == extra) && (extra == 0 || payer_extra)
}

/// The split an occurrence of a rule posts over its confirmed amount (DEC-202 Q8, DEC-264):
/// equal parts when the weights are an equal split for `payer`, else the weights as
/// percentages.
pub fn weights_input(payer: Option<&str>, weights: Vec<(Participant, u32)>) -> SplitInput {
    if is_equal_weights(payer, &weights) {
        SplitInput::Equal(weights.into_iter().map(|(p, _)| p).collect())
    } else {
        SplitInput::Percent(weights)
    }
}

impl SplitInput {
    /// The people of the split, in the order they were given.
    pub fn participants(&self) -> Vec<&Participant> {
        match self {
            SplitInput::Equal(people) => people.iter().collect(),
            SplitInput::Percent(parts) => parts.iter().map(|(p, _)| p).collect(),
            SplitInput::Fixed(parts) => parts.iter().map(|(p, _)| p).collect(),
        }
    }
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
    // A share kept by the payer alone, or an expense the household keeps none of, is not a
    // split (D0 Q-10, F181).
    if !people.iter().any(|p| matches!(p, Participant::Member(_))) {
        return Err(ShareError::NoMember);
    }
    if people.len() < 2 {
        return Err(ShareError::NoSecondPerson);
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
    people: &[&Participant],
    weights: &[u64],
) -> Result<Vec<Money>, ShareError> {
    let is_payer = |p: &Participant| matches!(p, Participant::Member(id) if id == payer);
    let mut order: Vec<usize> = (0..people.len()).collect();
    order.sort_by_key(|&i| !is_payer(people[i]));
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

/// What each part of a split stands for, while it is typed: the amount and its share of
/// `total` in basis points (the dialog's live preview, DEC-203 Q10). Equal parts are the
/// complete equal split; fixed parts are as typed; percent parts split `total` by their
/// weights and the unassigned rest (largest remainder), or, over 100 %, are each truncated.
/// Exact only when the split is complete — [`split`] is the rule; this is a hint. A percent
/// part's share is the percent typed. Complete equal and fixed parts' shares add up to exactly
/// 100 % (DEC-234): 10 000 bp allocated by their amounts, the payer first as the amounts are;
/// incomplete fixed parts' shares are their amounts', truncated.
pub fn part_hints(
    total: Money,
    payer: &str,
    input: &SplitInput,
) -> Result<Vec<(Money, i64)>, ShareError> {
    if total.minor <= 0 {
        return Err(ShareError::NotPositive);
    }
    let people = input.participants();
    let amounts = match input {
        SplitInput::Equal(_) => {
            if people.is_empty() {
                return Err(ShareError::EmptySplit);
            }
            allocate_payer_first(total, payer, &people, &vec![1; people.len()])?
        }
        SplitInput::Fixed(parts) => {
            if parts.iter().any(|(_, a)| a.currency != total.currency) {
                return Err(ShareError::CurrencyMismatch);
            }
            parts.iter().map(|(_, a)| *a).collect()
        }
        SplitInput::Percent(parts) => {
            let sum: i64 = parts.iter().map(|(_, bp)| i64::from(*bp)).sum();
            if sum <= FULL_BP {
                let mut weights: Vec<u64> = parts.iter().map(|(_, bp)| u64::from(*bp)).collect();
                weights.push((FULL_BP - sum).unsigned_abs());
                let mut all = total.allocate(&weights)?;
                all.pop();
                all
            } else {
                parts
                    .iter()
                    .map(|(_, bp)| unassigned_amount(total, i64::from(*bp)))
                    .collect()
            }
        }
    };
    let complete = amounts
        .iter()
        .try_fold(Money::zero(total.currency), |s, a| s.checked_add(*a))
        .is_ok_and(|s| s == total)
        && amounts.iter().all(|a| a.minor >= 0);
    let bps: Vec<i64> = match input {
        // A percent part shows what was typed, whatever the parts add up to: re-deriving it
        // from rounded amounts could show 100 % for a split typed at 99,99 % (F50).
        SplitInput::Percent(parts) => parts.iter().map(|(_, bp)| i64::from(*bp)).collect(),
        // Complete equal or fixed parts: 10 000 bp allocated by the amounts, the payer first,
        // as the amounts themselves are, so a part's percent and its amount agree on who
        // carries the rounding (DEC-234, F51).
        _ if complete => {
            let weights: Vec<u64> = amounts.iter().map(|a| a.minor.unsigned_abs()).collect();
            allocate_payer_first(
                Money::new(FULL_BP, total.currency),
                payer,
                &people,
                &weights,
            )?
            .into_iter()
            .map(|m| m.minor)
            .collect()
        }
        _ => amounts
            .iter()
            .map(|a| {
                let bp = i128::from(a.minor) * i128::from(FULL_BP) / i128::from(total.minor);
                i64::try_from(bp).unwrap_or(i64::MAX)
            })
            .collect(),
    };
    Ok(amounts.into_iter().zip(bps).collect())
}

/// What a partial split leaves unassigned.
///
/// A hint for the split dialog: sums that leave `i64` saturate; a fixed part in another
/// currency is refused, as `split` refuses it.
pub fn remaining(total: Money, input: &SplitInput) -> Result<Remaining, ShareError> {
    Ok(match input {
        SplitInput::Equal(_) => Remaining::None,
        SplitInput::Fixed(parts) => {
            if parts
                .iter()
                .any(|(_, amount)| amount.currency != total.currency)
            {
                return Err(ShareError::CurrencyMismatch);
            }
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
            Remaining::Percent {
                bp,
                amount: unassigned_amount(total, bp),
            }
        }
    })
}

/// The money `bp` of `total` stands for, as a hint. Within 0–100 % it is the unassigned part
/// of a largest-remainder split of the total in two; the completed split, which depends on the
/// payer and on who takes the rest, may differ from it by one minor unit. Over-assigned
/// (`bp < 0`) it is the truncated excess.
fn unassigned_amount(total: Money, bp: i64) -> Money {
    if (0..=FULL_BP).contains(&bp)
        && let Ok(parts) = total.allocate(&[(FULL_BP - bp).unsigned_abs(), bp.unsigned_abs()])
    {
        return parts[1];
    }
    let amount = i128::from(total.minor) * i128::from(bp) / i128::from(FULL_BP);
    let minor = i64::try_from(amount).unwrap_or(if amount < 0 { i64::MIN } else { i64::MAX });
    Money::new(minor, total.currency)
}

/// "Equal" when the shares are an equal split of `total`, else "fixed" (DEC-200 Q3).
///
/// Order-independent, since the store may return shares in any order: with `n` shares,
/// `total = n·base + rem`, an equal split gives `rem` shares `base + 1` (the payer's among them,
/// as the payer is first in allocation order) and the rest `base`.
pub fn shown_mode(total: Money, payer: &str, shares: &[Share]) -> ShownMode {
    let Ok(n) = i64::try_from(shares.len()) else {
        return ShownMode::Fixed;
    };
    if n == 0 || shares.iter().any(|s| s.amount.currency != total.currency) {
        return ShownMode::Fixed;
    }
    let (base, rem) = (total.minor.div_euclid(n), total.minor.rem_euclid(n));
    let is_payer = |s: &Share| matches!(&s.participant, Participant::Member(id) if id == payer);
    let mut extra = 0i64;
    for share in shares {
        match share.amount.minor.checked_sub(base) {
            Some(0) if rem > 0 && is_payer(share) => return ShownMode::Fixed,
            Some(0) => {}
            Some(1) => extra += 1,
            _ => return ShownMode::Fixed,
        }
    }
    if extra == rem {
        ShownMode::Equal
    } else {
        ShownMode::Fixed
    }
}

/// The running net balance per currency between the two members (DEC-203 Q11 (1)).
///
/// Each member owes the payer of a shared entry their own share; a settlement reduces what its
/// payer owes. External shares are receivables and never enter it. Currencies are never
/// converted (DEC-202 Q7). Events run in (date, id) order; the open lists restart whenever the
/// balance is exactly zero. Balances come back ordered by currency code.
pub fn settle_up(
    members: [&str; 2],
    entries: &[SharedEntry],
    settlements: &[Settlement],
) -> Result<Vec<CurrencyBalance>, ShareError> {
    let [first, second] = members;
    let pair = Pair { first, second };
    let mut events: Vec<Event<'_>> = Vec::with_capacity(entries.len() + settlements.len());
    for entry in entries {
        events.extend(pair.entry_event(entry)?);
    }
    for settlement in settlements {
        events.push(pair.settlement_event(settlement)?);
    }
    events.sort_by(|a, b| (a.date, a.id).cmp(&(b.date, b.id)));

    let mut running: BTreeMap<CurrencyCode, (i64, Vec<String>, Vec<String>)> = BTreeMap::new();
    for event in events {
        let (net, open_entries, open_settlements) = running.entry(event.currency).or_default();
        *net = net.checked_add(event.delta).ok_or(MoneyError::Overflow)?;
        if event.settlement {
            open_settlements.push(event.id.to_owned());
        } else {
            open_entries.push(event.id.to_owned());
        }
        if *net == 0 {
            open_entries.clear();
            open_settlements.clear();
        }
    }

    running
        .into_iter()
        .map(|(currency, (net, open_entries, open_settlements))| {
            let owes = |debtor: &str, creditor: &str, minor: i64| Net::Owes {
                debtor: debtor.to_owned(),
                creditor: creditor.to_owned(),
                amount: Money::new(minor, currency),
            };
            let net = match net {
                0 => Net::Even,
                n if n > 0 => owes(second, first, n),
                n => owes(first, second, n.checked_neg().ok_or(MoneyError::Overflow)?),
            };
            Ok(CurrencyBalance {
                currency,
                net,
                open_entries,
                open_settlements,
            })
        })
        .collect()
}

/// The two members; every event is a signed change to what `second` owes `first`.
struct Pair<'m> {
    first: &'m str,
    second: &'m str,
}

impl Pair<'_> {
    /// `true` for the first member, `false` for the second, an error for anyone else.
    fn is_first(&self, id: &str) -> Result<bool, ShareError> {
        match id {
            _ if id == self.first => Ok(true),
            _ if id == self.second => Ok(false),
            _ => Err(ShareError::UnknownMember(id.to_owned())),
        }
    }

    /// The other member's share of an entry is owed to its payer; an entry with no shares
    /// has no currency and no event.
    fn entry_event<'e>(&self, entry: &'e SharedEntry) -> Result<Option<Event<'e>>, ShareError> {
        let first_paid = self.is_first(&entry.payer)?;
        let mut currency = None;
        let mut delta = 0i64;
        for share in &entry.shares {
            if *currency.get_or_insert(share.amount.currency) != share.amount.currency {
                return Err(ShareError::CurrencyMismatch);
            }
            if share.amount.minor < 0 {
                return Err(ShareError::NegativeShare(share.participant.clone()));
            }
            let Participant::Member(id) = &share.participant else {
                continue;
            };
            delta = match (self.is_first(id)?, first_paid) {
                (false, true) => delta.checked_add(share.amount.minor),
                (true, false) => delta.checked_sub(share.amount.minor),
                _ => Some(delta),
            }
            .ok_or(MoneyError::Overflow)?;
        }
        Ok(currency.map(|currency| Event {
            date: &entry.date,
            id: &entry.id,
            settlement: false,
            currency,
            delta,
        }))
    }

    /// A settlement reduces what its payer owes.
    fn settlement_event<'e>(&self, s: &'e Settlement) -> Result<Event<'e>, ShareError> {
        let first_paid = self.is_first(&s.from)?;
        if first_paid == self.is_first(&s.to)? {
            return Err(ShareError::SettlementSameMember);
        }
        if s.amount.minor <= 0 {
            return Err(ShareError::NotPositive);
        }
        let delta = if first_paid {
            s.amount.minor
        } else {
            -s.amount.minor
        };
        Ok(Event {
            date: &s.date,
            id: &s.id,
            settlement: true,
            currency: s.amount.currency,
            delta,
        })
    }
}

/// One shared entry or settlement, as a signed change to what the second member owes the first.
struct Event<'a> {
    date: &'a str,
    id: &'a str,
    settlement: bool,
    currency: CurrencyCode,
    delta: i64,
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

#[cfg(test)]
mod tests {
    use mrk_money::Currency;
    use proptest::prelude::*;

    use super::*;

    fn clp(minor: i64) -> Money {
        Money::new(minor, Currency::CLP.code)
    }

    fn member(id: &str) -> Participant {
        Participant::Member(id.to_owned())
    }

    fn shares(parts: &[(&str, i64)]) -> Vec<Share> {
        parts
            .iter()
            .map(|&(id, minor)| Share {
                participant: member(id),
                amount: clp(minor),
            })
            .collect()
    }

    fn bp_hints(total: i64, payer: &str, input: &SplitInput) -> Vec<i64> {
        part_hints(clp(total), payer, input)
            .unwrap()
            .into_iter()
            .map(|(_, bp)| bp)
            .collect()
    }

    fn ext(id: &str) -> Participant {
        Participant::External(id.to_owned())
    }

    fn two() -> Vec<String> {
        vec!["me".to_owned(), "b".to_owned()]
    }

    /// DEC-202 Q8, DEC-234: Partes iguales becomes 10 000 bp, the payer's extra point first.
    #[test]
    fn rule_weights_of_an_equal_split_sum_to_10000_payer_first() {
        let input = SplitInput::Equal(vec![member("me"), member("b"), ext("f")]);
        assert_eq!(
            rule_weights("b", &two(), &input).unwrap(),
            vec![
                (member("me"), 3_333),
                (member("b"), 3_334),
                (ext("f"), 3_333)
            ]
        );
    }

    #[test]
    fn rule_weights_of_a_percent_split_are_the_typed_points() {
        let input = SplitInput::Percent(vec![
            (member("me"), 5_000),
            (member("b"), 3_000),
            (ext("f"), 2_000),
        ]);
        assert_eq!(
            rule_weights("me", &two(), &input).unwrap(),
            vec![
                (member("me"), 5_000),
                (member("b"), 3_000),
                (ext("f"), 2_000)
            ]
        );
    }

    #[test]
    fn rule_weights_refuse_fixed_amounts_and_every_split_rule() {
        let fixed = SplitInput::Fixed(vec![(member("me"), clp(1)), (member("b"), clp(1))]);
        assert_eq!(
            rule_weights("me", &two(), &fixed),
            Err(ShareError::FixedWeights)
        );
        let short = SplitInput::Percent(vec![(member("me"), 5_000), (member("b"), 4_999)]);
        assert_eq!(
            rule_weights("me", &two(), &short),
            Err(ShareError::PercentNotHundred { sum_bp: 9_999 })
        );
        let zero = SplitInput::Percent(vec![(member("me"), 10_000), (ext("f"), 0)]);
        assert_eq!(
            rule_weights("me", &two(), &zero),
            Err(ShareError::ExternalZero("f".to_owned()))
        );
        let alone = SplitInput::Equal(vec![member("me")]);
        assert_eq!(
            rule_weights("me", &two(), &alone),
            Err(ShareError::NoSecondPerson)
        );
    }

    /// DEC-264: equal is what Partes iguales stores, the payer's extra point included.
    #[test]
    fn equal_weights_give_the_extra_point_to_the_payer() {
        let three = |a, b, c| vec![(member("me"), a), (member("b"), b), (ext("f"), c)];
        assert!(is_equal_weights(Some("me"), &three(3_334, 3_333, 3_333)));
        assert!(is_equal_weights(Some("b"), &three(3_333, 3_334, 3_333)));
        // The same points with the extra elsewhere are a typed Porcentaje.
        assert!(!is_equal_weights(Some("me"), &three(3_333, 3_333, 3_334)));
        assert!(!is_equal_weights(Some("me"), &three(3_333, 3_334, 3_333)));
        assert!(!is_equal_weights(None, &three(3_334, 3_333, 3_333)));
        let two_way = |a, b| vec![(member("me"), a), (member("b"), b)];
        assert!(is_equal_weights(Some("me"), &two_way(5_000, 5_000)));
        assert!(!is_equal_weights(Some("me"), &two_way(6_000, 4_000)));
        assert!(!is_equal_weights(Some("me"), &two_way(5_000, 4_999)));
        assert!(!is_equal_weights(Some("me"), &[]));
    }

    /// R1 F7: with several extra points (n = 6), any order of the same people is equal, as long
    /// as the payer holds one; rows stored in another order than they were split in read back
    /// the same.
    #[test]
    fn equal_weights_do_not_depend_on_the_stored_order() {
        let six = |ws: [u32; 6]| {
            ["me", "b", "f1", "f2", "f3", "f4"]
                .iter()
                .zip(ws)
                .map(|(id, w)| {
                    let who = if id.starts_with('f') {
                        ext(id)
                    } else {
                        member(id)
                    };
                    (who, w)
                })
                .collect::<Vec<_>>()
        };
        // As Partes iguales splits [me, b, f1..f4]: me, b, f1, f2 hold 1 667.
        assert!(is_equal_weights(
            Some("me"),
            &six([1_667, 1_667, 1_667, 1_667, 1_666, 1_666])
        ));
        // The same split read back in another order ([me, f1..f4, b]).
        let mut stored = six([1_667, 1_667, 1_667, 1_667, 1_666, 1_666]);
        let b = stored.remove(1);
        stored.push(b);
        assert!(is_equal_weights(Some("me"), &stored));
        // The payer without an extra point is a typed Porcentaje.
        assert!(!is_equal_weights(
            Some("me"),
            &six([1_666, 1_667, 1_667, 1_667, 1_667, 1_666])
        ));
        // One extra point too many is not even.
        assert!(!is_equal_weights(
            Some("me"),
            &six([1_667, 1_667, 1_667, 1_667, 1_667, 1_665])
        ));
        // Every weight at base or base + 1, but too many extra points (R1 F32).
        let three = vec![
            (member("me"), 3_334),
            (member("b"), 3_334),
            (ext("f"), 3_334),
        ];
        assert!(!is_equal_weights(Some("me"), &three));
    }

    /// DEC-264: equal weights post equal parts; others post their percentages.
    #[test]
    fn weights_input_posts_equal_weights_as_equal_parts() {
        let equal = vec![
            (member("me"), 3_334),
            (member("b"), 3_333),
            (ext("f"), 3_333),
        ];
        let posted = split(
            clp(1_000_000),
            "me",
            &two(),
            &weights_input(Some("me"), equal),
        )
        .unwrap();
        let amounts: Vec<i64> = posted.shares.iter().map(|s| s.amount.minor).collect();
        assert_eq!(amounts, vec![333_334, 333_333, 333_333]);
        let uneven = vec![(member("me"), 6_000), (member("b"), 4_000)];
        assert_eq!(
            weights_input(Some("me"), uneven.clone()),
            SplitInput::Percent(uneven)
        );
    }

    /// F51 (DEC-234): an equal split's extra basis point goes where its extra peso goes, to
    /// the payer, wherever the payer is listed.
    #[test]
    fn part_hints_give_the_extra_point_to_the_payer_like_the_amounts() {
        let people = || SplitInput::Equal(vec![member("ana"), member("b"), member("me")]);
        let hints = part_hints(clp(10_001), "me", &people()).unwrap();
        let amounts: Vec<i64> = hints.iter().map(|(a, _)| a.minor).collect();
        assert_eq!(amounts, vec![3_334, 3_333, 3_334]);
        assert_eq!(bp_hints(10_001, "me", &people()), vec![3_333, 3_333, 3_334]);
        assert_eq!(bp_hints(30_000, "me", &people()), vec![3_333, 3_333, 3_334]);
    }

    /// F49 (DEC-234): a percent split typed to 100 % shows its typed percents.
    #[test]
    fn part_hints_show_typed_percents_that_make_100() {
        let input = SplitInput::Percent(vec![
            (member("a"), 3_333),
            (member("b"), 3_333),
            (member("c"), 3_334),
        ]);
        assert_eq!(bp_hints(100, "a", &input), vec![3_333, 3_333, 3_334]);
    }

    /// F49 (DEC-234): complete fixed parts show 10 000 bp allocated by their amounts.
    #[test]
    fn part_hints_allocate_100_percent_over_complete_fixed_parts() {
        let input = SplitInput::Fixed(vec![
            (member("a"), clp(1)),
            (member("b"), clp(1)),
            (member("c"), clp(1)),
        ]);
        assert_eq!(bp_hints(3, "a", &input), vec![3_334, 3_333, 3_333]);
    }

    /// F50/F49: a partial percent split shows the percents typed, though its amounts round up
    /// to the total; partial fixed parts show their amounts' shares, truncated.
    #[test]
    fn part_hints_show_a_partial_split_as_typed() {
        let input = SplitInput::Percent(vec![
            (member("a"), 3_333),
            (member("b"), 3_333),
            (member("c"), 3_333),
        ]);
        assert_eq!(bp_hints(100, "a", &input), vec![3_333, 3_333, 3_333]);
        let fixed = SplitInput::Fixed(vec![(member("a"), clp(30)), (member("b"), clp(30))]);
        assert_eq!(bp_hints(100, "a", &fixed), vec![3_000, 3_000]);
    }

    /// F1: the payer's extra unit is recognised wherever the payer sits in the shares.
    #[test]
    fn shown_mode_is_equal_when_the_payer_is_not_first() {
        let total = clp(10_001);
        assert_eq!(
            shown_mode(total, "b", &shares(&[("a", 5_000), ("b", 5_001)])),
            ShownMode::Equal
        );
        assert_eq!(
            shown_mode(total, "b", &shares(&[("a", 5_001), ("b", 5_000)])),
            ShownMode::Fixed
        );
    }

    /// F5: shares may come back from the store in any order.
    #[test]
    fn shown_mode_is_equal_whatever_order_the_shares_come_back_in() {
        let total = clp(10_001);
        assert_eq!(
            shown_mode(
                total,
                "a",
                &shares(&[("a", 3_334), ("c", 3_333), ("b", 3_334)])
            ),
            ShownMode::Equal
        );
        assert_eq!(
            shown_mode(
                total,
                "a",
                &shares(&[("a", 3_333), ("b", 3_334), ("c", 3_334)])
            ),
            ShownMode::Fixed
        );
    }

    /// F2: the hint is what completing the split assigns to the unassigned percentage.
    #[test]
    fn remaining_percent_matches_what_the_completed_split_assigns() {
        let total = clp(10_001);
        let hint = remaining(total, &SplitInput::Percent(vec![(member("a"), 2_500)]));
        let done = split(
            total,
            "a",
            &["a".to_owned(), "b".to_owned()],
            &SplitInput::Percent(vec![(member("a"), 2_500), (member("b"), 7_500)]),
        )
        .unwrap();
        assert_eq!(
            hint,
            Ok(Remaining::Percent {
                bp: 7_500,
                amount: done.shares[1].amount
            })
        );
        assert_eq!(done.shares[1].amount, clp(7_501));
    }

    /// F7: stored rows that `split` and `validate_settlement` would refuse never move the balance.
    #[test]
    fn settle_up_refuses_a_settlement_of_zero_or_less_and_a_negative_share() {
        for minor in [0, -500] {
            let s = Settlement {
                id: "s1".to_owned(),
                date: "2026-12-01".to_owned(),
                from: "b".to_owned(),
                to: "a".to_owned(),
                amount: clp(minor),
            };
            assert_eq!(
                settle_up(["a", "b"], &[], &[s]),
                Err(ShareError::NotPositive),
                "{minor}"
            );
        }
        let e = SharedEntry {
            id: "e1".to_owned(),
            date: "2026-12-01".to_owned(),
            payer: "a".to_owned(),
            shares: shares(&[("a", 600), ("b", -100)]),
        };
        assert_eq!(
            settle_up(["a", "b"], &[e], &[]),
            Err(ShareError::NegativeShare(member("b")))
        );
    }

    /// F3: a fixed part in another currency never yields a remainder in the total's currency.
    #[test]
    fn remaining_refuses_a_fixed_part_in_another_currency() {
        let usd = Money::new(5_000, Currency::USD.code);
        assert_eq!(
            remaining(clp(10_000), &SplitInput::Fixed(vec![(member("a"), usd)])),
            Err(ShareError::CurrencyMismatch)
        );
    }

    /// F13, F14, F20: the edges of an equal split.
    #[test]
    fn shown_mode_needs_the_exact_sum_one_currency_and_at_least_one_share() {
        assert_eq!(
            shown_mode(clp(10_000), "a", &shares(&[("a", 5_000), ("b", 5_000)])),
            ShownMode::Equal
        );
        assert_eq!(
            shown_mode(clp(10_001), "z", &shares(&[("a", 5_000), ("b", 5_000)])),
            ShownMode::Fixed
        );
        assert_eq!(
            shown_mode(clp(10_000), "a", &shares(&[("a", 5_001), ("b", 5_001)])),
            ShownMode::Fixed
        );
        assert_eq!(shown_mode(clp(100), "a", &[]), ShownMode::Fixed);
        let usd = |minor| Money::new(minor, Currency::USD.code);
        let in_usd = [
            Share {
                participant: member("a"),
                amount: usd(5_001),
            },
            Share {
                participant: member("b"),
                amount: usd(5_000),
            },
        ];
        assert_eq!(shown_mode(clp(10_001), "a", &in_usd), ShownMode::Fixed);
    }

    /// F15: stored amounts far from an equal split never overflow.
    #[test]
    fn shown_mode_is_fixed_not_a_panic_for_extreme_amounts() {
        assert_eq!(
            shown_mode(clp(10_000), "a", &shares(&[("a", i64::MIN), ("b", 0)])),
            ShownMode::Fixed
        );
        assert_eq!(
            shown_mode(clp(10_000), "a", &shares(&[("a", i64::MAX), ("b", 0)])),
            ShownMode::Fixed
        );
    }

    /// F18: one foreign part in a mixed list is enough to refuse.
    #[test]
    fn remaining_refuses_a_fixed_list_mixing_currencies() {
        let usd = Money::new(5_000, Currency::USD.code);
        assert_eq!(
            remaining(
                clp(10_000),
                &SplitInput::Fixed(vec![(member("a"), clp(3_000)), (member("b"), usd)])
            ),
            Err(ShareError::CurrencyMismatch)
        );
    }

    /// F19: a zero member share is valid; a negative external share is not.
    #[test]
    fn settle_up_accepts_a_zero_share_and_refuses_a_negative_external_one() {
        let entry = |shares: Vec<Share>| SharedEntry {
            id: "e1".to_owned(),
            date: "2026-12-01".to_owned(),
            payer: "a".to_owned(),
            shares,
        };
        let even = settle_up(["a", "b"], &[entry(shares(&[("a", 1), ("b", 0)]))], &[]).unwrap();
        assert_eq!(even[0].net, Net::Even);
        let friend = Participant::External("f".to_owned());
        let negative = Share {
            participant: friend.clone(),
            amount: clp(-1),
        };
        assert_eq!(
            settle_up(["a", "b"], &[entry(vec![negative])], &[]),
            Err(ShareError::NegativeShare(friend))
        );
    }

    #[test]
    fn a_settlement_to_oneself_is_refused() {
        let s = Settlement {
            id: "s1".to_owned(),
            date: "2026-12-01".to_owned(),
            from: "a".to_owned(),
            to: "a".to_owned(),
            amount: clp(1),
        };
        assert_eq!(
            settle_up(["a", "b"], &[], &[s]),
            Err(ShareError::SettlementSameMember)
        );
    }

    #[test]
    fn an_entry_whose_shares_mix_currencies_is_refused() {
        let e = SharedEntry {
            id: "e1".to_owned(),
            date: "2026-12-01".to_owned(),
            payer: "a".to_owned(),
            shares: vec![
                Share {
                    participant: member("a"),
                    amount: clp(1),
                },
                Share {
                    participant: member("b"),
                    amount: Money::new(1, Currency::USD.code),
                },
            ],
        };
        assert_eq!(
            settle_up(["a", "b"], &[e], &[]),
            Err(ShareError::CurrencyMismatch)
        );
    }

    proptest! {
        /// REQ-216: an occurrence of a 3-way rule splits any confirmed amount exactly — equal
        /// parts within one unit of each other, else by the weights with `allocate`.
        #[test]
        fn a_rule_posts_exact_shares_for_any_amount(
            total in 1i64..1_000_000_000_000,
            a in 0u32..=10_000,
            b_frac in 0u32..=10_000,
            equal in any::<bool>(),
        ) {
            let b = (10_000 - a) * b_frac / 10_000;
            let f = 10_000 - a - b;
            prop_assume!(f > 0);
            let input = if equal {
                SplitInput::Equal(vec![member("me"), member("b"), ext("f")])
            } else {
                SplitInput::Percent(vec![(member("me"), a), (member("b"), b), (ext("f"), f)])
            };
            // The generated weights are always valid: a refusal here is a bug (R1 F4).
            let weights = rule_weights("me", &two(), &input);
            prop_assert!(weights.is_ok(), "rule_weights refused {:?}: {:?}", input, weights);
            let weights = weights.unwrap();
            prop_assert_eq!(weights.iter().map(|(_, w)| i64::from(*w)).sum::<i64>(), 10_000);
            let posted = split(clp(total), "me", &two(), &weights_input(Some("me"), weights.clone()));
            let posted = match posted {
                Ok(posted) => posted,
                // A friend's part of a tiny amount may round to zero: refused, never wrong
                // (N-205). Any other refusal is a bug.
                Err(ShareError::ExternalZero(_)) => return Ok(()),
                Err(e) => return Err(TestCaseError::fail(format!("refused: {e:?}"))),
            };
            let amounts: Vec<i64> = posted.shares.iter().map(|s| s.amount.minor).collect();
            prop_assert_eq!(amounts.iter().sum::<i64>(), total);
            if equal {
                let (max, min) = (amounts.iter().max().unwrap(), amounts.iter().min().unwrap());
                prop_assert!(max - min <= 1);
                // The payer ("me", first) holds the extra unit when there is one.
                prop_assert_eq!(amounts[0], *max);
            } else {
                let points: Vec<u64> = weights.iter().map(|(_, w)| u64::from(*w)).collect();
                let want: Vec<i64> =
                    clp(total).allocate(&points).unwrap().iter().map(|m| m.minor).collect();
                prop_assert_eq!(amounts, want);
            }
        }

        /// F12: the percent hint is within one minor unit of what completing the split gives
        /// the rest, whoever pays.
        #[test]
        fn the_percent_hint_is_within_one_unit_of_the_completed_split(
            total in 1i64..1_000_000_000,
            bp_a in 0u32..=10_000,
            a_pays in any::<bool>(),
        ) {
            let payer = if a_pays { "a" } else { "b" };
            let Ok(Remaining::Percent { amount, .. }) =
                remaining(clp(total), &SplitInput::Percent(vec![(member("a"), bp_a)]))
            else {
                panic!("percent input gives a percent hint");
            };
            let done = split(
                clp(total),
                payer,
                &["a".to_owned(), "b".to_owned()],
                &SplitInput::Percent(vec![(member("a"), bp_a), (member("b"), 10_000 - bp_a)]),
            )
            .unwrap();
            prop_assert!((amount.minor - done.shares[1].amount.minor).abs() <= 1);
        }
    }
}
