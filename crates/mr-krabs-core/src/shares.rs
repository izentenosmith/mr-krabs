//! The household part of an expense (M3 K1): its split between members and friends
//! (DEC-200 Q3, DEC-201 Q5), resolved against the stored members, friends and receivables and
//! computed by `mrk_domain::share`; its attribution (DEC-201 Q6); and the split read back.
//! Every amount is computed in `mrk-domain`; core only loads rows, resolves ids and stores.

use std::collections::BTreeMap;

use mrk_domain::report::Scope;
use mrk_domain::{
    EntryKind, JournalEntry, Participant, Posting, Remaining, ReportPosting, ReportShare, Share,
    ShareError, ShownMode, SplitInput, normalize_name, part_hints, payer_of, remaining, shown_mode,
    split, with_receivable,
};
use mrk_money::{Currency, Money, parse_percent_es_cl};
use mrk_store::{AccountRow, EntryFilter, EntryRow, EntryShareRow, ParticipantRow};

use crate::api::{
    self, CategoryTxInput, PercentDto, RemainderKind, ShareDto, ShareMode, SplitDto,
    SplitPreviewDto, SplitPreviewInput, SplitPreviewPartDto, View,
};
use crate::household::NAME_MAX;
use crate::reports::report_share;
use crate::support::{check_id, field_error, new_id, parse_amount, stored_leg, wire};
use crate::{ApiError, App, ErrorCode, MoneyDto};

/// `account.system_role` of the "Por cobrar" accounts (DEC-201 Q5).
pub(crate) const RECEIVABLE: &str = "receivable";
/// The name core gives a receivable it creates.
const RECEIVABLE_NAME: &str = "Por cobrar";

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
            Some((s, r)) => with_receivable(entry, s.external_total, &r.account.id)
                .map_err(|_| split_error("noHouseholdPart", "the household keeps no part")),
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
                "notWithSplit",
                "a shared expense is not attributed",
            ));
        }
        let mut part = HouseholdPart::default();
        if let Some(member) = &c.attributed_member_id {
            if kind != EntryKind::Expense {
                return Err(field_error(
                    ErrorCode::Validation,
                    "attributedMemberId",
                    "notAllowed",
                    "only an expense is attributed",
                ));
            }
            if check_id(member).is_err() || !self.store.members()?.iter().any(|m| &m.id == member) {
                return Err(field_error(
                    ErrorCode::Validation,
                    "attributedMemberId",
                    "unknown",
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
        let scope = paying_scope(account);
        let payer = payer_of(kind, &scope).map_err(share_error)?;
        let members: Vec<String> = self.store.members()?.into_iter().map(|m| m.id).collect();
        let (domain_input, new_participants) = self.resolve(input, total)?;
        let computed = split(total, &payer, &members, &domain_input).map_err(share_error)?;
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
        let mut new: Vec<ParticipantRow> = Vec::new();
        let mut people = Vec::with_capacity(input.parts.len());
        for p in &input.parts {
            let who = match (&p.member_id, &p.participant_id, &p.new_participant_name) {
                (Some(m), None, None) => Participant::Member(m.clone()),
                (None, Some(id), None) => {
                    if check_id(id).is_err() || !stored.iter().any(|s| &s.id == id) {
                        return Err(split_error("unknownParticipant", "no such participant"));
                    }
                    Participant::External(id.clone())
                }
                (None, None, Some(name)) => {
                    let name = name.trim();
                    if name.is_empty() || name.chars().count() > NAME_MAX {
                        return Err(split_error("invalidName", "a participant name is required"));
                    }
                    let key = normalize_name(name);
                    let found = stored
                        .iter()
                        .chain(new.iter())
                        .find(|s| normalize_name(&s.name) == key)
                        .map(|s| s.id.clone());
                    let id = found.unwrap_or_else(|| {
                        let row = ParticipantRow {
                            id: new_id(),
                            name: name.to_owned(),
                        };
                        let id = row.id.clone();
                        new.push(row);
                        id
                    });
                    Participant::External(id)
                }
                _ => {
                    return Err(split_error(
                        "invalidPart",
                        "a part names exactly one person",
                    ));
                }
            };
            people.push((who, p.value.as_deref()));
        }
        let domain = match input.mode {
            ShareMode::Equal => SplitInput::Equal(people.into_iter().map(|(p, _)| p).collect()),
            ShareMode::Percent => SplitInput::Percent(
                people
                    .into_iter()
                    .map(|(p, v)| {
                        let bp = parse_percent_es_cl(required(v)?)
                            .map_err(|_| split_error("invalidPercent", "not a percentage"))?;
                        Ok((p, bp))
                    })
                    .collect::<Result<_, ApiError>>()?,
            ),
            ShareMode::Fixed => SplitInput::Fixed(
                people
                    .into_iter()
                    .map(|(p, v)| {
                        let amount = parse_amount("split", required(v)?, currency)
                            .map_err(|_| split_error("invalidAmount", "not an amount"))?;
                        Ok((p, amount))
                    })
                    .collect::<Result<_, ApiError>>()?,
            ),
        };
        Ok((domain, new))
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
                "notFound",
                "no such account",
            )
        })?;
        let currency = Currency::built_in(&input.amount.currency).ok_or_else(|| {
            field_error(
                ErrorCode::Validation,
                "amount",
                "unsupportedCurrency",
                "unsupported currency",
            )
        })?;
        if currency.code.as_str() != account.currency_code {
            return Err(field_error(
                ErrorCode::CurrencyMismatch,
                "amount",
                "currencyMismatch",
                "the amount is not in the account's currency",
            ));
        }
        let total = parse_amount("amount", &input.amount.amount, currency)?;
        if total.minor <= 0 {
            return Err(field_error(
                ErrorCode::Validation,
                "amount",
                "invalidAmount",
                "the amount must be positive",
            ));
        }
        let scope = paying_scope(&account);
        let payer = payer_of(EntryKind::Expense, &scope).map_err(share_error)?;
        let members: Vec<String> = self.store.members()?.into_iter().map(|m| m.id).collect();
        let (domain, _) = self.resolve(&input.split, total)?;
        let is_valid = match split(total, &payer, &members, &domain) {
            Ok(_) => true,
            Err(
                ShareError::FixedMismatch { .. }
                | ShareError::PercentNotHundred { .. }
                | ShareError::NoSecondPerson
                | ShareError::NoMember
                | ShareError::ExternalZero(_),
            ) => false,
            Err(e) => return Err(share_error(e)),
        };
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
                "invalid",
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

    /// The shares of one live entry.
    pub(crate) fn shares_of(&self, entry_id: &str) -> Result<Vec<EntryShareRow>, ApiError> {
        Ok(self
            .store
            .entry_shares()?
            .into_iter()
            .filter(|s| s.entry_id == entry_id)
            .collect())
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
fn paying_scope(account: &AccountRow) -> Scope {
    match account.owner_member_id.clone() {
        Some(owner) if account.scope == "personal" => Scope::Personal { owner },
        _ => Scope::Household,
    }
}

/// A percent or fixed part's value, which those modes require.
fn required(v: Option<&str>) -> Result<&str, ApiError> {
    v.ok_or_else(|| split_error("valueRequired", "a percent or fixed part needs a value"))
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
pub(crate) fn split_error(reason: &str, message: &str) -> ApiError {
    field_error(ErrorCode::Validation, "split", reason, message)
}

/// A split rule's refusal on `split`; the reason says which rule, never an amount.
pub(crate) fn share_error(e: ShareError) -> ApiError {
    tracing::debug!(rule = ?std::mem::discriminant(&e), "split refused");
    let (reason, message) = match e {
        ShareError::NotAnExpense => ("notAnExpense", "only an expense can be shared"),
        ShareError::HouseholdAccount => (
            "householdAccount",
            "an expense paid from a household account cannot be shared",
        ),
        ShareError::NotPositive => ("notPositive", "the amount must be positive"),
        ShareError::EmptySplit => ("empty", "a split needs at least one participant"),
        ShareError::NoSecondPerson => ("noSecondPerson", "a split needs a second person"),
        ShareError::NoMember => ("noMember", "a split needs a household member"),
        ShareError::DuplicateParticipant(_) => ("duplicate", "a participant appears twice"),
        ShareError::UnknownMember(_) => ("unknownMember", "no such member"),
        ShareError::NegativeShare(_) => ("negative", "a share is negative"),
        ShareError::ExternalZero(_) => ("externalZero", "a friend's share is zero"),
        ShareError::PercentNotHundred { .. } => {
            ("percentNotHundred", "percentages must add up to 100")
        }
        ShareError::FixedMismatch { remainder } if remainder.minor > 0 => {
            ("missing", "the shares leave part of the amount unassigned")
        }
        ShareError::FixedMismatch { .. } => ("over", "the shares add up to more than the amount"),
        ShareError::CurrencyMismatch => ("currencyMismatch", "a share is in another currency"),
        ShareError::SettlementSameMember | ShareError::SettlementNotPersonal => {
            ("invalid", "not a split")
        }
        ShareError::Money(_) => ("outOfRange", "the amount is out of range"),
    };
    split_error(reason, message)
}

impl App {
    /// One page of `tx_list` entries (`filter.limit` of them at most). Mío's candidates
    /// (`share_member_id`) are kept as the reports see them, by V1's one rule
    /// (`Viewer::sees_entry`, DEC-207): my entries, and the shared ones I hold a member share
    /// of. Candidates it drops are read past, so a page stays full while entries remain.
    pub(crate) fn entry_page_in_view(
        &self,
        mut filter: EntryFilter,
        view: View,
        limit: u32,
    ) -> Result<Vec<EntryRow>, ApiError> {
        if filter.share_member_id.is_none() {
            return Ok(self.store.entry_page(&filter)?);
        }
        let viewer = self.viewer(view)?;
        let accounts = self.report_accounts()?;
        let mut shares: BTreeMap<String, Vec<ReportShare>> = BTreeMap::new();
        for s in self.store.entry_shares()? {
            shares
                .entry(s.entry_id.clone())
                .or_default()
                .push(report_share(s)?);
        }
        let mut kept = Vec::new();
        loop {
            let batch = self.store.entry_page(&filter)?;
            let exhausted = batch.len() < filter.limit as usize;
            filter.after = batch.last().map(|e| (e.entry_date.clone(), e.id.clone()));
            let ids: Vec<String> = batch.iter().map(|e| e.id.clone()).collect();
            let mut legs: BTreeMap<String, Vec<ReportPosting>> = BTreeMap::new();
            for p in self
                .store
                .postings_of(&ids)?
                .into_iter()
                .filter(|p| !p.deleted)
            {
                let leg = stored_leg(&p)?.posting;
                legs.entry(p.entry_id.clone())
                    .or_default()
                    .push(ReportPosting {
                        entry_id: p.entry_id,
                        entry_date: String::new(),
                        opening_balance: false,
                        leg: leg.leg,
                        amount: leg.amount,
                    });
            }
            for e in batch {
                let entry_legs = legs.get(&e.id).map(Vec::as_slice).unwrap_or_default();
                let entry_shares = shares.get(&e.id).map(Vec::as_slice).unwrap_or_default();
                if viewer.sees_entry(entry_legs, &accounts, entry_shares) {
                    kept.push(e);
                }
            }
            if exhausted || kept.len() > limit as usize {
                return Ok(kept);
            }
        }
    }
}
