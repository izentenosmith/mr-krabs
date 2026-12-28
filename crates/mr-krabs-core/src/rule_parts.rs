//! A rule's conditions and actions: what the user sends, how they are stored, and what the app
//! and `mrk_domain::rules` read back.

use mrk_domain::recurring::Date;
use mrk_domain::rules::{Condition, TextOp};
use mrk_money::Money;
use mrk_store::{RuleActionRow, RuleConditionRow};

use crate::ApiError;
use crate::FieldReason;
use crate::api::{
    MoneyDto, MoneyInput, RuleActionInput, RuleConditionDto, RuleConditionInput, RuleTextOp,
};
use crate::support::{Fields, currency_code, from_wire, parse_amount, wire};

/// Values of an "es una de".
const VALUES_MAX: usize = 50;
const ONE_OF: &str = "one_of";
pub(crate) const SET_CATEGORY: &str = "set_category";
pub(crate) const SET_MEMO: &str = "set_memo";
pub(crate) const SET_STATUS: &str = "set_status";

/// The rows of each condition: an "es una de" is several in a row.
pub(crate) fn groups(rows: &[RuleConditionRow]) -> impl Iterator<Item = &[RuleConditionRow]> {
    rows.chunk_by(|a, b| a.op == ONE_OF && b.op == ONE_OF && a.field == b.field)
}

/// A condition from its rows. "Es" is a range whose ends are the same.
pub(crate) fn condition(group: &[RuleConditionRow]) -> Result<Condition, ApiError> {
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

pub(crate) fn condition_dto(group: &[RuleConditionRow]) -> Result<RuleConditionDto, ApiError> {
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
pub(crate) fn condition_rows(
    f: &mut Fields,
    input: &[RuleConditionInput],
) -> Vec<RuleConditionRow> {
    let mut rows = Vec::new();
    for (i, c) in input.iter().enumerate() {
        let row = |field: &str, op: &str| RuleConditionRow {
            field: field.into(),
            op: op.into(),
            ..RuleConditionRow::default()
        };
        match c {
            RuleConditionInput::Description { op, text } => rows.push(RuleConditionRow {
                // The spaces of an expression are part of it.
                text_value: Some(match op {
                    RuleTextOp::Matches => text.clone(),
                    _ => text.trim().into(),
                }),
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
                    f.add(&to_field, FieldReason::CurrencyMismatch);
                } else if from.minor > to.minor {
                    f.add(&from_field, FieldReason::RangeOrder);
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
                        f.add(field, FieldReason::InvalidDate);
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
                    f.add(&from_field, FieldReason::InvalidRange);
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
        f.add(field, FieldReason::InvalidAmount);
    }
    amount
}

/// An "es una de": some values, not too many, and one per field, since its values are stored as
/// rows of that field.
pub(crate) fn check_values(
    f: &mut Fields,
    at: &str,
    part: &str,
    values: &[String],
    is_second: bool,
) {
    if is_second {
        f.add(at, FieldReason::NotAllowed);
    }
    if values.is_empty() {
        f.add(&format!("{at}.{part}"), FieldReason::Required);
    } else if values.len() > VALUES_MAX {
        f.add(&format!("{at}.{part}"), FieldReason::TooMany);
    }
}

pub(crate) fn action_rows(input: &[RuleActionInput]) -> Vec<RuleActionRow> {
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

pub(crate) fn condition_content(rows: &[RuleConditionRow]) -> Vec<RuleConditionRow> {
    rows.iter()
        .map(|c| RuleConditionRow {
            id: String::new(),
            rule_id: String::new(),
            ..c.clone()
        })
        .collect()
}

/// What the user can edit: an old payee or tag is left out.
pub(crate) fn action_content(rows: &[RuleActionRow]) -> Vec<RuleActionRow> {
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

pub(crate) fn is_editable(a: &RuleActionRow) -> bool {
    [SET_CATEGORY, SET_MEMO, SET_STATUS].contains(&a.action.as_str())
}

pub(crate) fn deleted_action(a: &RuleActionRow) -> RuleActionRow {
    RuleActionRow {
        deleted: true,
        ..a.clone()
    }
}
