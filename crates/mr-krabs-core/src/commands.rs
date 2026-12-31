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
    AccountInput, AccountListQuery, BackupCreateInput, BackupRestoreInput, BudgetCopyInput,
    BudgetMatrixQuery, BudgetSetInput, CardSummaryQuery, CashFlowQuery, CategoryArchiveInput,
    CategoryDeleteInput, CategoryInput, CategoryMoveInput, CategoryTreeQuery, CategoryUpdateInput,
    FxImportInput, FxRateInput, FxRateQuery, HouseholdInput, InstallmentPreviewInput, MemberInput,
    MemberUpdateInput, MonthCalendarQuery, NetWorthQuery, NewTxInput, OccurrenceRef,
    ParticipantRenameInput, RecurringDetectQuery, RecurringDismissInput, RecurringLinkInput,
    RecurringPostInput, RecurringRuleInput, ReimbursementInput, SettingsUpdateInput,
    SettlementInput, SpendingQuery, SplitPreviewInput, TxEditDetailsInput, TxExportCsvInput,
    TxQuery, UpcomingQuery,
};
use crate::api::{
    ImportAccountSetInput, ImportCategoryResolveInput, ImportDetectInput, ImportMappingUpdateInput,
    ImportPreviewInput, ImportProfileSaveInput, ImportRowsQuery, ImportRowsShareInput,
    ImportRowsUpdateInput, ImportStageInput, ImportUndoInput, ImportWorkbookHeadingsInput,
    ImportWorkbookStageInput, ImportWorkbookUpdateInput, RuleApplyInput, RuleApplyPreviewInput,
    RuleInput, RuleMoveInput, RuleProposeInput, SuggestionIgnoreInput,
};
use crate::{ApiError, App, ErrorCode, ImportControl};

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
    "account_unarchive",
    "category_tree",
    "tx_create",
    "tx_get",
    "tx_list",
    "tx_update",
    "tx_edit_details",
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
    // M3 (DEC-204, REQ-200): NOT_IMPLEMENTED until each slice lands.
    "member_add",
    "member_update",
    "split_preview",
    "participant_list",
    "participant_rename",
    "settle_up_summary",
    "settlement_create",
    "reimbursement_create",
    // M9 (REQ-903–905)
    "backup_create",
    "backup_restore",
    // M9 (REQ-910)
    "backup_status",
    // M9 (DEC-902 Q5, REQ-906)
    "tx_export_csv",
    // M5 (REQ-500)
    "import_detect",
    "import_preview",
    "import_profile_list",
    "import_profile_save",
    "import_profile_delete",
    "import_stage",
    "import_workbook_headings",
    "import_workbook_stage",
    "import_list",
    "import_get",
    "import_account_set",
    "import_rows",
    "import_rows_update",
    "import_rows_share",
    "import_unknown_categories",
    "import_category_resolve",
    "import_discard",
    "import_commit",
    "import_undo_preview",
    "import_undo",
    "import_workbook_get",
    "import_workbook_update",
    "import_mapping_list",
    "import_mapping_update",
    "import_mapping_delete",
    "rule_list",
    "rule_save",
    "rule_move",
    "rule_delete",
    "rule_apply_preview",
    "rule_apply",
    "rule_propose",
    "suggestion_ignore",
    "suggestion_ignored_list",
    "suggestion_restore",
    "import_progress",
    "import_cancel",
    // M8 (REQ-805, REQ-813)
    "sync_status",
    "sync_pair_changes",
    "sync_pair_start",
    "sync_join_start",
    "sync_join_code",
    "sync_join_confirm",
    "sync_pairing",
    "sync_pair_cancel",
    "sync_unpair",
];

/// The ones that only [`crate::SyncService::dispatch`] runs: they outlive a call.
const OF_THE_SYNC_SERVICE: [&str; 8] = [
    "sync_status",
    "sync_pair_start",
    "sync_join_start",
    "sync_join_code",
    "sync_join_confirm",
    "sync_pairing",
    "sync_pair_cancel",
    "sync_unpair",
];

#[derive(serde::Deserialize)]
pub(crate) struct Input<T> {
    pub(crate) input: T,
}

/// What an edit form saves, and the same input from the item as it was when the form opened
/// (REQ-720).
#[derive(serde::Deserialize)]
struct Edit<T> {
    input: T,
    opened: Option<T>,
}

#[derive(serde::Deserialize)]
struct IdEdit<T> {
    id: String,
    input: T,
    opened: Option<T>,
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
            let a: IdEdit<AccountInput> = from_args(args)?;
            to_value(app.account_update(a.id, a.input, a.opened)?)
        }
        "account_archive" => {
            let a: Id = from_args(args)?;
            to_value(app.account_archive(a.id)?)
        }
        "account_unarchive" => {
            let a: Id = from_args(args)?;
            to_value(app.account_unarchive(a.id)?)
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
            let a: IdEdit<NewTxInput> = from_args(args)?;
            to_value(app.tx_update(a.id, a.input, a.opened)?)
        }
        "tx_edit_details" => {
            let a: Edit<TxEditDetailsInput> = from_args(args)?;
            to_value(app.tx_edit_details(a.input, a.opened)?)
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
            let a: Edit<RecurringRuleInput> = from_args(args)?;
            to_value(app.recurring_upsert(a.input, a.opened)?)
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
        "member_add" => {
            let a: Input<MemberInput> = from_args(args)?;
            to_value(app.member_add(a.input)?)
        }
        "member_update" => {
            let a: Input<MemberUpdateInput> = from_args(args)?;
            to_value(app.member_update(a.input)?)
        }
        "split_preview" => {
            let a: Input<SplitPreviewInput> = from_args(args)?;
            to_value(app.split_preview(a.input)?)
        }
        "participant_list" => to_value(app.participant_list()?),
        "participant_rename" => {
            let a: Input<ParticipantRenameInput> = from_args(args)?;
            to_value(app.participant_rename(a.input)?)
        }
        "settle_up_summary" => to_value(app.settle_up_summary()?),
        "settlement_create" => {
            let a: Input<SettlementInput> = from_args(args)?;
            to_value(app.settlement_create(a.input)?)
        }
        "reimbursement_create" => {
            let a: Input<ReimbursementInput> = from_args(args)?;
            to_value(app.reimbursement_create(a.input)?)
        }
        "backup_create" => {
            let a: Input<BackupCreateInput> = from_args(args)?;
            to_value(app.backup_create(a.input)?)
        }
        "backup_restore" => {
            let a: Input<BackupRestoreInput> = from_args(args)?;
            to_value(app.backup_restore(a.input)?)
        }
        "backup_status" => to_value(app.backup_status()?),
        "tx_export_csv" => {
            let a: Input<TxExportCsvInput> = from_args(args)?;
            to_value(app.tx_export_csv(a.input)?)
        }
        "import_detect" => {
            let a: Input<ImportDetectInput> = from_args(args)?;
            to_value(app.import_detect(a.input)?)
        }
        "import_preview" => {
            let a: Input<ImportPreviewInput> = from_args(args)?;
            to_value(app.import_preview(a.input)?)
        }
        "import_profile_list" => to_value(app.import_profile_list()?),
        "import_profile_save" => {
            let a: Input<ImportProfileSaveInput> = from_args(args)?;
            to_value(app.import_profile_save(a.input)?)
        }
        "import_profile_delete" => {
            let a: Id = from_args(args)?;
            to_value(app.import_profile_delete(a.id)?)
        }
        "import_stage" => {
            let a: Input<ImportStageInput> = from_args(args)?;
            to_value(app.import_stage(a.input)?)
        }
        "import_workbook_headings" => {
            let a: Input<ImportWorkbookHeadingsInput> = from_args(args)?;
            to_value(app.import_workbook_headings(a.input)?)
        }
        "import_workbook_stage" => {
            let a: Input<ImportWorkbookStageInput> = from_args(args)?;
            to_value(app.import_workbook_stage(a.input)?)
        }
        "import_list" => to_value(app.import_list()?),
        "import_get" => {
            let a: Id = from_args(args)?;
            to_value(app.import_get(a.id)?)
        }
        "import_account_set" => {
            let a: Input<ImportAccountSetInput> = from_args(args)?;
            to_value(app.import_account_set(a.input)?)
        }
        "import_rows" => {
            let a: Query<ImportRowsQuery> = from_args(args)?;
            to_value(app.import_rows(a.query)?)
        }
        "import_rows_update" => {
            let a: Input<ImportRowsUpdateInput> = from_args(args)?;
            to_value(app.import_rows_update(a.input)?)
        }
        "import_rows_share" => {
            let a: Input<ImportRowsShareInput> = from_args(args)?;
            to_value(app.import_rows_share(a.input)?)
        }
        "import_unknown_categories" => {
            let a: Id = from_args(args)?;
            to_value(app.import_unknown_categories(a.id)?)
        }
        "import_category_resolve" => {
            let a: Input<ImportCategoryResolveInput> = from_args(args)?;
            to_value(app.import_category_resolve(a.input)?)
        }
        "import_discard" => {
            let a: Id = from_args(args)?;
            to_value(app.import_discard(a.id)?)
        }
        "import_commit" => {
            let a: Id = from_args(args)?;
            to_value(app.import_commit(a.id)?)
        }
        "import_undo_preview" => {
            let a: Id = from_args(args)?;
            to_value(app.import_undo_preview(a.id)?)
        }
        "import_undo" => {
            let a: Input<ImportUndoInput> = from_args(args)?;
            to_value(app.import_undo(a.input)?)
        }
        "import_workbook_get" => {
            let a: Id = from_args(args)?;
            to_value(app.import_workbook_get(a.id)?)
        }
        "import_workbook_update" => {
            let a: Input<ImportWorkbookUpdateInput> = from_args(args)?;
            to_value(app.import_workbook_update(a.input)?)
        }
        "import_mapping_list" => to_value(app.import_mapping_list()?),
        "import_mapping_update" => {
            let a: Input<ImportMappingUpdateInput> = from_args(args)?;
            to_value(app.import_mapping_update(a.input)?)
        }
        "import_mapping_delete" => {
            let a: Id = from_args(args)?;
            to_value(app.import_mapping_delete(a.id)?)
        }
        "rule_list" => to_value(app.rule_list()?),
        "rule_save" => {
            let a: Edit<RuleInput> = from_args(args)?;
            to_value(app.rule_save(a.input, a.opened)?)
        }
        "rule_move" => {
            let a: Input<RuleMoveInput> = from_args(args)?;
            to_value(app.rule_move(a.input)?)
        }
        "rule_delete" => {
            let a: Id = from_args(args)?;
            to_value(app.rule_delete(a.id)?)
        }
        "rule_apply_preview" => {
            let a: Input<RuleApplyPreviewInput> = from_args(args)?;
            to_value(app.rule_apply_preview(a.input)?)
        }
        "rule_apply" => {
            let a: Input<RuleApplyInput> = from_args(args)?;
            to_value(app.rule_apply(a.input)?)
        }
        "rule_propose" => {
            let a: Input<RuleProposeInput> = from_args(args)?;
            to_value(app.rule_propose(a.input)?)
        }
        "suggestion_ignore" => {
            let a: Input<SuggestionIgnoreInput> = from_args(args)?;
            to_value(app.suggestion_ignore(a.input)?)
        }
        "suggestion_ignored_list" => to_value(app.suggestion_ignored_list()?),
        "suggestion_restore" => {
            let a: Id = from_args(args)?;
            to_value(app.suggestion_restore(a.id)?)
        }
        "sync_pair_changes" => to_value(app.sync_pair_changes()?),
        name if OF_THE_SYNC_SERVICE.contains(&name) => {
            Err(ApiError::internal(format!("{name} needs the sync service")))
        }
        other => while_running(&app.import_control(), other).unwrap_or_else(|| {
            Err(ApiError::new(
                ErrorCode::UnknownCommand,
                format!("unknown command {other:?}"),
            ))
        }),
    }
}

/// The commands that answer while an import holds the app (N-502): a shell asks here before it
/// waits for the app. `None` for every other command.
pub fn while_running(imports: &ImportControl, name: &str) -> Option<Result<Value, ApiError>> {
    match name {
        "import_progress" => Some(to_value(imports.progress())),
        "import_cancel" => Some(to_value(imports.cancel())),
        _ => None,
    }
}

/// The reason is left out: serde quotes what was sent, which may be a path or a bank's text
/// (DEC-504).
pub(crate) fn from_args<T: DeserializeOwned>(args: Value) -> Result<T, ApiError> {
    serde_json::from_value(args).map_err(|_| ApiError::validation("invalid arguments"))
}

pub(crate) fn to_value<T: Serialize>(v: T) -> Result<Value, ApiError> {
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
            // X-118, after M4: an account command like the ones above.
            ("account_unarchive", json!({ "id": "a" })),
            ("category_tree", json!({ "query": { "kind": "expense" } })),
            ("tx_create", json!({ "input": expense })),
            ("tx_get", json!({ "id": "t" })),
            (
                "tx_list",
                json!({ "query": { "view": "household", "accountId": "a", "limit": 500 } }),
            ),
            ("tx_update", json!({ "id": "t", "input": expense })),
            (
                "tx_edit_details",
                json!({ "input": { "id": "t", "date": "2026-11-21", "description": "Feria",
                                   "memo": "", "categoryId": "c" } }),
            ),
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

    /// Valid documented arguments for every M3 command (REQ-200, the shapes in bindings.ts).
    fn m3_calls() -> Vec<(&'static str, Value)> {
        let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
        vec![
            (
                "member_add",
                json!({ "input": { "displayName": "Pareja", "color": "member_b" } }),
            ),
            (
                "member_update",
                json!({ "input": { "id": "m", "displayName": "Yo", "color": "member_a" } }),
            ),
            (
                "split_preview",
                json!({ "input": { "accountId": "a", "amount": clp("15.000"), "split": {
                    "mode": "percent",
                    "parts": [
                        { "memberId": "m", "value": "60" },
                        { "participantId": "p", "value": "20" },
                        { "newParticipantName": "Ana", "value": "20" }
                    ]
                } } }),
            ),
            ("participant_list", json!({})),
            (
                "participant_rename",
                json!({ "input": { "id": "p", "name": "Ana María" } }),
            ),
            ("settle_up_summary", json!({})),
            (
                "settlement_create",
                json!({ "input": {
                    "fromAccountId": "a", "toAccountId": "b", "amount": clp("7.500"),
                    "date": "2026-12-21", "description": "Liquidación"
                } }),
            ),
            (
                "reimbursement_create",
                json!({ "input": {
                    "participantId": "p", "shareIds": ["s1", "s2"], "toAccountId": "a",
                    "date": "2026-12-21"
                } }),
            ),
        ]
    }

    /// The M9 commands (REQ-903–905, DEC-902 Q5) with documented arguments. On an in-memory
    /// app the restore refuses (VALIDATION); the round trip is proven over HTTP in the
    /// devserver.
    fn m9_calls() -> Vec<(&'static str, Value)> {
        vec![
            (
                "tx_export_csv",
                json!({ "input": { "query": { "view": "combined" }, "path": "/tmp/mrk-e1.csv" } }),
            ),
            (
                "backup_create",
                json!({ "input": { "folder": "/nonexistent", "passphrase": "ocho car" } }),
            ),
            (
                "backup_restore",
                json!({ "input": { "path": "/nonexistent.mrkbackup", "passphrase": "x" } }),
            ),
            ("backup_status", json!({})),
        ]
    }

    /// The M5 commands and the key of their argument, `""` for none. Their documented arguments
    /// are in `tests/m5_contract_acceptance.rs`.
    const M5_KEYS: [(&str, &str); 37] = [
        ("import_detect", "input"),
        ("import_preview", "input"),
        ("import_profile_list", ""),
        ("import_profile_save", "input"),
        ("import_profile_delete", "id"),
        ("import_stage", "input"),
        ("import_workbook_headings", "input"),
        ("import_workbook_stage", "input"),
        ("import_list", ""),
        ("import_get", "id"),
        ("import_account_set", "input"),
        ("import_rows", "query"),
        ("import_rows_update", "input"),
        ("import_rows_share", "input"),
        ("import_unknown_categories", "id"),
        ("import_category_resolve", "input"),
        ("import_discard", "id"),
        ("import_commit", "id"),
        ("import_undo_preview", "id"),
        ("import_undo", "input"),
        ("import_workbook_get", "id"),
        ("import_workbook_update", "input"),
        ("import_mapping_list", ""),
        ("import_mapping_update", "input"),
        ("import_mapping_delete", "id"),
        ("rule_list", ""),
        ("rule_save", "input"),
        ("rule_move", "input"),
        ("rule_delete", "id"),
        ("rule_apply_preview", "input"),
        ("rule_apply", "input"),
        ("rule_propose", "input"),
        ("suggestion_ignore", "input"),
        ("suggestion_ignored_list", ""),
        ("suggestion_restore", "id"),
        ("import_progress", ""),
        ("import_cancel", ""),
    ];

    /// The M8 commands and the key of their argument, or `""`.
    const M8_KEYS: [(&str, &str); 9] = [
        ("sync_status", ""),
        ("sync_pair_changes", ""),
        ("sync_pair_start", ""),
        ("sync_join_start", ""),
        ("sync_join_code", "input"),
        ("sync_join_confirm", ""),
        ("sync_pairing", ""),
        ("sync_pair_cancel", ""),
        ("sync_unpair", ""),
    ];

    /// The commands of an edit form, which also take `opened` (REQ-720).
    const M7_EDITS: [&str; 5] = [
        "account_update",
        "tx_update",
        "tx_edit_details",
        "recurring_upsert",
        "rule_save",
    ];

    /// The M3 commands that take no arguments.
    const M3_NO_ARGS: [&str; 2] = ["participant_list", "settle_up_summary"];

    /// Row counts of the change log and of every table an M3 command could write.
    fn m3_row_counts(app: &App) -> Vec<i64> {
        counts(
            app,
            &[
                "change_log",
                "member",
                "account",
                "journal_entry",
                "posting",
                "entry_share",
                "external_participant",
                "recurring_rule",
                "recurring_rule_share",
            ],
        )
    }

    fn counts(app: &App, tables: &[&str]) -> Vec<i64> {
        tables
            .iter()
            .map(|table| {
                app.store
                    .connection()
                    .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
                    .unwrap()
            })
            .collect()
    }

    /// REQ-200 tracer: an M3 command is catalogued and answers.
    #[test]
    fn participant_list_is_catalogued_and_implemented() {
        assert!(COMMANDS.contains(&"participant_list"));
        let list = dispatch(&mut household_app(), "participant_list", json!({})).unwrap();
        assert_eq!(list, json!([]));
    }

    /// REQ-200, REQ-205–210: no M3 command answers NOT_IMPLEMENTED; K2's writes, given
    /// unknown ids, are refused and write nothing, before onboarding and after.
    #[test]
    fn m3_commands_are_implemented_and_unknown_ids_write_nothing() {
        assert_eq!(m3_calls().len(), 8);
        for mut app in [app(), household_app()] {
            let before = m3_row_counts(&app);
            for (name, args) in m3_calls() {
                let at = m3_row_counts(&app);
                let r = dispatch(&mut app, name, args);
                assert!(
                    !matches!(&r, Err(e) if e.code == ErrorCode::NotImplemented),
                    "{name}: {r:?}"
                );
                if matches!(name, "settlement_create" | "reimbursement_create") {
                    assert!(r.is_err(), "{name}: {r:?}");
                    assert_eq!(m3_row_counts(&app), at, "{name} wrote");
                }
            }
            if before[1] == 0 {
                // Before onboarding nothing can be written.
                assert_eq!(m3_row_counts(&app), before);
            }
        }
    }

    /// REQ-200: the M3 commands without arguments accept `{}` (and ignore extra keys, as M4's).
    #[test]
    fn m3_commands_without_arguments_accept_empty_args() {
        let mut app = household_app();
        for name in M3_NO_ARGS {
            for args in [json!({}), json!({ "anything": 1 })] {
                let r = dispatch(&mut app, name, args).unwrap();
                // Settle-up of a new household is empty (REQ-210).
                if name == "settle_up_summary" {
                    assert_eq!(
                        r,
                        json!({ "balances": [], "entries": [], "receivables": [] })
                    );
                } else {
                    assert_eq!(r, json!([]), "{name}");
                }
            }
        }
    }

    /// REQ-200: an M3 input with an unknown key is VALIDATION, never a silently dropped field.
    #[test]
    fn m3_inputs_refuse_unknown_keys() {
        let mut app = household_app();
        for (name, mut args) in m3_calls() {
            if M3_NO_ARGS.contains(&name) {
                continue;
            }
            args["input"]["nope"] = json!(1);
            let e = dispatch(&mut app, name, args).unwrap_err();
            assert_eq!(e.code, ErrorCode::Validation, "{name}: {e}");
        }
        // Inside a split part too.
        let (_, mut args) = m3_calls().into_iter().nth(2).unwrap();
        args["input"]["split"]["parts"][0]["nope"] = json!(1);
        let e = dispatch(&mut app, "split_preview", args).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{e}");
        // On the split object itself (F3), in a preview and on an expense.
        let (_, mut args) = m3_calls().into_iter().nth(2).unwrap();
        args["input"]["split"]["nope"] = json!(1);
        let e = dispatch(&mut app, "split_preview", args).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{e}");
        let expense = json!({ "type": "expense", "accountId": "a", "categoryId": "k",
            "amount": { "amount": "1.000", "currency": "CLP" }, "date": "2026-12-01",
            "split": { "mode": "equal", "parts": [{ "memberId": "m1" }], "nope": 1 } });
        let e = dispatch(&mut app, "tx_create", json!({ "input": expense })).unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{e}");
    }

    /// REQ-200: a member colour is a token, never a raw colour (DEC-200 Q1).
    #[test]
    fn member_color_outside_the_tokens_is_validation() {
        let mut app = household_app();
        for color in [json!("#ff0000"), json!("member_c"), json!(null)] {
            let e = dispatch(
                &mut app,
                "member_add",
                json!({ "input": { "displayName": "Pareja", "color": color } }),
            )
            .unwrap_err();
            assert_eq!(e.code, ErrorCode::Validation, "{color}: {e}");
        }
    }

    /// REQ-200: no M3 field on an existing command answers NOT_IMPLEMENTED any more: K1's
    /// (REQ-205–209) and R1's recurring split (REQ-216) refuse unknown members without
    /// writing; without them M1/M2/M4 behaviour is unchanged, and the new output fields read
    /// as empty.
    #[test]
    fn m3_fields_on_existing_commands_refuse_unknown_members_without_writing() {
        let mut app = household_app();
        let account = checking_account(&mut app);
        let food = crate::seed::seed_id("expense.food.supermarket");
        let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
        let expense = json!({
            "type": "expense", "accountId": account, "categoryId": food,
            "amount": clp("15.000"), "date": "2026-12-01"
        });
        let tx = dispatch(&mut app, "tx_create", json!({ "input": expense })).unwrap();
        let id = tx["id"].clone();
        for key in ["payerMemberId", "attributedMemberId", "split"] {
            assert_eq!(tx[key], Value::Null, "{key}");
        }
        assert_eq!(tx["isSettlement"], false);
        let split =
            json!({ "mode": "equal", "parts": [{ "memberId": "m1" }, { "memberId": "m2" }] });
        let mut shared = expense.clone();
        shared["split"] = split.clone();
        let mut attributed = expense.clone();
        attributed["attributedMemberId"] = json!("m1");
        let mut shared_income = shared.clone();
        shared_income["type"] = json!("income");
        let mut owned = json!({ "name": "Mía", "kind": "checking", "currency": "CLP",
                                "scope": "personal" });
        owned["ownerMemberId"] = json!("m1");
        // The rule pays from an account a member owns, so its refusal is the unknown members',
        // not the household account's (R1 F30).
        let me = dispatch(&mut app, "app_bootstrap", json!({})).unwrap()["me"]["id"].clone();
        let mine = dispatch(
            &mut app,
            "account_create",
            json!({ "input": { "name": "Mía", "kind": "checking", "currency": "CLP",
                               "scope": "personal", "ownerMemberId": me } }),
        )
        .unwrap()["id"]
            .clone();
        let rule = json!({
            "name": "Luz", "kind": "bill",
            "template": { "type": "expense", "accountId": mine, "categoryId": food },
            "recurrence": { "freq": "monthly", "interval": 1, "monthDay": 5 },
            "startDate": "2027-01-05", "split": split
        });
        let before = m3_row_counts(&app);
        let calls = [
            ("tx_create", json!({ "input": shared })),
            ("tx_create", json!({ "input": attributed })),
            ("tx_create", json!({ "input": shared_income })),
            ("tx_update", json!({ "id": id, "input": shared })),
            ("tx_update", json!({ "id": id, "input": attributed })),
            // An unknown entry is refused before any lookup.
            ("tx_update", json!({ "id": "nope", "input": shared })),
            ("account_create", json!({ "input": owned })),
            ("account_update", json!({ "id": account, "input": owned })),
            ("account_update", json!({ "id": "nope", "input": owned })),
            (
                "tx_list",
                json!({ "query": { "view": "combined", "memberId": "m1" } }),
            ),
            (
                "report_spending",
                json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "combined",
                                   "memberId": "m1" } }),
            ),
            ("recurring_upsert", json!({ "input": rule })),
        ];
        for (name, args) in calls {
            let e = dispatch(&mut app, name, args.clone()).unwrap_err();
            // The unknown, non-UUID ids (`m1`, `nope`) are refused as VALIDATION (F32).
            assert_eq!(e.code, ErrorCode::Validation, "{name} {args}: {e}");
            if name == "recurring_upsert" {
                // The rule's refusal names the unknown member's part (R1 F12, F30).
                let fields = e.fields.as_ref();
                assert!(
                    fields.is_some_and(|f| f.iter().any(|(k, v)| {
                        k.starts_with("split.parts.") && v == "errors.field.unknownMember"
                    })),
                    "{name}: {fields:?}"
                );
            }
        }
        assert_eq!(m3_row_counts(&app), before);

        // Without the M3 fields: unchanged, and the new outputs read empty.
        let mut edited = expense.clone();
        edited["amount"] = clp("16.000");
        let tx = dispatch(&mut app, "tx_update", json!({ "id": id, "input": edited })).unwrap();
        assert_eq!(tx["amount"]["minor"], "16000");
        let page = dispatch(
            &mut app,
            "tx_list",
            json!({ "query": { "view": "combined" } }),
        )
        .unwrap();
        let row = &page["items"][0];
        assert_eq!(
            (
                &row["payerMemberId"],
                &row["attributedMemberId"],
                &row["isShared"],
                &row["isSettlement"]
            ),
            (&Value::Null, &Value::Null, &json!(false), &json!(false))
        );
        let a = dispatch(&mut app, "account_get", json!({ "id": account })).unwrap();
        assert_eq!(a["account"]["systemRole"], Value::Null);
        let list = dispatch(
            &mut app,
            "account_list",
            json!({ "query": { "view": "combined" } }),
        )
        .unwrap();
        assert_eq!(list[0]["account"]["systemRole"], Value::Null);
        let mut plain_rule = rule.clone();
        plain_rule.as_object_mut().unwrap().remove("split");
        let r = dispatch(&mut app, "recurring_upsert", json!({ "input": plain_rule })).unwrap();
        assert_eq!(r["split"], Value::Null);
        let rules = dispatch(&mut app, "recurring_list", json!({})).unwrap();
        assert_eq!(rules[0]["split"], Value::Null);
        // Próximos: combined, or no view, is today's answer, on a pinned date whose horizon
        // holds the rule's first occurrence (2027-01-05).
        app.set_today(Some("2026-12-20")).unwrap();
        let today = dispatch(
            &mut app,
            "report_upcoming",
            json!({ "query": { "days": 30 } }),
        )
        .unwrap();
        let combined = dispatch(
            &mut app,
            "report_upcoming",
            json!({ "query": { "days": 30, "view": "combined" } }),
        )
        .unwrap();
        assert_eq!(today, combined);
        assert_eq!(today["items"][0]["date"], "2027-01-05", "{today}");
        dispatch(
            &mut app,
            "report_spending",
            json!({ "query": { "from": "2026-12", "to": "2026-12", "view": "combined" } }),
        )
        .unwrap();
        let bootstrap = dispatch(&mut app, "app_bootstrap", json!({})).unwrap();
        // C0b (X-200 b): household_create gives me `member_a`.
        assert_eq!(bootstrap["me"]["color"], "member_a");
    }

    /// REQ-200 (F1): only an expense or income takes the M3 fields. A transfer, installment
    /// purchase or FX exchange carrying `split`, `attributedMemberId` or any other unknown key
    /// is VALIDATION (DEC-203 Q11: sharing a transfer is refused), never a silent drop, on
    /// create and update, and writes nothing.
    #[test]
    fn m3_fields_on_other_transaction_types_are_validation() {
        let mut app = household_app();
        let clp = |amount: &str| json!({ "amount": amount, "currency": "CLP" });
        let mut account = |input: Value| {
            dispatch(&mut app, "account_create", json!({ "input": input })).unwrap()["id"].clone()
        };
        let a = account(json!({ "name": "A", "kind": "checking", "currency": "CLP" }));
        let b = account(json!({ "name": "B", "kind": "checking", "currency": "CLP" }));
        let usd = account(json!({ "name": "U", "kind": "checking", "currency": "USD" }));
        let card = account(
            json!({ "name": "T", "kind": "credit_card", "currency": "CLP",
                                  "statementDay": 25, "dueDay": 5 }),
        );
        let food = crate::seed::seed_id("expense.food.supermarket");
        let transfer = json!({ "type": "transfer", "fromAccountId": a, "toAccountId": b,
                               "amount": clp("1.000"), "date": "2026-12-01" });
        let others = [
            transfer.clone(),
            json!({ "type": "installment_purchase", "accountId": card, "categoryId": food,
                    "price": clp("12.000"), "installments": 3,
                    "installmentAmount": clp("4.000"), "date": "2026-12-01" }),
            json!({ "type": "fx_exchange", "fromAccountId": a, "fromAmount": clp("1.000"),
                    "toAccountId": usd, "toAmount": { "amount": "1", "currency": "USD" },
                    "date": "2026-12-01" }),
        ];
        // Each input is valid as it stands, so only the extra key can refuse it.
        for input in &others {
            dispatch(&mut app, "tx_create", json!({ "input": input })).unwrap();
        }
        let id =
            dispatch(&mut app, "tx_create", json!({ "input": transfer })).unwrap()["id"].clone();
        dispatch(
            &mut app,
            "tx_update",
            json!({ "id": id, "input": transfer }),
        )
        .unwrap();
        let extras = [
            (
                "split",
                json!({ "mode": "equal", "parts": [{ "memberId": "m1" }] }),
            ),
            ("attributedMemberId", json!("m1")),
            ("nope", json!(1)),
        ];
        let before = m3_row_counts(&app);
        for input in others {
            for (key, value) in &extras {
                let mut input = input.clone();
                input[*key] = value.clone();
                let mut calls = vec![("tx_create", json!({ "input": input }))];
                if input["type"] == "transfer" {
                    calls.push(("tx_update", json!({ "id": id, "input": input })));
                }
                // C0b (X-200 c, DEC-202 Q7): an installment purchase may be shared, and K1 built
                // it: this one is paid from a household card, so its `split` is VALIDATION on
                // `split`, as every other extra here is VALIDATION.
                for (name, args) in calls {
                    let e = dispatch(&mut app, name, args).unwrap_err();
                    assert_eq!(e.code, ErrorCode::Validation, "{name} {input}: {e}");
                    if input["type"] == "installment_purchase" && *key == "split" {
                        assert!(
                            e.fields.as_ref().is_some_and(|f| f.contains_key("split")),
                            "{e:?}"
                        );
                    }
                }
            }
        }
        // C0b F1 (DEC-109): an installment purchase is never edited, so `tx_update` with an
        // installment input is VALIDATION `type: notEditable`, shared or not, before any
        // lookup: an unknown id answers the same (C0b F11).
        for (id, split) in [
            (id.clone(), None),
            (
                id.clone(),
                Some(json!({ "mode": "equal", "parts": [{ "memberId": "m1" }] })),
            ),
            (json!("nope"), None),
            (
                json!("nope"),
                Some(json!({ "mode": "equal", "parts": [{ "memberId": "m1" }] })),
            ),
        ] {
            let mut input = json!({ "type": "installment_purchase", "accountId": card,
                "categoryId": food, "price": clp("12.000"), "installments": 3,
                "installmentAmount": clp("4.000"), "date": "2026-12-01" });
            if let Some(split) = split {
                input["split"] = split;
            }
            let e =
                dispatch(&mut app, "tx_update", json!({ "id": id, "input": input })).unwrap_err();
            assert_eq!(e.code, ErrorCode::Validation, "{input}: {e}");
            assert_eq!(
                e.fields
                    .as_ref()
                    .and_then(|f| f.get("type"))
                    .map(String::as_str),
                Some("errors.field.notEditable"),
                "{e:?}"
            );
        }
        assert_eq!(m3_row_counts(&app), before);
    }

    /// C0b tracer (DEC-207): a list row keeps the entry's full amount and carries `myShare`,
    /// my share of a shared row computed in Rust; null on an unshared row.
    #[test]
    fn list_rows_carry_my_share_and_keep_the_full_amount() {
        let mut app = household_app();
        let account = checking_account(&mut app);
        let food = crate::seed::seed_id("expense.food.supermarket");
        let expense = json!({ "type": "expense", "accountId": account, "categoryId": food,
            "amount": { "amount": "15.000", "currency": "CLP" }, "date": "2026-12-01" });
        dispatch(&mut app, "tx_create", json!({ "input": expense })).unwrap();
        let page = dispatch(
            &mut app,
            "tx_list",
            json!({ "query": { "view": "combined" } }),
        )
        .unwrap();
        let row = &page["items"][0];
        assert!(row.as_object().unwrap().contains_key("myShare"), "{row}");
        assert_eq!(row["myShare"], Value::Null);
        assert_eq!(row["amount"]["minor"], "-15000");
    }

    /// C0b (X-200 b): the household's creator holds `member_a`; the partner will get
    /// `member_b` from `member_add` (K1).
    #[test]
    fn household_create_gives_me_member_a() {
        let mut app = household_app();
        let bootstrap = dispatch(&mut app, "app_bootstrap", json!({})).unwrap();
        assert_eq!(bootstrap["me"]["color"], "member_a");
    }

    /// C0b (X-200 d, DEC-202 Q7, Q-m3-contract-2-1 A): `budget_copy_month` takes a lens.
    /// Todo copies nothing (VALIDATION on `view`); an unknown lens or key is VALIDATION; all
    /// write nothing. Personal and household copy only their own lines; omitted, it copies
    /// both.
    #[test]
    fn budget_copy_month_takes_a_lens() {
        let mut app = household_app();
        let food = crate::seed::seed_id("expense.food.supermarket");
        for (scope, amount) in [("household", "100.000"), ("personal", "20.000")] {
            dispatch(
                &mut app,
                "budget_set",
                json!({ "input": { "period": "2026-11", "categoryId": food, "scope": scope,
                                   "amount": amount } }),
            )
            .unwrap();
        }
        let copy = |view: Value| {
            json!({ "input": { "from": "2026-11", "to": "2026-12",
                                                    "view": view } })
        };
        let before = m3_row_counts(&app);
        let lines_before = counts(&app, &["budget_line"]);
        for (args, code) in [
            (copy(json!("combined")), ErrorCode::Validation),
            (copy(json!("mine")), ErrorCode::Validation),
            (
                json!({ "input": { "from": "2026-11", "to": "2026-12", "nope": 1 } }),
                ErrorCode::Validation,
            ),
        ] {
            let e = dispatch(&mut app, "budget_copy_month", args.clone()).unwrap_err();
            assert_eq!(e.code, code, "{args}: {e}");
            if args["input"]["view"] == "combined" {
                assert_eq!(
                    e.fields
                        .as_ref()
                        .and_then(|f| f.get("view"))
                        .map(String::as_str),
                    Some("errors.field.notAllowed"),
                    "{e:?}"
                );
            }
        }
        assert_eq!(m3_row_counts(&app), before);
        assert_eq!(counts(&app, &["budget_line"]), lines_before);
        // Each lens writes its one line, and only once.
        for view in ["personal", "household"] {
            for expected in [1, 0] {
                let n = dispatch(&mut app, "budget_copy_month", copy(json!(view))).unwrap();
                assert_eq!(n, expected, "{view}");
            }
        }
        // Omitted: both scopes.
        let n = dispatch(
            &mut app,
            "budget_copy_month",
            json!({ "input": { "from": "2026-11", "to": "2027-01" } }),
        )
        .unwrap();
        assert_eq!(n, 2);
    }

    /// REQ-200 (F2): the budget lens guard (Todo copies no lines) runs before any lookup or
    /// check: the rest of the call would fail differently (bad months, `overwrite`), before
    /// onboarding and after.
    #[test]
    fn budget_copy_refuses_the_combined_lens_before_any_lookup() {
        for mut app in [app(), household_app()] {
            let before = m3_row_counts(&app);
            let args = json!({ "input": { "from": "bad", "to": "2026-13", "overwrite": true,
                                          "view": "combined" } });
            let e = dispatch(&mut app, "budget_copy_month", args).unwrap_err();
            assert_eq!(e.code, ErrorCode::Validation, "{e}");
            let fields = e.fields.unwrap();
            assert_eq!(fields.keys().collect::<Vec<_>>(), ["view"]);
            assert_eq!(m3_row_counts(&app), before);
        }
    }

    /// The M4 commands that take no arguments (built by R1).
    const M4_NO_ARGS: [&str; 2] = ["recurring_list", "recurring_since_last_run"];

    /// REQ-35 is fully replaced: every M4 slice has landed (F2 built `report_net_worth`, the
    /// last stub), so no M4 command answers NOT_IMPLEMENTED any more — over the whole
    /// non-empty list of M4 calls, onboarded or not. (C0's two stub tests iterated over the
    /// commands still stubbed and would pass on zero cases once that list emptied.)
    #[test]
    fn no_m4_command_answers_not_implemented() {
        // Complete: the catalogue test checks M1 + M2 + M4 calls are exactly `COMMANDS`.
        assert!(!m4_calls().is_empty());
        for mut app in [app(), household_app()] {
            for (name, args) in m4_calls() {
                let r = dispatch(&mut app, name, args);
                assert!(
                    !matches!(&r, Err(e) if e.code == ErrorCode::NotImplemented),
                    "{name}: {r:?}"
                );
            }
        }
    }

    /// Commands without arguments ignore what they are sent (REQ-35), also before onboarding.
    #[test]
    fn m4_commands_without_arguments_ignore_what_they_are_sent() {
        let mut app = app();
        for name in M4_NO_ARGS {
            let out = dispatch(&mut app, name, json!({ "anything": 1 })).unwrap();
            assert_eq!(out, json!([]), "{name}");
        }
    }

    /// Row counts of the change log and of every table an M4 command could write
    /// through the existing paths (C0 F15).
    fn row_counts(app: &App) -> Vec<i64> {
        counts(
            app,
            &[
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
            ],
        )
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

    /// REQ-35: every M4 transaction part is built (R1's recurring link, K1's installment
    /// purchase, F1's FX exchange; their acceptance tests live with the slice). An edit into
    /// an installment purchase is refused; a link to an unknown rule is refused and writes
    /// nothing; without the M4 parts M1 behaviour is unchanged.
    #[test]
    fn m4_transaction_inputs_are_built_and_m1_is_unchanged() {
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
        // K1 built installment purchases: create-only, so an edit into one is VALIDATION.
        let installment = json!({
            "type": "installment_purchase", "accountId": account, "categoryId": food,
            "price": clp("300.000"), "installments": 3, "installmentAmount": clp("105.000"),
            "interestCategoryId": food, "interestRate": "1,5", "budgetMode": "per_installment",
            "firstDueMonth": "2027-01", "date": "2026-12-01", "description": "Notebook"
        });
        let e = dispatch(
            &mut app,
            "tx_update",
            json!({ "id": id, "input": installment }),
        )
        .unwrap_err();
        assert_eq!(e.code, ErrorCode::Validation, "{e}");
        let before = row_counts(&app);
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

    /// K1 (REQ-36): card fields are written and read back on `credit_card` accounts (the
    /// rules are proved in `tests/cards_installments.rs`).
    #[test]
    fn card_fields_round_trip() {
        let mut app = household_app();
        let card = dispatch(
            &mut app,
            "account_create",
            json!({ "input": { "name": "Visa", "kind": "credit_card", "currency": "CLP",
                     "creditLimit": { "amount": "2.000.000", "currency": "CLP" },
                     "statementDay": 25, "dueDay": 5 } }),
        )
        .unwrap();
        assert_eq!(card["creditLimit"]["minor"], "2000000");
        assert_eq!(
            (&card["statementDay"], &card["dueDay"]),
            (&json!(25), &json!(5))
        );
        assert_eq!(card["linkedAccountId"], Value::Null);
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
    fn catalogue_lists_every_command() {
        let mut expected: Vec<&str> = vec!["app_health", "money_parse"];
        expected.extend(m1_stub_calls().iter().map(|(n, _)| *n));
        expected.extend(m2_calls().iter().map(|(n, _)| *n));
        expected.extend(m4_calls().iter().map(|(n, _)| *n));
        expected.extend(m3_calls().iter().map(|(n, _)| *n));
        expected.extend(m9_calls().iter().map(|(n, _)| *n));
        expected.extend(M5_KEYS.iter().map(|(n, _)| *n));
        expected.extend(M8_KEYS.iter().map(|(n, _)| *n));
        assert_eq!(COMMANDS.len(), 47 + 8 + 3 + 37 + 1 + 1 + 1 + 9);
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
            .chain(m3_calls())
            .chain(m9_calls())
        {
            if ["app_bootstrap", "settings_get", "backup_status"].contains(&name)
                || M4_NO_ARGS.contains(&name)
                || M3_NO_ARGS.contains(&name)
            {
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
            // `(async)`: off the main thread, for a command that runs for seconds (scrypt).
            assert!(
                source.contains(&format!("#[tauri::command]\nfn {name}("))
                    || source.contains(&format!("#[tauri::command(async)]\nfn {name}(")),
                "{name} has no #[tauri::command]"
            );
        }
        // The CSV export writes a file, maybe to a slow volume: it runs off the main thread,
        // so the window stays responsive (M9 E1 F7).
        assert!(
            source.contains("#[tauri::command(async)]\nfn tx_export_csv("),
            "tx_export_csv runs on the main thread"
        );
        let calls = m1_stub_calls()
            .into_iter()
            .chain(m2_calls())
            .chain(m4_calls())
            .chain(m3_calls())
            .chain(m9_calls())
            .chain([("money_parse", json!({ "input": {} }))])
            .chain(
                M5_KEYS
                    .into_iter()
                    .chain(M8_KEYS)
                    .map(|(name, key)| match key {
                        "" => (name, json!({})),
                        _ => (name, json!({ key: {} })),
                    }),
            );
        for (name, args) in calls {
            let signature = source
                .split(&format!("fn {name}("))
                .nth(1)
                .and_then(|rest| rest.split(") ->").next())
                .unwrap_or_else(|| panic!("{name}: no handler"));
            let mut params: Vec<&str> = signature
                .split(',')
                .filter_map(|p| p.split_once(':').map(|(name, _)| name.trim()))
                .filter(|p| !["core", "imports", "sync"].contains(p))
                .collect();
            params.sort_unstable();
            let mut keys: Vec<&str> = args
                .as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect();
            if M7_EDITS.contains(&name) {
                keys.push("opened");
            }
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
            .register::<TxEditDetailsInput>()
            .register::<TxExportCsvInput>()
            .register::<TxExportCsvDto>()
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
            .register::<FxImportResultDto>()
            // M3 (REQ-200)
            .register::<MemberInput>()
            .register::<MemberUpdateInput>()
            .register::<SplitPreviewInput>()
            .register::<SplitPreviewDto>()
            .register::<ParticipantDto>()
            .register::<ParticipantRenameInput>()
            .register::<SettleUpDto>()
            .register::<SettlementInput>()
            .register::<ReimbursementInput>()
            // M9 (REQ-903–905)
            .register::<crate::api::BackupCreateInput>()
            .register::<crate::api::BackupDto>()
            .register::<crate::api::BackupStatusDto>()
            .register::<crate::api::BackupRestoreInput>()
            .register::<crate::api::RestoreDto>()
            // M5 (REQ-500)
            .register::<IgnoredSuggestionDto>()
            .register::<ImportAccountSetInput>()
            .register::<ImportBatchDto>()
            .register::<ImportCategoryResolveInput>()
            .register::<ImportCommitDto>()
            .register::<ImportDetectDto>()
            .register::<ImportDetectInput>()
            .register::<ImportMappingDto>()
            .register::<ImportMappingUpdateInput>()
            .register::<ImportPreviewDto>()
            .register::<ImportPreviewInput>()
            .register::<ImportProfileDto>()
            .register::<ImportProfileSaveInput>()
            .register::<ImportProgressDto>()
            .register::<Page<ImportRowDto>>()
            .register::<ImportRowsChangeDto>()
            .register::<ImportRowsQuery>()
            .register::<ImportRowsShareInput>()
            .register::<ImportRowsUpdateInput>()
            .register::<ImportStageInput>()
            .register::<ImportUndoDto>()
            .register::<ImportUndoInput>()
            .register::<ImportUndoPreviewDto>()
            .register::<ImportWorkbookDto>()
            .register::<ImportWorkbookHeadingsDto>()
            .register::<ImportWorkbookHeadingsInput>()
            .register::<ImportWorkbookStageInput>()
            .register::<ImportWorkbookUpdateInput>()
            .register::<RuleApplyDto>()
            .register::<RuleApplyInput>()
            .register::<RuleApplyPreviewDto>()
            .register::<RuleApplyPreviewInput>()
            .register::<RuleDto>()
            .register::<RuleInput>()
            .register::<RuleMoveInput>()
            .register::<RuleProposalDto>()
            .register::<RuleProposeInput>()
            .register::<RuleSaveDto>()
            .register::<SuggestionIgnoreInput>()
            .register::<UnknownCategoryDto>()
            // M8 (REQ-805, REQ-813)
            .register::<AccountChangeDto>()
            .register::<JoinCodeInput>()
            .register::<PairingDto>()
            .register::<SyncStatusDto>();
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
