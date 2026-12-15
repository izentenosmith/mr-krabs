//! Name-based command catalogue. The Tauri shell exposes each command as a typed
//! `#[tauri::command]`; the devserver exposes the same names over HTTP via [`dispatch`].
//! Both end up calling the same `App` methods, so behavior is identical.
//!
//! JSON argument keys are the Tauri parameter names: `{input}`, `{id}`, `{id, input}`,
//! `{query}`, or `{}`.

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::api::{
    AccountInput, AccountListQuery, BudgetCopyInput, BudgetMatrixQuery, BudgetSetInput,
    CardSummaryQuery, CashFlowQuery, CategoryArchiveInput, CategoryDeleteInput, CategoryInput,
    CategoryMoveInput, CategoryTreeQuery, CategoryUpdateInput, FxImportInput, FxRateInput,
    FxRateQuery, HouseholdInput, InstallmentPreviewInput, MonthCalendarQuery, NetWorthQuery,
    NewTxInput, OccurrenceRef, RecurringDetectQuery, RecurringDismissInput, RecurringLinkInput,
    RecurringPostInput, RecurringRuleInput, SettingsUpdateInput, SpendingQuery, TxQuery,
    UpcomingQuery,
};
use crate::{ApiError, App, ErrorCode};

/// Every command available to the UI, in catalogue order.
pub const COMMANDS: &[&str] = &[
    "app_health",
    "app_bootstrap",
    "household_create",
    "settings_get",
    "money_parse",
    "account_list",
    "account_get",
    "account_create",
    "account_update",
    "account_archive",
    "category_tree",
    "tx_create",
    "tx_get",
    "tx_list",
    "tx_update",
    "tx_delete",
    "tx_restore",
    "category_create",
    "category_update",
    "category_move",
    "category_archive",
    "category_delete",
    "budget_set",
    "budget_copy_month",
    "budget_matrix",
    "report_month_calendar",
    "report_cash_flow",
    "report_spending",
    // M4 (DEC-105, REQ-35): NOT_IMPLEMENTED until each slice lands.
    "settings_update",
    "card_summary",
    "installment_plan_preview",
    "recurring_list",
    "recurring_upsert",
    "recurring_delete",
    "recurring_post",
    "recurring_skip",
    "recurring_link",
    "recurring_candidates",
    "recurring_since_last_run",
    "recurring_detect",
    "recurring_dismiss",
    "report_upcoming",
    "report_net_worth",
    "fx_rate_list",
    "fx_rate_upsert",
    "fx_rate_delete",
    "fx_rate_import_csv",
];

#[derive(serde::Deserialize)]
struct Input<T> {
    input: T,
}

#[derive(serde::Deserialize)]
struct Id {
    id: String,
}

#[derive(serde::Deserialize)]
struct IdInput<T> {
    id: String,
    input: T,
}

#[derive(serde::Deserialize)]
struct Query<T> {
    query: T,
}

/// Executes a command by name with JSON arguments (`{}` when the command takes none).
/// Arguments are deserialized before the command runs, so malformed input is `VALIDATION`.
pub fn dispatch(app: &mut App, name: &str, args: Value) -> Result<Value, ApiError> {
    match name {
        "app_health" => to_value(app.health()?),
        "app_bootstrap" => to_value(app.bootstrap()?),
        "household_create" => {
            let a: Input<HouseholdInput> = from_args(args)?;
            to_value(app.household_create(a.input)?)
        }
        "settings_get" => to_value(app.settings_get()?),
        "money_parse" => {
            let a: Input<crate::MoneyInput> = from_args(args)?;
            to_value(app.money_parse(a.input)?)
        }
        "account_list" => {
            let a: Query<AccountListQuery> = from_args(args)?;
            to_value(app.account_list(a.query)?)
        }
        "account_get" => {
            let a: Id = from_args(args)?;
            to_value(app.account_get(a.id)?)
        }
        "account_create" => {
            let a: Input<AccountInput> = from_args(args)?;
            to_value(app.account_create(a.input)?)
        }
        "account_update" => {
            let a: IdInput<AccountInput> = from_args(args)?;
            to_value(app.account_update(a.id, a.input)?)
        }
        "account_archive" => {
            let a: Id = from_args(args)?;
            to_value(app.account_archive(a.id)?)
        }
        "category_tree" => {
            let a: Query<CategoryTreeQuery> = from_args(args)?;
            to_value(app.category_tree(a.query)?)
        }
        "tx_create" => {
            let a: Input<NewTxInput> = from_args(args)?;
            to_value(app.tx_create(a.input)?)
        }
        "tx_get" => {
            let a: Id = from_args(args)?;
            to_value(app.tx_get(a.id)?)
        }
        "tx_list" => {
            let a: Query<TxQuery> = from_args(args)?;
            to_value(app.tx_list(a.query)?)
        }
        "tx_update" => {
            let a: IdInput<NewTxInput> = from_args(args)?;
            to_value(app.tx_update(a.id, a.input)?)
        }
        "tx_delete" => {
            let a: Id = from_args(args)?;
            to_value(app.tx_delete(a.id)?)
        }
        "tx_restore" => {
            let a: Id = from_args(args)?;
            to_value(app.tx_restore(a.id)?)
        }
        "category_create" => {
            let a: Input<CategoryInput> = from_args(args)?;
            to_value(app.category_create(a.input)?)
        }
        "category_update" => {
            let a: Input<CategoryUpdateInput> = from_args(args)?;
            to_value(app.category_update(a.input)?)
        }
        "category_move" => {
            let a: Input<CategoryMoveInput> = from_args(args)?;
            to_value(app.category_move(a.input)?)
        }
        "category_archive" => {
            let a: Input<CategoryArchiveInput> = from_args(args)?;
            to_value(app.category_archive(a.input)?)
        }
        "category_delete" => {
            let a: Input<CategoryDeleteInput> = from_args(args)?;
            to_value(app.category_delete(&a.input.id, a.input.merge_into_id.as_deref())?)
        }
        "budget_set" => {
            let a: Input<BudgetSetInput> = from_args(args)?;
            to_value(app.budget_set(a.input)?)
        }
        "budget_copy_month" => {
            let a: Input<BudgetCopyInput> = from_args(args)?;
            to_value(app.budget_copy_month(a.input)?)
        }
        "budget_matrix" => {
            let a: Query<BudgetMatrixQuery> = from_args(args)?;
            to_value(app.budget_matrix(a.query)?)
        }
        "report_month_calendar" => {
            let a: Query<MonthCalendarQuery> = from_args(args)?;
            to_value(app.report_month_calendar(a.query)?)
        }
        "report_cash_flow" => {
            let a: Query<CashFlowQuery> = from_args(args)?;
            to_value(app.report_cash_flow(a.query)?)
        }
        "report_spending" => {
            let a: Query<SpendingQuery> = from_args(args)?;
            to_value(app.report_spending(a.query)?)
        }
        "settings_update" => {
            let a: Input<SettingsUpdateInput> = from_args(args)?;
            to_value(app.settings_update(a.input)?)
        }
        "card_summary" => {
            let a: Query<CardSummaryQuery> = from_args(args)?;
            to_value(app.card_summary(a.query)?)
        }
        "installment_plan_preview" => {
            let a: Input<InstallmentPreviewInput> = from_args(args)?;
            to_value(app.installment_plan_preview(a.input)?)
        }
        "recurring_list" => to_value(app.recurring_list()?),
        "recurring_upsert" => {
            let a: Input<RecurringRuleInput> = from_args(args)?;
            to_value(app.recurring_upsert(a.input)?)
        }
        "recurring_delete" => {
            let a: Id = from_args(args)?;
            to_value(app.recurring_delete(a.id)?)
        }
        "recurring_post" => {
            let a: Input<RecurringPostInput> = from_args(args)?;
            to_value(app.recurring_post(a.input)?)
        }
        "recurring_skip" => {
            let a: Input<OccurrenceRef> = from_args(args)?;
            to_value(app.recurring_skip(a.input)?)
        }
        "recurring_link" => {
            let a: Input<RecurringLinkInput> = from_args(args)?;
            to_value(app.recurring_link(a.input)?)
        }
        "recurring_candidates" => {
            let a: Input<OccurrenceRef> = from_args(args)?;
            to_value(app.recurring_candidates(a.input)?)
        }
        "recurring_since_last_run" => to_value(app.recurring_since_last_run()?),
        "recurring_detect" => {
            let a: Query<RecurringDetectQuery> = from_args(args)?;
            to_value(app.recurring_detect(a.query)?)
        }
        "recurring_dismiss" => {
            let a: Input<RecurringDismissInput> = from_args(args)?;
            to_value(app.recurring_dismiss(a.input)?)
        }
        "report_upcoming" => {
            let a: Query<UpcomingQuery> = from_args(args)?;
            to_value(app.report_upcoming(a.query)?)
        }
        "report_net_worth" => {
            let a: Query<NetWorthQuery> = from_args(args)?;
            to_value(app.report_net_worth(a.query)?)
        }
        "fx_rate_list" => {
            let a: Query<FxRateQuery> = from_args(args)?;
            to_value(app.fx_rate_list(a.query)?)
        }
        "fx_rate_upsert" => {
            let a: Input<FxRateInput> = from_args(args)?;
            to_value(app.fx_rate_upsert(a.input)?)
        }
        "fx_rate_delete" => {
            let a: Id = from_args(args)?;
            to_value(app.fx_rate_delete(a.id)?)
        }
        "fx_rate_import_csv" => {
            let a: Input<FxImportInput> = from_args(args)?;
            to_value(app.fx_rate_import_csv(a.input)?)
        }
        other => Err(ApiError::new(
            ErrorCode::UnknownCommand,
            format!("unknown command {other:?}"),
        )),
    }
}

fn from_args<T: DeserializeOwned>(args: Value) -> Result<T, ApiError> {
    serde_json::from_value(args).map_err(ApiError::validation)
}

fn to_value<T: Serialize>(v: T) -> Result<Value, ApiError> {
    serde_json::to_value(v).map_err(ApiError::internal)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    fn app() -> App {
        App::open_in_memory().unwrap()
    }

    #[test]
    fn dispatches_health() {
        let v = dispatch(&mut app(), "app_health", json!({})).unwrap();
        assert_eq!(v["status"], "ok");
        assert!(v["schemaVersion"].is_number());
    }

    #[test]
    fn dispatches_money_parse_with_camel_case_args() {
        let v = dispatch(
            &mut app(),
            "money_parse",
            json!({ "input": { "amount": "27.990", "currency": "CLP" } }),
        )
        .unwrap();
        // Wire contract with @mr-krabs/api-client: camelCase, minor units as a string.
        insta::assert_json_snapshot!(v, @r#"
        {
          "currency": "CLP",
          "display": "$27.990",
          "minor": "27990"
        }
        "#);
    }

    #[test]
    fn bad_args_are_validation_errors() {
        let e = dispatch(&mut app(), "money_parse", json!({ "nope": 1 })).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
    }

    #[test]
    fn unknown_command() {
        let e = dispatch(&mut app(), "rm_rf", json!({})).unwrap_err();
        assert_eq!(e.code, ErrorCode::UnknownCommand);
    }

    #[test]
    fn catalogue_is_dispatchable() {
        let mut app = app();
        for name in COMMANDS {
            let r = dispatch(&mut app, name, json!({}));
            assert!(
                !matches!(
                    r,
                    Err(ApiError {
                        code: ErrorCode::UnknownCommand,
                        ..
                    })
                ),
                "{name} is listed but not dispatchable"
            );
        }
    }

    /// Valid documented arguments for every M1 command (the shapes in bindings.ts).
    fn m1_stub_calls() -> Vec<(&'static str, Value)> {
        let money = json!({ "amount": "27.990", "currency": "CLP" });
        let expense = json!({
            "type": "expense", "accountId": "a", "categoryId": "c",
            "amount": money, "date": "2026-11-21"
        });
        let account = json!({
            "name": "Cuenta", "kind": "checking", "currency": "CLP",
            "openingBalance": { "amount": money, "date": "2026-11-01" }
        });
        vec![
            ("app_bootstrap", json!({})),
            (
                "household_create",
                json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
            ),
            ("settings_get", json!({})),
            ("account_list", json!({ "query": { "view": "combined" } })),
            ("account_get", json!({ "id": "a" })),
            ("account_create", json!({ "input": account })),
            ("account_update", json!({ "id": "a", "input": account })),
            ("account_archive", json!({ "id": "a" })),
            ("category_tree", json!({ "query": { "kind": "expense" } })),
            ("tx_create", json!({ "input": expense })),
            ("tx_get", json!({ "id": "t" })),
            (
                "tx_list",
                json!({ "query": { "view": "household", "accountId": "a", "limit": 500 } }),
            ),
            ("tx_update", json!({ "id": "t", "input": expense })),
            ("tx_delete", json!({ "id": "t" })),
            ("tx_restore", json!({ "id": "t" })),
        ]
    }

    /// Valid documented arguments for every M2 command (DEC-30, the shapes in bindings.ts).
    fn m2_calls() -> Vec<(&'static str, Value)> {
        vec![
            (
                "category_create",
                json!({ "input": { "kind": "expense", "parentId": "p", "name": "Cine", "icon": "film" } }),
            ),
            (
                "category_update",
                json!({ "input": { "id": "c", "name": "Cine" } }),
            ),
            (
                "category_move",
                json!({ "input": { "id": "c", "parentId": null, "index": 0 } }),
            ),
            (
                "category_archive",
                json!({ "input": { "id": "c", "archived": true } }),
            ),
            (
                "category_delete",
                json!({ "input": { "id": "c", "mergeIntoId": "d" } }),
            ),
            (
                "budget_set",
                json!({ "input": { "period": "2026-11", "categoryId": "c", "scope": "household", "amount": "150.000" } }),
            ),
            (
                "budget_copy_month",
                json!({ "input": { "from": "2026-10", "to": "2026-11" } }),
            ),
            (
                "budget_matrix",
                json!({ "query": { "year": 2026, "view": "combined" } }),
            ),
            (
                "report_month_calendar",
                json!({ "query": { "month": "2026-11", "view": "household" } }),
            ),
            (
                "report_cash_flow",
                json!({ "query": { "from": "2026-01", "to": "2026-11", "view": "combined" } }),
            ),
            (
                "report_spending",
                json!({ "query": { "from": "2026-11", "to": "2026-11", "view": "personal" } }),
            ),
        ]
    }

    /// Valid documented arguments for every M4 command (REQ-35, the shapes in bindings.ts).
    fn m4_calls() -> Vec<(&'static str, Value)> {
        let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
        let rule = json!({
            "name": "Luz", "kind": "bill",
            "template": { "type": "expense", "accountId": "a", "categoryId": "c" },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": -1 },
            "startDate": "2026-12-31", "windowDays": 5,
            "amount": { "mode": "approximate", "amount": clp("35.000"), "tolerancePct": 10 },
            "description": "Enel"
        });
        let occurrence = json!({ "ruleId": "r", "occurrenceDate": "2026-12-31" });
        vec![
            (
                "settings_update",
                json!({ "input": { "budgetMode": "at_purchase" } }),
            ),
            (
                "card_summary",
                json!({ "query": { "accountId": "a", "asOf": "2026-12-06" } }),
            ),
            (
                "installment_plan_preview",
                json!({ "input": {
                    "accountId": "a", "price": clp("300.000"), "installments": 3,
                    "installmentAmount": clp("105.000"), "firstDueMonth": "2027-01"
                } }),
            ),
            ("recurring_list", json!({})),
            ("recurring_upsert", json!({ "input": rule })),
            ("recurring_delete", json!({ "id": "r" })),
            (
                "recurring_post",
                json!({ "input": {
                    "ruleId": "r", "occurrenceDate": "2026-12-31",
                    "amount": clp("36.200"), "date": "2027-01-02"
                } }),
            ),
            ("recurring_skip", json!({ "input": occurrence })),
            (
                "recurring_link",
                json!({ "input": { "ruleId": "r", "occurrenceDate": "2026-12-31", "entryId": "t" } }),
            ),
            ("recurring_candidates", json!({ "input": occurrence })),
            ("recurring_since_last_run", json!({})),
            (
                "recurring_detect",
                json!({ "query": { "from": "2025-12-01", "to": "2026-11-30" } }),
            ),
            ("recurring_dismiss", json!({ "input": { "key": "k" } })),
            ("report_upcoming", json!({ "query": { "days": 30 } })),
            (
                "report_net_worth",
                json!({ "query": { "from": "2026-01", "to": "2026-12", "view": "combined" } }),
            ),
            (
                "fx_rate_list",
                json!({ "query": { "base": "USD", "quote": "CLP", "from": "2026-01-01", "to": "2026-12-31" } }),
            ),
            (
                "fx_rate_upsert",
                json!({ "input": { "base": "USD", "quote": "CLP", "date": "2026-12-05", "rate": "950,12" } }),
            ),
            ("fx_rate_delete", json!({ "id": "x" })),
            (
                "fx_rate_import_csv",
                json!({ "input": { "path": "/tmp/dolar.csv", "base": "USD", "quote": "CLP", "overwrite": false } }),
            ),
        ]
    }

    /// The M4 commands that take no arguments (built by R1).
    const M4_NO_ARGS: [&str; 2] = ["recurring_list", "recurring_since_last_run"];

    /// The M4 commands still answering NOT_IMPLEMENTED: every M4 call but R1's recurring
    /// commands (REQ-40–43), which are built.
    fn m4_stub_calls() -> Vec<(&'static str, Value)> {
        m4_calls()
            .into_iter()
            .filter(|(name, _)| !name.starts_with("recurring_"))
            .collect()
    }

    /// Row counts of the change log and of every table an M4 stub's slice would write
    /// through the existing paths (C0 F15).
    fn row_counts(app: &App) -> Vec<i64> {
        [
            "change_log",
            "account",
            "journal_entry",
            "posting",
            "household",
            "installment_plan",
            "installment",
            "recurring_rule",
            "fx_rate",
            "local_setting",
        ]
        .iter()
        .map(|table| {
            app.store
                .connection()
                .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                .unwrap()
        })
        .collect()
    }

    /// REQ-35: every M4 command answers NOT_IMPLEMENTED to its documented arguments and writes
    /// nothing, until its slice lands.
    #[test]
    fn m4_commands_answer_not_implemented_and_write_nothing() {
        let mut app = household_app();
        let before = row_counts(&app);
        for (name, args) in m4_stub_calls() {
            let e = dispatch(&mut app, name, args).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "{name}: {e}");
        }
        assert_eq!(row_counts(&app), before);
    }

    /// REQ-35: commands without arguments ignore what they are sent, and a stub answers before
    /// any lookup (an unknown id is NOT_IMPLEMENTED, not NOT_FOUND) — also before onboarding.
    #[test]
    fn m4_stubs_answer_before_any_lookup() {
        let mut app = app();
        for name in M4_NO_ARGS {
            let out = dispatch(&mut app, name, json!({ "anything": 1 })).unwrap();
            assert_eq!(out, json!([]), "{name}");
        }
        for (name, args) in m4_stub_calls() {
            let e = dispatch(&mut app, name, args).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "{name}: {e}");
        }
        // The tracer call: every filter omitted (C0 F18).
        let e = dispatch(&mut app, "fx_rate_list", json!({ "query": {} })).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotImplemented);
        // The M4 parts of existing commands are refused before any lookup too (C0 F14): an
        // unknown id, and before onboarding.
        let card = json!({ "name": "Visa", "kind": "credit_card", "currency": "CLP", "dueDay": 5 });
        let fx = json!({
            "type": "fx_exchange", "fromAccountId": "a",
            "fromAmount": { "amount": "950.000", "currency": "CLP" }, "toAccountId": "b",
            "toAmount": { "amount": "1.000", "currency": "USD" }, "date": "2026-12-01"
        });
        for (name, args) in [
            ("account_create", json!({ "input": card })),
            ("account_update", json!({ "id": "unknown", "input": card })),
            ("tx_create", json!({ "input": fx })),
            ("tx_update", json!({ "id": "unknown", "input": fx })),
        ] {
            let e = dispatch(&mut app, name, args).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "{name}: {e}");
        }
        let mut app = household_app();
        for (name, args) in [
            ("account_update", json!({ "id": "unknown", "input": card })),
            ("tx_update", json!({ "id": "unknown", "input": fx })),
        ] {
            let e = dispatch(&mut app, name, args).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "{name}: {e}");
        }
    }

    fn checking_account(app: &mut App) -> Value {
        dispatch(
            app,
            "account_create",
            json!({ "input": { "name": "Cuenta", "kind": "checking", "currency": "CLP" } }),
        )
        .unwrap()["id"]
            .clone()
    }

    /// REQ-35: the new transaction types answer NOT_IMPLEMENTED in `tx_create` and
    /// `tx_update` and write nothing; without them nothing changes. A recurring link is built
    /// (R1): one to an unknown rule is refused and writes nothing.
    #[test]
    fn m4_transaction_inputs_answer_not_implemented() {
        let mut app = household_app();
        let account = checking_account(&mut app);
        let food = crate::seed::seed_id("expense.food.supermarket");
        let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
        let expense = json!({
            "type": "expense", "accountId": account, "categoryId": food,
            "amount": clp("5.000"), "date": "2026-12-01"
        });
        let tx = dispatch(&mut app, "tx_create", json!({ "input": expense })).unwrap();
        assert_eq!(tx["recurringRuleId"], Value::Null);
        assert_eq!(tx["installment"], Value::Null);
        assert_eq!(tx["toAmount"], Value::Null);
        let id = tx["id"].clone();
        let mut linked = expense.clone();
        linked["recurringLink"] = json!({ "ruleId": "r" });
        let mut unlinked = expense.clone();
        unlinked["recurringLink"] = json!({ "ruleId": null });
        let mut income = linked.clone();
        income["type"] = json!("income");
        income["categoryId"] = json!(crate::seed::seed_id("income.salary"));
        let pending = [
            json!({
                "type": "installment_purchase", "accountId": account, "categoryId": food,
                "price": clp("300.000"), "installments": 3, "installmentAmount": clp("105.000"),
                "interestCategoryId": food, "interestRate": "1,5", "budgetMode": "per_installment",
                "firstDueMonth": "2027-01", "date": "2026-12-01", "description": "Notebook"
            }),
            json!({
                "type": "fx_exchange", "fromAccountId": account,
                "fromAmount": clp("950.000"), "toAccountId": "usd",
                "toAmount": { "amount": "1.000", "currency": "USD" }, "date": "2026-12-01"
            }),
        ];
        let before = row_counts(&app);
        for input in pending {
            let e = dispatch(&mut app, "tx_create", json!({ "input": input })).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "create {input}: {e}");
            let e =
                dispatch(&mut app, "tx_update", json!({ "id": id, "input": input })).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "update {input}: {e}");
        }
        let unknown_rule = json!({ "ruleId": crate::seed::seed_id("no.such.rule") });
        for mut input in [linked, income] {
            input["recurringLink"] = unknown_rule.clone();
            let e = dispatch(&mut app, "tx_create", json!({ "input": input })).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotFound, "create {input}: {e}");
        }
        let tx = dispatch(
            &mut app,
            "tx_update",
            json!({ "id": id, "input": unlinked }),
        )
        .unwrap();
        assert_eq!(tx["recurringRuleId"], Value::Null);
        assert_eq!(row_counts(&app), before);
        // Without the M4 parts, M1 behaviour is unchanged.
        let mut edited = expense.clone();
        edited["amount"] = clp("6.000");
        let tx = dispatch(&mut app, "tx_update", json!({ "id": id, "input": edited })).unwrap();
        assert_eq!(tx["amount"]["minor"], "6000");
    }

    /// REQ-35: card fields answer NOT_IMPLEMENTED in `account_create`/`account_update` and
    /// write nothing; accounts show them as `null`.
    #[test]
    fn m4_card_fields_answer_not_implemented() {
        let mut app = household_app();
        let account = checking_account(&mut app);
        let base = json!({ "name": "Visa", "kind": "credit_card", "currency": "CLP" });
        let fields = [
            (
                "creditLimit",
                json!({ "amount": "2.000.000", "currency": "CLP" }),
            ),
            ("statementDay", json!(25)),
            ("dueDay", json!(5)),
            ("linkedAccountId", json!("usd")),
        ];
        let before = row_counts(&app);
        for (field, value) in fields {
            let mut input = base.clone();
            input[field] = value;
            let e = dispatch(&mut app, "account_create", json!({ "input": input })).unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "create {field}: {e}");
            let e = dispatch(
                &mut app,
                "account_update",
                json!({ "id": account, "input": input }),
            )
            .unwrap_err();
            assert_eq!(e.code, ErrorCode::NotImplemented, "update {field}: {e}");
        }
        assert_eq!(row_counts(&app), before);
        let got = dispatch(&mut app, "account_get", json!({ "id": account })).unwrap();
        for field in ["creditLimit", "statementDay", "dueDay", "linkedAccountId"] {
            assert_eq!(got["account"][field], Value::Null, "{field}");
        }
        let card = dispatch(&mut app, "account_create", json!({ "input": base })).unwrap();
        assert_eq!(card["kind"], "credit_card");
        assert_eq!(card["creditLimit"], Value::Null);
    }

    /// REQ-35: the M2 reports answer `converted: []` until F2.
    #[test]
    fn m2_reports_carry_an_empty_converted_list() {
        let mut app = household_app();
        for (name, args) in m2_calls().into_iter().filter(|(n, _)| {
            [
                "budget_matrix",
                "report_month_calendar",
                "report_cash_flow",
                "report_spending",
            ]
            .contains(n)
        }) {
            let v = dispatch(&mut app, name, args).unwrap();
            assert_eq!(v["converted"], json!([]), "{name}");
            assert!(v["excluded"].is_array(), "{name}");
        }
    }

    #[test]
    fn catalogue_lists_every_m1_m2_and_m4_command() {
        let mut expected: Vec<&str> = vec!["app_health", "money_parse"];
        expected.extend(m1_stub_calls().iter().map(|(n, _)| *n));
        expected.extend(m2_calls().iter().map(|(n, _)| *n));
        expected.extend(m4_calls().iter().map(|(n, _)| *n));
        let mut listed = COMMANDS.to_vec();
        listed.sort_unstable();
        expected.sort_unstable();
        assert_eq!(listed, expected);
    }

    #[test]
    fn commands_with_malformed_args_are_validation_errors() {
        let mut app = app();
        for (name, _) in m1_stub_calls()
            .into_iter()
            .chain(m2_calls())
            .chain(m4_calls())
        {
            if ["app_bootstrap", "settings_get"].contains(&name) || M4_NO_ARGS.contains(&name) {
                continue; // take no arguments
            }
            let e = dispatch(
                &mut app,
                name,
                json!({ "id": 1, "input": { "type": "split" } }),
            )
            .unwrap_err();
            assert_eq!(e.code, ErrorCode::Validation, "{name}: {e}");
        }
    }

    /// REQ-32: every M2 command is built (category_* by K1, budget writes by B1 in
    /// `tests/budget_commands.rs`, reports by R1); each report accepts its documented arguments.
    #[test]
    fn m2_reports_accept_their_documented_arguments() {
        const REPORTS: [&str; 4] = [
            "budget_matrix",
            "report_month_calendar",
            "report_cash_flow",
            "report_spending",
        ];
        let mut app = household_app();
        for (name, args) in m2_calls().into_iter().filter(|(n, _)| REPORTS.contains(n)) {
            dispatch(&mut app, name, args).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
    }

    fn household_app() -> App {
        let mut app = app();
        dispatch(
            &mut app,
            "household_create",
            json!({ "input": { "name": "Casa", "myName": "Yo", "baseCurrency": "CLP" } }),
        )
        .unwrap();
        app
    }

    fn expense_tree(app: &mut App) -> Vec<Value> {
        let v = dispatch(
            app,
            "category_tree",
            json!({ "query": { "kind": "expense" } }),
        )
        .unwrap();
        v.as_array().unwrap().clone()
    }

    fn ids(nodes: &[Value]) -> Vec<String> {
        nodes
            .iter()
            .flat_map(|n| {
                let mut out = vec![n["id"].as_str().unwrap().to_owned()];
                out.extend(ids(n["children"].as_array().unwrap()));
                out
            })
            .collect()
    }

    /// REQ-32: `category_delete` dispatches to the real `App::category_delete`.
    #[test]
    fn category_delete_dispatches_for_real() {
        let mut app = household_app();
        let tree = expense_tree(&mut app);
        let group = tree
            .iter()
            .find(|n| !n["children"].as_array().unwrap().is_empty())
            .unwrap();
        let leaf = group["children"][0]["id"].as_str().unwrap().to_owned();
        let group_id = group["id"].as_str().unwrap().to_owned();
        let other_root = tree
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .find(|id| *id != group_id)
            .unwrap();

        // An unused leaf is deleted outright.
        let v = dispatch(
            &mut app,
            "category_delete",
            json!({ "input": { "id": leaf } }),
        )
        .unwrap();
        assert_eq!(v, Value::Null);
        assert!(!ids(&expense_tree(&mut app)).contains(&leaf));
        let e = dispatch(
            &mut app,
            "category_delete",
            json!({ "input": { "id": leaf } }),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);

        // A group with sub-categories needs a merge target; with one, its children move.
        let e = dispatch(
            &mut app,
            "category_delete",
            json!({ "input": { "id": group_id } }),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
        let children = ids(group["children"].as_array().unwrap());
        dispatch(
            &mut app,
            "category_delete",
            json!({ "input": { "id": group_id, "mergeIntoId": other_root } }),
        )
        .unwrap();
        let tree = expense_tree(&mut app);
        assert!(!ids(&tree).contains(&group_id));
        let target = tree
            .iter()
            .find(|n| n["id"] == other_root.as_str())
            .unwrap();
        let moved = ids(target["children"].as_array().unwrap());
        for child in children.iter().filter(|c| **c != leaf) {
            assert!(
                moved.contains(child),
                "{child} did not move under the merge target"
            );
        }
    }

    /// #37 F2: a category whose only transaction was deleted still needs a merge target, so
    /// the deleted transaction stays restorable.
    #[test]
    fn category_delete_keeps_deleted_transactions_restorable() {
        let mut app = household_app();
        let account = dispatch(
            &mut app,
            "account_create",
            json!({ "input": { "name": "Cuenta", "kind": "checking", "currency": "CLP" } }),
        )
        .unwrap()["id"]
            .clone();
        let tree = expense_tree(&mut app);
        let group = tree
            .iter()
            .find(|n| n["children"].as_array().unwrap().len() >= 2)
            .unwrap();
        let (leaf, sibling) = (
            group["children"][0]["id"].clone(),
            group["children"][1]["id"].clone(),
        );
        let tx = dispatch(
            &mut app,
            "tx_create",
            json!({ "input": {
                "type": "expense", "accountId": account, "categoryId": leaf,
                "amount": { "amount": "5.000", "currency": "CLP" }, "date": "2026-11-21"
            } }),
        )
        .unwrap()["id"]
            .clone();
        dispatch(&mut app, "tx_delete", json!({ "id": tx })).unwrap();

        let e = dispatch(
            &mut app,
            "category_delete",
            json!({ "input": { "id": leaf } }),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation);
        dispatch(
            &mut app,
            "category_delete",
            json!({ "input": { "id": leaf, "mergeIntoId": sibling } }),
        )
        .unwrap();
        dispatch(&mut app, "tx_restore", json!({ "id": tx })).unwrap();
        let restored = dispatch(&mut app, "tx_get", json!({ "id": tx })).unwrap();
        assert_eq!(restored["categoryId"], sibling);
        assert_eq!(restored["deleted"], false);
    }

    /// `TxQuery.categoryId` filters by the category's subtree (REQ-26, `tests/report_commands`):
    /// a group lists its child's entry and not another group's; without it `tx_list` lists both.
    #[test]
    fn tx_list_filters_by_category_and_is_unchanged_without_it() {
        use crate::seed::seed_id;
        let mut app = household_app();
        let account = dispatch(
            &mut app,
            "account_create",
            json!({ "input": { "name": "Cuenta", "kind": "checking", "currency": "CLP" } }),
        )
        .unwrap()["id"]
            .clone();
        let mut spend = |category: String| {
            dispatch(
                &mut app,
                "tx_create",
                json!({ "input": {
                    "type": "expense", "accountId": account, "categoryId": category,
                    "amount": { "amount": "1.000", "currency": "CLP" }, "date": "2026-11-03"
                } }),
            )
            .unwrap()["id"]
                .clone()
        };
        let food = spend(seed_id("expense.food.supermarket"));
        let fuel = spend(seed_id("expense.transport.fuel"));
        let ids = |v: Value| -> Vec<Value> {
            v["items"]
                .as_array()
                .unwrap()
                .iter()
                .map(|r| r["id"].clone())
                .collect()
        };
        let by_group = dispatch(
            &mut app,
            "tx_list",
            json!({ "query": { "view": "combined", "categoryId": seed_id("expense.food") } }),
        )
        .unwrap();
        assert_eq!(ids(by_group), vec![food.clone()]);
        let all = dispatch(
            &mut app,
            "tx_list",
            json!({ "query": { "view": "combined" } }),
        )
        .unwrap();
        assert_eq!(ids(all).len(), 2, "{fuel} and {food}");
    }

    /// The Tauri shell registers exactly the catalogue, each handler taking its arguments under
    /// the keys `dispatch` reads (C0 F17). CI's `desktop` job compiles the shell on macOS but is
    /// not a required check, so this reads the source to guard the required `rust` job too.
    #[test]
    fn tauri_shell_registers_the_catalogue() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../apps/desktop/src-tauri/src/lib.rs");
        let source = std::fs::read_to_string(&path).unwrap();
        let list = source
            .split("generate_handler![")
            .nth(1)
            .and_then(|rest| rest.split(']').next())
            .unwrap();
        let mut handlers: Vec<&str> = list
            .split(',')
            .map(str::trim)
            .filter(|n| !n.is_empty())
            .collect();
        handlers.sort_unstable();
        let mut listed = COMMANDS.to_vec();
        listed.sort_unstable();
        assert_eq!(handlers, listed);
        for name in COMMANDS {
            assert!(
                source.contains(&format!("#[tauri::command]\nfn {name}(")),
                "{name} has no #[tauri::command]"
            );
        }
        let calls = m1_stub_calls()
            .into_iter()
            .chain(m2_calls())
            .chain(m4_calls())
            .chain([("money_parse", json!({ "input": {} }))]);
        for (name, args) in calls {
            let signature = source
                .split(&format!("fn {name}("))
                .nth(1)
                .and_then(|rest| rest.split(") ->").next())
                .unwrap_or_else(|| panic!("{name}: no handler"));
            let mut params: Vec<&str> = signature
                .split(',')
                .filter_map(|p| p.split_once(':').map(|(name, _)| name.trim()))
                .filter(|p| *p != "core")
                .collect();
            params.sort_unstable();
            let mut keys: Vec<&str> = args
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            keys.sort_unstable();
            assert_eq!(params, keys, "{name}: Tauri parameters vs dispatch keys");
        }
    }

    /// Generates `packages/api-client/src/bindings.ts` from the DTOs (design Q4).
    /// Fails when the committed file is stale; `MRK_UPDATE_BINDINGS=1` rewrites it.
    #[test]
    fn bindings_are_fresh() {
        use crate::api::*;
        let types = specta::Types::default()
            .register::<ErrorCode>()
            .register::<ApiError>()
            .register::<HealthDto>()
            .register::<MoneyDto>()
            .register::<MoneyInput>()
            .register::<BootstrapDto>()
            .register::<HouseholdInput>()
            .register::<HouseholdDto>()
            .register::<SettingsDto>()
            .register::<AccountListQuery>()
            .register::<AccountSummaryDto>()
            .register::<AccountDetailDto>()
            .register::<AccountInput>()
            .register::<AccountDto>()
            .register::<CategoryTreeQuery>()
            .register::<CategoryNodeDto>()
            .register::<NewTxInput>()
            .register::<TxQuery>()
            .register::<Page<TxRowDto>>()
            .register::<TxDetailDto>()
            .register::<CategoryDto>()
            .register::<CategoryInput>()
            .register::<CategoryUpdateInput>()
            .register::<CategoryMoveInput>()
            .register::<CategoryArchiveInput>()
            .register::<CategoryDeleteInput>()
            .register::<BudgetSetInput>()
            .register::<crate::api::BudgetCellDto>()
            .register::<BudgetCopyInput>()
            .register::<BudgetMatrixQuery>()
            .register::<BudgetMatrixDto>()
            .register::<MonthCalendarQuery>()
            .register::<CalendarDto>()
            .register::<CashFlowQuery>()
            .register::<CashFlowDto>()
            .register::<SpendingQuery>()
            .register::<BreakdownDto>()
            // M4 (REQ-35)
            .register::<SettingsUpdateInput>()
            .register::<CardSummaryQuery>()
            .register::<CardSummaryDto>()
            .register::<InstallmentPreviewInput>()
            .register::<InstallmentPreviewDto>()
            .register::<RecurringRuleInput>()
            .register::<RecurringRuleDto>()
            .register::<OccurrenceRef>()
            .register::<OccurrenceDto>()
            .register::<RecurringPostInput>()
            .register::<RecurringLinkInput>()
            .register::<RecurringDetectQuery>()
            .register::<RecurringSuggestionDto>()
            .register::<RecurringDismissInput>()
            .register::<UpcomingQuery>()
            .register::<UpcomingDto>()
            .register::<NetWorthQuery>()
            .register::<NetWorthDto>()
            .register::<FxRateQuery>()
            .register::<FxRateInput>()
            .register::<FxRateDto>()
            .register::<FxImportInput>()
            .register::<FxImportResultDto>();
        let generated = specta_typescript::Typescript::default()
            .header(
                "// Generated from crates/mr-krabs-core/src/api.rs by the `bindings_are_fresh` test.\n\
                 // Do not edit: change the Rust DTOs, then run it with MRK_UPDATE_BINDINGS=1.",
            )
            .export(&types, specta_serde::Format)
            .unwrap();
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../packages/api-client/src/bindings.ts");
        if std::env::var_os("MRK_UPDATE_BINDINGS").is_some() {
            std::fs::write(&path, &generated).unwrap();
        }
        let committed = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            committed == generated,
            "{} is stale: run `MRK_UPDATE_BINDINGS=1 cargo test -p mr-krabs-core bindings_are_fresh` \
             and commit the result",
            path.display()
        );
    }
}
