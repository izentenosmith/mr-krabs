//! Rules (FR-TX-10, REQ-509): the ordered list, saving one, and using a new one on the review it
//! was made from. Which rule decides what is `mrk_domain::rules`; trying one on saved
//! transactions is `rules_apply`.

use std::collections::{BTreeMap, BTreeSet};

use mrk_domain::move_position;
use mrk_domain::recurring::Date;
use mrk_domain::rules::{
    Condition, Movement, PatternError, Rule, RuleCategory, RuleSet, TextOp, check_pattern,
};
use mrk_domain::{CategoryTree, normalize_name, rules};
use mrk_money::Money;
use mrk_store::{
    AccountRow, LabelAccountRow, ReviewRow, RuleActionRow, RuleConditionRow, RuleRow, Write,
};

use crate::api::{
    CategorySource, MoneyDto, MoneyInput, RuleActionDto, RuleActionInput, RuleConditionDto,
    RuleConditionInput, RuleDto, RuleInput, RuleMoveInput, RuleSaveDto, RuleStatus, RuleTextOp,
};
use crate::categories::category_tree_of;
use crate::rule_name::rule_name;
use crate::seed::Locale;
use crate::support::{
    Fields, command, currency_code, field_error, from_wire, new_id, parse_amount, wire,
};
use crate::transactions::{DESCRIPTION_MAX, MEMO_MAX};
use crate::{ApiError, App, ErrorCode};

const NAME_MAX: usize = 80;
const CONDITIONS_MAX: usize = 20;
/// Values of an "es una de".
const VALUES_MAX: usize = 50;
/// The stage of every rule a user makes; stages are stored and never shown (DEC-508).
const STAGE: &str = "default";
const ONE_OF: &str = "one_of";
const SET_CATEGORY: &str = "set_category";
const SET_MEMO: &str = "set_memo";
const SET_STATUS: &str = "set_status";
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

    pub(crate) fn is_archived(&self, id: &str) -> bool {
        self.tree.archived_in_effect(id)
    }

    /// Why a rule or a remembered name can't point to `id`, as an `errors.field` reason.
    pub(crate) fn refusal(&self, id: &str) -> Option<&'static str> {
        match self.is_income(id) {
            None => Some("notFound"),
            Some(_) if self.is_archived(id) => Some("archived"),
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
    /// rule is used at once on that review.
    pub fn rule_save(&mut self, input: RuleInput) -> Result<RuleSaveDto, ApiError> {
        command("rule_save", || {
            let book = self.rule_book()?;
            let old = input.id.as_deref().map(|id| book.find(id)).transpose()?;
            let mut f = Fields::default();
            if old.is_some() && input.review_id.is_some() {
                f.add("reviewId", "notAllowed");
            }
            let scope = wire(input.scope);
            let conditions = condition_rows(&mut f, &input.conditions);
            let name = match f.optional("name", input.name.as_deref(), NAME_MAX) {
                Some(name) => name,
                None => self.default_name(&conditions)?,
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
            f.finish()?;
            let review = input
                .review_id
                .as_deref()
                .map(|id| Ok::<_, ApiError>((id, self.review(id)?)))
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
                    Some((id, review)) => self.use_on_review(w, &row.id, id, review).map(Some),
                    None => Ok(None),
                }
            })?;
            tracing::debug!(rule = %row.id, "rule saved");
            Ok(RuleSaveDto {
                rule: self.stored_rule_dto(self.rule_book()?.find(&row.id)?)?,
                review_rows_changed,
            })
        })
    }

    /// Moves a rule in the order; answers the new list. Only rules whose place changes are
    /// written.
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
            let order = move_position(&others, id, index)
                .map_err(|e| field_error(ErrorCode::Validation, "index", "outOfRange", e))?;
            self.store.write(|w| {
                for (place, id) in order.iter().enumerate() {
                    w.update_rule(&RuleRow {
                        stage: STAGE.into(),
                        priority: i64::try_from(place).map_err(ApiError::internal)?,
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
    fn default_name(&self, conditions: &[RuleConditionRow]) -> Result<String, ApiError> {
        let Some(first) = groups(conditions).next() else {
            return Ok(String::new());
        };
        // The language of the app is each device's and stays there (MASTER §5.3); the household's
        // is the one it starts from, and all Rust knows (Q-m5-rules-9).
        let household = self.household_row()?;
        let locale = Locale::parse(&household.locale)
            .ok_or_else(|| ApiError::internal("unsupported locale"))?;
        let accounts = self.store.accounts()?;
        // An account that isn't there is refused by `check_rule`.
        let account_name = |id: &str| {
            let account = accounts.iter().find(|a| a.id == id);
            account.map(|a| a.name.clone()).unwrap_or_default()
        };
        let first = condition_dto(first)?;
        Ok(rule_name(&first, locale, NAME_MAX, account_name))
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
            f.add("conditions", "required");
        } else if input.conditions.len() > CONDITIONS_MAX {
            f.add("conditions", "tooLong");
        }
        let accounts: BTreeMap<String, AccountRow> = self
            .store
            .accounts()?
            .into_iter()
            .map(|a| (a.id.clone(), a))
            .collect();
        let account_refusal = |id: &String| match accounts.get(id) {
            None => Some("notFound"),
            Some(a) if a.is_archived => Some("archived"),
            Some(_) => None,
        };
        let (mut has_texts, mut has_accounts) = (false, false);
        for (i, c) in input.conditions.iter().enumerate() {
            let at = |part: &str| format!("conditions.{i}.{part}");
            match c {
                RuleConditionInput::Description { op, text } => {
                    f.name(&at("text"), text, DESCRIPTION_MAX);
                    if *op == RuleTextOp::Matches
                        && let Err(e) = check_pattern(text.trim())
                    {
                        let reason = match e {
                            PatternError::TooLong => "tooLong",
                            PatternError::Invalid | PatternError::TooLarge => "invalid",
                        };
                        if !text.trim().is_empty() {
                            f.add(&at("text"), reason);
                        }
                    }
                }
                RuleConditionInput::DescriptionOneOf { texts } => {
                    check_values(f, &format!("conditions.{i}"), "texts", texts, has_texts);
                    for text in texts {
                        f.name(&at("texts"), text, DESCRIPTION_MAX);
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
            f.add("actions", "required");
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
                f.add(&format!("actions.{i}"), "notAllowed");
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
    /// them (DEC-503). It is first in the order, so nothing before it decides otherwise. Answers
    /// how many rows changed.
    fn use_on_review(
        &self,
        w: &Write<'_>,
        rule_id: &str,
        review_id: &str,
        review: &Review,
    ) -> Result<u32, ApiError> {
        let book = self.rule_book()?;
        let set = RuleSet::new(vec![book.rule(book.find(rule_id)?)?]);
        let mut changed = 0;
        for row in &self.store.review_rows(review_id)? {
            // One that writes nothing, or changes a recorded transaction, takes nothing.
            let (takes_category, takes_rest) = match row.decision.as_str() {
                "pending" | "create" | "installment_purchase" | "installment_rest" => (true, true),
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

struct Review {
    account_id: Option<String>,
    labels: Vec<LabelAccountRow>,
}

impl Review {
    /// The row's own account, else its label's, else the review's.
    fn account_of<'a>(&'a self, row: &'a ReviewRow) -> Option<&'a str> {
        let label = || {
            let name = normalize_name(row.source_category.as_deref()?);
            let part = row.sheet_part.as_deref()?;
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

// ───────────────────────────── stored conditions ─────────────────────────────

/// The rows of each condition: an "es una de" is several in a row.
fn groups(rows: &[RuleConditionRow]) -> impl Iterator<Item = &[RuleConditionRow]> {
    rows.chunk_by(|a, b| a.op == ONE_OF && b.op == ONE_OF && a.field == b.field)
}

/// A condition from its rows. "Es" is a range whose ends are the same.
fn condition(group: &[RuleConditionRow]) -> Result<Condition, ApiError> {
    let malformed = || ApiError::internal("malformed rule condition");
    let c = group.first().ok_or_else(malformed)?;
    let texts = || group.iter().filter_map(|c| c.text_value.clone()).collect();
    match c.field.as_str() {
        "description" if c.op == ONE_OF => Ok(Condition::TextOneOf(texts())),
        "description" => Ok(Condition::Text {
            op: match from_wire(&c.op)? {
                RuleTextOp::Contains => TextOp::Contains,
                RuleTextOp::StartsWith => TextOp::StartsWith,
                RuleTextOp::Is => TextOp::Is,
                RuleTextOp::Matches => TextOp::Matches,
            },
            text: c.text_value.clone().ok_or_else(malformed)?,
        }),
        "account" => Ok(Condition::AccountOneOf(
            group.iter().filter_map(|c| c.account_id.clone()).collect(),
        )),
        "amount" => {
            let currency = currency_code(c.currency_code.as_deref().ok_or_else(malformed)?)?;
            let from = c.amount_min_minor.ok_or_else(malformed)?;
            Ok(Condition::Amount {
                from: Money::new(from, currency),
                to: Money::new(c.amount_max_minor.unwrap_or(from), currency),
            })
        }
        "date" => {
            let date = |d: &str| d.parse::<Date>().map_err(|_| malformed());
            let from = date(c.date_from.as_deref().ok_or_else(malformed)?)?;
            Ok(Condition::Date {
                from,
                to: c.date_to.as_deref().map_or(Ok(from), date)?,
            })
        }
        _ => Err(malformed()),
    }
}

fn condition_dto(group: &[RuleConditionRow]) -> Result<RuleConditionDto, ApiError> {
    let is_one_of = group.first().is_some_and(|c| c.op == ONE_OF);
    Ok(match condition(group)? {
        Condition::Text { op, text } => RuleConditionDto::Description {
            op: match op {
                TextOp::Contains => RuleTextOp::Contains,
                TextOp::StartsWith => RuleTextOp::StartsWith,
                TextOp::Is => RuleTextOp::Is,
                TextOp::Matches => RuleTextOp::Matches,
            },
            text,
        },
        Condition::TextOneOf(texts) => RuleConditionDto::DescriptionOneOf { texts },
        Condition::Amount { from, to } => RuleConditionDto::Amount {
            from: MoneyDto::from_money(from),
            to: MoneyDto::from_money(to),
        },
        Condition::AccountOneOf(account_ids) if is_one_of => {
            RuleConditionDto::AccountOneOf { account_ids }
        }
        Condition::AccountOneOf(ids) => RuleConditionDto::Account {
            account_id: ids.into_iter().next().unwrap_or_default(),
        },
        Condition::Date { from, to } => RuleConditionDto::Date {
            from: from.to_string(),
            to: to.to_string(),
        },
    })
}

/// The conditions as rows still without ids. An unreadable amount or date is left out and named
/// in `f`.
fn condition_rows(f: &mut Fields, input: &[RuleConditionInput]) -> Vec<RuleConditionRow> {
    let mut rows = Vec::new();
    for (i, c) in input.iter().enumerate() {
        let row = |field: &str, op: &str| RuleConditionRow {
            field: field.into(),
            op: op.into(),
            ..RuleConditionRow::default()
        };
        match c {
            RuleConditionInput::Description { op, text } => rows.push(RuleConditionRow {
                text_value: Some(text.trim().into()),
                ..row("description", &wire(*op))
            }),
            RuleConditionInput::DescriptionOneOf { texts } => {
                rows.extend(texts.iter().map(|text| RuleConditionRow {
                    text_value: Some(text.trim().into()),
                    ..row("description", ONE_OF)
                }));
            }
            RuleConditionInput::Account { account_id } => rows.push(RuleConditionRow {
                account_id: Some(account_id.clone()),
                ..row("account", "is")
            }),
            RuleConditionInput::AccountOneOf { account_ids } => {
                rows.extend(account_ids.iter().map(|id| RuleConditionRow {
                    account_id: Some(id.clone()),
                    ..row("account", ONE_OF)
                }));
            }
            RuleConditionInput::Amount { from, to } => {
                let from_field = format!("conditions.{i}.from");
                let to_field = format!("conditions.{i}.to");
                let ends = (limit(f, &from_field, from), limit(f, &to_field, to));
                let (Some(from), Some(to)) = ends else {
                    continue;
                };
                if from.currency != to.currency {
                    f.add(&to_field, "currencyMismatch");
                } else if from.minor > to.minor {
                    f.add(&from_field, "rangeOrder");
                }
                let is_one = from == to;
                rows.push(RuleConditionRow {
                    amount_min_minor: Some(from.minor),
                    amount_max_minor: (!is_one).then_some(to.minor),
                    currency_code: Some(from.currency.to_string()),
                    ..row("amount", if is_one { "is" } else { "between" })
                });
            }
            RuleConditionInput::Date { from, to } => {
                let from_field = format!("conditions.{i}.from");
                let mut date = |field: &str, text: &str| {
                    let date = text.parse::<Date>().ok();
                    if date.is_none() {
                        f.add(field, "invalidDate");
                    }
                    date
                };
                let ends = (
                    date(&from_field, from),
                    date(&format!("conditions.{i}.to"), to),
                );
                let (Some(from), Some(to)) = ends else {
                    continue;
                };
                if from > to {
                    f.add(&from_field, "invalidRange");
                }
                let is_one = from == to;
                rows.push(RuleConditionRow {
                    date_from: Some(from.to_string()),
                    date_to: (!is_one).then(|| to.to_string()),
                    ..row("date", if is_one { "is" } else { "between" })
                });
            }
        }
    }
    rows
}

/// An end of an amount range: no sign (N-500).
fn limit(f: &mut Fields, field: &str, input: &MoneyInput) -> Option<Money> {
    let currency = f.currency(field, &input.currency)?;
    let amount = parse_amount(field, &input.amount, currency)
        .ok()
        .filter(|m| m.minor >= 0);
    if amount.is_none() {
        f.add(field, "invalidAmount");
    }
    amount
}

/// An "es una de": some values, not too many, and one per field, since its values are stored as
/// rows of that field.
fn check_values(f: &mut Fields, at: &str, part: &str, values: &[String], is_second: bool) {
    if is_second {
        f.add(at, "notAllowed");
    }
    if values.is_empty() {
        f.add(&format!("{at}.{part}"), "required");
    } else if values.len() > VALUES_MAX {
        f.add(&format!("{at}.{part}"), "tooLong");
    }
}

fn action_rows(input: &[RuleActionInput]) -> Vec<RuleActionRow> {
    let row = |action: &str| RuleActionRow {
        action: action.into(),
        ..RuleActionRow::default()
    };
    let mut rows: Vec<RuleActionRow> = input
        .iter()
        .map(|a| match a {
            RuleActionInput::Category { category_id } => RuleActionRow {
                category_id: Some(category_id.clone()),
                ..row(SET_CATEGORY)
            },
            RuleActionInput::Memo { text } => RuleActionRow {
                text_value: Some(text.trim().into()),
                ..row(SET_MEMO)
            },
            RuleActionInput::Status { status } => RuleActionRow {
                text_value: Some(wire(*status)),
                ..row(SET_STATUS)
            },
        })
        .collect();
    rows.sort_by(|a, b| a.action.cmp(&b.action));
    rows
}

fn condition_content(rows: &[RuleConditionRow]) -> Vec<RuleConditionRow> {
    rows.iter()
        .map(|c| RuleConditionRow {
            id: String::new(),
            rule_id: String::new(),
            ..c.clone()
        })
        .collect()
}

/// What the user can edit: an old payee or tag is left out.
fn action_content(rows: &[RuleActionRow]) -> Vec<RuleActionRow> {
    let mut rows: Vec<RuleActionRow> = rows
        .iter()
        .filter(|a| is_editable(a))
        .map(|a| RuleActionRow {
            id: String::new(),
            rule_id: String::new(),
            ..a.clone()
        })
        .collect();
    rows.sort_by(|a, b| a.action.cmp(&b.action));
    rows
}

fn is_editable(a: &RuleActionRow) -> bool {
    [SET_CATEGORY, SET_MEMO, SET_STATUS].contains(&a.action.as_str())
}

fn deleted_action(a: &RuleActionRow) -> RuleActionRow {
    RuleActionRow {
        deleted: true,
        ..a.clone()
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
