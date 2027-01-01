//! What a save of the rule's edit form changes (REQ-720; DEC-760, DEC-779, DEC-781), as
//! `recurring::opened` does for a recurring item: the conditions together; the name, the scope and
//! each result alone.

use std::mem::discriminant;

use crate::ApiError;
use crate::api::{
    MoneyInput, RuleActionDto, RuleActionInput, RuleConditionDto, RuleConditionInput, RuleDto,
    RuleInput,
};
use crate::support::{as_shown, keep};

/// `input` with its amounts as Rust shows them.
pub(super) fn normalized(mut input: RuleInput) -> RuleInput {
    for condition in &mut input.conditions {
        if let RuleConditionInput::Amount { from, to } = condition {
            as_shown(from);
            as_shown(to);
        }
    }
    input
}

/// The input that saves what was edited and leaves the rest as it is stored. `input` and `opened`
/// are [`normalized`].
pub(super) fn with_only_edits(input: &RuleInput, opened: &RuleInput, stored: RuleDto) -> RuleInput {
    let conditions = stored.conditions.into_iter().map(condition).collect();
    let actions: Vec<_> = stored.actions.into_iter().map(action).collect();
    RuleInput {
        id: input.id.clone(),
        name: keep(input.name.clone(), &opened.name, Some(stored.name)),
        language: input.language,
        is_enabled: keep(input.is_enabled, &opened.is_enabled, stored.is_enabled),
        scope: keep(input.scope, &opened.scope, stored.scope),
        conditions: keep(input.conditions.clone(), &opened.conditions, conditions),
        actions: edited_actions(&input.actions, &opened.actions, &actions),
        review_id: input.review_id.clone(),
    }
}

fn edited_actions(
    input: &[RuleActionInput],
    opened: &[RuleActionInput],
    stored: &[RuleActionInput],
) -> Vec<RuleActionInput> {
    let mut kinds = Vec::new();
    for kind in stored.iter().chain(input).map(discriminant) {
        if !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
        .into_iter()
        .flat_map(|kind| {
            let of = |actions: &[RuleActionInput]| -> Vec<RuleActionInput> {
                let of_kind = actions.iter().filter(|a| discriminant(*a) == kind);
                of_kind.cloned().collect()
            };
            keep(of(input), &of(opened), of(stored))
        })
        .collect()
}

/// A refusal of `saved`, with each condition and result named by its place in `sent`, which is
/// what the form shows; past its end when it isn't there.
pub(super) fn in_the_forms_places(
    mut error: ApiError,
    saved: &RuleInput,
    sent: &RuleInput,
) -> ApiError {
    let place = |path: String| -> String {
        let mut parts = path.splitn(3, '.');
        let (Some(list), Some(Ok(n))) = (parts.next(), parts.next().map(str::parse::<usize>))
        else {
            return path;
        };
        let (at, len) = match list {
            "conditions" => {
                let refused = saved.conditions.get(n);
                let at = if sent.conditions.get(n) == refused {
                    Some(n)
                } else {
                    sent.conditions.iter().position(|c| Some(c) == refused)
                };
                (at, sent.conditions.len())
            }
            "actions" => {
                let refused = saved.actions.get(n).map(discriminant);
                // A kind given twice is refused on the second one.
                let at = if sent.actions.get(n).map(discriminant) == refused {
                    Some(n)
                } else {
                    let mut kinds = sent.actions.iter().map(discriminant);
                    kinds.position(|kind| Some(kind) == refused)
                };
                (at, sent.actions.len())
            }
            _ => return path,
        };
        let at = at.unwrap_or(len.saturating_add(n));
        match parts.next() {
            Some(rest) => format!("{list}.{at}.{rest}"),
            None => format!("{list}.{at}"),
        }
    };
    error.fields = error
        .fields
        .map(|fields| fields.into_iter().map(|(k, v)| (place(k), v)).collect());
    error
}

fn condition(c: RuleConditionDto) -> RuleConditionInput {
    match c {
        RuleConditionDto::Description { op, text } => RuleConditionInput::Description { op, text },
        RuleConditionDto::DescriptionOneOf { texts } => {
            RuleConditionInput::DescriptionOneOf { texts }
        }
        RuleConditionDto::Amount { from, to } => {
            // Rust reads its own text back to the same amount.
            let [from, to] = [from, to].map(MoneyInput::from);
            RuleConditionInput::Amount { from, to }
        }
        RuleConditionDto::Account { account_id } => RuleConditionInput::Account { account_id },
        RuleConditionDto::AccountOneOf { account_ids } => {
            RuleConditionInput::AccountOneOf { account_ids }
        }
        RuleConditionDto::Date { from, to } => RuleConditionInput::Date { from, to },
    }
}

fn action(a: RuleActionDto) -> RuleActionInput {
    match a {
        RuleActionDto::Category { category_id } => RuleActionInput::Category { category_id },
        RuleActionDto::Memo { text } => RuleActionInput::Memo { text },
        RuleActionDto::Status { status } => RuleActionInput::Status { status },
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::{assert_eq, assert_ne};
    use serde_json::{Value, json};

    use super::*;
    use crate::ErrorCode;

    fn rule(texts: &[&str], actions: Value) -> RuleInput {
        let conditions: Vec<Value> = texts
            .iter()
            .map(|text| json!({ "type": "description", "op": "contains", "text": text }))
            .collect();
        serde_json::from_value(json!({ "id": "r", "name": "Ferias", "isEnabled": true,
            "scope": "household", "conditions": conditions, "actions": actions }))
        .unwrap()
    }
    fn category(id: &str) -> Value {
        json!({ "type": "category", "categoryId": id })
    }
    fn memo(text: &str) -> Value {
        json!({ "type": "memo", "text": text })
    }
    fn stored(rule: &RuleInput) -> RuleDto {
        let mut dto = serde_json::to_value(rule).unwrap();
        dto["payeeName"] = Value::Null;
        dto["isSuspended"] = json!(false);
        serde_json::from_value(dto).unwrap()
    }
    fn json_of(rule: &RuleInput) -> Value {
        serde_json::to_value(rule).unwrap()
    }

    #[test]
    fn each_result_is_the_edited_one_or_the_stored_one() {
        let opened = rule(&["FERIA"], json!([category("c"), memo("nota")]));
        let mut now = rule(&["OTRA"], json!([memo("nueva")]));
        now.is_enabled = false;
        let input = rule(&["FERIA"], json!([category("c2"), memo("nota")]));
        let saved = with_only_edits(&input, &opened, stored(&now));
        let mut expected = rule(&["OTRA"], json!([memo("nueva"), category("c2")]));
        expected.is_enabled = false;
        assert_eq!(json_of(&saved), json_of(&expected));
        // One taken away here goes, and one that came meanwhile stays.
        let input = rule(&["FERIA"], json!([memo("nota")]));
        let now = rule(
            &["FERIA"],
            json!([category("c"), memo("nota"), { "type": "status", "status": "cleared" }]),
        );
        let saved = with_only_edits(&input, &opened, stored(&now));
        let expected = json!([memo("nota"), { "type": "status", "status": "cleared" }]);
        assert_eq!(json_of(&saved)["actions"], expected);
    }

    #[test]
    fn a_range_typed_another_way_is_not_an_edit_and_another_sign_is() {
        let range = |from: &str| {
            let mut rule = json_of(&rule(&[], json!([category("c")])));
            rule["conditions"] = json!([{ "type": "amount",
                "from": { "amount": from, "currency": "CLP" },
                "to": { "amount": "$9.000", "currency": "CLP" } }]);
            json_of(&normalized(serde_json::from_value(rule).unwrap()))
        };
        assert_eq!(range("-5000"), range("\u{2212}$5.000"));
        assert_ne!(range("-5000"), range("$5.000"));
    }

    #[test]
    fn a_refusal_names_the_place_the_form_shows() {
        let sent = rule(&["FERIA", "PAN"], json!([category("c"), memo("nota")]));
        let saved = rule(&["PAN", "OTRA"], json!([memo("nota"), category("c")]));
        let places = |path: &str| {
            let mut e = ApiError::new(ErrorCode::Validation, "refused");
            e.fields = Some([(path.to_owned(), "x".to_owned())].into());
            let fields = in_the_forms_places(e, &saved, &sent).fields.unwrap();
            fields.into_keys().next().unwrap()
        };
        assert_eq!(places("actions.0.text"), "actions.1.text");
        assert_eq!(places("actions.1.categoryId"), "actions.0.categoryId");
        assert_eq!(places("conditions.0.text"), "conditions.1.text");
        // The form doesn't show it.
        assert_eq!(places("conditions.1.text"), "conditions.3.text");
        for same in ["name", "conditions", "actions"] {
            assert_eq!(places(same), same);
        }
        let twice = rule(&["FERIA"], json!([category("c"), category("c2")]));
        let mut e = ApiError::new(ErrorCode::Validation, "refused");
        e.fields = Some([("actions.1".to_owned(), "x".to_owned())].into());
        let fields = in_the_forms_places(e, &twice, &twice).fields.unwrap();
        assert!(fields.contains_key("actions.1"), "{fields:?}");
    }
}
