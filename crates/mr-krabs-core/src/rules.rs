//! Rules (FR-TX-10, REQ-509): the ordered list, saving one, and using a new one on the review it
//! was made from. Which rule decides what is `mrk_domain::rules`; trying one on saved
//! transactions is `rules_apply`.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::move_position;
use mrk_domain::recurring::Date;
use mrk_domain::rules::{
    CONDITIONS_MAX, Movement, PatternError, Rule, RuleCategory, RuleSet, check_pattern,
};
use mrk_domain::{CategoryTree, normalize_name, rules};
use mrk_money::Money;
use mrk_store::{LabelAccountRow, ReviewRow, RuleActionRow, RuleConditionRow, RuleRow, Write};

mod opened;

use crate::FieldReason;
use crate::api::{
    CategorySource, Locale, RuleActionDto, RuleActionInput, RuleConditionInput, RuleDto, RuleInput,
    RuleMoveInput, RuleSaveDto, RuleStatus, RuleTextOp,
};
use crate::categories::category_tree_of;
use crate::rule_name::rule_name;
use crate::rule_parts::{
    SET_CATEGORY, SET_MEMO, SET_STATUS, action_content, action_rows, check_values, condition,
    condition_content, condition_dto, condition_rows, deleted_action, groups, is_editable,
};
use crate::support::{Fields, command, currency_code, field_error, from_wire, new_id, wire};
use crate::transactions::{DESCRIPTION_MAX, MEMO_MAX};
use crate::{ApiError, App, ErrorCode};

const NAME_MAX: usize = 80;
/// The stage of every rule a user makes; stages are stored and never shown (DEC-508).
const STAGE: &str = "default";
const SET_PAYEE: &str = "set_payee";

/// A rule with its parts.
pub(crate) struct StoredRule {
    pub(crate) row: RuleRow,
    conditions: Vec<RuleConditionRow>,
    actions: Vec<RuleActionRow>,
    /// It names a category or an account that is archived or gone, so it isn't applied.
    pub(crate) is_suspended: bool,
}

/// The rules in order, and what they are checked against. Read once per command.
pub(crate) struct RuleBook {
    pub(crate) rules: Vec<StoredRule>,
    categories: Categories,
}

/// The live categories: which are income, which are archived.
pub(crate) struct Categories {
    tree: CategoryTree,
    income: BTreeMap<String, bool>,
}

impl Categories {
    /// `None` when no live category has this id.
    pub(crate) fn is_income(&self, id: &str) -> Option<bool> {
        self.income.get(id).copied()
    }

    /// Why a rule or a remembered name can't point to `id`, as an `errors.field` reason.
    pub(crate) fn refusal(&self, id: &str) -> Option<FieldReason> {
        match self.is_income(id) {
            None => Some(FieldReason::NotFound),
            Some(_) if self.tree.archived_in_effect(id) => Some(FieldReason::Archived),
            Some(_) => None,
        }
    }
}

impl App {
    /// The rules, in the order they apply.
    pub fn rule_list(&self) -> Result<Vec<RuleDto>, ApiError> {
        command("rule_list", || self.rule_dtos())
    }

    /// Creates a rule, first in the order, or edits one in its place. With `reviewId`, the new
    /// rule is used at once on that review. An edit form also sends the rule as it was when it
    /// opened: only what differs is saved (REQ-720).
    pub fn rule_save(
        &mut self,
        input: RuleInput,
        opened: Option<RuleInput>,
    ) -> Result<RuleSaveDto, ApiError> {
        command("rule_save", || {
            let book = self.rule_book()?;
            let old = input.id.as_deref().map(|id| book.find(id)).transpose()?;
            let (sent, opened) = match opened {
                Some(opened) => (
                    opened::normalized(input),
                    Some(opened::normalized(opened)),
                ),
                None => (input, None),
            };
            let input = match (old, &opened) {
                (Some(old), Some(opened)) => {
                    let rule = self.stored_rule_dto(old)?;
                    if sent == *opened {
                        return Ok(RuleSaveDto {
                            rule,
                            review_rows_changed: None,
                        });
                    }
                    opened::with_only_edits(&sent, opened, rule)
                }
                _ => sent.clone(),
            };
            let mut f = Fields::default();
            if old.is_some() && input.review_id.is_some() {
                f.add("reviewId", FieldReason::NotAllowed);
            }
            let scope = wire(input.scope);
            let conditions = condition_rows(&mut f, &input.conditions);
            let name = match f.optional("name", input.name.as_deref(), NAME_MAX) {
                Some(name) => name,
                None => self.default_name(&conditions, input.language)?,
            };
            let actions = action_rows(&input.actions);
            // Turning on or off a rule that couldn't be saved today, such as a suspended one.
            let is_same = old.is_some_and(|o| {
                o.row.name == name
                    && o.row.scope == scope
                    && condition_content(&o.conditions) == conditions
                    && action_content(&o.actions) == actions
            });
            if !is_same {
                self.check_rule(&mut f, &book, &input)?;
            }
            f.finish()
                .map_err(|e| opened::in_the_forms_places(e, &input, &sent))?;
            let review = input
                .review_id
                .as_deref()
                .map(|id| {
                    let review = self.review(id)?;
                    // A workbook leaves out what isn't imported. It takes the rule if it comes in.
                    let (rows, _) =
                        self.imported_rows(&self.batch(id)?, self.store.import_rows(id)?)?;
                    let seen = rows.into_iter().map(|row| row.id).collect();
                    Ok::<_, ApiError>((id, review, seen))
                })
                .transpose()?;

            let first = book.rules.first().map(|r| &r.row);
            let row = RuleRow {
                id: old.map_or_else(new_id, |o| o.row.id.clone()),
                name,
                stage: old
                    .map(|o| &o.row)
                    .or(first)
                    .map_or_else(|| STAGE.to_owned(), |r| r.stage.clone()),
                priority: old.map_or_else(
                    || first.map_or(0, |r| r.priority.saturating_sub(1)),
                    |o| o.row.priority,
                ),
                is_enabled: input.is_enabled,
                scope,
                deleted: false,
            };
            let review_rows_changed = self.store.write(|w| {
                write_rule(w, &row, old, conditions, actions)?;
                match &review {
                    Some((id, review, seen)) => {
                        self.use_on_review(w, &row.id, id, review, seen).map(Some)
                    }
                    None => Ok(None),
                }
            })?;
            if review.is_some() {
                self.rematch_reviews();
            }
            tracing::debug!(rule = %row.id, "rule saved");
            Ok(RuleSaveDto {
                rule: self.stored_rule_dto(self.rule_book()?.find(&row.id)?)?,
                review_rows_changed,
            })
        })
    }

    /// Moves a rule in the order; answers the new list. Each place keeps its priority, so only
    /// the rules whose place changes are written.
    pub fn rule_move(&mut self, input: RuleMoveInput) -> Result<Vec<RuleDto>, ApiError> {
        command("rule_move", || {
            let book = self.rule_book()?;
            let id = &book.find(&input.id)?.row.id;
            let index = usize::try_from(input.index).map_err(ApiError::internal)?;
            let others: Vec<String> = book
                .rules
                .iter()
                .map(|r| r.row.id.clone())
                .filter(|r| r != id)
                .collect();
            let order = move_position(&others, id, index).map_err(|e| {
                field_error(ErrorCode::Validation, "index", FieldReason::OutOfRange, e)
            })?;
            let mut places: Vec<(String, i64)> = book
                .rules
                .iter()
                .map(|r| (r.row.stage.clone(), r.row.priority))
                .collect();
            // Two rules with the same priority, from an older version, are in the order of their
            // ids: they need places of their own.
            if places.windows(2).any(|p| p[0] == p[1]) {
                places = (0..)
                    .map(|n| (STAGE.to_owned(), n))
                    .take(order.len())
                    .collect();
            }
            self.store.write(|w| {
                for ((stage, priority), id) in places.into_iter().zip(&order) {
                    w.update_rule(&RuleRow {
                        stage,
                        priority,
                        ..book.find(id)?.row.clone()
                    })?;
                }
                Ok::<_, ApiError>(())
            })?;
            self.rule_dtos()
        })
    }

    /// Deletes a rule; what it set stays.
    pub fn rule_delete(&mut self, id: String) -> Result<(), ApiError> {
        command("rule_delete", || {
            let book = self.rule_book()?;
            let rule = book.find(&id)?;
            let vis = rule.row.log_visibility();
            self.store.write(|w| {
                for c in &rule.conditions {
                    w.delete_rule_condition(&c.id, vis)?;
                }
                for a in &rule.actions {
                    w.update_rule_action(&deleted_action(a), vis)?;
                }
                w.update_rule(&RuleRow {
                    deleted: true,
                    ..rule.row.clone()
                })?;
                Ok(())
            })
        })
    }

    fn rule_dtos(&self) -> Result<Vec<RuleDto>, ApiError> {
        let book = self.rule_book()?;
        book.rules.iter().map(|r| self.stored_rule_dto(r)).collect()
    }

    /// The name of a rule saved without one. Empty when it has no conditions, which is refused.
    fn default_name(
        &self,
        conditions: &[RuleConditionRow],
        language: Option<Locale>,
    ) -> Result<String, ApiError> {
        let conditions: Vec<_> = groups(conditions)
            .map(condition_dto)
            .collect::<Result<_, _>>()?;
        let Some((first, rest)) = conditions.split_first() else {
            return Ok(String::new());
        };
        let language = match language {
            Some(language) => language,
            None => from_wire(&self.household_row()?.locale)?,
        };
        let accounts = self.store.accounts()?;
        // An account that isn't there is refused by `check_rule`.
        let account_name = |id: &str| {
            let account = accounts.iter().find(|a| a.id == id);
            account.map(|a| a.name.clone()).unwrap_or_default()
        };
        Ok(rule_name(first, rest, language, NAME_MAX, account_name))
    }

    fn stored_rule_dto(&self, rule: &StoredRule) -> Result<RuleDto, ApiError> {
        let mut actions = Vec::new();
        let mut payee_name = None;
        for a in &rule.actions {
            let text = a.text_value.clone().unwrap_or_default();
            match a.action.as_str() {
                SET_CATEGORY => actions.push(RuleActionDto::Category {
                    category_id: a.category_id.clone().unwrap_or_default(),
                }),
                SET_MEMO => actions.push(RuleActionDto::Memo { text }),
                SET_STATUS => actions.push(RuleActionDto::Status {
                    status: from_wire(&text)?,
                }),
                SET_PAYEE => {
                    let id = a.payee_id.as_deref().unwrap_or_default();
                    payee_name = self.store.payee_name(id)?;
                }
                // Tags are stored and never used (DEC-503).
                _ => {}
            }
        }
        Ok(RuleDto {
            id: rule.row.id.clone(),
            name: rule.row.name.clone(),
            is_enabled: rule.row.is_enabled,
            scope: from_wire(&rule.row.scope)?,
            conditions: groups(&rule.conditions)
                .map(condition_dto)
                .collect::<Result<_, _>>()?,
            actions,
            payee_name,
            is_suspended: rule.is_suspended,
        })
    }

    pub(crate) fn categories(&self) -> Result<Categories, ApiError> {
        let rows = self.store.category_rows()?;
        Ok(Categories {
            tree: category_tree_of(&rows)?,
            income: rows
                .into_iter()
                .filter(|c| !c.deleted)
                .map(|c| (c.id, c.kind == "income"))
                .collect(),
        })
    }

    pub(crate) fn rule_book(&self) -> Result<RuleBook, ApiError> {
        let categories = self.categories()?;
        let usable: BTreeSet<String> = self
            .store
            .accounts()?
            .into_iter()
            .filter(|a| !a.is_archived)
            .map(|a| a.id)
            .collect();
        let mut conditions: BTreeMap<String, Vec<RuleConditionRow>> = BTreeMap::new();
        for c in self.store.rule_conditions()? {
            conditions.entry(c.rule_id.clone()).or_default().push(c);
        }
        let mut actions: BTreeMap<String, Vec<RuleActionRow>> = BTreeMap::new();
        for a in self.store.rule_actions()? {
            actions.entry(a.rule_id.clone()).or_default().push(a);
        }
        let rules = self
            .store
            .rules()?
            .into_iter()
            .map(|row| {
                let conditions = conditions.remove(&row.id).unwrap_or_default();
                let actions = actions.remove(&row.id).unwrap_or_default();
                let is_suspended = conditions
                    .iter()
                    .filter_map(|c| c.account_id.as_ref())
                    .any(|a| !usable.contains(a))
                    || actions
                        .iter()
                        .filter_map(|a| a.category_id.as_deref())
                        .any(|c| categories.refusal(c).is_some());
                StoredRule {
                    row,
                    conditions,
                    actions,
                    is_suspended,
                }
            })
            .collect();
        Ok(RuleBook { rules, categories })
    }

    /// What a rule must have to be saved, beyond readable amounts and dates.
    fn check_rule(
        &self,
        f: &mut Fields,
        book: &RuleBook,
        input: &RuleInput,
    ) -> Result<(), ApiError> {
        if input.conditions.is_empty() {
            f.add("conditions", FieldReason::Required);
        } else if input.conditions.len() > CONDITIONS_MAX {
            f.add("conditions", FieldReason::TooMany);
        }
        let accounts = self.accounts_by_id()?;
        let account_refusal = |id: &String| match accounts.get(id) {
            None => Some(FieldReason::NotFound),
            Some(a) if a.is_archived => Some(FieldReason::Archived),
            Some(_) => None,
        };
        let (mut has_texts, mut has_accounts) = (false, false);
        for (i, c) in input.conditions.iter().enumerate() {
            let at = |part: &str| format!("conditions.{i}.{part}");
            match c {
                RuleConditionInput::Description { op, text } => {
                    if *op != RuleTextOp::Matches {
                        check_text(f, &at("text"), text);
                    } else if text.trim().is_empty() {
                        f.add(&at("text"), FieldReason::Required);
                    } else if let Err(e) = check_pattern(text) {
                        let reason = match e {
                            PatternError::TooLong => FieldReason::TooLong,
                            PatternError::Invalid | PatternError::TooLarge => FieldReason::Invalid,
                        };
                        f.add(&at("text"), reason);
                    }
                }
                RuleConditionInput::DescriptionOneOf { texts } => {
                    check_values(f, &format!("conditions.{i}"), "texts", texts, has_texts);
                    for text in texts {
                        check_text(f, &at("texts"), text);
                    }
                    has_texts = true;
                }
                RuleConditionInput::Account { account_id } => {
                    if let Some(reason) = account_refusal(account_id) {
                        f.add(&at("accountId"), reason);
                    }
                }
                RuleConditionInput::AccountOneOf { account_ids } => {
                    check_values(
                        f,
                        &format!("conditions.{i}"),
                        "accountIds",
                        account_ids,
                        has_accounts,
                    );
                    if let Some(reason) = account_ids.iter().find_map(account_refusal) {
                        f.add(&at("accountIds"), reason);
                    }
                    has_accounts = true;
                }
                // Checked while read (`condition_rows`).
                RuleConditionInput::Amount { .. } | RuleConditionInput::Date { .. } => {}
            }
        }
        if input.actions.is_empty() {
            f.add("actions", FieldReason::Required);
        }
        let mut seen = BTreeSet::new();
        for (i, a) in input.actions.iter().enumerate() {
            let kind = match a {
                RuleActionInput::Category { category_id } => {
                    if let Some(reason) = book.categories.refusal(category_id) {
                        f.add(&format!("actions.{i}.categoryId"), reason);
                    }
                    SET_CATEGORY
                }
                RuleActionInput::Memo { text } => {
                    f.name(&format!("actions.{i}.text"), text, MEMO_MAX);
                    SET_MEMO
                }
                RuleActionInput::Status { .. } => SET_STATUS,
            };
            if !seen.insert(kind) {
                f.add(&format!("actions.{i}"), FieldReason::NotAllowed);
            }
        }
        Ok(())
    }

    /// An open review; `NOT_FOUND` for any other id.
    fn review(&self, id: &str) -> Result<Review, ApiError> {
        Ok(Review {
            account_id: self
                .store
                .open_review_account(id)?
                .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no open review has this id"))?,
            labels: self.store.label_accounts(id)?,
        })
    }

    /// A line of an open review, with the account it is on; `NOT_FOUND` for any other id.
    pub(crate) fn review_line(&self, id: &str) -> Result<(ReviewRow, Option<String>), ApiError> {
        let row = self
            .store
            .review_row(id)?
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no row under review has this id"))?;
        let review = self.review(&row.batch_id)?;
        let account_id = review.account_of(&row).map(str::to_owned);
        Ok((row, account_id))
    }

    /// Fills in what a new rule decides on the review it was made from: the category where there
    /// is none or a suggested one, the note and status where neither a rule nor the user set
    /// them (DEC-503). It is first in the order, so nothing before it decides otherwise. Only the
    /// `seen` rows take it. Answers how many changed.
    fn use_on_review(
        &self,
        w: &Write<'_>,
        rule_id: &str,
        review_id: &str,
        review: &Review,
        seen: &BTreeSet<String>,
    ) -> Result<u32, ApiError> {
        let book = self.rule_book()?;
        let set = RuleSet::new(vec![book.rule(book.find(rule_id)?)?]);
        let items = self.store.recurring_rules()?;
        let pays = |row: &ReviewRow| {
            let id = row.recurring_rule_id.as_deref();
            items.iter().any(|item| Some(item.id.as_str()) == id)
        };
        let mut changed = 0;
        let rows = self.store.review_rows(review_id)?;
        for row in rows.iter().filter(|row| seen.contains(&row.id)) {
            // One that writes nothing, or changes a recorded transaction, takes nothing. A
            // payment has its recurring item's category (N-531).
            let (takes_category, takes_rest) = match row.decision.as_str() {
                "pending" | "create" | "installment_purchase" | "installment_rest" => {
                    (!pays(row), true)
                }
                "transfer" => (false, true),
                _ => (false, false),
            };
            let account_id = review.account_of(row);
            let Some(movement) = movement_of(row, account_id)?.filter(|_| takes_rest) else {
                continue;
            };
            let decision = set.decide(&movement);
            let mut new = row.clone();
            let is_open = match row.category_source.as_deref() {
                Some(source) => source == wire(CategorySource::Suggested),
                // A name of the file nobody matched yet waits for the user (DEC-528).
                None => row.category_id.is_none() && row.source_category.is_none(),
            };
            if let Some(c) = decision.category.filter(|_| takes_category && is_open) {
                new.category_id = Some(c.value.to_owned());
                new.category_source = Some(wire(CategorySource::Rule));
                new.rule_id = Some(c.rule_id.to_owned());
            }
            if row.memo.is_none() {
                new.memo = decision.memo.map(|m| m.value.to_owned());
            }
            if row.status.is_none() {
                new.status = decision.status.map(|s| wire(api_status(s.value)));
            }
            if new != *row {
                w.update_review_row(&new)?;
                changed += 1;
            }
        }
        Ok(changed)
    }
}

/// A text to compare: without case or accents, something must be left.
fn check_text(f: &mut Fields, field: &str, text: &str) {
    f.name(field, text, DESCRIPTION_MAX);
    if normalize_name(text).is_empty() {
        f.add(field, FieldReason::Required);
    }
}

struct Review {
    account_id: Option<String>,
    labels: Vec<LabelAccountRow>,
}

impl Review {
    /// The row's own account, else its label's, else the review's.
    fn account_of<'a>(&'a self, row: &'a ReviewRow) -> Option<&'a str> {
        let label = || {
            let name = normalize_name(row.source_category.as_deref()?);
            let part = row.sheet_part.as_deref().unwrap_or_default();
            self.labels
                .iter()
                .find(|l| l.name_key == name && l.sheet_part == part)
                .map(|l| l.account_id.as_str())
        };
        row.account_id
            .as_deref()
            .or_else(label)
            .or(self.account_id.as_deref())
    }
}

/// A line under review as rules see it; `None` while its date, amount or account is missing.
pub(crate) fn movement_of<'a>(
    row: &'a ReviewRow,
    account_id: Option<&'a str>,
) -> Result<Option<Movement<'a>>, ApiError> {
    let date = row.date.as_deref().and_then(|d| d.parse::<Date>().ok());
    let amount = row.amount_minor.zip(row.currency_code.as_deref());
    let (Some(date), Some((minor, currency)), Some(account_id)) = (date, amount, account_id) else {
        return Ok(None);
    };
    Ok(Some(Movement {
        description: row.description.as_deref().unwrap_or_default(),
        amount: Money::new(minor, currency_code(currency)?),
        account_id,
        date,
    }))
}

impl RuleBook {
    pub(crate) fn find(&self, id: &str) -> Result<&StoredRule, ApiError> {
        self.rules
            .iter()
            .find(|r| r.row.id == id)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, "no rule has this id"))
    }

    pub(crate) fn categories(&self) -> &Categories {
        &self.categories
    }

    pub(crate) fn into_categories(self) -> Categories {
        self.categories
    }

    /// Every rule, ready to run.
    pub(crate) fn set(&self) -> Result<RuleSet, ApiError> {
        let rules = self.rules.iter().map(|r| self.rule(r));
        Ok(RuleSet::new(rules.collect::<Result<_, _>>()?))
    }

    fn rule(&self, stored: &StoredRule) -> Result<Rule, ApiError> {
        let action = |kind: &str| stored.actions.iter().find(|a| a.action == kind);
        let text = |kind: &str| action(kind).and_then(|a| a.text_value.clone());
        Ok(Rule {
            id: stored.row.id.clone(),
            is_active: stored.row.is_enabled && !stored.is_suspended,
            conditions: groups(&stored.conditions)
                .map(condition)
                .collect::<Result<_, _>>()?,
            category: action(SET_CATEGORY)
                .and_then(|a| a.category_id.clone())
                .map(|id| RuleCategory {
                    is_income: self.categories.is_income(&id).unwrap_or_default(),
                    id,
                }),
            memo: text(SET_MEMO),
            status: text(SET_STATUS)
                .map(|s| from_wire(&s).map(domain_status))
                .transpose()?,
        })
    }
}

pub(crate) fn api_status(s: rules::RuleStatus) -> RuleStatus {
    match s {
        rules::RuleStatus::Pending => RuleStatus::Pending,
        rules::RuleStatus::Cleared => RuleStatus::Cleared,
    }
}

fn domain_status(s: RuleStatus) -> rules::RuleStatus {
    match s {
        RuleStatus::Pending => rules::RuleStatus::Pending,
        RuleStatus::Cleared => rules::RuleStatus::Cleared,
    }
}

/// Writes a rule and its parts. An old payee or tag stays (N-500).
fn write_rule(
    w: &Write<'_>,
    row: &RuleRow,
    old: Option<&StoredRule>,
    conditions: Vec<RuleConditionRow>,
    actions: Vec<RuleActionRow>,
) -> Result<(), ApiError> {
    let vis = row.log_visibility();
    match old {
        Some(_) => w.update_rule(row)?,
        None => w.insert_rule(row)?,
    }
    let old_conditions = old.map(|o| o.conditions.as_slice()).unwrap_or_default();
    if condition_content(old_conditions) != conditions {
        for c in old_conditions {
            w.delete_rule_condition(&c.id, vis)?;
        }
        for c in conditions {
            let c = RuleConditionRow {
                id: new_id(),
                rule_id: row.id.clone(),
                ..c
            };
            w.insert_rule_condition(&c, vis)?;
        }
    }
    let old_actions = old.map(|o| o.actions.as_slice()).unwrap_or_default();
    for o in old_actions.iter().filter(|o| is_editable(o)) {
        if !actions.iter().any(|a| a.action == o.action) {
            w.update_rule_action(&deleted_action(o), vis)?;
        }
    }
    for a in actions {
        let kept = old_actions.iter().find(|o| o.action == a.action);
        let a = RuleActionRow {
            id: kept.map_or_else(new_id, |o| o.id.clone()),
            rule_id: row.id.clone(),
            ..a
        };
        match kept {
            Some(_) => w.update_rule_action(&a, vis)?,
            None => w.insert_rule_action(&a, vis)?,
        }
    }
    Ok(())
}
