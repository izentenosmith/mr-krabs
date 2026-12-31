//! What a save of a transaction's edit form changes (REQ-720; DEC-760, DEC-779, DEC-781), as
//! `recurring::opened` does for a recurring item.

use crate::api::{
    CategoryTxInput, MoneyInput, NewTxInput, RecurringLinkPatch, RefundInput, ShareDto, ShareMode,
    SharePartInput, SplitDto, SplitInput, TransferInput, TxDetailDto, TxEditDetailsInput, TxKind,
};
use crate::support::{as_shown, keep, text_as_shown};

/// Any transaction an edit can save, its type aside. Cuotas and exchanges are never edited.
struct Tx {
    kind: TxKind,
    account: String,
    to_account: Option<String>,
    category: Option<String>,
    amount: MoneyInput,
    /// The split, and whose an unshared expense is.
    sharing: (Option<SplitInput>, Option<String>),
    date: String,
    description: Option<String>,
    memo: Option<String>,
    link: Option<RecurringLinkPatch>,
}

impl Tx {
    fn read(input: NewTxInput) -> Result<Self, Box<NewTxInput>> {
        let of_category = |kind, c: CategoryTxInput| Tx {
            kind,
            account: c.account_id,
            to_account: None,
            category: Some(c.category_id),
            amount: c.amount,
            sharing: (c.split, c.attributed_member_id),
            date: c.date,
            description: c.description,
            memo: c.memo,
            link: c.recurring_link,
        };
        Ok(match input {
            NewTxInput::Expense(c) => of_category(TxKind::Expense, c),
            NewTxInput::Income(c) => of_category(TxKind::Income, c),
            NewTxInput::Transfer(t) => Tx {
                kind: TxKind::Transfer,
                account: t.from_account_id,
                to_account: Some(t.to_account_id),
                category: None,
                amount: t.amount,
                sharing: (None, None),
                date: t.date,
                description: t.description,
                memo: t.memo,
                link: t.recurring_link,
            },
            NewTxInput::Refund(r) => Tx {
                kind: TxKind::Refund,
                account: r.account_id,
                to_account: None,
                category: Some(r.category_id),
                amount: r.amount,
                sharing: (None, None),
                date: r.date,
                description: r.description,
                memo: r.memo,
                link: None,
            },
            NewTxInput::InstallmentPurchase(_) | NewTxInput::FxExchange(_) => {
                return Err(Box::new(input));
            }
        })
    }

    /// The stored one, as the form sends it: Rust reads its own text back to the same amount.
    fn stored(tx: TxDetailDto) -> Self {
        Tx {
            kind: tx.kind,
            account: tx.account_id,
            to_account: tx.to_account_id,
            category: tx.category_id,
            amount: MoneyInput::from(tx.amount),
            sharing: (tx.split.map(split_input), tx.attributed_member_id),
            date: tx.date,
            description: Some(tx.description),
            memo: Some(tx.memo),
            link: None,
        }
    }

    fn write(self) -> NewTxInput {
        let category_id = self.category.unwrap_or_default();
        let of_category = |category_id| CategoryTxInput {
            account_id: self.account.clone(),
            category_id,
            amount: self.amount.clone(),
            date: self.date.clone(),
            description: self.description.clone(),
            memo: self.memo.clone(),
            recurring_link: self.link.clone(),
            split: self.sharing.0.clone(),
            attributed_member_id: self.sharing.1.clone(),
        };
        match self.kind {
            TxKind::Income => NewTxInput::Income(of_category(category_id)),
            TxKind::Transfer => NewTxInput::Transfer(TransferInput {
                from_account_id: self.account,
                to_account_id: self.to_account.unwrap_or_default(),
                amount: self.amount,
                date: self.date,
                description: self.description,
                memo: self.memo,
                recurring_link: self.link,
            }),
            TxKind::Refund => NewTxInput::Refund(RefundInput {
                account_id: self.account,
                category_id,
                amount: self.amount,
                date: self.date,
                description: self.description,
                memo: self.memo,
            }),
            // An opening balance never gets here: `App::editable`.
            TxKind::Expense | TxKind::OpeningBalance => {
                NewTxInput::Expense(of_category(category_id))
            }
        }
    }

    fn has_fixed_split(&self) -> bool {
        let split = self.sharing.0.as_ref();
        split.is_some_and(|s| s.mode == ShareMode::Fixed)
    }
}

fn split_input(split: SplitDto) -> SplitInput {
    let is_fixed = split.mode == ShareMode::Fixed;
    let part = |share: ShareDto| SharePartInput {
        member_id: share.member_id,
        participant_id: share.participant_id,
        new_participant_name: None,
        value: is_fixed.then_some(share.amount.display),
    };
    SplitInput {
        mode: split.mode,
        parts: split.shares.into_iter().map(part).collect(),
    }
}

/// `input` with its amounts as Rust shows them.
pub(super) fn normalized(mut input: NewTxInput) -> NewTxInput {
    match &mut input {
        NewTxInput::Expense(c) | NewTxInput::Income(c) => {
            as_shown(&mut c.amount);
            let fixed = c.split.iter_mut().filter(|s| s.mode == ShareMode::Fixed);
            for value in fixed
                .flat_map(|s| &mut s.parts)
                .filter_map(|p| p.value.as_mut())
            {
                text_as_shown(value, &c.amount.currency);
            }
        }
        NewTxInput::Transfer(t) => as_shown(&mut t.amount),
        NewTxInput::Refund(r) => as_shown(&mut r.amount),
        NewTxInput::InstallmentPurchase(_) | NewTxInput::FxExchange(_) => {}
    }
    input
}

/// The input that saves what was edited and leaves the rest as it is stored. `input` and `opened`
/// are [`normalized`]. The link of `input` stays as it comes: without one, Rust keeps it.
pub(super) fn with_only_edits(
    input: NewTxInput,
    opened: NewTxInput,
    stored: TxDetailDto,
) -> NewTxInput {
    let input = match Tx::read(input) {
        Ok(input) => input,
        // The command refuses it.
        Err(input) => return *input,
    };
    let Ok(opened) = Tx::read(opened) else {
        // Nothing of it can be compared: all of it counts as edited.
        return input.write();
    };
    resolved(input, &opened, Tx::stored(stored)).write()
}

fn resolved(input: Tx, opened: &Tx, stored: Tx) -> Tx {
    let is_one_kind = input.kind == opened.kind && stored.kind == opened.kind;
    let currency = &opened.amount.currency;
    let is_one_currency = input.amount.currency == *currency && stored.amount.currency == *currency;
    let is_fixed = [&input, opened, &stored]
        .iter()
        .any(|tx| tx.has_fixed_split());

    let is_account_edited = input.account != opened.account;
    let is_to_edited = input.to_account != opened.to_account;
    let is_category_edited = input.category != opened.category;
    let is_amount_edited = input.amount != opened.amount;
    let is_sharing_edited = input.sharing != opened.sharing;
    let is_money_edited = is_account_edited || is_to_edited || is_amount_edited;

    // The type brings the accounts, the category, the amount and the split.
    let has_kind = !is_one_kind
        && (input.kind != opened.kind
            || is_money_edited
            || is_category_edited
            || is_sharing_edited);
    // An amount only fits an account in its currency, and fixed parts add up to one amount.
    let mut has_money = !is_one_currency && is_money_edited;
    let mut has_parts = is_fixed && (is_amount_edited || is_sharing_edited);
    if !is_one_currency && is_fixed {
        has_money |= has_parts;
        has_parts = has_money;
    }
    let pick = |is_input: bool, input, stored| if is_input { input } else { stored };
    Tx {
        kind: if has_kind { input.kind } else { stored.kind },
        account: if is_account_edited || has_kind || has_money {
            input.account
        } else {
            stored.account
        },
        to_account: pick(
            is_to_edited || has_kind || has_money,
            input.to_account,
            stored.to_account,
        ),
        category: pick(
            is_category_edited || has_kind,
            input.category,
            stored.category,
        ),
        amount: if is_amount_edited || has_kind || has_money || has_parts {
            input.amount
        } else {
            stored.amount
        },
        sharing: if is_sharing_edited || has_kind || has_parts {
            input.sharing
        } else {
            stored.sharing
        },
        date: keep(input.date, &opened.date, stored.date),
        description: keep(input.description, &opened.description, stored.description),
        memo: keep(input.memo, &opened.memo, stored.memo),
        link: input.link,
    }
}

/// The same for the details of an entry with a hidden account: each of them alone.
pub(super) fn details_with_only_edits(
    input: TxEditDetailsInput,
    opened: &TxEditDetailsInput,
    stored: TxDetailDto,
) -> TxEditDetailsInput {
    TxEditDetailsInput {
        id: input.id,
        date: keep(input.date, &opened.date, stored.date),
        description: keep(input.description, &opened.description, stored.description),
        memo: keep(input.memo, &opened.memo, stored.memo),
        category_id: keep(
            input.category_id,
            &opened.category_id,
            stored.category_id.unwrap_or_default(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::{Value, json};

    use super::*;

    fn tx(changes: Value) -> NewTxInput {
        let mut tx = json!({ "type": "expense", "accountId": "a", "categoryId": "c",
            "amount": clp("$10.000"), "date": "2026-11-05", "description": "pan", "memo": "" });
        for (key, value) in changes.as_object().unwrap() {
            tx[key] = value.clone();
        }
        serde_json::from_value(tx).unwrap()
    }
    fn clp(amount: &str) -> Value {
        json!({ "amount": amount, "currency": "CLP" })
    }
    fn split(mode: &str, values: [Option<&str>; 2]) -> Value {
        json!({ "mode": mode, "parts": [{ "memberId": "ana", "value": values[0] },
                                        { "memberId": "beto", "value": values[1] }] })
    }
    fn fixed(first: &str, second: &str) -> Value {
        split("fixed", [Some(first), Some(second)])
    }
    fn transfer(from: &str, to: &str, amount: Value) -> NewTxInput {
        serde_json::from_value(json!({ "type": "transfer", "fromAccountId": from,
            "toAccountId": to, "amount": amount, "date": "2026-11-05", "description": "pan",
            "memo": "" }))
        .unwrap()
    }
    fn saved(input: NewTxInput, opened: NewTxInput, stored: NewTxInput) -> NewTxInput {
        let [input, opened, stored] =
            [input, opened, stored].map(|t| Tx::read(normalized(t)).ok().unwrap());
        resolved(input, &opened, stored).write()
    }

    #[test]
    fn each_field_alone_is_the_edited_one_or_the_stored_one() {
        let newer = tx(json!({ "accountId": "b", "description": "feria",
                               "split": split("equal", [None, None]) }));
        let ours = tx(json!({ "amount": clp("$5.000"), "memo": "nota" }));
        let expected = tx(
            json!({ "accountId": "b", "description": "feria", "memo": "nota",
            "amount": clp("$5.000"), "split": split("equal", [None, None]) }),
        );
        assert_eq!(saved(ours, tx(json!({})), newer), expected);
    }

    #[test]
    fn an_amount_typed_another_way_is_not_an_edit() {
        let opened = tx(json!({ "split": fixed("$4.000", "$6.000") }));
        let typed = tx(json!({ "amount": clp("10000"), "split": fixed("4000", "6.000") }));
        assert_eq!(normalized(typed), normalized(opened));
        // The sign is part of it: the command refuses a negative one.
        let negative = tx(json!({ "amount": clp("-$10.000") }));
        assert_eq!(
            normalized(tx(json!({ "amount": clp("-10000") }))),
            normalized(negative.clone())
        );
        let newer = tx(json!({ "amount": clp("$8.000") }));
        assert_eq!(saved(negative.clone(), tx(json!({})), newer), negative);
    }

    #[test]
    fn an_amount_and_its_accounts_go_together_when_the_currency_is_another() {
        let usd = json!({ "amount": "US$9,50", "currency": "USD" });
        let newer = tx(json!({ "accountId": "usd", "amount": usd, "categoryId": "c2" }));
        let ours = tx(json!({ "amount": clp("$5.000") }));
        let expected = tx(json!({ "amount": clp("$5.000"), "categoryId": "c2" }));
        assert_eq!(saved(ours, tx(json!({})), newer.clone()), expected);
        let renamed = tx(json!({ "description": "feria" }));
        let expected = tx(
            json!({ "accountId": "usd", "amount": usd, "categoryId": "c2",
                                  "description": "feria" }),
        );
        assert_eq!(saved(renamed, tx(json!({})), newer), expected);

        let opened = transfer("a", "b", clp("$10.000"));
        let ours = transfer("a", "c", clp("$10.000"));
        let newer = transfer("usd", "usd2", usd);
        assert_eq!(saved(ours.clone(), opened.clone(), newer), ours);
        // Contrast: in one currency, each account alone.
        let newer = transfer("d", "b", clp("$10.000"));
        let expected = transfer("d", "c", clp("$10.000"));
        assert_eq!(saved(ours, opened, newer), expected);
    }

    #[test]
    fn a_split_in_fixed_amounts_and_the_amount_go_together() {
        let halves = tx(json!({ "split": split("equal", [None, None]) }));
        let newer = tx(
            json!({ "amount": clp("$20.000"), "split": fixed("$8.000", "$12.000"),
                               "categoryId": "c2" }),
        );
        let ours = tx(json!({ "amount": clp("$30.000"), "split": split("equal", [None, None]) }));
        let expected = tx(json!({ "amount": clp("$30.000"), "categoryId": "c2",
                                  "split": split("equal", [None, None]) }));
        assert_eq!(saved(ours, halves.clone(), newer.clone()), expected);
        let recategorized = tx(json!({ "split": split("equal", [None, None]),
                                       "categoryId": "c3" }));
        let expected = tx(
            json!({ "amount": clp("$20.000"), "split": fixed("$8.000", "$12.000"),
                                  "categoryId": "c3" }),
        );
        assert_eq!(saved(recategorized, halves, newer), expected);
    }

    #[test]
    fn whose_it_is_goes_with_the_split() {
        let shared = tx(json!({ "split": split("equal", [None, None]) }));
        let ours = tx(json!({ "attributedMemberId": "ana" }));
        assert_eq!(saved(ours.clone(), tx(json!({})), shared), ours);
    }

    #[test]
    fn a_type_changed_by_either_side_brings_what_depends_on_it() {
        let newer = tx(json!({ "type": "income", "categoryId": "sueldo",
                               "amount": clp("$90.000"), "memo": "nota" }));
        let ours = tx(json!({ "amount": clp("$5.000") }));
        let expected = tx(json!({ "amount": clp("$5.000"), "memo": "nota" }));
        assert_eq!(saved(ours, tx(json!({})), newer.clone()), expected);
        let renamed = tx(json!({ "description": "feria" }));
        let expected = tx(
            json!({ "type": "income", "categoryId": "sueldo", "memo": "nota",
            "amount": clp("$90.000"), "description": "feria" }),
        );
        assert_eq!(saved(renamed, tx(json!({})), newer), expected);
        let moved = transfer("a", "b", clp("$10.000"));
        let newer = tx(json!({ "accountId": "d" }));
        assert_eq!(saved(moved.clone(), tx(json!({})), newer), moved);
    }
}
