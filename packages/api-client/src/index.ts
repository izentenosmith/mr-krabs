import {
  createHttpInvoke,
  createPromptOpenFile,
  createPromptOpenFolder,
  createPromptSaveFile,
  detectTransport,
  noOpenFile,
  noOpenFolder,
  noSaveFile,
  tauriInvoke,
  tauriOpenFile,
  tauriOpenFolder,
  tauriSaveFile,
  type Invoke,
  type OpenFile,
  type OpenFolder,
  type SaveFile,
} from "./transport";
import type {
  AccountDetailDto,
  AccountDto,
  AccountInput,
  AccountListQuery,
  AccountSummaryDto,
  BackupCreateInput,
  BackupDto,
  BackupRestoreInput,
  BootstrapDto,
  BreakdownDto,
  BudgetCellDto,
  BudgetCopyInput,
  BudgetMatrixDto,
  BudgetMatrixQuery,
  BudgetSetInput,
  CalendarDto,
  CardSummaryDto,
  CardSummaryQuery,
  CashFlowDto,
  CashFlowQuery,
  CategoryArchiveInput,
  CategoryDeleteInput,
  CategoryDto,
  CategoryInput,
  CategoryMoveInput,
  CategoryNodeDto,
  CategoryTreeQuery,
  CategoryUpdateInput,
  FxImportInput,
  FxImportResultDto,
  FxRateDto,
  FxRateInput,
  FxRateQuery,
  HealthDto,
  HouseholdDto,
  HouseholdInput,
  InstallmentPreviewDto,
  InstallmentPreviewInput,
  MoneyDto,
  MoneyInput,
  MonthCalendarQuery,
  NetWorthDto,
  NetWorthQuery,
  NewTxInput,
  OccurrenceDto,
  OccurrenceRef,
  Page,
  RecurringDetectQuery,
  RecurringDismissInput,
  RecurringLinkInput,
  RecurringPostInput,
  RecurringRuleDto,
  RecurringRuleInput,
  RecurringSuggestionDto,
  RestoreDto,
  SettingsDto,
  SettingsUpdateInput,
  SpendingQuery,
  TxDetailDto,
  TxExportCsvDto,
  TxExportCsvInput,
  TxQuery,
  TxRowDto,
  UpcomingDto,
  UpcomingQuery,
  MemberDto,
  MemberInput,
  MemberUpdateInput,
  ParticipantDto,
  ParticipantRenameInput,
  ReimbursementInput,
  SettleUpDto,
  SettlementInput,
  SplitPreviewDto,
  SplitPreviewInput,
} from "./types";

export * from "./types";
export { ApiError, type FieldErrors } from "./errors";
export {
  createHttpInvoke,
  createPromptOpenFile,
  createPromptOpenFolder,
  createPromptSaveFile,
  detectTransport,
  noOpenFile,
  noOpenFolder,
  noSaveFile,
  type FileFilter,
  type Invoke,
  type OpenFile,
  type OpenFolder,
  type SaveFile,
  type TransportKind,
} from "./transport";

export function createApi(
  invoke: Invoke,
  openFile: OpenFile = noOpenFile,
  openFolder: OpenFolder = noOpenFolder,
  saveFile: SaveFile = noSaveFile,
) {
  // One method per command in `COMMANDS` (crates/mr-krabs-core/src/commands.rs); argument
  // keys are the Tauri parameter names. A command registered before its slice lands answers
  // NOT_IMPLEMENTED; every M2 command is built, `tx.list` with `categoryId` included. The M4
  // commands (card, installment, recurring, fx, settings.update, report.upcoming/netWorth) and
  // the M4 transaction types, recurring links and card fields answer NOT_IMPLEMENTED until
  // their slice lands (REQ-35). The M3 commands (member, split, participant, settleUp,
  // settlement, reimbursement) and the M3 fields on existing inputs (split, attribution,
  // account owner, memberId filters, rule splits, a non-combined Próximos view) answer
  // NOT_IMPLEMENTED until their slice lands (REQ-200).
  return {
    /** Shell-only, not a core command: the user's file pick (`dialog_open_file`). */
    dialog: {
      openFile: openFile,
      /** Shell-only: the folder a backup goes to (B1, Q-backup-restore-2). */
      openFolder: openFolder,
      /** `dialog_save_file` (M9 E1): where the CSV export writes, or null when cancelled. */
      saveFile: saveFile,
    },
    /** M9 B1 (REQ-903–905). The passphrase goes only into this one call; it is never stored. */
    backup: {
      create: (input: BackupCreateInput) => invoke<BackupDto>("backup_create", { input }),
      /** Replaces all data; afterwards every query must be refetched. */
      restore: (input: BackupRestoreInput) => invoke<RestoreDto>("backup_restore", { input }),
    },
    app: {
      health: () => invoke<HealthDto>("app_health"),
      bootstrap: () => invoke<BootstrapDto>("app_bootstrap"),
    },
    household: {
      create: (input: HouseholdInput) => invoke<HouseholdDto>("household_create", { input }),
    },
    settings: {
      get: () => invoke<SettingsDto>("settings_get"),
      update: (input: SettingsUpdateInput) => invoke<SettingsDto>("settings_update", { input }),
    },
    member: {
      add: (input: MemberInput) => invoke<MemberDto>("member_add", { input }),
      /** Omitted fields are left unchanged. */
      update: (input: MemberUpdateInput) => invoke<MemberDto>("member_update", { input }),
    },
    split: {
      /** The dialog's live split and "faltan $X", computed in Rust. */
      preview: (input: SplitPreviewInput) => invoke<SplitPreviewDto>("split_preview", { input }),
    },
    participant: {
      list: () => invoke<ParticipantDto[]>("participant_list"),
      rename: (input: ParticipantRenameInput) =>
        invoke<ParticipantDto>("participant_rename", { input }),
    },
    settleUp: {
      summary: () => invoke<SettleUpDto>("settle_up_summary"),
    },
    settlement: {
      create: (input: SettlementInput) => invoke<TxDetailDto>("settlement_create", { input }),
    },
    reimbursement: {
      create: (input: ReimbursementInput) => invoke<TxDetailDto>("reimbursement_create", { input }),
    },
    money: {
      parse: (input: MoneyInput) => invoke<MoneyDto>("money_parse", { input }),
    },
    account: {
      list: (query: AccountListQuery) => invoke<AccountSummaryDto[]>("account_list", { query }),
      get: (id: string) => invoke<AccountDetailDto>("account_get", { id }),
      create: (input: AccountInput) => invoke<AccountDto>("account_create", { input }),
      update: (id: string, input: AccountInput) =>
        invoke<AccountDto>("account_update", { id, input }),
      archive: (id: string) => invoke<AccountDto>("account_archive", { id }),
    },
    category: {
      tree: (query: CategoryTreeQuery) => invoke<CategoryNodeDto[]>("category_tree", { query }),
      create: (input: CategoryInput) => invoke<CategoryDto>("category_create", { input }),
      update: (input: CategoryUpdateInput) => invoke<CategoryDto>("category_update", { input }),
      move: (input: CategoryMoveInput) => invoke<CategoryDto>("category_move", { input }),
      archive: (input: CategoryArchiveInput) => invoke<CategoryDto>("category_archive", { input }),
      delete: (input: CategoryDeleteInput) => invoke<null>("category_delete", { input }),
    },
    budget: {
      /** `null` when an empty or zero amount deleted the line. */
      set: (input: BudgetSetInput) => invoke<BudgetCellDto | null>("budget_set", { input }),
      /** Resolves to the number of lines written. */
      copyMonth: (input: BudgetCopyInput) => invoke<number>("budget_copy_month", { input }),
      matrix: (query: BudgetMatrixQuery) => invoke<BudgetMatrixDto>("budget_matrix", { query }),
    },
    report: {
      monthCalendar: (query: MonthCalendarQuery) =>
        invoke<CalendarDto>("report_month_calendar", { query }),
      cashFlow: (query: CashFlowQuery) => invoke<CashFlowDto>("report_cash_flow", { query }),
      spending: (query: SpendingQuery) => invoke<BreakdownDto>("report_spending", { query }),
      upcoming: (query: UpcomingQuery) => invoke<UpcomingDto>("report_upcoming", { query }),
      netWorth: (query: NetWorthQuery) => invoke<NetWorthDto>("report_net_worth", { query }),
    },
    card: {
      summary: (query: CardSummaryQuery) => invoke<CardSummaryDto>("card_summary", { query }),
    },
    installment: {
      preview: (input: InstallmentPreviewInput) =>
        invoke<InstallmentPreviewDto>("installment_plan_preview", { input }),
    },
    recurring: {
      list: () => invoke<RecurringRuleDto[]>("recurring_list"),
      /** Creates the rule when `input.id` is omitted. */
      upsert: (input: RecurringRuleInput) => invoke<RecurringRuleDto>("recurring_upsert", { input }),
      delete: (id: string) => invoke<null>("recurring_delete", { id }),
      post: (input: RecurringPostInput) => invoke<TxDetailDto>("recurring_post", { input }),
      skip: (input: OccurrenceRef) => invoke<RecurringRuleDto>("recurring_skip", { input }),
      link: (input: RecurringLinkInput) => invoke<TxDetailDto>("recurring_link", { input }),
      candidates: (input: OccurrenceRef) => invoke<TxRowDto[]>("recurring_candidates", { input }),
      sinceLastRun: () => invoke<OccurrenceDto[]>("recurring_since_last_run"),
      detect: (query: RecurringDetectQuery) =>
        invoke<RecurringSuggestionDto[]>("recurring_detect", { query }),
      dismiss: (input: RecurringDismissInput) => invoke<null>("recurring_dismiss", { input }),
    },
    fx: {
      list: (query: FxRateQuery) => invoke<FxRateDto[]>("fx_rate_list", { query }),
      upsert: (input: FxRateInput) => invoke<FxRateDto>("fx_rate_upsert", { input }),
      delete: (id: string) => invoke<null>("fx_rate_delete", { id }),
      importCsv: (input: FxImportInput) => invoke<FxImportResultDto>("fx_rate_import_csv", { input }),
    },
    tx: {
      create: (input: NewTxInput) => invoke<TxDetailDto>("tx_create", { input }),
      get: (id: string) => invoke<TxDetailDto>("tx_get", { id }),
      list: (query: TxQuery) => invoke<Page<TxRowDto>>("tx_list", { query }),
      update: (id: string, input: NewTxInput) => invoke<TxDetailDto>("tx_update", { id, input }),
      delete: (id: string) => invoke<null>("tx_delete", { id }),
      restore: (id: string) => invoke<null>("tx_restore", { id }),
      /** M9 E1 (DEC-902 Q5): the whole list under `input.query`, written to `input.path`. */
      exportCsv: (input: TxExportCsvInput) => invoke<TxExportCsvDto>("tx_export_csv", { input }),
    },
  };
}

export type Api = ReturnType<typeof createApi>;

const baseUrl =
  (import.meta as ImportMeta & { env?: Record<string, string | undefined> }).env?.VITE_API_URL ?? "";

export const transport = detectTransport();

/** Default client: Tauri IPC in the desktop app, HTTP devserver in the browser. */
export const api: Api =
  transport === "tauri"
    ? createApi(tauriInvoke, tauriOpenFile, tauriOpenFolder, tauriSaveFile)
    : createApi(createHttpInvoke(baseUrl), createPromptOpenFile(), createPromptOpenFolder(), createPromptSaveFile());
