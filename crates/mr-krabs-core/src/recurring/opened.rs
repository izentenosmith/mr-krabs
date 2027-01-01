//! What a save of the edit form changes (REQ-720; DEC-760, DEC-779, DEC-781): the form also sends
//! the item as it was when it opened, and what is equal in both keeps the value stored now. What
//! comes out is an input like any other, which every existing check then judges.

use std::mem::discriminant;

use crate::api::{
    AmountExpectationDto, AmountExpectationInput, ApproximateAmountInput, ExactAmountInput,
    MoneyInput, RangeAmountInput, RecurringRuleDto, RecurringRuleInput, RecurringTemplateInput,
    SplitInput, TemplateCategoryInput, TemplateTransferInput,
};
use crate::support::{as_shown, keep};
use crate::{ApiError, App};

use super::Rule;
use crate::shares::posting_split;

/// `input` with its amounts as Rust shows them.
pub(super) fn normalized(mut input: RecurringRuleInput) -> RecurringRuleInput {
    match &mut input.amount {
        Some(AmountExpectationInput::Exact(a)) => as_shown(&mut a.amount),
        Some(AmountExpectationInput::Approximate(a)) => as_shown(&mut a.amount),
        Some(AmountExpectationInput::Range(a)) => {
            as_shown(&mut a.min);
            as_shown(&mut a.max);
        }
        None => {}
    }
    input
}

/// A template's accounts (the one paid from, and a transfer's other one) and its category.
#[derive(Clone, PartialEq)]
struct Parts {
    accounts: (String, Option<String>),
    category: Option<String>,
}

fn parts(template: &RecurringTemplateInput) -> Parts {
    match template {
        RecurringTemplateInput::Expense(t) | RecurringTemplateInput::Income(t) => Parts {
            accounts: (t.account_id.clone(), None),
            category: Some(t.category_id.clone()),
        },
        RecurringTemplateInput::Transfer(t) => Parts {
            accounts: (t.from_account_id.clone(), Some(t.to_account_id.clone())),
            category: None,
        },
    }
}

/// A template of `like`'s type.
fn template(like: &RecurringTemplateInput, parts: Parts) -> RecurringTemplateInput {
    let (account_id, to) = parts.accounts;
    let with_category = |account_id| TemplateCategoryInput {
        account_id,
        category_id: parts.category.unwrap_or_default(),
    };
    match like {
        RecurringTemplateInput::Expense(_) => {
            RecurringTemplateInput::Expense(with_category(account_id))
        }
        RecurringTemplateInput::Income(_) => {
            RecurringTemplateInput::Income(with_category(account_id))
        }
        RecurringTemplateInput::Transfer(_) => {
            RecurringTemplateInput::Transfer(TemplateTransferInput {
                from_account_id: account_id,
                to_account_id: to.unwrap_or_default(),
            })
        }
    }
}

/// `is_one_currency`: the amounts of the three are in the same one.
fn resolved(
    input: RecurringRuleInput,
    opened: &RecurringRuleInput,
    stored: RecurringRuleInput,
    is_one_currency: bool,
) -> RecurringRuleInput {
    let is_one_type = [&input, &stored].iter().all(|r| {
        r.kind == opened.kind && discriminant(&r.template) == discriminant(&opened.template)
    });
    // With no day of its own, the repetition's is the first date's.
    let is_day_of_date = [&input, opened, &stored]
        .iter()
        .any(|r| r.recurrence.month_day.is_none());
    // The type brings the accounts, the category, the amount and the split.
    let (kind, template, amount, split) = if is_one_type {
        let [new, old, now] = [&input, opened, &stored].map(|r| parts(&r.template));
        let (accounts, amount) = if is_one_currency {
            let source = keep(new.accounts.0, &old.accounts.0, now.accounts.0);
            let other = keep(new.accounts.1, &old.accounts.1, now.accounts.1);
            let amount = keep(input.amount, &opened.amount, stored.amount);
            ((source, other), amount)
        } else {
            // An amount only fits an account in its currency.
            keep(
                (new.accounts, input.amount),
                &(old.accounts, opened.amount.clone()),
                (now.accounts, stored.amount),
            )
        };
        let category = keep(new.category, &old.category, now.category);
        (
            input.kind,
            template(&input.template, Parts { accounts, category }),
            amount,
            keep(input.split, &opened.split, stored.split),
        )
    } else {
        keep(
            (input.kind, input.template, input.amount, input.split),
            &(
                opened.kind,
                opened.template.clone(),
                opened.amount.clone(),
                opened.split.clone(),
            ),
            (stored.kind, stored.template, stored.amount, stored.split),
        )
    };
    let (recurrence, start_date) = if is_day_of_date {
        keep(
            (input.recurrence, input.start_date),
            &(opened.recurrence.clone(), opened.start_date.clone()),
            (stored.recurrence, stored.start_date),
        )
    } else {
        (
            keep(input.recurrence, &opened.recurrence, stored.recurrence),
            keep(input.start_date, &opened.start_date, stored.start_date),
        )
    };
    RecurringRuleInput {
        id: input.id,
        name: keep(input.name, &opened.name, stored.name),
        kind,
        template,
        recurrence,
        start_date,
        window_days: keep(input.window_days, &opened.window_days, stored.window_days),
        amount,
        description: keep(input.description, &opened.description, stored.description),
        split,
    }
}

/// The stored rule as the form sends it: Rust reads its own text back to the same amount.
fn as_input(
    rule: RecurringRuleDto,
    template: RecurringTemplateInput,
    split: Option<SplitInput>,
) -> RecurringRuleInput {
    let amount = rule.amount.map(|a| match a {
        AmountExpectationDto::Exact(a) => AmountExpectationInput::Exact(ExactAmountInput {
            amount: MoneyInput::from(a.amount),
        }),
        AmountExpectationDto::Approximate(a) => {
            AmountExpectationInput::Approximate(ApproximateAmountInput {
                amount: MoneyInput::from(a.amount),
                tolerance_pct: a.tolerance_pct,
            })
        }
        AmountExpectationDto::Range(a) => AmountExpectationInput::Range(RangeAmountInput {
            min: MoneyInput::from(a.min),
            max: MoneyInput::from(a.max),
        }),
    });
    RecurringRuleInput {
        id: Some(rule.id),
        name: rule.name,
        kind: rule.kind,
        template,
        recurrence: rule.recurrence,
        start_date: rule.next_date,
        window_days: Some(rule.window_days),
        amount,
        description: Some(rule.description).filter(|d| !d.is_empty()),
        split,
    }
}

impl App {
    /// The input that saves what was edited of `rule` and leaves the rest as it is stored. `input`
    /// and `opened` are [`normalized`].
    pub(super) fn with_only_edits(
        &self,
        rule: &Rule,
        input: RecurringRuleInput,
        opened: &RecurringRuleInput,
    ) -> Result<RecurringRuleInput, ApiError> {
        let split = if rule.shares.is_empty() {
            None
        } else {
            let payer = self.payer_of_account(rule.account_id())?;
            Some(posting_split(payer.as_deref(), rule.weights()?)?)
        };
        let dto = self.rule_dto(rule, &self.names()?)?;
        let stored = as_input(dto, rule.template()?, split);
        let now = Some(rule.currency().to_owned());
        let is_one_currency =
            self.template_currency(&input)? == now && self.template_currency(opened)? == now;
        Ok(resolved(input, opened, stored, is_one_currency))
    }

    /// The currency an input's amounts are typed in; with none, its account's.
    fn template_currency(&self, input: &RecurringRuleInput) -> Result<Option<String>, ApiError> {
        Ok(match &input.amount {
            Some(AmountExpectationInput::Exact(a)) => Some(a.amount.currency.clone()),
            Some(AmountExpectationInput::Approximate(a)) => Some(a.amount.currency.clone()),
            Some(AmountExpectationInput::Range(a)) => Some(a.min.currency.clone()),
            None => {
                let (account, _) = parts(&input.template).accounts;
                self.store.account(&account)?.map(|a| a.currency_code)
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Value, json};

    use super::*;

    fn rule(changes: Value) -> RecurringRuleInput {
        let mut rule = json!({
            "id": "r", "name": "Arriendo", "kind": "bill",
            "template": expense("a", "c"),
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": "2030-01-05", "windowDays": 0,
            "amount": { "mode": "exact", "amount": { "amount": "650", "currency": "CLP" } },
            "description": "pago"
        });
        for (key, value) in changes.as_object().unwrap() {
            rule[key] = value.clone();
        }
        serde_json::from_value(rule).unwrap()
    }
    fn exact(amount: &str, currency: &str) -> Value {
        json!({ "mode": "exact", "amount": { "amount": amount, "currency": currency } })
    }
    fn expense(account: &str, category: &str) -> Value {
        json!({ "type": "expense", "accountId": account, "categoryId": category })
    }

    #[test]
    fn each_field_alone_is_the_edited_one_or_the_stored_one() {
        let saved = resolved(
            rule(json!({ "name": "Casa", "template": expense("a", "c2") })),
            &rule(json!({})),
            rule(
                json!({ "template": expense("b", "c"), "amount": exact("700", "CLP"),
                         "windowDays": 3, "description": "otro" }),
            ),
            true,
        );
        let expected = rule(json!({ "name": "Casa", "template": expense("b", "c2"),
            "amount": exact("700", "CLP"), "windowDays": 3, "description": "otro" }));
        assert_eq!(saved, expected);
    }

    #[test]
    fn an_amount_typed_another_way_is_not_an_edit() {
        for (typed, shown) in [("650.000", "$650.000"), ("-650000", "\u{2212}$650.000")] {
            let [typed, shown] =
                [typed, shown].map(|a| normalized(rule(json!({ "amount": exact(a, "CLP") }))));
            assert_eq!(typed, shown);
        }
        let range = |min: &str| {
            json!({ "mode": "range", "min": { "amount": min, "currency": "CLP" },
                    "max": { "amount": "$9.000", "currency": "CLP" } })
        };
        let [typed, shown, other] = ["5000", "$5.000", "-$5.000"]
            .map(|min| normalized(rule(json!({ "amount": range(min) }))));
        assert_eq!(typed, shown);
        assert_ne!(typed, other);
    }

    #[test]
    fn an_amount_and_its_account_go_together_when_the_currency_is_another() {
        let stored = rule(json!({ "template": expense("usd", "c2"), "amount": exact("9", "USD") }));
        let edited = rule(json!({ "amount": exact("700", "CLP") }));
        let saved = resolved(edited, &rule(json!({})), stored.clone(), false);
        let expected =
            rule(json!({ "template": expense("a", "c2"), "amount": exact("700", "CLP") }));
        assert_eq!(saved, expected);
        let renamed = rule(json!({ "name": "Casa" }));
        let saved = resolved(renamed, &rule(json!({})), stored, false);
        let expected = rule(json!({ "name": "Casa", "template": expense("usd", "c2"),
                                    "amount": exact("9", "USD") }));
        assert_eq!(saved, expected);
    }

    #[test]
    fn a_type_changed_by_either_side_brings_what_depends_on_it() {
        let transfer = json!({ "kind": "transfer", "amount": exact("9", "CLP"),
            "template": { "type": "transfer", "fromAccountId": "a", "toAccountId": "b" } });
        let edited = rule(json!({ "amount": exact("700", "CLP") }));
        let saved = resolved(
            edited.clone(),
            &rule(json!({})),
            rule(transfer.clone()),
            true,
        );
        assert_eq!(saved, edited);
        let renamed = rule(json!({ "name": "Casa" }));
        let saved = resolved(renamed, &rule(json!({})), rule(transfer.clone()), true);
        let mut expected = transfer;
        expected["name"] = json!("Casa");
        assert_eq!(saved, rule(expected));
    }

    #[test]
    fn a_repetition_with_no_day_of_its_own_goes_with_its_date() {
        let weekly = json!({ "freq": "weekly", "interval": 1, "monthDay": null });
        let every_two = json!({ "freq": "weekly", "interval": 2, "monthDay": null });
        let opened = rule(json!({ "recurrence": weekly }));
        let saved = resolved(
            rule(json!({ "recurrence": every_two })),
            &opened,
            rule(json!({ "recurrence": weekly, "startDate": "2030-01-09" })),
            true,
        );
        assert_eq!(saved, rule(json!({ "recurrence": every_two })));
        // Contrast: with its own day, a date paid meanwhile stays.
        let every_two = json!({ "freq": "monthly", "interval": 2, "monthDay": 5 });
        let saved = resolved(
            rule(json!({ "recurrence": every_two })),
            &rule(json!({})),
            rule(json!({ "startDate": "2030-02-05" })),
            true,
        );
        let expected = rule(json!({ "recurrence": every_two, "startDate": "2030-02-05" }));
        assert_eq!(saved, expected);
    }
}
