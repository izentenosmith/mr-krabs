//! What a save of the account's edit form changes (REQ-720; DEC-760, DEC-779, DEC-781), as
//! `recurring::opened` does for a recurring item.

use crate::MoneyDto;
use crate::api::{AccountDto, AccountInput, AccountScope, MoneyInput, OpeningBalanceInput};
use crate::support::{as_shown, keep};

/// The input that saves what was edited and leaves the rest as it is stored; `None` when nothing
/// was edited.
pub(super) fn with_only_edits(
    mut input: AccountInput,
    mut opened: AccountInput,
    stored: AccountInput,
) -> Option<AccountInput> {
    // The form leaves out an untouched owner, because one that is sent is a move (F25).
    if input.scope == Some(AccountScope::Personal) && input.owner_member_id.is_none() {
        input.owner_member_id.clone_from(&opened.owner_member_id);
    }
    for account in [&mut input, &mut opened] {
        let opening = account.opening_balance.as_mut().map(|o| &mut o.amount);
        for money in opening.into_iter().chain(&mut account.credit_limit) {
            as_shown(money);
        }
    }
    if input == opened {
        return None;
    }

    let is_one_kind = input.kind == opened.kind && stored.kind == opened.kind;
    let is_one_currency = input.currency == opened.currency && stored.currency == opened.currency;
    let is_opening_edited = input.opening_balance != opened.opening_balance;
    let is_limit_edited = input.credit_limit != opened.credit_limit;
    let is_statement_edited = input.statement_day != opened.statement_day;
    let is_due_edited = input.due_day != opened.due_day;
    let is_link_edited = input.linked_account_id != opened.linked_account_id;

    // The type brings the card's fields; the currency, what is in it and the section in another.
    let mut has_kind = !is_one_kind
        && (input.kind != opened.kind
            || is_limit_edited
            || is_statement_edited
            || is_due_edited
            || is_link_edited);
    let mut has_currency = !is_one_currency
        && (input.currency != opened.currency
            || is_opening_edited
            || is_limit_edited
            || is_link_edited);
    if !is_one_kind && !is_one_currency {
        // The limit and the section belong to both.
        has_kind |= has_currency;
        has_currency = has_kind;
    }
    let (scope, visibility, owner_member_id) = keep(
        (input.scope, input.visibility, input.owner_member_id),
        &(opened.scope, opened.visibility, opened.owner_member_id),
        (stored.scope, stored.visibility, stored.owner_member_id),
    );
    Some(AccountInput {
        name: keep(input.name, &opened.name, stored.name),
        kind: pick(has_kind, input.kind, stored.kind),
        currency: pick(has_currency, input.currency, stored.currency),
        scope,
        visibility,
        institution: keep(input.institution, &opened.institution, stored.institution),
        number_mask: keep(input.number_mask, &opened.number_mask, stored.number_mask),
        opening_balance: pick(
            is_opening_edited || has_currency,
            input.opening_balance,
            stored.opening_balance,
        ),
        credit_limit: pick(
            is_limit_edited || has_kind || has_currency,
            input.credit_limit,
            stored.credit_limit,
        ),
        statement_day: pick(
            is_statement_edited || has_kind,
            input.statement_day,
            stored.statement_day,
        ),
        due_day: pick(is_due_edited || has_kind, input.due_day, stored.due_day),
        linked_account_id: pick(
            is_link_edited || has_kind || has_currency,
            input.linked_account_id,
            stored.linked_account_id,
        ),
        owner_member_id,
    })
}

fn pick<T>(is_input: bool, input: T, stored: T) -> T {
    if is_input { input } else { stored }
}

/// The stored account as the form sends it: Rust reads its own text back to the same amount.
pub(super) fn as_input(account: AccountDto, opening: Option<(MoneyDto, String)>) -> AccountInput {
    AccountInput {
        name: account.name,
        kind: account.kind,
        currency: account.currency,
        scope: Some(account.scope),
        visibility: Some(account.visibility),
        institution: account.institution,
        number_mask: account.number_mask,
        opening_balance: opening.map(|(amount, date)| OpeningBalanceInput {
            amount: MoneyInput::from(amount),
            date,
        }),
        credit_limit: account.credit_limit.map(MoneyInput::from),
        statement_day: account.statement_day,
        due_day: account.due_day,
        linked_account_id: account.linked_account_id,
        owner_member_id: account.owner_member_id,
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    use super::*;

    fn account(changes: Value) -> AccountInput {
        let mut account = json!({ "name": "Visa", "kind": "credit_card", "currency": "CLP",
            "scope": "personal", "visibility": "shared_full", "ownerMemberId": "ana",
            "institution": "Banco Uno", "openingBalance": opening("-$5.000", "2026-01-01"),
            "creditLimit": clp("$500.000"), "statementDay": 5, "dueDay": 20 });
        for (key, value) in changes.as_object().unwrap() {
            account[key] = value.clone();
        }
        serde_json::from_value(account).unwrap()
    }
    fn clp(amount: &str) -> Value {
        json!({ "amount": amount, "currency": "CLP" })
    }
    fn opening(amount: &str, date: &str) -> Value {
        json!({ "amount": clp(amount), "date": date })
    }
    fn saved(input: Value, stored: Value) -> Option<AccountInput> {
        with_only_edits(account(input), account(json!({})), account(stored))
    }

    #[test]
    fn each_field_alone_is_the_edited_one_or_the_stored_one() {
        let newer = json!({ "institution": "Banco Dos", "dueDay": 25, "creditLimit": clp("$9") });
        let expected = json!({ "name": "Otra", "institution": "Banco Dos", "dueDay": 25,
                               "creditLimit": clp("$9"), "statementDay": 7 });
        assert_eq!(
            saved(json!({ "name": "Otra", "statementDay": 7 }), newer),
            Some(account(expected))
        );
    }

    #[test]
    fn an_amount_typed_another_way_is_not_an_edit_and_another_sign_is() {
        for same in ["-5000", "-5.000", "- $5.000", "(5.000)", "\u{2212}$5.000"] {
            let typed = json!({ "openingBalance": opening(same, "2026-01-01") });
            assert_eq!(saved(typed.clone(), json!({})), None, "{same}");
            // With something else edited, the newer one stays.
            let newer = json!({ "openingBalance": opening("-$7.000", "2026-01-02") });
            let mut renamed = typed;
            renamed["name"] = json!("Otra");
            let mut expected = newer.clone();
            expected["name"] = json!("Otra");
            assert_eq!(saved(renamed, newer), Some(account(expected)), "{same}");
        }
        let positive = json!({ "openingBalance": opening("$5.000", "2026-01-01") });
        assert_eq!(
            saved(positive.clone(), json!({})),
            Some(account(positive)),
            "the sign is the amount's"
        );
        // One that can't be read is an edit, which the command then refuses.
        let unread = json!({ "openingBalance": opening("cinco", "2026-01-01") });
        assert_eq!(saved(unread.clone(), json!({})), Some(account(unread)));
    }

    #[test]
    fn an_opening_balance_goes_with_its_date() {
        let newer = json!({ "openingBalance": opening("-$7.000", "2026-01-02") });
        let ours = json!({ "openingBalance": opening("-$5.000", "2026-02-01") });
        assert_eq!(saved(ours.clone(), newer), Some(account(ours)));
    }

    #[test]
    fn an_owner_left_out_is_the_one_it_opened_with() {
        let theirs = json!({ "ownerMemberId": "beto", "visibility": "private" });
        let mut renamed = theirs.clone();
        renamed["name"] = json!("Otra");
        assert_eq!(
            saved(json!({ "name": "Otra", "ownerMemberId": null }), theirs),
            Some(account(renamed))
        );
        assert_eq!(saved(json!({ "ownerMemberId": null }), json!({})), None);
        // Given to the household it has none, and who sees it goes with that.
        let given = json!({ "scope": "household", "visibility": null, "ownerMemberId": null });
        assert_eq!(
            saved(given.clone(), json!({ "visibility": "private" })),
            Some(account(given))
        );
    }

    #[test]
    fn a_type_or_a_currency_changed_by_either_side_brings_what_depends_on_it() {
        let plain = json!({ "kind": "checking", "creditLimit": null, "statementDay": null,
                            "dueDay": null });
        // Untouched, what the other side made of it stays; edited, the form's comes whole.
        let mut renamed = plain.clone();
        renamed["name"] = json!("Otra");
        assert_eq!(
            saved(json!({ "name": "Otra" }), plain.clone()),
            Some(account(renamed))
        );
        let due = json!({ "dueDay": 28 });
        assert_eq!(saved(due.clone(), plain), Some(account(due)));

        let usd = |amount: &str| json!({ "amount": amount, "currency": "USD" });
        let dollars = json!({ "currency": "USD", "creditLimit": usd("US$100"),
            "openingBalance": { "amount": usd("-US$9"), "date": "2026-01-01" }, "dueDay": 25 });
        let limit = json!({ "creditLimit": clp("$600.000") });
        let mut expected = limit.clone();
        expected["dueDay"] = json!(25);
        assert_eq!(saved(limit, dollars.clone()), Some(account(expected)));
        let mut expected = dollars.clone();
        expected["statementDay"] = json!(7);
        assert_eq!(
            saved(json!({ "statementDay": 7 }), dollars),
            Some(account(expected))
        );
    }
}
