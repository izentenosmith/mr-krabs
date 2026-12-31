//! The household part of an expense (M3 K1): its split between members and friends
//! (DEC-200 Q3, DEC-201 Q5), resolved against the stored members, friends and receivables and
//! computed by `mrk_domain::share`; its attribution (DEC-201 Q6); and the split read back.
//! Every amount is computed in `mrk-domain`; core only loads rows, resolves ids and stores.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::report::Scope;
use mrk_domain::{
    EntryKind, JournalEntry, Leg, Participant, Posting, Remaining, Share, ShareError, ShownMode,
    Split, SplitInput, StoredLeg, normalize_name, part_hints, payer_of, remaining, rule_weights,
    shown_mode, split, weights_input, with_receivable,
};
use mrk_money::{Currency, Money, format_percent_es_cl, parse_percent_es_cl};
use mrk_store::{AccountRow, EntryShareRow, ParticipantRow};

use crate::FieldReason;
use crate::api::{
    self, CategoryTxInput, PercentDto, RemainderKind, ShareDto, ShareMode, SplitDto,
    SplitPreviewDto, SplitPreviewInput, SplitPreviewPartDto,
};
use crate::household::NAME_MAX;
use crate::support::{check_id, currency_code, field_error, new_id, parse_amount, wire};
use crate::{ApiError, App, ErrorCode, MoneyDto};

/// `account.system_role` of the "Por cobrar" accounts (DEC-201 Q5).
pub(crate) const RECEIVABLE: &str = "receivable";
/// The name core gives a receivable it creates.
const RECEIVABLE_NAME: &str = "Por cobrar";

pub(crate) fn is_category(leg: &StoredLeg) -> bool {
    matches!(leg.posting.leg, Leg::Category(_))
}

/// The shares of an expense, none below zero, add up to what it spent. `legs` with the friends'
/// part back in the category. One without shares has nothing to add up.
pub(crate) fn add_up(shares: &[EntryShareRow], legs: &[StoredLeg]) -> Result<bool, ApiError> {
    let Some(first) = shares.first() else {
        return Ok(true);
    };
    let currency = currency_code(&first.currency_code)?;
    let mut parts = Vec::new();
    for s in shares {
        parts.push(Money::new(s.amount_minor, currency_code(&s.currency_code)?));
    }
    let spent = legs.iter().filter(|l| is_category(l));
    let zero = Money::zero(currency);
    let shared = parts.into_iter().try_fold(zero, Money::checked_add);
    let spent = spent
        .map(|l| l.posting.amount)
        .try_fold(zero, Money::checked_add);
    Ok(match (shared, spent) {
        (Ok(shared), Ok(spent)) => {
            shared == spent && spent.minor > 0 && shares.iter().all(|s| s.amount_minor >= 0)
        }
        _ => false,
    })
}

/// A split as [`App::check_split`] leaves it: the parts resolved, and the computed shares or
/// why the split is not complete yet.
struct CheckedSplit {
    payer: String,
    domain: SplitInput,
    new_participants: Vec<ParticipantRow>,
    outcome: Result<Split, ApiError>,
}

/// What an expense or income carries besides its two legs.
#[derive(Default)]
pub(crate) struct HouseholdPart {
    /// The paying account's owner, when the entry is shared.
    pub(crate) payer: Option<String>,
    pub(crate) attributed: Option<String>,
    pub(crate) split: Option<PlannedSplit>,
}

/// A computed split, ready to store.
pub(crate) struct PlannedSplit {
    pub(crate) shares: Vec<Share>,
    pub(crate) external_total: Money,
    /// Friends typed by name who are not stored yet.
    pub(crate) new_participants: Vec<ParticipantRow>,
    /// The receivable the friends' part posts to, when there is one.
    pub(crate) receivable: Option<Receivable>,
}

/// A recurring rule's weights in basis points, by person, and the friends typed by name who
/// are not stored yet (stored with the rule).
#[derive(Default)]
pub(crate) struct RuleWeights {
    pub(crate) weights: Vec<(Participant, u32)>,
    pub(crate) new_participants: Vec<ParticipantRow>,
}

pub(crate) struct Receivable {
    pub(crate) account: AccountRow,
    /// Not stored yet (created on first need) or stored archived (unarchived on reuse).
    pub(crate) write: bool,
}

impl HouseholdPart {
    /// The entry's postings: its two legs, or three when friends share it.
    pub(crate) fn postings(&self, entry: &JournalEntry) -> Result<Vec<Posting>, ApiError> {
        match self
            .split
            .as_ref()
            .and_then(|s| Some((s, s.receivable.as_ref()?)))
        {
            Some((s, r)) => with_receivable(entry, s.external_total, &r.account.id).map_err(|_| {
                split_error(FieldReason::NoHouseholdPart, "the household keeps no part")
            }),
            None => Ok(entry.postings().to_vec()),
        }
    }
}

impl App {
    /// Checks the household fields of `input` against its checked entry and resolves them
    /// (DEC-203 Q11 (2)(5), DEC-201 Q6). The entry must already be valid.
    pub(crate) fn household_part(
        &self,
        input: Option<&CategoryTxInput>,
        entry: &JournalEntry,
        kind: EntryKind,
    ) -> Result<HouseholdPart, ApiError> {
        let Some(c) = input else {
            return Ok(HouseholdPart::default());
        };
        if c.split.is_some() && c.attributed_member_id.is_some() {
            return Err(field_error(
                ErrorCode::Validation,
                "attributedMemberId",
                FieldReason::NotWithSplit,
                "a shared expense is not attributed",
            ));
        }
        let mut part = HouseholdPart::default();
        if let Some(member) = &c.attributed_member_id {
            if kind != EntryKind::Expense {
                return Err(field_error(
                    ErrorCode::Validation,
                    "attributedMemberId",
                    FieldReason::NotAllowed,
                    "only an expense is attributed",
                ));
            }
            if check_id(member).is_err() || !self.store.members()?.iter().any(|m| &m.id == member) {
                return Err(field_error(
                    ErrorCode::Validation,
                    "attributedMemberId",
                    FieldReason::Unknown,
                    "no such member",
                ));
            }
            part.attributed = Some(member.clone());
        }
        if let Some(input) = &c.split {
            let account_id = match &entry.account_leg.leg {
                mrk_domain::Leg::Account(a) => a.clone(),
                _ => return Err(ApiError::internal("an expense's account leg")),
            };
            let account = self
                .store
                .account(&account_id)?
                .ok_or_else(|| ApiError::internal("the entry was validated"))?;
            let total = entry.counter_leg.amount;
            let (payer, planned) = self.plan_split(&account, kind, total, input)?;
            part.payer = Some(payer);
            part.split = Some(planned);
        }
        Ok(part)
    }

    /// Resolves and computes a split of `total` paid from `account`; answers the payer.
    pub(crate) fn plan_split(
        &self,
        account: &AccountRow,
        kind: EntryKind,
        total: Money,
        input: &api::SplitInput,
    ) -> Result<(String, PlannedSplit), ApiError> {
        let checked = self.check_split(account, kind, total, input)?;
        let (payer, new_participants) = (checked.payer, checked.new_participants);
        let computed = checked.outcome?;
        let receivable = if computed.external_total.is_zero() {
            None
        } else {
            Some(self.receivable_for(account, &payer)?)
        };
        Ok((
            payer,
            PlannedSplit {
                shares: computed.shares,
                external_total: computed.external_total,
                new_participants,
                receivable,
            },
        ))
    }

    /// Checks a split of `total` paid from `account` the one way both `split_preview` and the
    /// commit do (N2, F5, F15). An error about one part, or a malformed split, is the outer
    /// error; a split that is not complete as a whole (missing/over, percent not 100, no second
    /// person, no member, the household keeping no part) is the inner one, which the preview
    /// answers as `isValid: false` and the commit refuses.
    fn check_split(
        &self,
        account: &AccountRow,
        kind: EntryKind,
        total: Money,
        input: &api::SplitInput,
    ) -> Result<CheckedSplit, ApiError> {
        let scope = paying_scope(account);
        let payer = payer_of(kind, &scope).map_err(share_error)?;
        let members: Vec<String> = self.store.members()?.into_iter().map(|m| m.id).collect();
        let (domain, new_participants) = self.resolve(input, total)?;
        let outcome = match split(total, &payer, &members, &domain) {
            Ok(s) if s.member_total.is_zero() && !s.external_total.is_zero() => Err(split_error(
                FieldReason::NoHouseholdPart,
                "the household keeps no part",
            )),
            Ok(s) => Ok(s),
            Err(
                e @ (ShareError::FixedMismatch { .. }
                | ShareError::PercentNotHundred { .. }
                | ShareError::NoSecondPerson
                | ShareError::NoMember),
            ) => Err(split_refused(e, &domain)),
            Err(e) => return Err(split_refused(e, &domain)),
        };
        Ok(CheckedSplit {
            payer,
            domain,
            new_participants,
            outcome,
        })
    }

    /// The split as typed, with friends resolved to ids: an existing one by id or by name
    /// (ignoring case and accents), else a new one created with the entry (DEC-201 Q5).
    fn resolve(
        &self,
        input: &api::SplitInput,
        total: Money,
    ) -> Result<(SplitInput, Vec<ParticipantRow>), ApiError> {
        let currency = Currency::built_in(total.currency.as_str())
            .ok_or_else(|| ApiError::internal("a stored currency is built in"))?;
        let stored = self.store.participants()?;
        // Looked up once, not per part: 10 000 named parts stay linear (F23).
        let known_ids: BTreeSet<&str> = stored.iter().map(|s| s.id.as_str()).collect();
        let mut by_key: BTreeMap<String, String> = BTreeMap::new();
        for s in &stored {
            by_key
                .entry(participant_key(&s.name))
                .or_insert_with(|| s.id.clone());
        }
        let mut new: Vec<ParticipantRow> = Vec::new();
        let mut people = Vec::with_capacity(input.parts.len());
        for (i, p) in input.parts.iter().enumerate() {
            let who = match (&p.member_id, &p.participant_id, &p.new_participant_name) {
                (Some(m), None, None) => Participant::Member(m.clone()),
                (None, Some(id), None) => {
                    if check_id(id).is_err() || !known_ids.contains(id.as_str()) {
                        return Err(part_error(
                            i,
                            FieldReason::UnknownParticipant,
                            "no such participant",
                        ));
                    }
                    Participant::External(id.clone())
                }
                (None, None, Some(name)) => {
                    let name = name.trim();
                    let key = participant_key(name);
                    // A name with no visible character is no name (F20).
                    if key.is_empty() || name.chars().count() > NAME_MAX {
                        return Err(part_error(
                            i,
                            FieldReason::InvalidName,
                            "a participant name is required",
                        ));
                    }
                    let id = by_key
                        .entry(key)
                        .or_insert_with(|| {
                            let row = ParticipantRow {
                                id: new_id(),
                                name: name.to_owned(),
                            };
                            let id = row.id.clone();
                            new.push(row);
                            id
                        })
                        .clone();
                    Participant::External(id)
                }
                _ => {
                    return Err(part_error(
                        i,
                        FieldReason::InvalidPart,
                        "a part names exactly one person",
                    ));
                }
            };
            people.push((i, who, p.value.as_deref()));
        }
        let domain = match input.mode {
            ShareMode::Equal => SplitInput::Equal(people.into_iter().map(|(_, p, _)| p).collect()),
            ShareMode::Percent => SplitInput::Percent(
                people
                    .into_iter()
                    .map(|(i, p, v)| {
                        let bp = parse_percent_es_cl(required(i, v)?).map_err(|_| {
                            part_error(i, FieldReason::InvalidPercent, "not a percentage")
                        })?;
                        Ok((p, bp))
                    })
                    .collect::<Result<_, ApiError>>()?,
            ),
            ShareMode::Fixed => SplitInput::Fixed(
                people
                    .into_iter()
                    .map(|(i, p, v)| {
                        let amount =
                            parse_amount("split", required(i, v)?, currency).map_err(|_| {
                                part_error(i, FieldReason::InvalidAmount, "not an amount")
                            })?;
                        Ok((p, amount))
                    })
                    .collect::<Result<_, ApiError>>()?,
            ),
        };
        Ok((domain, new))
    }

    /// The recorded friend that a typed name means.
    pub(crate) fn participant_named(&self, name: &str) -> Result<Option<String>, ApiError> {
        let key = participant_key(name.trim());
        let mut stored = self.store.participants()?.into_iter();
        Ok(stored
            .find(|p| participant_key(&p.name) == key)
            .map(|p| p.id))
    }

    /// A recurring rule's weights (DEC-202 Q8): the split `input` makes of 10 000 basis points
    /// when the rule is paid from `account`, checked by the rules a shared expense is checked
    /// with and refused with the same keys; friends typed by name resolve as for an expense
    /// (the new ones come back to be stored with the rule). Montos fijos has no weights
    /// (N-204).
    pub(crate) fn rule_weights(
        &self,
        account: &AccountRow,
        input: &api::SplitInput,
    ) -> Result<RuleWeights, ApiError> {
        if matches!(input.mode, ShareMode::Fixed) {
            return Err(share_error(ShareError::FixedWeights));
        }
        let payer = payer_of(EntryKind::Expense, &paying_scope(account)).map_err(share_error)?;
        let members: Vec<String> = self.store.members()?.into_iter().map(|m| m.id).collect();
        let currency = crate::support::currency_code(&account.currency_code)?;
        // The total only gives `resolve` a currency: equal and percent parts carry no amount.
        let (domain, new_participants) = self.resolve(input, Money::zero(currency))?;
        let weights =
            rule_weights(&payer, &members, &domain).map_err(|e| split_refused(e, &domain))?;
        let kept = |member: bool| {
            weights
                .iter()
                .any(|(p, bp)| matches!(p, Participant::Member(_)) == member && *bp > 0)
        };
        if !kept(true) && kept(false) {
            return Err(split_error(
                FieldReason::NoHouseholdPart,
                "the household keeps no part",
            ));
        }
        Ok(RuleWeights {
            weights,
            new_participants,
        })
    }

    /// Who pays an expense from `account_id` (its owner, when it is a personal account);
    /// `None` when it would not be shared: a household or unknown account.
    pub(crate) fn payer_of_account(&self, account_id: &str) -> Result<Option<String>, ApiError> {
        Ok(self
            .store
            .account(account_id)?
            .and_then(|a| payer_of(EntryKind::Expense, &paying_scope(&a)).ok()))
    }

    /// The payer's "Por cobrar" in the entry's currency: the live one, else a new one with
    /// the paying account's scope, owner and visibility (DEC-201 Q5).
    fn receivable_for(&self, paying: &AccountRow, owner: &str) -> Result<Receivable, ApiError> {
        let found = self.store.accounts()?.into_iter().find(|a| {
            a.system_role.as_deref() == Some(RECEIVABLE)
                && a.owner_member_id.as_deref() == Some(owner)
                && a.currency_code == paying.currency_code
        });
        Ok(match found {
            Some(a) if a.is_archived => Receivable {
                account: AccountRow {
                    is_archived: false,
                    ..a
                },
                write: true,
            },
            Some(a) => Receivable {
                account: a,
                write: false,
            },
            None => Receivable {
                account: AccountRow {
                    id: new_id(),
                    name: RECEIVABLE_NAME.to_owned(),
                    kind: wire(api::AccountKind::OtherAsset),
                    currency_code: paying.currency_code.clone(),
                    scope: paying.scope.clone(),
                    owner_member_id: Some(owner.to_owned()),
                    // Both members see what a friend owes, not its entries (DEC-211).
                    visibility: wire(api::Visibility::SharedSummary),
                    institution: None,
                    number_mask: None,
                    credit_limit_minor: None,
                    statement_day: None,
                    due_day: None,
                    linked_account_id: None,
                    is_archived: false,
                    sort_order: 0,
                    system_role: Some(RECEIVABLE.to_owned()),
                    usual_split_json: None,
                },
                write: true,
            },
        })
    }

    /// The dialog's live split (DEC-203 Q10): each part's amount and share, the remainder
    /// and whether the split can be saved. Writes nothing; friends typed by name are not
    /// created.
    pub(crate) fn preview(&self, input: &SplitPreviewInput) -> Result<SplitPreviewDto, ApiError> {
        check_id(&input.account_id)?;
        let account = self.store.account(&input.account_id)?.ok_or_else(|| {
            field_error(
                ErrorCode::NotFound,
                "accountId",
                FieldReason::NotFound,
                "no such account",
            )
        })?;
        let currency = Currency::built_in(&input.amount.currency).ok_or_else(|| {
            field_error(
                ErrorCode::Validation,
                "amount",
                FieldReason::UnsupportedCurrency,
                "unsupported currency",
            )
        })?;
        if currency.code.as_str() != account.currency_code {
            return Err(field_error(
                ErrorCode::CurrencyMismatch,
                "amount",
                FieldReason::CurrencyMismatch,
                "the amount is not in the account's currency",
            ));
        }
        let total = parse_amount("amount", &input.amount.amount, currency)?;
        if total.minor <= 0 {
            return Err(field_error(
                ErrorCode::Validation,
                "amount",
                FieldReason::InvalidAmount,
                "the amount must be positive",
            ));
        }
        let checked = self.check_split(&account, EntryKind::Expense, total, &input.split)?;
        let (payer, domain) = (checked.payer, checked.domain);
        let is_valid = checked.outcome.is_ok();
        let hints = part_hints(total, &payer, &domain).map_err(share_error)?;
        let remainder = match remaining(total, &domain).map_err(share_error)? {
            Remaining::None => Money::zero(total.currency),
            Remaining::Fixed(m) | Remaining::Percent { amount: m, .. } => m,
        };
        let parts = input
            .split
            .parts
            .iter()
            .zip(hints)
            .map(|(p, (amount, bp))| SplitPreviewPartDto {
                member_id: p.member_id.clone(),
                participant_id: p.participant_id.clone(),
                new_participant_name: p.new_participant_name.clone(),
                amount: MoneyDto::from_money(amount),
                percent: PercentDto::from_bp(i32::try_from(bp).unwrap_or(i32::MAX)),
            })
            .collect();
        Ok(SplitPreviewDto {
            total: MoneyDto::from_money(total),
            parts,
            // Unsigned, with the side it falls on (X-200 a): > 0 missing, < 0 over.
            remainder_kind: match remainder.minor.signum() {
                1 => Some(RemainderKind::Missing),
                -1 => Some(RemainderKind::Over),
                _ => None,
            },
            remainder: MoneyDto::from_money(if remainder.minor < 0 {
                remainder.checked_neg().map_err(ApiError::internal)?
            } else {
                remainder
            }),
            is_valid,
        })
    }

    /// A `memberId` filter names a member: `VALIDATION` when it is no id, `NOT_FOUND` when
    /// no member has it.
    pub(crate) fn check_member_filter(&self, id: &str) -> Result<(), ApiError> {
        if check_id(id).is_err() {
            return Err(field_error(
                ErrorCode::Validation,
                "memberId",
                FieldReason::Invalid,
                "memberId is not a UUID",
            ));
        }
        if !self.store.members()?.iter().any(|m| m.id == id) {
            return Err(ApiError::new(ErrorCode::NotFound, "no such member"));
        }
        Ok(())
    }

    /// Ids of every receivable account (live or archived).
    pub(crate) fn receivable_ids(&self) -> Result<Vec<String>, ApiError> {
        Ok(self
            .store
            .accounts()?
            .into_iter()
            .filter(|a| a.system_role.as_deref() == Some(RECEIVABLE))
            .map(|a| a.id)
            .collect())
    }

    /// The shares of one live entry (none when the entry is deleted), read by its id: a detail
    /// or an edit reads one entry's shares, not every share (F25, DEC-236).
    pub(crate) fn shares_of(&self, entry_id: &str) -> Result<Vec<EntryShareRow>, ApiError> {
        Ok(self.store.entry_shares_of(&[entry_id.to_owned()])?)
    }

    /// A shared expense's split as read back (`equal` when equal parts reproduce it,
    /// DEC-200 Q3); `None` when it has no shares.
    pub(crate) fn split_dto(
        &self,
        rows: &[EntryShareRow],
        total: Money,
        payer: Option<&str>,
    ) -> Result<Option<SplitDto>, ApiError> {
        if rows.is_empty() {
            return Ok(None);
        }
        let names = self.store.participants()?;
        let mut shares = Vec::with_capacity(rows.len());
        let mut domain = Vec::with_capacity(rows.len());
        for r in rows {
            let amount = share_money(r)?;
            domain.push(Share {
                participant: participant_of(r)?,
                amount,
            });
            shares.push(ShareDto {
                id: r.id.clone(),
                member_id: r.member_id.clone(),
                participant_id: r.participant_id.clone(),
                participant_name: r
                    .participant_id
                    .as_ref()
                    .and_then(|p| names.iter().find(|n| &n.id == p).map(|n| n.name.clone())),
                amount: MoneyDto::from_money(amount),
                settled_entry_id: r.settled_entry_id.clone(),
            });
        }
        let mode = match shown_mode(total, payer.unwrap_or_default(), &domain) {
            ShownMode::Equal => ShareMode::Equal,
            ShownMode::Fixed => ShareMode::Fixed,
        };
        Ok(Some(SplitDto { mode, shares }))
    }
}

/// The split an occurrence of a rule with `weights` posts, in the shape `tx_create` takes:
/// equal parts when the weights are an equal split for `payer`, else the weights as
/// percentages (DEC-264). Its amounts are then computed as any shared expense's are.
pub(crate) fn posting_split(
    payer: Option<&str>,
    weights: Vec<(Participant, u32)>,
) -> Result<api::SplitInput, ApiError> {
    let part = |who: Participant, value: Option<String>| {
        let (member_id, participant_id) = match who {
            Participant::Member(m) => (Some(m), None),
            Participant::External(p) => (None, Some(p)),
        };
        api::SharePartInput {
            member_id,
            participant_id,
            new_participant_name: None,
            value,
        }
    };
    Ok(match weights_input(payer, weights) {
        SplitInput::Equal(people) => api::SplitInput {
            mode: ShareMode::Equal,
            parts: people.into_iter().map(|p| part(p, None)).collect(),
        },
        SplitInput::Percent(parts) => api::SplitInput {
            mode: ShareMode::Percent,
            parts: parts
                .into_iter()
                .map(|(p, bp)| part(p, Some(format_percent_es_cl(bp))))
                .collect(),
        },
        SplitInput::Fixed(_) => return Err(ApiError::internal("a rule's weights are not fixed")),
    })
}

/// Stores a new entry's shares.
pub(crate) fn insert_shares(
    w: &mrk_store::Write<'_>,
    entry_id: &str,
    shares: &[Share],
    vis: mrk_store::Visibility,
) -> Result<(), ApiError> {
    for share in shares {
        w.insert_share(&share_row(entry_id, share), vis)?;
    }
    Ok(())
}

/// The scope of the account an expense is paid from, as the share rules read it.
pub(crate) fn paying_scope(account: &AccountRow) -> Scope {
    match account.owner_member_id.clone() {
        Some(owner) if account.scope == "personal" => Scope::Personal { owner },
        _ => Scope::Household,
    }
}

/// A percent or fixed part's value, which those modes require.
fn required(i: usize, v: Option<&str>) -> Result<&str, ApiError> {
    v.ok_or_else(|| {
        part_error(
            i,
            FieldReason::ValueRequired,
            "a percent or fixed part needs a value",
        )
    })
}

/// A stored share as money.
pub(crate) fn share_money(r: &EntryShareRow) -> Result<Money, ApiError> {
    Ok(Money::new(
        r.amount_minor,
        crate::support::currency_code(&r.currency_code)?,
    ))
}

/// Who a stored share belongs to.
pub(crate) fn participant_of(r: &EntryShareRow) -> Result<Participant, ApiError> {
    match (&r.member_id, &r.participant_id) {
        (Some(m), None) => Ok(Participant::Member(m.clone())),
        (None, Some(p)) => Ok(Participant::External(p.clone())),
        _ => Err(ApiError::internal(format!("malformed share {}", r.id))),
    }
}

/// A share to store for `entry_id`.
pub(crate) fn share_row(entry_id: &str, s: &Share) -> EntryShareRow {
    let (member_id, participant_id) = match &s.participant {
        Participant::Member(m) => (Some(m.clone()), None),
        Participant::External(p) => (None, Some(p.clone())),
    };
    EntryShareRow {
        id: new_id(),
        entry_id: entry_id.to_owned(),
        member_id,
        participant_id,
        amount_minor: s.amount.minor,
        currency_code: s.amount.currency.to_string(),
        settled_entry_id: None,
    }
}

/// `VALIDATION` on `split` with `errors.field.<reason>`. Messages name no amount or name
/// (DEC-202 Q9).
pub(crate) fn split_error(reason: FieldReason, message: &str) -> ApiError {
    field_error(ErrorCode::Validation, "split", reason, message)
}

/// `VALIDATION` on the part at index `i` of the parts sent, `split.parts.<i>` (X-206).
fn part_error(i: usize, reason: FieldReason, message: &str) -> ApiError {
    field_error(
        ErrorCode::Validation,
        &format!("split.parts.{i}"),
        reason,
        message,
    )
}

/// A split rule's refusal: on the part it names when it names one (X-206), else on `split`
/// (an unknown payer is not a part).
fn split_refused(e: ShareError, input: &SplitInput) -> ApiError {
    let (who, reason, message) = match &e {
        ShareError::NegativeShare(p) => (p.clone(), FieldReason::Negative, "a share is negative"),
        ShareError::UnknownMember(id) => (
            Participant::Member(id.clone()),
            FieldReason::UnknownMember,
            "no such member",
        ),
        ShareError::ExternalZero(id) => (
            Participant::External(id.clone()),
            FieldReason::ExternalZero,
            "a friend's share is zero",
        ),
        _ => return share_error(e),
    };
    let Some(i) = input.participants().iter().position(|q| **q == who) else {
        return share_error(e);
    };
    tracing::debug!(rule = reason.as_str(), part = i, "split refused");
    part_error(i, reason, message)
}

/// A split rule's refusal on `split`; the reason says which rule, never an amount.
pub(crate) fn share_error(e: ShareError) -> ApiError {
    tracing::debug!(rule = ?std::mem::discriminant(&e), "split refused");
    let (reason, message) = match e {
        ShareError::NotAnExpense => (FieldReason::NotAnExpense, "only an expense can be shared"),
        ShareError::HouseholdAccount => (
            FieldReason::HouseholdAccount,
            "an expense paid from a household account cannot be shared",
        ),
        ShareError::NotPositive => (FieldReason::NotPositive, "the amount must be positive"),
        ShareError::EmptySplit => (FieldReason::Empty, "a split needs at least one participant"),
        ShareError::NoSecondPerson => {
            (FieldReason::NoSecondPerson, "a split needs a second person")
        }
        ShareError::NoMember => (FieldReason::NoMember, "a split needs a household member"),
        ShareError::DuplicateParticipant(_) => {
            (FieldReason::Duplicate, "a participant appears twice")
        }
        ShareError::UnknownMember(_) => (FieldReason::UnknownMember, "no such member"),
        ShareError::NegativeShare(_) => (FieldReason::Negative, "a share is negative"),
        ShareError::ExternalZero(_) => (FieldReason::ExternalZero, "a friend's share is zero"),
        ShareError::PercentNotHundred { .. } => (
            FieldReason::PercentNotHundred,
            "percentages must add up to 100",
        ),
        ShareError::FixedMismatch { remainder } if remainder.minor > 0 => (
            FieldReason::Missing,
            "the shares leave part of the amount unassigned",
        ),
        ShareError::FixedMismatch { .. } => (
            FieldReason::Over,
            "the shares add up to more than the amount",
        ),
        ShareError::CurrencyMismatch => (
            FieldReason::CurrencyMismatch,
            "a share is in another currency",
        ),
        ShareError::FixedWeights => (
            FieldReason::FixedNotAllowed,
            "a recurring rule is split by percentages, not fixed amounts",
        ),
        ShareError::SettlementSameMember | ShareError::SettlementNotPersonal => {
            (FieldReason::Invalid, "not a split")
        }
        ShareError::Money(_) => (FieldReason::OutOfRange, "the amount is out of range"),
    };
    split_error(reason, message)
}

/// The key a friend's name is matched by: the category-name key (case, accents, spaces)
/// with invisible characters left out, so a name differing only by a zero-width, bidi
/// control, filler or combining character is the same friend, and one with no visible
/// character is empty (F20, F40). Typed names (`resolve`) and renames use the same key.
pub(crate) fn participant_key(name: &str) -> String {
    let visible: String = name.chars().filter(|c| !is_invisible(*c)).collect();
    normalize_name(&visible)
}

/// Characters that draw nothing: Unicode's default-ignorable code points (zero-width spaces
/// and joiners, bidi marks, embeddings and isolates, word joiners and deprecated format
/// characters, the BOM, soft hyphen, combining grapheme joiner, variation selectors, Hangul
/// and Khmer fillers, Mongolian selectors, musical format characters, tags) and the
/// interlinear annotation marks (F40, F48).
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{AD}'
            | '\u{34F}'
            | '\u{61C}'
            | '\u{115F}'..='\u{1160}'
            | '\u{17B4}'..='\u{17B5}'
            | '\u{180B}'..='\u{180F}'
            | '\u{200B}'..='\u{200F}'
            | '\u{202A}'..='\u{202E}'
            | '\u{2060}'..='\u{206F}'
            | '\u{3164}'
            | '\u{FE00}'..='\u{FE0F}'
            | '\u{FEFF}'
            | '\u{FFA0}'
            | '\u{FFF0}'..='\u{FFFB}'
            | '\u{1BCA0}'..='\u{1BCA3}'
            | '\u{1D173}'..='\u{1D17A}'
            | '\u{E0000}'..='\u{E0FFF}'
    )
}
