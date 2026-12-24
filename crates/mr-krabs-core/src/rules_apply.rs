//! A rule and what is already there: trying it on saved transactions with a preview (REQ-509),
//! and what "Crear regla" starts from.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::recurring::Date;
use mrk_domain::rules::{Movement, proposal_text};
use mrk_money::Money;
use mrk_store::{AccountRow, EntryRow, PostingRow, Visibility};

use crate::api::{
    CategoryChangeDto, MemoChangeDto, RuleApplyDto, RuleApplyInput, RuleApplyPreviewDto,
    RuleApplyPreviewInput, RuleApplyRowDto, RuleProposalDto, RuleProposeInput, RuleStatus,
    ShareScope, StatusChangeDto, TxKind,
};
use crate::cards::{INSTALLMENT_PURCHASE, InstallmentLegs};
use crate::rules::{RuleBook, api_status, movement_of};
use crate::shares::RECEIVABLE;
use crate::support::{check_id, command, currency_code, field_error, from_wire, wire};
use crate::transactions::{REGULAR, row_amount};
use crate::{ApiError, App, ErrorCode};

const RECONCILED: &str = "reconciled";

/// What the preview was made from. A row stamped after `clock` has changed since (as an import's
/// undo tells, `committed_hlc`); archiving stamps no rule, so which ones were applied goes too.
#[derive(PartialEq, Eq)]
struct Token {
    clock: i64,
    /// `1` for each rule in order that was applied, `0` for the others.
    active: String,
}

impl Token {
    fn now(app: &App, book: &RuleBook) -> Result<Self, ApiError> {
        Ok(Self {
            clock: app.store.logged_clock()?,
            active: book
                .rules
                .iter()
                .map(|r| {
                    if r.row.is_enabled && !r.is_suspended {
                        '1'
                    } else {
                        '0'
                    }
                })
                .collect(),
        })
    }

    fn text(&self) -> String {
        format!("{}.{}", self.clock, self.active)
    }

    fn parse(text: &str) -> Result<Self, ApiError> {
        text.split_once('.')
            .and_then(|(clock, active)| {
                Some(Self {
                    clock: clock.parse().ok()?,
                    active: active.to_owned(),
                })
            })
            .ok_or_else(|| {
                field_error(
                    ErrorCode::Validation,
                    "token",
                    "invalid",
                    "not a preview's token",
                )
            })
    }
}

/// A saved transaction a rule would change.
struct Change {
    entry: EntryRow,
    account_leg: PostingRow,
    category_leg: PostingRow,
    category_id: Option<String>,
    memo: Option<String>,
    status: Option<RuleStatus>,
    vis: Visibility,
}

/// What a rule would change, newest first, and how many it can't.
#[derive(Default)]
struct Changes {
    rows: Vec<Change>,
    reconciled: u32,
    installments: u32,
}

impl App {
    /// The transactions a rule would change: only the values it decides, not those an earlier
    /// rule gives.
    pub fn rule_apply_preview(
        &self,
        input: RuleApplyPreviewInput,
    ) -> Result<RuleApplyPreviewDto, ApiError> {
        command("rule_apply_preview", || {
            let book = self.rule_book()?;
            let changes = self.rule_changes(&book, &input.rule_id)?;
            Ok(RuleApplyPreviewDto {
                token: Token::now(self, &book)?.text(),
                rows: changes
                    .rows
                    .into_iter()
                    .map(change_dto)
                    .collect::<Result<_, _>>()?,
                reconciled_count: changes.reconciled,
                installment_count: changes.installments,
            })
        })
    }

    /// Applies a rule to the chosen transactions of its preview, all or none. One that changed
    /// since is left alone and counted.
    pub fn rule_apply(&mut self, input: RuleApplyInput) -> Result<RuleApplyDto, ApiError> {
        command("rule_apply", || {
            let book = self.rule_book()?;
            book.find(&input.rule_id)?;
            let seen = Token::parse(&input.token)?;
            if self.store.rules_clock()? > seen.clock
                || Token::now(self, &book)?.active != seen.active
            {
                return Ok(RuleApplyDto::RuleChanged {});
            }
            let ticked: BTreeSet<String> = input.entry_ids.into_iter().collect();
            let ids: Vec<String> = ticked.iter().cloned().collect();
            let changed_since: BTreeSet<String> = self
                .store
                .entry_stamps(&ids)?
                .into_iter()
                .filter(|(_, hlc)| *hlc > seen.clock)
                .map(|(id, _)| id)
                .collect();
            let mut rows = self.rule_changes(&book, &input.rule_id)?.rows;
            rows.retain(|c| ticked.contains(&c.entry.id) && !changed_since.contains(&c.entry.id));
            self.store.write(|w| {
                for c in &rows {
                    if let Some(memo) = &c.memo {
                        w.update_entry(
                            &EntryRow {
                                memo: memo.clone(),
                                ..c.entry.clone()
                            },
                            c.vis,
                        )?;
                    }
                    if let Some(id) = &c.category_id {
                        w.update_posting(
                            &PostingRow {
                                category_id: Some(id.clone()),
                                ..c.category_leg.clone()
                            },
                            c.vis,
                        )?;
                    }
                    if let Some(status) = c.status {
                        w.update_posting(
                            &PostingRow {
                                status: Some(wire(status)),
                                ..c.account_leg.clone()
                            },
                            c.vis,
                        )?;
                    }
                }
                Ok::<_, ApiError>(())
            })?;
            let count = |n: usize| u32::try_from(n).map_err(ApiError::internal);
            tracing::debug!(rule = %input.rule_id, changed = rows.len(), "rule applied");
            Ok(RuleApplyDto::Applied {
                changed: count(rows.len())?,
                skipped: count(ticked.len() - rows.len())?,
            })
        })
    }

    /// What "Crear regla" starts from.
    pub fn rule_propose(&self, input: RuleProposeInput) -> Result<RuleProposalDto, ApiError> {
        command("rule_propose", || {
            let book = self.rule_book()?;
            let accounts = self.accounts_by_id()?;
            let covers = |movement: Option<Movement<'_>>, category: Option<&str>| {
                let set = book.set()?;
                let given = movement.and_then(|m| set.decide(&m).category);
                Ok::<_, ApiError>(category.is_some() && given.map(|c| c.value) == category)
            };
            match input {
                RuleProposeInput::Row { row_id } => {
                    let (row, account_id) = self.review_line(&row_id)?;
                    let account = account_id.as_deref().and_then(|a| accounts.get(a));
                    let movement = movement_of(&row, account_id.as_deref())?;
                    Ok(RuleProposalDto {
                        text: proposal_text(row.description.as_deref().unwrap_or_default()),
                        scope: preset_scope(account),
                        is_covered: covers(movement, row.category_id.as_deref())?,
                        category_id: row.category_id,
                    })
                }
                RuleProposeInput::Entry { entry_id } => {
                    check_id(&entry_id)?;
                    let entry = self
                        .store
                        .entry(&entry_id)?
                        .filter(|e| !e.deleted)
                        .ok_or_else(|| {
                            ApiError::new(ErrorCode::NotFound, "no transaction has this id")
                        })?;
                    let mut legs = self.store.entry_postings(&entry_id)?;
                    legs.retain(|p| !p.deleted);
                    let own = own_accounts(&legs, &accounts);
                    let movement = match own.as_slice() {
                        [(leg, _)] => Some(entry_movement(&entry, leg)?),
                        _ => None,
                    };
                    // A purchase in installments has its interest in a second one.
                    let category_id = legs.iter().find_map(|p| p.category_id.clone());
                    let private = own.iter().map(|(_, a)| preset_scope(Some(a)));
                    Ok(RuleProposalDto {
                        text: proposal_text(&entry.description),
                        scope: private
                            .into_iter()
                            .find(|s| *s == ShareScope::Device)
                            .unwrap_or(ShareScope::Household),
                        is_covered: covers(movement, category_id.as_deref())?,
                        category_id,
                    })
                }
            }
        })
    }

    fn accounts_by_id(&self) -> Result<BTreeMap<String, AccountRow>, ApiError> {
        let accounts = self.store.accounts()?;
        Ok(accounts.into_iter().map(|a| (a.id.clone(), a)).collect())
    }

    /// What `rule_id` decides on the saved transactions and would change. Transfers, settlements,
    /// reimbursements, exchanges and opening balances have no category and are left out.
    fn rule_changes(&self, book: &RuleBook, rule_id: &str) -> Result<Changes, ApiError> {
        book.find(rule_id)?;
        let set = book.set()?;
        let accounts = self.accounts_by_id()?;
        let mut entries = self.store.live_entries_of_kind(REGULAR)?;
        entries.extend(self.store.live_entries_of_kind(INSTALLMENT_PURCHASE)?);
        entries.sort_by(|a, b| (&b.entry_date, &b.id).cmp(&(&a.entry_date, &a.id)));
        let ids: Vec<String> = entries.iter().map(|e| e.id.clone()).collect();
        let mut legs: BTreeMap<String, Vec<PostingRow>> = BTreeMap::new();
        for p in self.store.postings_of(&ids)? {
            if !p.deleted {
                legs.entry(p.entry_id.clone()).or_default().push(p);
            }
        }
        let shared: BTreeSet<String> = self
            .store
            .entry_shares_of(&ids)?
            .into_iter()
            .map(|s| s.entry_id)
            .collect();

        let mut changes = Changes::default();
        for entry in entries {
            let legs = legs.remove(&entry.id).unwrap_or_default();
            let is_installment = entry.kind == INSTALLMENT_PURCHASE;
            let category_leg = if is_installment {
                Some(InstallmentLegs::of(&legs)?.price)
            } else {
                legs.iter().find(|p| p.category_id.is_some())
            };
            let own = own_accounts(&legs, &accounts);
            let (Some(category_leg), [(account_leg, _)]) = (category_leg, own.as_slice()) else {
                continue;
            };
            let decision = set.decide(&entry_movement(&entry, account_leg)?);
            let status = account_leg.status.as_deref().unwrap_or_default();
            let change = Change {
                category_id: decision
                    .category
                    .filter(|d| d.rule_id == rule_id)
                    .map(|d| d.value.to_owned())
                    .filter(|id| Some(id) != category_leg.category_id.as_ref()),
                memo: decision
                    .memo
                    .filter(|d| d.rule_id == rule_id)
                    .map(|d| d.value.to_owned())
                    .filter(|memo| *memo != entry.memo),
                status: decision
                    .status
                    .filter(|d| d.rule_id == rule_id)
                    .map(|d| api_status(d.value))
                    .filter(|s| wire(*s) != status),
                vis: legs
                    .iter()
                    .filter_map(|p| accounts.get(p.account_id.as_deref()?))
                    .map(AccountRow::log_visibility)
                    .find(|v| *v == Visibility::Private)
                    .unwrap_or(Visibility::Household),
                account_leg: (*account_leg).clone(),
                category_leg: category_leg.clone(),
                entry,
            };
            if change.category_id.is_none() && change.memo.is_none() && change.status.is_none() {
                continue;
            }
            if is_installment {
                changes.installments += 1;
            } else if awaits_ruling(book, &change, &shared) {
                continue;
            } else if status == RECONCILED {
                changes.reconciled += 1;
            } else {
                changes.rows.push(change);
            }
        }
        Ok(changes)
    }
}

/// Criterion 25 (Q-m5-rules-3, -4 and -5): shared transactions, those that pay a recurring item
/// and those the category would turn between income and refund. Left alone until it is ruled.
fn awaits_ruling(book: &RuleBook, change: &Change, shared: &BTreeSet<String>) -> bool {
    let is_income = |id: &Option<String>| {
        id.as_deref()
            .and_then(|id| book.categories().is_income(id))
            .unwrap_or_default()
    };
    shared.contains(&change.entry.id)
        || change.entry.recurring_rule_id.is_some()
        || (change.category_id.is_some()
            && is_income(&change.category_id) != is_income(&change.category_leg.category_id))
}

/// The account legs but a shared expense's "Por cobrar", with their accounts: one, or the two of
/// a transfer.
fn own_accounts<'a>(
    legs: &'a [PostingRow],
    accounts: &'a BTreeMap<String, AccountRow>,
) -> Vec<(&'a PostingRow, &'a AccountRow)> {
    legs.iter()
        .filter_map(|p| Some((p, accounts.get(p.account_id.as_deref()?)?)))
        .filter(|(_, a)| a.system_role.as_deref() != Some(RECEIVABLE))
        .collect()
}

/// A saved transaction as rules see it: what its account paid or got.
fn entry_movement<'a>(
    entry: &'a EntryRow,
    account_leg: &'a PostingRow,
) -> Result<Movement<'a>, ApiError> {
    Ok(Movement {
        description: &entry.description,
        amount: Money::new(
            account_leg.amount_minor,
            currency_code(&account_leg.currency_code)?,
        ),
        account_id: account_leg.account_id.as_deref().unwrap_or_default(),
        date: entry
            .entry_date
            .parse::<Date>()
            .map_err(|_| ApiError::internal("malformed entry date"))?,
    })
}

/// A rule made from a personal or private account starts on this Mac only (DEC-504 Q11).
fn preset_scope(account: Option<&AccountRow>) -> ShareScope {
    match account {
        Some(a) if a.scope == "personal" || a.visibility == "private" => ShareScope::Device,
        _ => ShareScope::Household,
    }
}

fn change_dto(c: Change) -> Result<RuleApplyRowDto, ApiError> {
    let amount = Money::new(
        c.account_leg.amount_minor,
        currency_code(&c.account_leg.currency_code)?,
    );
    // Only the sign is shown: a refund reads as an income.
    let kind = if amount.minor < 0 {
        TxKind::Expense
    } else {
        TxKind::Income
    };
    let before = c.account_leg.status.as_deref().unwrap_or_default();
    Ok(RuleApplyRowDto {
        amount: row_amount(kind, amount)?,
        category: c.category_id.map(|after_id| CategoryChangeDto {
            before_id: c.category_leg.category_id,
            after_id,
        }),
        memo: c.memo.map(|after| MemoChangeDto {
            before: c.entry.memo,
            after,
        }),
        status: c
            .status
            .map(|after| {
                Ok::<_, ApiError>(StatusChangeDto {
                    before: from_wire(before)?,
                    after,
                })
            })
            .transpose()?,
        entry_id: c.entry.id,
        date: c.entry.entry_date,
        description: c.entry.description,
    })
}
