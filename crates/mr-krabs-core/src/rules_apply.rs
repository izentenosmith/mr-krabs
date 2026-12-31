//! A rule and what is already there: trying it on saved transactions with a preview (REQ-509),
//! and what "Crear regla" starts from.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::recurring::Date;
use mrk_domain::rules::{Movement, proposal_texts};
use mrk_money::Money;
use mrk_store::{AccountRow, EntryRow, PostingRow, Visibility};

use crate::FieldReason;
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
struct Token {
    /// The rule that was tried.
    rule_id: String,
    clock: i64,
    /// `1` for each rule in order that was applied, `0` for the others.
    active: String,
}

impl Token {
    fn now(app: &App, book: &RuleBook, rule_id: &str) -> Result<Self, ApiError> {
        Ok(Self {
            rule_id: rule_id.to_owned(),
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
        format!("{}.{}.{}", self.clock, self.active, self.rule_id)
    }

    /// The token of a preview of `rule_id`.
    fn parse(text: &str, rule_id: &str) -> Result<Self, ApiError> {
        let mut parts = text.splitn(3, '.');
        let mut part = || parts.next().map(str::to_owned);
        part()
            .and_then(|clock| {
                Some(Self {
                    clock: clock.parse().ok()?,
                    active: part()?,
                    rule_id: part()?,
                })
            })
            .filter(|t| t.rule_id == rule_id)
            .ok_or_else(|| {
                field_error(
                    ErrorCode::Validation,
                    "token",
                    FieldReason::Invalid,
                    "not the token of a preview of this rule",
                )
            })
    }
}

/// A saved transaction with a category: what an account of the household paid or got. For a
/// purchase in installments, the category is its price's.
pub(crate) struct Categorized {
    pub(crate) entry: EntryRow,
    pub(crate) account_leg: PostingRow,
    pub(crate) category_leg: PostingRow,
    /// Any of its parts is, which locks it whole (as `tx_update` does).
    is_reconciled: bool,
    /// Part of it is on an account this Mac doesn't have, or whose entries only its owner changes
    /// but for their words: a rule leaves both alone.
    has_hidden_part: bool,
    vis: Visibility,
}

/// A saved transaction a rule would change.
struct Change {
    tx: Categorized,
    category_id: Option<String>,
    memo: Option<String>,
    status: Option<RuleStatus>,
}

/// What a rule would change, newest first, and how many it can't.
#[derive(Default)]
struct Changes {
    rows: Vec<Change>,
    reconciled: u32,
    installments: u32,
    kept_category: u32,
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
                token: Token::now(self, &book, &input.rule_id)?.text(),
                rows: changes
                    .rows
                    .into_iter()
                    .map(change_dto)
                    .collect::<Result<_, _>>()?,
                reconciled_count: changes.reconciled,
                installment_count: changes.installments,
                category_kept_count: changes.kept_category,
            })
        })
    }

    /// Applies a rule to the chosen transactions of its preview, all or none. One that changed
    /// since is left alone and counted.
    pub fn rule_apply(&mut self, input: RuleApplyInput) -> Result<RuleApplyDto, ApiError> {
        command("rule_apply", || {
            let book = self.rule_book()?;
            book.find(&input.rule_id)?;
            let seen = Token::parse(&input.token, &input.rule_id)?;
            let now = Token::now(self, &book, &input.rule_id)?;
            // Restoring a backup from before the preview takes its last change out of the log.
            if !self.store.is_logged(seen.clock)?
                || self.store.rules_clock()? > seen.clock
                || now.active != seen.active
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
            rows.retain(|c| {
                ticked.contains(&c.tx.entry.id) && !changed_since.contains(&c.tx.entry.id)
            });
            self.store.write(|w| {
                for c in &rows {
                    if let Some(memo) = &c.memo {
                        w.update_entry(
                            &EntryRow {
                                memo: memo.clone(),
                                ..c.tx.entry.clone()
                            },
                            c.tx.vis,
                        )?;
                    }
                    if let Some(id) = &c.category_id {
                        w.update_posting(
                            &PostingRow {
                                category_id: Some(id.clone()),
                                ..c.tx.category_leg.clone()
                            },
                            c.tx.vis,
                        )?;
                    }
                    if let Some(status) = c.status {
                        w.update_posting(
                            &PostingRow {
                                status: Some(wire(status)),
                                ..c.tx.account_leg.clone()
                            },
                            c.tx.vis,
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
                        texts: proposal_texts(row.description.as_deref().unwrap_or_default()),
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
                    // A hidden account is another member's personal one.
                    let is_private = legs.iter().any(|p| p.leg == "hidden")
                        || own
                            .iter()
                            .any(|(_, a)| preset_scope(Some(a)) == ShareScope::Device);
                    Ok(RuleProposalDto {
                        texts: proposal_texts(&entry.description),
                        scope: if is_private {
                            ShareScope::Device
                        } else {
                            ShareScope::Household
                        },
                        is_covered: covers(movement, category_id.as_deref())?,
                        category_id,
                    })
                }
            }
        })
    }

    pub(crate) fn accounts_by_id(&self) -> Result<BTreeMap<String, AccountRow>, ApiError> {
        let accounts = self.store.accounts()?;
        Ok(accounts.into_iter().map(|a| (a.id.clone(), a)).collect())
    }

    /// The saved transactions with a category, newest first. Transfers, settlements,
    /// reimbursements, exchanges and opening balances have none and are left out.
    pub(crate) fn categorized(
        &self,
        accounts: &BTreeMap<String, AccountRow>,
    ) -> Result<Vec<Categorized>, ApiError> {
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
        let mut closed = BTreeSet::new();
        for account in accounts.values() {
            if self.is_closed_to_me(account)? {
                closed.insert(account.id.as_str());
            }
        }
        let mut categorized = Vec::new();
        for entry in entries {
            let legs = legs.remove(&entry.id).unwrap_or_default();
            let category_leg = if entry.kind == INSTALLMENT_PURCHASE {
                Some(InstallmentLegs::of(&legs)?.price)
            } else {
                legs.iter().find(|p| p.category_id.is_some())
            };
            let own = own_accounts(&legs, accounts);
            let (Some(category_leg), [(account_leg, _)]) = (category_leg, own.as_slice()) else {
                continue;
            };
            categorized.push(Categorized {
                is_reconciled: legs.iter().any(|p| p.status.as_deref() == Some(RECONCILED)),
                has_hidden_part: legs.iter().any(|p| {
                    let account = p.account_id.as_deref();
                    p.leg == "hidden" || account.is_some_and(|a| closed.contains(a))
                }),
                vis: legs
                    .iter()
                    .filter_map(|p| accounts.get(p.account_id.as_deref()?))
                    .map(AccountRow::log_visibility)
                    .find(|v| *v == Visibility::Private)
                    .unwrap_or(Visibility::Household),
                account_leg: (*account_leg).clone(),
                category_leg: category_leg.clone(),
                entry,
            });
        }
        Ok(categorized)
    }

    /// What `rule_id` decides on the saved transactions and would change.
    fn rule_changes(&self, book: &RuleBook, rule_id: &str) -> Result<Changes, ApiError> {
        book.find(rule_id)?;
        let set = book.set()?;
        let items = self.store.recurring_rules()?;
        let items: BTreeSet<&str> = items.iter().map(|r| r.id.as_str()).collect();

        let mut changes = Changes::default();
        for tx in self.categorized(&self.accounts_by_id()?)? {
            // Only a bank's line may confirm its visible side (REQ-705, DEC-727).
            if tx.has_hidden_part {
                continue;
            }
            let decision = set.decide(&entry_movement(&tx.entry, &tx.account_leg)?);
            let before = tx.category_leg.category_id.as_deref();
            let status = tx.account_leg.status.as_deref().unwrap_or_default();
            let pays_item = tx
                .entry
                .recurring_rule_id
                .as_deref()
                .is_some_and(|id| items.contains(id));
            let is_income = before.and_then(|id| book.categories().is_income(id));
            let new_category = decision
                .category
                .filter(|d| d.rule_id == rule_id && Some(d.value) != before);
            // A payment keeps its item's category, and income never becomes a refund nor a
            // refund income (DEC-528).
            let category_id = new_category
                .as_ref()
                .filter(|d| !pays_item && book.categories().is_income(d.value) == is_income)
                .map(|d| d.value.to_owned());
            let is_locked = tx.is_reconciled || tx.entry.kind == INSTALLMENT_PURCHASE;
            if new_category.is_some() && category_id.is_none() && !is_locked {
                changes.kept_category += 1;
            }
            let memo = decision
                .memo
                .filter(|d| d.rule_id == rule_id && d.value != tx.entry.memo)
                .map(|d| d.value.to_owned());
            let new_status = decision
                .status
                .filter(|d| d.rule_id == rule_id)
                .map(|d| api_status(d.value))
                .filter(|s| wire(*s) != status);
            if category_id.is_none() && memo.is_none() && new_status.is_none() {
                continue;
            }
            if tx.entry.kind == INSTALLMENT_PURCHASE {
                changes.installments += 1;
            } else if tx.is_reconciled {
                changes.reconciled += 1;
            } else {
                changes.rows.push(Change {
                    tx,
                    category_id,
                    memo,
                    status: new_status,
                });
            }
        }
        Ok(changes)
    }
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

/// A rule made from a personal or private account starts on this Mac only (DEC-504 Q11), and so
/// does one from a line whose account isn't known yet.
fn preset_scope(account: Option<&AccountRow>) -> ShareScope {
    match account {
        Some(a) if a.scope != "personal" && a.visibility != "private" => ShareScope::Household,
        _ => ShareScope::Device,
    }
}

fn change_dto(c: Change) -> Result<RuleApplyRowDto, ApiError> {
    let amount = Money::new(
        c.tx.account_leg.amount_minor,
        currency_code(&c.tx.account_leg.currency_code)?,
    );
    // Only the sign is shown: a refund reads as an income.
    let kind = if amount.minor < 0 {
        TxKind::Expense
    } else {
        TxKind::Income
    };
    let before = c.tx.account_leg.status.as_deref().unwrap_or_default();
    Ok(RuleApplyRowDto {
        amount: row_amount(kind, amount)?,
        category: c.category_id.map(|after_id| CategoryChangeDto {
            before_id: c.tx.category_leg.category_id,
            after_id,
        }),
        memo: c.memo.map(|after| MemoChangeDto {
            before: c.tx.entry.memo,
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
        entry_id: c.tx.entry.id,
        date: c.tx.entry.entry_date,
        description: c.tx.entry.description,
    })
}
