//! Budget commands (REQ-20, REQ-21; DEC-30 Q9): `budget_set` upserts the one live line of a
//! slot, `budget_copy_month` fills a month's empty slots from another. The rules live in
//! `mrk_domain::budget`; each command is one SQL transaction (a refusal writes nothing).

use std::collections::BTreeSet;

use mrk_domain::{
    BudgetChange, BudgetError, BudgetLineRow, parse_budget_amount, plan_copy, plan_set,
    validate_period,
};
use mrk_money::{Currency, Money};
use mrk_store::BudgetLineAmount;

use crate::FieldReason;
use crate::api::{BudgetCellDto, BudgetCopyInput, BudgetScope, BudgetSetInput, View};
use crate::categories::category_tree_of;
use crate::support::{check_id, command, currency_code, field_error, from_wire, new_id, wire};
use crate::{ApiError, App, ErrorCode, MoneyDto};

impl App {
    /// `null` when the amount was empty or zero and the line was deleted (or absent).
    pub fn budget_set(&mut self, input: BudgetSetInput) -> Result<Option<BudgetCellDto>, ApiError> {
        command("budget_set", || {
            period("period", &input.period)?;
            check_id(&input.category_id)
                .map_err(|e| e.with_field("categoryId", FieldReason::Invalid))?;
            let base = self.base_currency()?;
            let amount = parse_budget_amount(&input.amount, base).map_err(amount_error)?;
            let not_found = || {
                field_error(
                    ErrorCode::NotFound,
                    "categoryId",
                    FieldReason::NotFound,
                    "no such category",
                )
            };
            let category = self
                .store
                .category(&input.category_id)?
                .ok_or_else(not_found)?;
            // Setting an amount needs a budgetable category; clearing does not, so a line
            // left on a category archived (or, through sync, deleted) later can be removed.
            if amount.is_some() {
                if category.deleted {
                    return Err(not_found());
                }
                if !self.budgetable_categories()?.contains(&input.category_id) {
                    return Err(field_error(
                        ErrorCode::Validation,
                        "categoryId",
                        FieldReason::Archived,
                        "the category is archived",
                    ));
                }
            }
            let scope = wire(input.scope);
            let member = match input.scope {
                BudgetScope::Household => None,
                BudgetScope::Personal => Some(self.me()?),
            };
            self.store.write(|w| {
                let live = self
                    .store
                    .live_budget_line(&input.period, &input.category_id, &scope, member.as_deref())?
                    .map(|l| domain_line(&l))
                    .transpose()?;
                let line = match plan_set(live.as_ref(), amount) {
                    BudgetChange::Nothing => live.map(|l| stored_line(&l)),
                    BudgetChange::Insert(a) => {
                        let l = BudgetLineAmount {
                            id: new_id(),
                            category_id: input.category_id.clone(),
                            period: input.period.clone(),
                            scope: scope.clone(),
                            member_id: member.clone(),
                            amount_minor: a.minor,
                            currency_code: a.currency.to_string(),
                        };
                        w.insert_budget_line(&l)?;
                        Some(l)
                    }
                    BudgetChange::Update { id, amount } => {
                        let currency = amount.currency.to_string();
                        w.update_budget_amount(&id, amount.minor, &currency)?;
                        live.map(|l| BudgetLineAmount {
                            amount_minor: amount.minor,
                            currency_code: currency,
                            ..stored_line(&l)
                        })
                    }
                    BudgetChange::Delete { id } => {
                        w.delete_budget_line(&id)?;
                        None
                    }
                };
                line.map(|l| cell_dto(&l)).transpose()
            })
        })
    }

    /// The number of lines written into `to`.
    pub fn budget_copy_month(&mut self, input: BudgetCopyInput) -> Result<u32, ApiError> {
        command("budget_copy_month", || {
            // DEC-202 Q7 (X-200 d): a lens copies its own lines; Todo copies none.
            let scope = match input.view {
                None => None,
                Some(View::Personal) => Some(wire(BudgetScope::Personal)),
                Some(View::Household) => Some(wire(BudgetScope::Household)),
                Some(View::Combined) => {
                    return Err(field_error(
                        ErrorCode::Validation,
                        "view",
                        FieldReason::NotAllowed,
                        "the combined view copies no budget lines",
                    ));
                }
            };
            period("from", &input.from)?;
            period("to", &input.to)?;
            if input.overwrite == Some(true) {
                // DEC-30 Q9: copy fills empty slots only (Q-budget-commands-1).
                return Err(field_error(
                    ErrorCode::Validation,
                    "overwrite",
                    FieldReason::NotAllowed,
                    "copying never overwrites a budget",
                ));
            }
            let budgetable = self.budgetable_categories()?;
            let me = self.me()?;
            self.store.write(|w| {
                let load = |p: &str| -> Result<Vec<BudgetLineRow>, ApiError> {
                    self.store
                        .live_budget_lines_in(p)?
                        .iter()
                        .map(domain_line)
                        .collect()
                };
                let (source, target) = (load(&input.from)?, load(&input.to)?);
                let copies = plan_copy(&source, &target, &me, scope.as_deref(), |c| {
                    budgetable.contains(c)
                });
                for l in &copies {
                    w.insert_budget_line(&BudgetLineAmount {
                        id: new_id(),
                        period: input.to.clone(),
                        ..stored_line(l)
                    })?;
                }
                u32::try_from(copies.len()).map_err(ApiError::internal)
            })
        })
    }

    /// The household's base currency: budgets are set in it (DEC-29 Q8).
    fn base_currency(&self) -> Result<Currency, ApiError> {
        let code = self.household_row()?.base_currency_code;
        Currency::built_in(&code)
            .ok_or_else(|| ApiError::internal(format!("unknown base currency {code:?}")))
    }

    /// Live categories that are not archived in effect (X-19: it or an ancestor as placed by
    /// the X-16 tree rule is archived): the ones a budget line may be set or copied on. Uses
    /// the same rule as `category_tree` and the category commands (K1).
    fn budgetable_categories(&self) -> Result<BTreeSet<String>, ApiError> {
        let tree = category_tree_of(&self.store.category_rows()?)?;
        Ok(tree
            .rows()
            .iter()
            .filter(|r| !tree.archived_in_effect(&r.id))
            .map(|r| r.id.clone())
            .collect())
    }
}

fn period(field: &str, value: &str) -> Result<(), ApiError> {
    validate_period(value)
        .map_err(|e| field_error(ErrorCode::Validation, field, FieldReason::Invalid, e))
}

fn amount_error(e: BudgetError) -> ApiError {
    let reason = match e {
        BudgetError::Negative => FieldReason::OutOfRange,
        _ => FieldReason::InvalidAmount,
    };
    field_error(ErrorCode::Validation, "amount", reason, e)
}

fn domain_line(l: &BudgetLineAmount) -> Result<BudgetLineRow, ApiError> {
    Ok(BudgetLineRow {
        id: l.id.clone(),
        category_id: l.category_id.clone(),
        period: l.period.clone(),
        scope: l.scope.clone(),
        member_id: l.member_id.clone(),
        amount: Money::new(l.amount_minor, currency_code(&l.currency_code)?),
    })
}

fn stored_line(l: &BudgetLineRow) -> BudgetLineAmount {
    BudgetLineAmount {
        id: l.id.clone(),
        category_id: l.category_id.clone(),
        period: l.period.clone(),
        scope: l.scope.clone(),
        member_id: l.member_id.clone(),
        amount_minor: l.amount.minor,
        currency_code: l.amount.currency.to_string(),
    }
}

fn cell_dto(l: &BudgetLineAmount) -> Result<BudgetCellDto, ApiError> {
    Ok(BudgetCellDto {
        id: l.id.clone(),
        period: l.period.clone(),
        category_id: l.category_id.clone(),
        scope: from_wire(&l.scope)?,
        member_id: l.member_id.clone(),
        amount: MoneyDto::from_money(Money::new(l.amount_minor, currency_code(&l.currency_code)?)),
    })
}
