//! Tauri shell: windowing, OS paths and command wiring only (ADR-0002).
//! Every command deserializes its input, delegates to `mr_krabs_core`, and returns.

use std::sync::{Arc, Mutex};

use mr_krabs_core::api::{AccountChangeDto, JoinCodeInput, PairingDto, SyncStatusDto};
use mr_krabs_core::api::{
    AccountDetailDto, AccountDto, AccountInput, AccountListQuery, AccountSummaryDto, BootstrapDto,
    BreakdownDto, BudgetCellDto, BudgetCopyInput, BudgetMatrixDto, BudgetMatrixQuery,
    BudgetSetInput, CalendarDto, CashFlowDto, CashFlowQuery, CategoryArchiveInput,
    CategoryDeleteInput, CategoryDto, CategoryInput, CategoryMoveInput, CategoryNodeDto,
    CategoryTreeQuery, CategoryUpdateInput, HouseholdDto, HouseholdInput, MonthCalendarQuery,
    NewTxInput, Page, SettingsDto, SpendingQuery, TxDetailDto, TxQuery, TxRowDto,
};
use mr_krabs_core::api::{
    BackupCreateInput, BackupDto, BackupRestoreInput, BackupStatusDto, RestoreDto,
};
use mr_krabs_core::api::{
    CardSummaryDto, CardSummaryQuery, FxImportInput, FxImportResultDto, FxRateDto, FxRateInput,
    FxRateQuery, InstallmentPreviewDto, InstallmentPreviewInput, NetWorthDto, NetWorthQuery,
    OccurrenceDto, OccurrenceRef, RecurringDetectQuery, RecurringDismissInput, RecurringLinkInput,
    RecurringPostInput, RecurringRuleDto, RecurringRuleInput, RecurringSuggestionDto,
    SettingsUpdateInput, UpcomingDto, UpcomingQuery,
};
use mr_krabs_core::api::{
    IgnoredSuggestionDto, ImportAccountSetInput, ImportBatchDto, ImportCategoryResolveInput,
    ImportCommitDto, ImportDetectDto, ImportDetectInput, ImportMappingDto,
    ImportMappingUpdateInput, ImportPreviewDto, ImportPreviewInput, ImportProfileDto,
    ImportProfileSaveInput, ImportProgressDto, ImportRowDto, ImportRowsChangeDto, ImportRowsQuery,
    ImportRowsShareInput, ImportRowsUpdateInput, ImportStageInput, ImportUndoDto, ImportUndoInput,
    ImportUndoPreviewDto, ImportWorkbookDto, ImportWorkbookHeadingsDto,
    ImportWorkbookHeadingsInput, ImportWorkbookStageInput, ImportWorkbookUpdateInput, RuleApplyDto,
    RuleApplyInput, RuleApplyPreviewDto, RuleApplyPreviewInput, RuleDto, RuleInput, RuleMoveInput,
    RuleProposalDto, RuleProposeInput, RuleSaveDto, SuggestionIgnoreInput, UnknownCategoryDto,
};
use mr_krabs_core::api::{
    MemberDto, MemberInput, MemberUpdateInput, ParticipantDto, ParticipantRenameInput,
    ReimbursementInput, SettleUpDto, SettlementInput, SplitPreviewDto, SplitPreviewInput,
};
use mr_krabs_core::api::{TxEditDetailsInput, TxExportCsvDto, TxExportCsvInput};
use mr_krabs_core::{
    ApiError, App, AppLock, HealthDto, ImportControl, KeyStore, KeyStoreError, LockStatusDto,
    Machine, MoneyDto, MoneyInput, OpenAloneError, StoredKey, SyncNetwork, SyncService,
    already_open_message,
};
use tauri::{Emitter, Manager, RunEvent, State};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons};

type Core = Arc<Mutex<App>>;

fn with_core<T>(
    core: &State<'_, Core>,
    f: impl FnOnce(&App) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let app = core
        .lock()
        .map_err(|_| ApiError::internal("core lock poisoned"))?;
    f(&app)
}

fn with_core_mut<T>(
    core: &State<'_, Core>,
    f: impl FnOnce(&mut App) -> Result<T, ApiError>,
) -> Result<T, ApiError> {
    let mut app = core
        .lock()
        .map_err(|_| ApiError::internal("core lock poisoned"))?;
    f(&mut app)
}

#[tauri::command]
fn app_health(core: State<'_, Core>) -> Result<HealthDto, ApiError> {
    with_core(&core, App::health)
}

#[tauri::command]
fn money_parse(core: State<'_, Core>, input: MoneyInput) -> Result<MoneyDto, ApiError> {
    with_core(&core, |app| app.money_parse(input))
}

#[tauri::command]
fn app_bootstrap(core: State<'_, Core>) -> Result<BootstrapDto, ApiError> {
    with_core(&core, App::bootstrap)
}

#[tauri::command]
fn household_create(
    core: State<'_, Core>,
    input: HouseholdInput,
) -> Result<HouseholdDto, ApiError> {
    with_core_mut(&core, |app| app.household_create(input))
}

#[tauri::command]
fn settings_get(core: State<'_, Core>) -> Result<SettingsDto, ApiError> {
    with_core(&core, App::settings_get)
}

#[tauri::command]
fn account_list(
    core: State<'_, Core>,
    query: AccountListQuery,
) -> Result<Vec<AccountSummaryDto>, ApiError> {
    with_core(&core, |app| app.account_list(query))
}

#[tauri::command]
fn account_get(core: State<'_, Core>, id: String) -> Result<AccountDetailDto, ApiError> {
    with_core(&core, |app| app.account_get(id))
}

#[tauri::command]
fn account_create(core: State<'_, Core>, input: AccountInput) -> Result<AccountDto, ApiError> {
    with_core_mut(&core, |app| app.account_create(input))
}

#[tauri::command]
fn account_update(
    core: State<'_, Core>,
    id: String,
    input: AccountInput,
) -> Result<AccountDto, ApiError> {
    with_core_mut(&core, |app| app.account_update(id, input))
}

#[tauri::command]
fn account_archive(core: State<'_, Core>, id: String) -> Result<AccountDto, ApiError> {
    with_core_mut(&core, |app| app.account_archive(id))
}

#[tauri::command]
fn account_unarchive(core: State<'_, Core>, id: String) -> Result<AccountDto, ApiError> {
    with_core_mut(&core, |app| app.account_unarchive(id))
}

#[tauri::command]
fn category_tree(
    core: State<'_, Core>,
    query: CategoryTreeQuery,
) -> Result<Vec<CategoryNodeDto>, ApiError> {
    with_core(&core, |app| app.category_tree(query))
}

#[tauri::command]
fn tx_create(core: State<'_, Core>, input: NewTxInput) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.tx_create(input))
}

#[tauri::command]
fn tx_get(core: State<'_, Core>, id: String) -> Result<TxDetailDto, ApiError> {
    with_core(&core, |app| app.tx_get(id))
}

#[tauri::command]
fn tx_list(core: State<'_, Core>, query: TxQuery) -> Result<Page<TxRowDto>, ApiError> {
    with_core(&core, |app| app.tx_list(query))
}

#[tauri::command]
fn tx_update(
    core: State<'_, Core>,
    id: String,
    input: NewTxInput,
) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.tx_update(id, input))
}

#[tauri::command]
fn tx_edit_details(
    core: State<'_, Core>,
    input: TxEditDetailsInput,
) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.tx_edit_details(input))
}

#[tauri::command]
fn tx_delete(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.tx_delete(id))
}

#[tauri::command]
fn tx_restore(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.tx_restore(id))
}

#[tauri::command]
fn category_create(core: State<'_, Core>, input: CategoryInput) -> Result<CategoryDto, ApiError> {
    with_core_mut(&core, |app| app.category_create(input))
}

#[tauri::command]
fn category_update(
    core: State<'_, Core>,
    input: CategoryUpdateInput,
) -> Result<CategoryDto, ApiError> {
    with_core_mut(&core, |app| app.category_update(input))
}

#[tauri::command]
fn category_move(core: State<'_, Core>, input: CategoryMoveInput) -> Result<CategoryDto, ApiError> {
    with_core_mut(&core, |app| app.category_move(input))
}

#[tauri::command]
fn category_archive(
    core: State<'_, Core>,
    input: CategoryArchiveInput,
) -> Result<CategoryDto, ApiError> {
    with_core_mut(&core, |app| app.category_archive(input))
}

#[tauri::command]
fn category_delete(core: State<'_, Core>, input: CategoryDeleteInput) -> Result<(), ApiError> {
    with_core_mut(&core, |app| {
        app.category_delete(&input.id, input.merge_into_id.as_deref())
    })
}

#[tauri::command]
fn budget_set(
    core: State<'_, Core>,
    input: BudgetSetInput,
) -> Result<Option<BudgetCellDto>, ApiError> {
    with_core_mut(&core, |app| app.budget_set(input))
}

#[tauri::command]
fn budget_copy_month(core: State<'_, Core>, input: BudgetCopyInput) -> Result<u32, ApiError> {
    with_core_mut(&core, |app| app.budget_copy_month(input))
}

#[tauri::command]
fn budget_matrix(
    core: State<'_, Core>,
    query: BudgetMatrixQuery,
) -> Result<BudgetMatrixDto, ApiError> {
    with_core(&core, |app| app.budget_matrix(query))
}

#[tauri::command]
fn report_month_calendar(
    core: State<'_, Core>,
    query: MonthCalendarQuery,
) -> Result<CalendarDto, ApiError> {
    with_core(&core, |app| app.report_month_calendar(query))
}

#[tauri::command]
fn report_cash_flow(core: State<'_, Core>, query: CashFlowQuery) -> Result<CashFlowDto, ApiError> {
    with_core(&core, |app| app.report_cash_flow(query))
}

#[tauri::command]
fn report_spending(core: State<'_, Core>, query: SpendingQuery) -> Result<BreakdownDto, ApiError> {
    with_core(&core, |app| app.report_spending(query))
}

// ───── M4 (REQ-35): NOT_IMPLEMENTED in core until each slice lands ─────

#[tauri::command]
fn settings_update(
    core: State<'_, Core>,
    input: SettingsUpdateInput,
) -> Result<SettingsDto, ApiError> {
    with_core_mut(&core, |app| app.settings_update(input))
}

#[tauri::command]
fn card_summary(
    core: State<'_, Core>,
    query: CardSummaryQuery,
) -> Result<CardSummaryDto, ApiError> {
    with_core(&core, |app| app.card_summary(query))
}

#[tauri::command]
fn installment_plan_preview(
    core: State<'_, Core>,
    input: InstallmentPreviewInput,
) -> Result<InstallmentPreviewDto, ApiError> {
    with_core(&core, |app| app.installment_plan_preview(input))
}

#[tauri::command]
fn recurring_list(core: State<'_, Core>) -> Result<Vec<RecurringRuleDto>, ApiError> {
    with_core(&core, App::recurring_list)
}

#[tauri::command]
fn recurring_upsert(
    core: State<'_, Core>,
    input: RecurringRuleInput,
) -> Result<RecurringRuleDto, ApiError> {
    with_core_mut(&core, |app| app.recurring_upsert(input))
}

#[tauri::command]
fn recurring_delete(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.recurring_delete(id))
}

#[tauri::command]
fn recurring_post(
    core: State<'_, Core>,
    input: RecurringPostInput,
) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.recurring_post(input))
}

#[tauri::command]
fn recurring_skip(
    core: State<'_, Core>,
    input: OccurrenceRef,
) -> Result<RecurringRuleDto, ApiError> {
    with_core_mut(&core, |app| app.recurring_skip(input))
}

#[tauri::command]
fn recurring_link(
    core: State<'_, Core>,
    input: RecurringLinkInput,
) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.recurring_link(input))
}

#[tauri::command]
fn recurring_candidates(
    core: State<'_, Core>,
    input: OccurrenceRef,
) -> Result<Vec<TxRowDto>, ApiError> {
    with_core(&core, |app| app.recurring_candidates(input))
}

#[tauri::command]
fn recurring_since_last_run(core: State<'_, Core>) -> Result<Vec<OccurrenceDto>, ApiError> {
    with_core(&core, App::recurring_since_last_run)
}

#[tauri::command]
fn recurring_detect(
    core: State<'_, Core>,
    query: RecurringDetectQuery,
) -> Result<Vec<RecurringSuggestionDto>, ApiError> {
    with_core(&core, |app| app.recurring_detect(query))
}

#[tauri::command]
fn recurring_dismiss(core: State<'_, Core>, input: RecurringDismissInput) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.recurring_dismiss(input))
}

#[tauri::command]
fn report_upcoming(core: State<'_, Core>, query: UpcomingQuery) -> Result<UpcomingDto, ApiError> {
    with_core(&core, |app| app.report_upcoming(query))
}

#[tauri::command]
fn report_net_worth(core: State<'_, Core>, query: NetWorthQuery) -> Result<NetWorthDto, ApiError> {
    with_core(&core, |app| app.report_net_worth(query))
}

#[tauri::command]
fn fx_rate_list(core: State<'_, Core>, query: FxRateQuery) -> Result<Vec<FxRateDto>, ApiError> {
    with_core(&core, |app| app.fx_rate_list(query))
}

#[tauri::command]
fn fx_rate_upsert(core: State<'_, Core>, input: FxRateInput) -> Result<FxRateDto, ApiError> {
    with_core_mut(&core, |app| app.fx_rate_upsert(input))
}

#[tauri::command]
fn fx_rate_delete(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.fx_rate_delete(id))
}

#[tauri::command]
fn fx_rate_import_csv(
    core: State<'_, Core>,
    input: FxImportInput,
) -> Result<FxImportResultDto, ApiError> {
    with_core_mut(&core, |app| app.fx_rate_import_csv(input))
}

// ── M3 (REQ-200): NOT_IMPLEMENTED until each slice lands.

#[tauri::command]
fn member_add(core: State<'_, Core>, input: MemberInput) -> Result<MemberDto, ApiError> {
    with_core_mut(&core, |app| app.member_add(input))
}

#[tauri::command]
fn member_update(core: State<'_, Core>, input: MemberUpdateInput) -> Result<MemberDto, ApiError> {
    with_core_mut(&core, |app| app.member_update(input))
}

#[tauri::command]
fn split_preview(
    core: State<'_, Core>,
    input: SplitPreviewInput,
) -> Result<SplitPreviewDto, ApiError> {
    with_core(&core, |app| app.split_preview(input))
}

#[tauri::command]
fn participant_list(core: State<'_, Core>) -> Result<Vec<ParticipantDto>, ApiError> {
    with_core(&core, App::participant_list)
}

#[tauri::command]
fn participant_rename(
    core: State<'_, Core>,
    input: ParticipantRenameInput,
) -> Result<ParticipantDto, ApiError> {
    with_core_mut(&core, |app| app.participant_rename(input))
}

#[tauri::command]
fn settle_up_summary(core: State<'_, Core>) -> Result<SettleUpDto, ApiError> {
    with_core(&core, App::settle_up_summary)
}

#[tauri::command]
fn settlement_create(
    core: State<'_, Core>,
    input: SettlementInput,
) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.settlement_create(input))
}

#[tauri::command]
fn reimbursement_create(
    core: State<'_, Core>,
    input: ReimbursementInput,
) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.reimbursement_create(input))
}

/// Off the main thread, and the core lock is released before the file is written: the file
/// may go to a slow volume (M9 E1 F7, F19).
#[tauri::command(async)]
fn tx_export_csv(
    core: State<'_, Core>,
    input: TxExportCsvInput,
) -> Result<TxExportCsvDto, ApiError> {
    App::tx_export_csv_shared(&core, input)
}

// M9 (REQ-903–905): async, so the ~1 s of scrypt runs off the main thread. The folder and the
// file come from the dialog; core treats them as untrusted and never logs them.
#[tauri::command(async)]
fn backup_create(core: State<'_, Core>, input: BackupCreateInput) -> Result<BackupDto, ApiError> {
    with_core_mut(&core, |app| app.backup_create(input))
}

#[tauri::command(async)]
fn backup_restore(
    core: State<'_, Core>,
    input: BackupRestoreInput,
) -> Result<RestoreDto, ApiError> {
    with_core_mut(&core, |app| app.backup_restore(input))
}

#[tauri::command]
fn backup_status(core: State<'_, Core>) -> Result<BackupStatusDto, ApiError> {
    with_core(&core, App::backup_status)
}

// M5 (REQ-500): off the main thread, since reading or writing a large file takes seconds.

#[tauri::command(async)]
fn import_detect(
    core: State<'_, Core>,
    input: ImportDetectInput,
) -> Result<ImportDetectDto, ApiError> {
    with_core(&core, |app| app.import_detect(input))
}

#[tauri::command(async)]
fn import_preview(
    core: State<'_, Core>,
    input: ImportPreviewInput,
) -> Result<ImportPreviewDto, ApiError> {
    with_core(&core, |app| app.import_preview(input))
}

#[tauri::command(async)]
fn import_profile_list(core: State<'_, Core>) -> Result<Vec<ImportProfileDto>, ApiError> {
    with_core(&core, App::import_profile_list)
}

#[tauri::command(async)]
fn import_profile_save(
    core: State<'_, Core>,
    input: ImportProfileSaveInput,
) -> Result<ImportProfileDto, ApiError> {
    with_core_mut(&core, |app| app.import_profile_save(input))
}

#[tauri::command(async)]
fn import_profile_delete(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.import_profile_delete(id))
}

#[tauri::command(async)]
fn import_stage(
    core: State<'_, Core>,
    input: ImportStageInput,
) -> Result<ImportBatchDto, ApiError> {
    with_core_mut(&core, |app| app.import_stage(input))
}

#[tauri::command(async)]
fn import_workbook_headings(
    core: State<'_, Core>,
    input: ImportWorkbookHeadingsInput,
) -> Result<ImportWorkbookHeadingsDto, ApiError> {
    with_core(&core, |app| app.import_workbook_headings(input))
}

#[tauri::command(async)]
fn import_workbook_stage(
    core: State<'_, Core>,
    input: ImportWorkbookStageInput,
) -> Result<ImportWorkbookDto, ApiError> {
    with_core_mut(&core, |app| app.import_workbook_stage(input))
}

#[tauri::command(async)]
fn import_list(core: State<'_, Core>) -> Result<Vec<ImportBatchDto>, ApiError> {
    with_core(&core, App::import_list)
}

#[tauri::command(async)]
fn import_get(core: State<'_, Core>, id: String) -> Result<ImportBatchDto, ApiError> {
    with_core(&core, |app| app.import_get(id))
}

#[tauri::command(async)]
fn import_account_set(
    core: State<'_, Core>,
    input: ImportAccountSetInput,
) -> Result<ImportBatchDto, ApiError> {
    with_core_mut(&core, |app| app.import_account_set(input))
}

#[tauri::command(async)]
fn import_rows(
    core: State<'_, Core>,
    query: ImportRowsQuery,
) -> Result<Page<ImportRowDto>, ApiError> {
    with_core(&core, |app| app.import_rows(query))
}

#[tauri::command(async)]
fn import_rows_update(
    core: State<'_, Core>,
    input: ImportRowsUpdateInput,
) -> Result<ImportRowsChangeDto, ApiError> {
    with_core_mut(&core, |app| app.import_rows_update(input))
}

#[tauri::command(async)]
fn import_rows_share(
    core: State<'_, Core>,
    input: ImportRowsShareInput,
) -> Result<ImportRowsChangeDto, ApiError> {
    with_core_mut(&core, |app| app.import_rows_share(input))
}

#[tauri::command(async)]
fn import_unknown_categories(
    core: State<'_, Core>,
    id: String,
) -> Result<Vec<UnknownCategoryDto>, ApiError> {
    with_core(&core, |app| app.import_unknown_categories(id))
}

#[tauri::command(async)]
fn import_category_resolve(
    core: State<'_, Core>,
    input: ImportCategoryResolveInput,
) -> Result<ImportRowsChangeDto, ApiError> {
    with_core_mut(&core, |app| app.import_category_resolve(input))
}

#[tauri::command(async)]
fn import_discard(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.import_discard(id))
}

#[tauri::command(async)]
fn import_commit(core: State<'_, Core>, id: String) -> Result<ImportCommitDto, ApiError> {
    with_core_mut(&core, |app| app.import_commit(id))
}

#[tauri::command(async)]
fn import_undo_preview(
    core: State<'_, Core>,
    id: String,
) -> Result<ImportUndoPreviewDto, ApiError> {
    with_core(&core, |app| app.import_undo_preview(id))
}

#[tauri::command(async)]
fn import_undo(core: State<'_, Core>, input: ImportUndoInput) -> Result<ImportUndoDto, ApiError> {
    with_core_mut(&core, |app| app.import_undo(input))
}

#[tauri::command(async)]
fn import_workbook_get(core: State<'_, Core>, id: String) -> Result<ImportWorkbookDto, ApiError> {
    with_core(&core, |app| app.import_workbook_get(id))
}

#[tauri::command(async)]
fn import_workbook_update(
    core: State<'_, Core>,
    input: ImportWorkbookUpdateInput,
) -> Result<ImportWorkbookDto, ApiError> {
    with_core_mut(&core, |app| app.import_workbook_update(input))
}

#[tauri::command(async)]
fn import_mapping_list(core: State<'_, Core>) -> Result<Vec<ImportMappingDto>, ApiError> {
    with_core(&core, App::import_mapping_list)
}

#[tauri::command(async)]
fn import_mapping_update(
    core: State<'_, Core>,
    input: ImportMappingUpdateInput,
) -> Result<ImportMappingDto, ApiError> {
    with_core_mut(&core, |app| app.import_mapping_update(input))
}

#[tauri::command(async)]
fn import_mapping_delete(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.import_mapping_delete(id))
}

#[tauri::command(async)]
fn rule_list(core: State<'_, Core>) -> Result<Vec<RuleDto>, ApiError> {
    with_core(&core, App::rule_list)
}

#[tauri::command(async)]
fn rule_save(core: State<'_, Core>, input: RuleInput) -> Result<RuleSaveDto, ApiError> {
    with_core_mut(&core, |app| app.rule_save(input))
}

#[tauri::command(async)]
fn rule_move(core: State<'_, Core>, input: RuleMoveInput) -> Result<Vec<RuleDto>, ApiError> {
    with_core_mut(&core, |app| app.rule_move(input))
}

#[tauri::command(async)]
fn rule_delete(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.rule_delete(id))
}

#[tauri::command(async)]
fn rule_apply_preview(
    core: State<'_, Core>,
    input: RuleApplyPreviewInput,
) -> Result<RuleApplyPreviewDto, ApiError> {
    with_core(&core, |app| app.rule_apply_preview(input))
}

#[tauri::command(async)]
fn rule_apply(core: State<'_, Core>, input: RuleApplyInput) -> Result<RuleApplyDto, ApiError> {
    with_core_mut(&core, |app| app.rule_apply(input))
}

#[tauri::command(async)]
fn rule_propose(
    core: State<'_, Core>,
    input: RuleProposeInput,
) -> Result<RuleProposalDto, ApiError> {
    with_core(&core, |app| app.rule_propose(input))
}

#[tauri::command(async)]
fn suggestion_ignore(core: State<'_, Core>, input: SuggestionIgnoreInput) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.suggestion_ignore(input))
}

#[tauri::command(async)]
fn suggestion_ignored_list(core: State<'_, Core>) -> Result<Vec<IgnoredSuggestionDto>, ApiError> {
    with_core(&core, App::suggestion_ignored_list)
}

#[tauri::command(async)]
fn suggestion_restore(core: State<'_, Core>, id: String) -> Result<(), ApiError> {
    with_core_mut(&core, |app| app.suggestion_restore(id))
}

// These two never wait for the app, which a running import holds.

#[tauri::command]
fn import_progress(imports: State<'_, ImportControl>) -> Option<ImportProgressDto> {
    imports.progress()
}

#[tauri::command]
fn import_cancel(imports: State<'_, ImportControl>) -> bool {
    imports.cancel()
}

#[tauri::command(async)]
fn sync_pair_changes(core: State<'_, Core>) -> Result<Vec<AccountChangeDto>, ApiError> {
    with_core(&core, App::sync_pair_changes)
}

#[tauri::command(async)]
fn sync_pair_start(sync: State<'_, SyncService>) -> Result<PairingDto, ApiError> {
    sync.pair_start()
}

#[tauri::command(async)]
fn sync_join_start(sync: State<'_, SyncService>) -> Result<PairingDto, ApiError> {
    sync.join_start()
}

#[tauri::command(async)]
fn sync_unpair(sync: State<'_, SyncService>) -> Result<SyncStatusDto, ApiError> {
    sync.unpair()
}

#[tauri::command(async)]
fn lock_status(lock: State<'_, AppLock>) -> LockStatusDto {
    lock.status()
}

/// Nothing to unlock here yet (`AppLock::off`), so there is never an app to take.
#[tauri::command(async)]
fn lock_unlock(lock: State<'_, AppLock>) -> LockStatusDto {
    lock.unlock(|_| {})
}

// The rest of pairing never waits for the app, the network or the key store.

#[tauri::command]
fn sync_status(sync: State<'_, SyncService>) -> SyncStatusDto {
    sync.status()
}

#[tauri::command]
fn sync_join_code(
    sync: State<'_, SyncService>,
    input: JoinCodeInput,
) -> Result<PairingDto, ApiError> {
    sync.join_code(input)
}

#[tauri::command]
fn sync_join_confirm(sync: State<'_, SyncService>) -> Result<PairingDto, ApiError> {
    sync.join_confirm()
}

#[tauri::command]
fn sync_pairing(sync: State<'_, SyncService>) -> Option<PairingDto> {
    sync.pairing()
}

#[tauri::command]
fn sync_pair_cancel(sync: State<'_, SyncService>) -> Option<PairingDto> {
    sync.pair_cancel()
}

/// No place for this Mac's key yet (REQ-804): a pairing ends before it begins.
struct NoKeyStore;

impl KeyStore for NoKeyStore {
    fn load(&self) -> Result<Option<StoredKey>, KeyStoreError> {
        Err(KeyStoreError::Unavailable)
    }
    fn save(&self, _: &StoredKey) -> Result<(), KeyStoreError> {
        Err(KeyStoreError::Unavailable)
    }
    /// It never has one.
    fn delete(&self) -> Result<(), KeyStoreError> {
        Ok(())
    }
}

/// Daily-rotated local log file; no remote sink (docs/02-architecture.md). `RUST_LOG`
/// overrides the default level. Never log amounts or descriptions at `info`.
/// A logging failure must not stop the app from opening, so it is reported and skipped.
fn init_logging(dir: &std::path::Path) {
    use tracing_appender::rolling::{RollingFileAppender, Rotation};

    let appender = match RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix("mrkrabs")
        .filename_suffix("log")
        .max_log_files(14)
        .build(dir)
    {
        Ok(a) => a,
        Err(e) => {
            eprintln!("file logging disabled: {e}");
            return;
        }
    };
    let filter =
        tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into());
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_ansi(false)
        .with_writer(appender)
        .try_init();
}

/// Starts the log and opens the core on this Mac's data.
fn open_core(app: &tauri::App) -> Result<App, OpenAloneError> {
    init_logging(&app.path().app_log_dir().map_err(ApiError::internal)?);
    let data_dir = app.path().app_data_dir().map_err(ApiError::internal)?;
    App::open_alone(&mr_krabs_core::default_db_file(&data_dir))
}

/// Gives the open core to the commands.
fn manage_core(app: &tauri::App, core: App) {
    let imports = core.import_control();
    let handle = app.handle().clone();
    imports.on_progress(move |progress| {
        // A missed step doesn't matter: the next one, or `import_progress`, tells.
        let _ = handle.emit("import:progress", progress);
    });
    app.manage(imports);
    // The Mac's own key and state come with the lock's second part (REQ-909). Until then no
    // database is encrypted, and nothing locks.
    app.manage(AppLock::off());
    let core: Core = Arc::new(Mutex::new(core));
    let machine = Machine {
        keys: Arc::new(NoKeyStore),
        computer_name: String::new(),
    };
    app.manage(SyncService::new(core.clone(), machine, SyncNetwork::home()));
    app.manage(core);
}

/// The system's message of a second copy; returns when it is closed. The plugin rules out the
/// blocking call on the main thread because of the event loop, which isn't running yet.
fn say_already_open(app: &tauri::App) {
    let said = already_open_message(mac_language().as_deref());
    app.dialog()
        .message(said.message)
        .title(said.title)
        .buttons(MessageDialogButtons::OkCustom(said.button.into()))
        .blocking_show();
}

/// The first of the languages chosen in the Mac's settings, such as `es-CL`.
#[cfg(target_os = "macos")]
fn mac_language() -> Option<String> {
    let languages = objc2_foundation::NSLocale::preferredLanguages();
    languages.iter().next().map(|tag| tag.to_string())
}

#[cfg(not(target_os = "macos"))]
fn mac_language() -> Option<String> {
    None
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let app = tauri::Builder::default()
        // `dialog_open_file` (docs/04 "Shell-only"): the file picker the rate CSV import uses
        // (Q-ui-fx-networth-2). The capability allows `open` only.
        .plugin(tauri_plugin_dialog::init())
        // Keep in step with mr_krabs_core::commands::COMMANDS.
        .invoke_handler(tauri::generate_handler![
            app_health,
            app_bootstrap,
            household_create,
            settings_get,
            money_parse,
            account_list,
            account_get,
            account_create,
            account_update,
            account_archive,
            account_unarchive,
            category_tree,
            tx_create,
            tx_get,
            tx_list,
            tx_update,
            tx_edit_details,
            tx_delete,
            tx_restore,
            category_create,
            category_update,
            category_move,
            category_archive,
            category_delete,
            budget_set,
            budget_copy_month,
            budget_matrix,
            report_month_calendar,
            report_cash_flow,
            report_spending,
            settings_update,
            card_summary,
            installment_plan_preview,
            recurring_list,
            recurring_upsert,
            recurring_delete,
            recurring_post,
            recurring_skip,
            recurring_link,
            recurring_candidates,
            recurring_since_last_run,
            recurring_detect,
            recurring_dismiss,
            report_upcoming,
            report_net_worth,
            fx_rate_list,
            fx_rate_upsert,
            fx_rate_delete,
            fx_rate_import_csv,
            member_add,
            member_update,
            split_preview,
            participant_list,
            participant_rename,
            settle_up_summary,
            settlement_create,
            reimbursement_create,
            tx_export_csv,
            backup_create,
            backup_restore,
            backup_status,
            import_detect,
            import_preview,
            import_profile_list,
            import_profile_save,
            import_profile_delete,
            import_stage,
            import_workbook_headings,
            import_workbook_stage,
            import_list,
            import_get,
            import_account_set,
            import_rows,
            import_rows_update,
            import_rows_share,
            import_unknown_categories,
            import_category_resolve,
            import_discard,
            import_commit,
            import_undo_preview,
            import_undo,
            import_workbook_get,
            import_workbook_update,
            import_mapping_list,
            import_mapping_update,
            import_mapping_delete,
            rule_list,
            rule_save,
            rule_move,
            rule_delete,
            rule_apply_preview,
            rule_apply,
            rule_propose,
            suggestion_ignore,
            suggestion_ignored_list,
            suggestion_restore,
            import_progress,
            import_cancel,
            sync_status,
            sync_pair_changes,
            sync_pair_start,
            sync_join_start,
            sync_join_code,
            sync_join_confirm,
            sync_pairing,
            sync_pair_cancel,
            sync_unpair,
            lock_status,
            lock_unlock,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Mr Krabs");
    // Before `run`, which creates the window: a second copy never has one.
    match open_core(&app) {
        Ok(core) => manage_core(&app, core),
        Err(OpenAloneError::AlreadyOpen) => {
            tracing::info!("mr krabs is already open: this copy closes");
            say_already_open(&app);
            return;
        }
        Err(e) => panic!("error while opening Mr Krabs: {e}"),
    }
    app.run(|app, event| match event {
        // The window is built by now, which the release's launch check takes this line to prove.
        RunEvent::Ready => {
            tracing::info!(version = env!("CARGO_PKG_VERSION"), "mr krabs started");
        }
        RunEvent::Exit => {
            // The other Mac hears that this one goes. There is none if the app couldn't start.
            if let Some(sync) = app.try_state::<SyncService>() {
                sync.close();
            }
        }
        _ => {}
    });
}
