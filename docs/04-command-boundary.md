# 04 · Command Boundary (React ⇄ Rust)

## Design

```mermaid
flowchart LR
    subgraph React
      Comp[Component] --> Hook["useQuery / useMutation<br/>(TanStack Query)"]
      Hook --> Api["api.tx.create(...)<br/>@mr-krabs/api-client"]
    end
    Api -- "invoke('tx_create', {input})" --> Cmd["src-tauri<br/>#[tauri::command] tx_create"]
    Cmd --> Svc["core::App::tx_create(input)"]
    Svc -- "TxDetailDto" --> Hook
    Hook -- "invalidate queries" --> Hook
```

- **Two transports, one API.** `@mr-krabs/api-client` uses Tauri IPC inside the desktop app and HTTP (`POST /api/invoke/{command}` on `mrk-devserver`) in the browser during Docker development ([ADR-0007](adr/0007-devserver-http-shell.md)). Both shells call `mr_krabs_core` the same way.
- **Single source of truth for types: Rust.** DTOs are `#[derive(Serialize, Deserialize, specta::Type)]` in `mr-krabs-core::api`. A core test exports them with `specta-typescript` to `packages/api-client/src/bindings.ts`; CI fails if the generated file is stale. Commands stay hand-registered in both shells, so the core never depends on Tauri. `types.ts` only adds what exists on the client side.
- **Commands are a façade.** Each command: `(state: State<App>, input: XInput) -> Result<XDto, ApiError>` and one call into core.
- **DTOs ≠ domain types.** DTOs are flat, serializable, versioned; core maps domain ↔ DTO.
- **Reads return view models** already shaped for the screen (e.g. `BudgetMatrixDto`), so React never aggregates.
- **Writes return the updated entity**; the UI then invalidates its TanStack Query keys itself. The `ledger:changed` event is planned with sync (M7), when changes can arrive without the UI asking.

## Money on the wire

```ts
// generated
export type MoneyDto = {
  minor: string;        // i64 as decimal string — never a JS number (avoids 2^53 issues)
  currency: string;     // "CLP"
  display: string;      // "$1.234.567" — formatted in Rust for the active locale
};
export type MoneyInput = {
  amount: string;       // user-typed text, e.g. "1.234.567" or "12,50"
  currency: string;
};
```

React shows `display`, sorts by the server's order, and sends user text back as `MoneyInput.amount`. **Parsing and validation happen in Rust** (`money_parse` is also exposed so forms can validate as you type). There is deliberately **no** TS helper to add or convert money.

## Errors

```ts
export type ApiError = {
  code: "VALIDATION" | "NOT_FOUND" | "UNKNOWN_COMMAND" | "NOT_IMPLEMENTED" | "CONFLICT" | "UNBALANCED_ENTRY" | "CURRENCY_MISMATCH"
      | "IMPORT_PARSE" | "IMPORT_CANCELLED" | "BACKUP_PASSPHRASE" | "BACKUP_TOO_NEW" | "BACKUP_INVALID" | "AI_DISABLED" | "AI_PROVIDER" | "SYNC_UNPAIRED" | "SYNC_INCOMPATIBLE" | "INTERNAL";
  message: string;                       // developer message (English)
  fields: Record<string, string> | null; // field → i18n key, for forms; null when no field is at fault
};
```

Defined today: all of the above except the `AI_*` and `SYNC_*` codes, which arrive with their features (the live list is `ErrorCode` in `crates/mr-krabs-core/src/api.rs`). `fields` is always sent, and is null unless the error is about fields. Commands that are registered before they are built (a milestone's contract stubs) return `NOT_IMPLEMENTED` until their slice lands. The TS client adds a client-only `TRANSPORT` code for IPC/HTTP failures.

## Command catalogue (v1)

Naming: `<area>_<verb>`. Core is synchronous. In the desktop shell, a command that can take long is `#[tauri::command(async)]`, which runs it off the main thread; the rest are plain `#[tauri::command]`. Inputs/outputs abbreviated, with the names they have on the wire. Implemented so far (the live list is `COMMANDS` in `crates/mr-krabs-core/src/commands.rs`): `app_health` and `money_parse` (M0), and the 15 M1 commands `app_bootstrap`, `household_create`, `settings_get`, `account_list`, `account_get`, `account_create`, `account_update`, `account_archive`, `category_tree`, `tx_create`, `tx_get`, `tx_list`, `tx_update`, `tx_delete`, `tx_restore`. M2 adds 11 more (DEC-30, DEC-31), all implemented: `category_create`, `category_update`, `category_move`, `category_archive`, `category_delete`, `budget_set`, `budget_copy_month`, `budget_matrix`, `report_month_calendar`, `report_cash_flow`, `report_spending`, and `tx_list` takes an optional `categoryId` (the category and its descendants, for drill-down). M4 adds 19 more (REQ-35, DEC-105), all implemented (`no_m4_command_answers_not_implemented` in `commands.rs` checks it; JRN-3, `apps/devserver/src/journey_m4.rs`, proves them end to end): `settings_update`, `card_summary`, `installment_plan_preview`, `recurring_list`, `recurring_upsert`, `recurring_delete`, `recurring_post`, `recurring_skip`, `recurring_link`, `recurring_candidates`, `recurring_since_last_run`, `recurring_detect`, `recurring_dismiss`, `report_upcoming`, `report_net_worth`, `fx_rate_list`, `fx_rate_upsert`, `fx_rate_delete`, `fx_rate_import_csv`. Existing commands take M4's input too: `tx_create` the `installment_purchase` and `fx_exchange` types (create-only, DEC-109: `tx_update` refuses them with `VALIDATION`), `tx_create`/`tx_update` the `recurringLink` patch, `account_create`/`account_update` the card fields. M3 adds 8 more (REQ-200), all implemented (JRN-200, `apps/devserver/src/journey_m3.rs`, proves them end to end). M9 adds `backup_create`, `backup_restore` and `tx_export_csv`, all implemented, and `account_unarchive` came after M4 (X-118). K1 builds `member_add`, `member_update`, `split_preview`, `participant_list` and `participant_rename`, and the M3 fields on existing commands: `split` and `attributedMemberId` on `tx_create`/`tx_update` (expenses only: on income or a transfer, or both together, `VALIDATION`), `ownerMemberId` on `account_create`/`account_update`, `memberId` on `tx_list` and `report_spending`, `split` on an installment purchase (members only: a friend's part is `VALIDATION` on `split`, `notWithInstallments`), `myShare` on list rows (the sum of my member shares; null on an unshared row) and `remainderKind` on `split_preview`. `tx_list` lists each view's own accounts' entries plus the shared entries it counts: Mío (personal) every entry with a posting on one of my accounts plus the shared entries I hold a member share of, an entry I paid without holding a share at full amount with `myShare` 0 (DEC-233; reports still count only my share); Household every entry on a household account plus every shared entry, whatever account paid it, as the Household report counts them (DEC-207, F7). Their refusals: a third member, a scope or owner change on an account that pays shared entries, editing a system account, deleting or editing away a reimbursed share, and a duplicate participant name are `CONFLICT`; a colour already held on `member_add` (`member_update` swaps the two colours instead), a fixed split that does not add up, and an unknown member are `VALIDATION`. K2 builds `settle_up_summary`, `settlement_create` and `reimbursement_create` (REQ-210). A settlement is a `settlement` entry between two members' personal accounts, refused on the same fields as a transfer, plus `VALIDATION` with `notPersonal`, `sameMember` or `currencyMismatch`. A reimbursement closes whole open shares of one friend held in one "Por cobrar". On `shareIds` it is `VALIDATION` with `required`, `duplicate`, `invalid` or `mixed`. A share already reimbursed is `CONFLICT`, an unknown participant is `NOT_FOUND`, and a `toAccountId` that is not the receivable owner's live personal account in its currency is `VALIDATION`. Neither is edited: `tx_update` answers `VALIDATION`, so delete it and record it again. Deleting a reimbursement reopens its shares, and `tx_restore` of one is `CONFLICT` (DEC-244). A reimbursement on an archived "Por cobrar" unarchives it in the same write. A deleted settlement is restored only while its accounts still qualify (`VALIDATION` on the field and reason `settlement_create` would give) and the from account is still its payer's (`CONFLICT`). An account with a live settlement leg keeps its scope and owner (`CONFLICT`, DEC-243); rename and archive stay allowed. R1 builds `split` on `recurring_upsert` (REQ-216): the weights are what the split makes of 10 000 basis points (Partes iguales payer first, Porcentaje as typed, summing to exactly 10 000, DEC-234), checked by K1's rules and refused with K1's keys, plus `VALIDATION` on `split` with `notAnExpense` (an income or transfer rule), `householdAccount` and `fixedNotAllowed` (Montos fijos on a rule, N-204). An edit replaces the split: a person already there keeps their row, a removed one is soft-deleted, an omitted `split` unshares the rule, and an unchanged save logs nothing. `recurring_post` posts a shared rule's occurrence through `tx_create`'s split path, as Partes iguales when the weights are an equal split and as Porcentaje otherwise (DEC-264), so it refuses what `tx_create` would (`householdAccount` once the account moved to Hogar, `split.parts.<i>` `externalZero` when a friend's part rounds to nothing) and writes nothing. `RecurringRuleDto.split` reads the weights back, `mode` derived and never `fixed`. Reports total the base currency: a posting in another currency is converted once with the latest rate on or before its date, half to even, and counted in `converted`; one with no such rate is left out and counted in `excluded` (DEC-100 Q3, ADR-0014; M2 left them all out). `report_net_worth` converts each account's balance at its point's date and counts accounts (DEC-103 Q9); `card_summary` converts a linked USD section's total at today's rate (DEC-102 Q4); `report_upcoming` keeps each item in its own currency. Everything they show arrives ready from Rust (X-17): percentages as `PercentDto { bp, display: { "es-CL", en } }`, one text per UI language (DEC-953), chart coordinates as signed `plot` money values (outflows negative). The table below is the full target catalogue; signatures of the implemented commands follow the generated `packages/api-client/src/bindings.ts` where they differ from this sketch.

M5 (Import I, DEC-501–506) adds 37 more, all built: the Import and Rules rows of the
table below. `tx_create` and `tx_update` take a `refund` type, built by F1: an expense category only (`VALIDATION`, `wrongKind`), never `split` or `attributedMemberId`. `tx_get` and `tx_list` answer `TxKind` `refund` for money in on an expense category, also when it was written before M5. `recurring_detect` ignores refunds. An expense that paid a recurring item and becomes a refund stops paying it, and `tx_update` moves the item's next date back to the one it paid when that is the date just before; `TxDetailDto.refundReopensDate` says so beforehand (DEC-523). A shared expense that becomes a refund stops being shared in the same `tx_update`, or is `CONFLICT` once a friend has reimbursed their share (DEC-524). `ErrorCode` gains `IMPORT_CANCELLED` and
uses `IMPORT_PARSE`. Over HTTP they are 409 and 422. A refused file's `fields` hold `file: errors.import.<reason>`: `tooLarge`, `tooLargeUnpacked`, `tooManyRows`, `damaged`, `password`, `typeMismatch`, `oldExcel`, `notATable`, `noDates`, `noRows`, `cannotOpen`, for a PDF `passwordNeeded`, `passwordWrong`, `lockUnsupported`, `noText` and `unknownLayout`, and for the workbook `sheetsMissing`, `daysUnreadable` and `headingsChanged`. `import_workbook_stage` also answers `headings: errors.import.headingsMissing` when a heading has no answer, and it and `import_workbook_headings` answer `year: errors.import.yearEmpty` when the workbook has nothing in that year. A bad row's issue is one of `date_unreadable`, `date_missing`, `amount_unreadable`, `amount_missing`, `both_amounts`, `formula_no_result`, `installment_unreadable`, `other_table`.

M3 (household features, DEC-200–204) added 8 commands, first as contract stubs (REQ-200, C0)
and then built by their slices (K1 members, splits and participants; K2 settle-up): `member_add`, `member_update`, `split_preview`, `participant_list`,
`participant_rename`, `settle_up_summary`, `settlement_create`, `reimbursement_create`. Additive
fields on existing commands: `AccountInput.ownerMemberId?` (personal accounts; default me) and
`AccountDto.systemRole` (`receivable` | null); `CategoryTxInput.split?` (`SplitInput {mode:
equal|percent|fixed, parts[{memberId? | participantId? | newParticipantName?, value?}]}`, values as
es-CL text) and `.attributedMemberId?`; `TxRowDto.payerMemberId / attributedMemberId / isShared /
isSettlement / reimbursedParticipantId`; `TxDetailDto.payerMemberId / attributedMemberId / split /
isSettlement / reimbursedParticipantId`;
`TxQuery.memberId?`; `SpendingQuery.memberId?`; `UpcomingQuery.view` (default `combined`);
`RecurringRuleInput.split?` and `RecurringRuleDto.split` (weights as `PercentDto`); `MemberDto.color`
`member_a` | `member_b` | null (the design-system tokens `member-a` / `member-b`). `TxKind` is
unchanged: a settlement classifies as a transfer and carries `isSettlement`; a reimbursement is
a transfer between the paying account owner's own accounts (DEC-201 Q5: `checking +x` ·
`Por cobrar −x`). Only a settlement carries `isSettlement` true; a reimbursement is `false`
(X-200 f) and carries `reimbursedParticipantId`, the friend whose shares it closed (DEC-242;
`null` on every other entry and once the reimbursement is deleted, DEC-244). The members'
settle-up balance counts only `settlement` entries, never reimbursements. New DTOs, as C0 names them: `SplitDto { mode, shares[ShareDto] }` (on
`TxDetailDto.split`) and `ShareDto { id, memberId: string | null, participantId: string | null,
participantName: string | null, amount, settledEntryId: string | null }` (every key present,
nullable, as `bindings.ts` has it) *(approved, DEC-219)*. C0b adds (Q-m3-design-system-4 → A):
`BudgetCopyInput.view?`, `ReceivableDto.ownerMemberId`, `InstallmentPurchaseInput.split?` (its
shares sum to price plus interest, the card leg) `RuleSplitDto.mode` (derived by Rust from
the weights) and `RuleSharePartDto.weightText` (the weight's exact es-CL text, to seed an edit;
Q-7 a) *(approved, DEC-219)*.
`tx_update` **replaces** split and attribution: an omitted `split` / `attributedMemberId` means
unshared / unattributed (DEC-203 Q11: an edit resends the split). A `tx_update` that removes or changes a reimbursed share is `CONFLICT`, as deleting the
entry is (DEC-203 Q11.3) *(approved, DEC-219)*. Errors (DEC-203 Q11):
`VALIDATION` for a fixed split that does not sum (on `split`, the key naming `missing` or `over`; the amount comes from `split_preview`, never the error: Q-household-commands-5 → A, DEC-202 Q9), a split with no second person or with no member (`noSecondPerson`, `noMember`: D0 Q-10, F181), shares on a
household account, an income or a transfer, an unknown member, an external participant at 0, and a
settlement that is not between two members' personal accounts in one currency with amount > 0.
A split error about one part is keyed `split.parts.<i>`, `i` its index in the parts sent
(`externalZero`, `invalidPercent`, `invalidAmount`, `valueRequired`, `negative`,
`unknownParticipant`, `invalidName`, `invalidPart`, `unknownMember`; X-206, M1/DEC-6); every other split refusal stays on `split`;
`split_preview` checks a split the way the commit does: an error about one part is the same keyed `VALIDATION`, and a split not complete as a whole (missing/over, percent not 100, no second person, no member, the household keeping no part) answers `isValid: false` where the commit refuses it (F5, F15);
`VALIDATION` with `notAllowed` on the account field (`accountId`, `fromAccountId`, `toAccountId`) for an entry a user enters (`tx_create`, `tx_update`, FX, a recurring template) that names a "Por cobrar" account: it is app-owned, and only a split's receivable leg posts to it (F2, K1 remediation);
`CONFLICT` for any change of an entry with a hidden account except `tx_edit_details` and deleting a payment between members that has one account here (M7, DEC-712);
`CONFLICT` for a third member, a scope or owner change of an account with shared entries,
deleting an entry whose external share is reimbursed, a `tx_update` that removes or changes
a reimbursed share, and a `tx_update` that moves a shared entry to the other member's account
when a friend's share is already reimbursed (otherwise allowed: Rust recomputes the payer and
re-homes the receivable, DEC-210). *(approved, DEC-219: names approved under
M1/DEC-6 from C0's brief.)*

| Area | Command | Input | Output |
|---|---|---|---|
| **App** | `app_health` | – | `HealthDto` (status, version, schema version, DB path) |
| | `app_bootstrap` | – | `BootstrapDto` (household, members, me, settings, schema version) |
| | `household_create` | `{ input: HouseholdInput { name, myName, baseCurrency, locale? } }` | `HouseholdDto` |
| **Members** (M3) | `member_add` | `{ input: MemberInput { displayName, color: member_a\|member_b } }` (only while one member; a third is `CONFLICT`) | `MemberDto` |
| | `member_update` | `{ input: MemberUpdateInput { id, displayName?, color? } }` | `MemberDto` |
| **Settings** | `settings_get` / `settings_update` | – / `SettingsUpdateInput { budgetMode? }` | `SettingsDto` |
| **Money** | `money_parse` | `MoneyInput` | `MoneyDto` |
| | `currency_list` / `currency_upsert` *(not built; after v1, Design/DEC-1013: the currencies are the built-in ones)* | `CurrencyInput` | `CurrencyDto[]` |
| | `fx_rate_list` / `fx_rate_upsert` / `fx_rate_delete` | `{ base?, quote?, from?, to? }` / `{ base, quote, date, rate }` (es-CL text) / `{ id }` | `FxRateDto[]` / `FxRateDto` / `()` |
| | `fx_rate_import_csv` | `{ path, base, quote, overwrite }` (`fecha;valor`, all-or-nothing) | `{ added, replaced, unchanged }` |
| **Accounts** | `account_list` | `{ query: { view, includeArchived? } }` | `AccountSummaryDto[]` (with balance) |
| | `account_get` | `{ id }` | `AccountDetailDto` |
| | `account_create` / `account_update` | `AccountInput`; while the account has an open review, its currency and its kind are refused with `underReview` *(N-546, N-547)* | `AccountDto` |
| | `account_archive` / `account_unarchive` | `{ id }` (this account only; a linked USD section keeps its own state) | `AccountDto` |
| **Categories** | `category_tree` | `{ kind? }` | `CategoryNodeDto[]` |
| | `category_create` | `CategoryInput { kind, parentId?, name, icon? }` | `CategoryDto` |
| | `category_update` / `category_move` / `category_archive` | `{ id, name?, icon? }` / `{ id, parentId?, index }` / `{ id, archived }` | `CategoryDto` |
| | `category_delete` | `{ id, mergeIntoId? }` (required when the category is in use, also by what the undo of an import may give back) | `()` |
| **Transactions** | `tx_list` | `TxQuery { view, accountId?, categoryId?, memberId? (M3), from?, to?, cursor?, limit? }` | `Page<TxRowDto>` |
| | `tx_get` | `{ id }` | `TxDetailDto` |
| | `tx_create` | `NewTxInput`, one of `expense`, `income`, `transfer`, `installment_purchase`, `fx_exchange` and `refund`; `split` and `attributedMemberId` are fields, not types | `TxDetailDto` |
| | `tx_update` | `{ id, input: NewTxInput }` (the whole transaction, not a patch: a split or an attribution left out is removed. Only `recurringLink` differs: left out, the link stays, and `{ ruleId: null }` clears it; an entry that becomes a refund always loses it) | `TxDetailDto` |
| | `tx_edit_details` | `{ id, date, description, memo, categoryId }`: all that can change of a shared expense whose account, or only its friends' part, is hidden on this Mac (M7, REQ-705, DEC-722); for an entry whose accounts are all here it is `VALIDATION` | `TxDetailDto` |
| | `tx_delete` / `tx_restore` | `{ id }` | `()` |
| | `tx_set_status` *(not built; comes with reconciliation, not scheduled)* | `{ ids, status }` | `()` |
| | `split_preview` (M3) | `{ input: SplitPreviewInput { accountId, amount, split: SplitInput } }` | `SplitPreviewDto { total, parts[{ memberId \| participantId \| newParticipantName, amount, percent }], remainder, remainderKind, isValid }` |
| | `participant_list` / `participant_rename` (M3) | – / `{ input: { id, name } }` | `ParticipantDto[] { id, name, inUse }` / `ParticipantDto` |
| | `card_summary` | `{ query: { accountId, asOf? } }` | `CardSummaryDto` (limit, used, available, closed and open cycle, linked section) |
| | `installment_plan_preview` | `{ input: { accountId, price, installments, installmentAmount, firstDueMonth?, date? } }` (`date` is required without `firstDueMonth`) | `InstallmentPreviewDto` (schedule, total, interest, default interest category) |
| **Recurring** | `recurring_list` / `recurring_upsert` / `recurring_delete` | – / `RecurringRuleInput` / `{ id }` | `RecurringRuleDto[]` / `RecurringRuleDto` / `()` |
| | `recurring_post` / `recurring_skip` / `recurring_link` | `{ ruleId, occurrenceDate, amount, date? }` / `{ ruleId, occurrenceDate }` / `{ …, entryId }` | `TxDetailDto` / `RecurringRuleDto` / `TxDetailDto` |
| | `recurring_candidates` | `{ ruleId, occurrenceDate }` | `TxRowDto[]` (unlinked entries in the window) |
| | `recurring_detect` / `recurring_dismiss` | `{ from?, to? }` / `{ key }` | `RecurringSuggestionDto[]` / `()` |
| | `recurring_since_last_run` | – | `OccurrenceDto[]` |
| **Budgets** | `budget_matrix` | `{ year, view }` | `BudgetMatrixDto` (rows × months × planned/actual/diff plus a year total, roll-up subtotals, summary rows income/expense/saved/free cash flow) |
| | `budget_set` | `{ period, categoryId, scope, amount }` (empty/zero deletes, also on an archived category; a positive amount needs a live, unarchived one) | `BudgetCellDto \| null` |
| | `budget_copy_month` | `{ from, to, overwrite?, view? }` (fills empty slots only, never overwrites: `overwrite: true` is `VALIDATION`; `view: "personal"` copies only my personal lines and `"household"` only household lines, `"combined"` is `VALIDATION` on `view` (`notAllowed`), omitted copies both, DEC-202 Q7, DEC-219; archived or deleted categories skipped) | lines written (`number`) |
| **Reports** | `report_month_calendar` | `{ month, view }` | `CalendarDto` (days × categories) |
| | `report_cash_flow` | `{ from, to, view }` (months; monthly only in M2) | `CashFlowDto` |
| | `report_net_worth` | `{ from, to, view }` | `NetWorthDto` (month-end points) |
| | `report_spending` | `{ from, to, view, memberId? (M3) }` (months; by category; by payee is after v1, Design/DEC-1013) | `BreakdownDto` |
| | `report_upcoming` | `{ days, view (M3, default combined) }` | `UpcomingDto` (bills, installments, card due dates, expected income) |
| | `settle_up_summary` (M3) | – | `SettleUpDto { balances[{ currency, debtorMemberId, creditorMemberId, amount }], entries[{ entryId, date, description, currency, kind: shared\|settlement, payerMemberId, amount }], receivables[{ ownerMemberId, participantId, participantName, currency, amount, shares[{ shareId, entryId, date, description, amount }] }] }` (per currency, never converted) |
| **Settle-up** (M3) | `settlement_create` | `{ input: { fromAccountId, toAccountId, amount, date, description? } }` (two members' personal accounts, one currency, amount > 0; overpay flips the balance) | `TxDetailDto` |
| | `reimbursement_create` | `{ input: { participantId, shareIds[], toAccountId, date, description? } }` (whole shares of one participant and one currency; `toAccountId` is one of the "Por cobrar" owner's personal accounts in that currency, else `VALIDATION`, *approved, DEC-219*) | `TxDetailDto` |
| **Import** (M5) | `import_detect` / `import_preview` | the file's path (from the shell dialog); preview also takes a mapping, which may still lack its date, its date's format, description or amount: then it returns the raw lines only. Each row says whether it will arrive omitted (`isSkipped`). `import_detect` never suggests the amount (DEC-541) | sheets, encoding, separator, header row, suggested mapping, text preview, matching profiles with the account last used, the batch already under review for this same file |
| | `import_detect` / `import_preview` / `import_stage` of a PDF | also `password`, for a locked one. There is no mapping: one sent is refused (`mapping: notAllowed`). Staged with `profile: { "type": "built_in" }`, which keeps the layout's format, or with a saved one, and only into an account in CLP (`CURRENCY_MISMATCH` on `accountId`) | `mapping` null, no sheets or lines, the first 20 movements, and `checks`: each sum of the file beside the one read; null when the file has none, empty for any other kind of file. Its own reasons are among those of `IMPORT_PARSE`, above |
| | `import_profile_list` / `import_profile_save` / `import_profile_delete` | – / name, scope and, for a new format or changed columns, the mapping and the path of a file in it, whose titles recognise the next one. Refused on its field: no name, no mapping or path for a new format, or no sheet, encoding or delimiter for a kind of file that needs it (`required`); a name over its length (`tooLong`); a name that is taken, even by a format this version can't read back, or a column used twice (`duplicate`); a mapping for another kind of file (`notAllowed`); a sheet or a column the file does not have (`notFound`); a titles line without titles, or no titles for a file that has them (`mapping.headerRow: invalid`); a column of dates or amounts with nothing that can be read (`invalid`); and a path without a mapping (`mapping: required`). A file that can't be read is `IMPORT_PARSE`, and a format that isn't there, or that this version can't read back, `NOT_FOUND` / id | saved formats, their scope and the account last used with each |
| | `import_stage` | path, account, and a saved profile (its id and, to update it, the changed mapping) or the new one to save with the review (mapping, name, scope); when a file is read again, the review it replaces (`replacesBatchId`). Refused on its field, with nothing written: `accountId` (unknown, archived, or "Por cobrar"), `profile`, `name`, `mapping.*`, `file`, and `replacesBatchId` for a review of another file | the batch, under review |
| | `import_list` / `import_get` | – / batch | `ImportBatchDto`: status, counts per filter, `suggestedCount`, whether the user has made choices (`hasChoices`), Commit counts (transactions, opening balances), whether it can be committed (`canCommit`), `closing` (date, both balances, whether they agree; null without one), `checks` (a PDF's own sums beside those read, as in the preview; null too when they can't be read back; empty in `import_list`), `totalsExcludePayments` (a card's totals leave its payments out; only of an open review), `warnings` (`workbook_months`, `before_opening_balance`, `account_archived`, `opening_balance_changes`, each with its rows, accounts, months or date), whether this Mac can undo it |
| | `import_account_set` | batch, account; one in another currency is `CURRENCY_MISMATCH` on `accountId` (N-544) | the batch, prepared again from its stored rows, without the user's choices |
| | `import_rows` | batch, filter `unresolved`\|`duplicates`\|`transfers`\|`errors`\|`all`, page | rows with category source and rule id, `pendingReason` (what an unresolved one lacks), candidates with score, whether another row of the review (`takenByDate`), a row of another open review (`isUsedByAnotherReview`) or an earlier import (`isUsedByEarlierImport`) already uses them, and why one can't be converted (`notConvertibleReason`), `transfer` (`own_accounts` or `between_people`: its amount has no sign), `firstDueMonth`, `restCount` (how many installments `installment_rest` creates), `purchaseTotal` (what the purchase it would create adds up to), for an omitted one whether it can come back (`canRestore`) and whether it is no movement (`isNotMovement`), issues (code, field, the failed cell); never the raw row |
| | `import_rows_update` / `import_rows_share` | row ids, or a whole filter with exceptions; the change / a `SplitInput` or null. A row takes the whole change or stays as it was: one row alone says why it can't, and of several, those that can't are left and counted. `isUsual` on a share says whether the account's next imported purchases arrive with that split (`true`, equal parts or percentages between people already recorded; anything else is refused on `isUsual`), don't (`false`), or stay as they were (omitted). It is saved with the rows, not at Commit, and a discard keeps it. The batch answers with `hasUsualSplit`, the account's setting now, and `arrivedSplit`, the one an open review arrived with *(DEC-550)*. An id that is not of a row of the review is `NOT_FOUND`, and nothing changes. `choice` has to be one of the row's `options`. When a save changes the date, amount or cuota of a row, the row starts again as if the file had said that all along: it is prepared again, and any earlier choice of what to do with it is dropped, one sent in the same save included (DEC-511). How the row was shared is dropped too, but a split the user removed stays removed; everything else the user entered stays while it still fits, and the user is told what was lost (DEC-512). When a correction changes the amount or the number of cuotas, the user is asked to check a cash price they had typed (DEC-513). | the batch, how many rows `changed` and were `skipped`, and `askedAgain`: each corrected row that still lacks something, did not end as the user had marked, lost something or has a cash price to check (`checkCashPrice`), as it is now and with what was `dropped` (`choice`, `split`, `account`, `category`, `cash_price`, `interest_category`, `first_due_month`) |
| | `import_unknown_categories` / `import_category_resolve` | batch / batch, name, an existing category or account, and the side it applies to (`charges`, `credits`, `both`); rows whose category the user chose keep it, and the format remembers the name at Commit. An income category takes only the credits | names in the file that match nothing, with their charges, credits and suggested kind |
| | `import_commit` | batch | `committed`, or `needs_review` with the rows whose recorded data changed or that now match a transaction recorded since that the user was not shown (maybe none); the ledger is then untouched. A workbook also moves its accounts' opening balances, as its page showed; while a label with rows has no target it is `VALIDATION`, and its page is open again |
| | `import_discard` | batch; deletes the review and keeps its format, with nothing of its texts left in the database file (DEC-549) | – |
| | `import_undo_preview` / `import_undo` | batch / batch and the preview's token | counts (deleted, edited since, already there and going back to how they were, opening balances), `unpaidRecurring` (count and names), `laterMerges` (count and file of each later import), blockers with entry id and reason, settlement warning, a token / `undone`, or `preview_changed` with the new preview and nothing written. `CONFLICT` while there are blockers; `NOT_FOUND` for an import that isn't recorded, was undone or was made on another Mac |
| | `import_workbook_headings` / `import_workbook_stage` / `import_workbook_get` / `import_workbook_update` | path, year and the answers so far / path, year, default account, an answer for each heading, the list's fingerprint and, read again, the review it replaces / batch / changes: labels, months, default account, whether the review is opened | the year's headings, with what is proposed for each, the names without amounts and the file's fingerprint; it keeps nothing (DEC-576) / the workbook's page, the same for the other three: labels, each with its part of the sheet (`part`: `income`, `expense`, `savings`, or `null` when it depends on the row) and its type (`null` until the user says it, DEC-581), months, each account's opening balance before and after, how many labels are missing and how many rows of sums were left out |
| | `import_progress` / `import_cancel` | – | step, done, total, `cancellable` / whether it was cancelled. Both answer while an import holds the app |
| **Rules** (M5) | `rule_list` / `rule_save` / `rule_move` / `rule_delete` | – / rule and, from a review, its batch / id and place / id | rules in order, a new one first; saving from a review also says how many of its rows changed |
| | `rule_propose` | a review row or a transaction | the texts, category and scope a new rule would start with, and whether a rule already covers it |
| | `rule_apply_preview` / `rule_apply` | rule / rule, the entry ids listed and the preview's token | what would change, how many are left out as reconciled or in installments, a token / `applied` with how many `changed` and were `skipped`, or `rule_changed` with nothing written when the rules changed since the preview (X-505) |
| | `import_mapping_list` / `import_mapping_update` / `import_mapping_delete` | – / id and target / id | remembered categories, each with the side it is for and, for a workbook's, its part of the sheet |
| | `suggestion_ignore` / `suggestion_ignored_list` / `suggestion_restore` | text and category / – / id | ignored suggestions |
| **AI** (M6, not built) | `ai_status` | – | `{ enabled, provider, model, reachable }` |
| | `ai_configure` | `{ provider: "ollama"\|"openai_compatible"\|"anthropic", baseUrl?, model }` (+ key via `secret_set`) | `AiStatusDto` |
| **Secrets** (M6, not built) | `secret_set` / `secret_clear` | `{ name, value }` | `()` — shell stores in Keychain; value never returned |
| **Pairing** (M8, [below](#pairing-m8)) | `sync_status` | – | `SyncStatusDto { pairedMac: { computerName } \| null, state, problem, tooLarge, lastSyncAt }` |
| | `sync_pair_changes` | – | `AccountChangeDto[] { id, name, stays, canChange }`: the partner's accounts that show less here once paired. `NOT_FOUND` without a household |
| | `sync_pair_start` | – | `PairingDto`: this Mac shows a code. `CONFLICT` with a Mac paired or no partner; `NOT_FOUND` without a household |
| | `sync_join_start` | – | `PairingDto`: this Mac looks for one that shows a code. `CONFLICT` with a Mac paired |
| | `sync_join_code` | `{ input: { macId, code } }` | `PairingDto`. `VALIDATION` on `code` (`invalid`) or `macId` (`notFound`), which costs no try; `CONFLICT` at another step |
| | `sync_join_confirm` | – | `PairingDto`. `CONFLICT` at another step |
| | `sync_pairing` / `sync_pair_cancel` | – | `PairingDto \| null` |
| | `sync_unpair` | – | `SyncStatusDto`. `INTERNAL` when it can't be saved: still paired |
| **Sync** (M7 and M8, not built) | `sync_now` / `sync_conflicts` / `sync_conflict_resolve` | … | … |
| **Data** | `backup_create` | `{ input: { folder, passphrase } }` (folder from `dialog_open_folder`) | `BackupDto { fileName, schemaVersion, appVersion }` — `VALIDATION` (passphrase < 8 chars, DEC-907; no folder) |
| | `backup_restore` | `{ input: { path, passphrase } }` (file from `dialog_open_file`) | `RestoreDto { backupSchemaVersion, schemaVersion, preRestoreFileName }` — `BACKUP_PASSPHRASE` / `BACKUP_TOO_NEW` / `BACKUP_INVALID` (DEC-903 Q7; format: ADR-0017 "backup file format v1") |
| | `backup_status` | — | `BackupStatusDto { lastBackup "YYYY-MM-DD"?, reminderDue }` — `reminderDue` from day 31 after the last backup, or after this Mac's first change when none is recorded (REQ-910). The day is device-local and never synced; each backup file carries its own, so a restore brings it back |
| | `tx_export_csv` | `{ input: { query: TxQuery, path } }` (path from `dialog_save_file`; no `cursor` or `limit`) | `TxExportCsvDto { rows }` ([CSV export](#csv-export-m9)) |
| **Shell-only** | `dialog_open_file` / `dialog_open_folder` / `dialog_save_file` | filters | `string \| null` |

### Rules (M5)

Built by L1. How a category is suggested is in [docs/06](06-statement-ingestion.md).

- **`rule_save`** puts a new rule first and leaves an edited one in its place. Refusals name the field (`conditions`,
  `conditions.0.from`, `actions.0.categoryId`…). Limits: 20 conditions, 50 values in an "es una de" and one of those per
  field, 500 characters a text, 2,000 a note, 80 a name. A `matches` expression is at most 200 characters and is refused
  when it is invalid or too large once compiled.
- **Suspended:** a rule that names an archived category or account has `isSuspended` and isn't applied. It can still be
  turned on or off when nothing else about it changes; any other edit must replace what is archived.
- **`reviewId`** is for a new rule and an open review (`VALIDATION` when editing, `NOT_FOUND` for any other batch). The
  rule is used at once on that review, in the same transaction: the category on rows that have none or a suggested one, the
  note and the status where neither a rule nor the user set them. Rows to skip, merged ones and those already recorded take
  nothing; a transfer takes the note and the status only. A row counts once in `reviewRowsChanged`.
- **`rule_propose`** answers one text for each piece of the description without a number (DEC-537), each a "contiene" condition, so that together they still find that description: "COMPRA 1234 LIDER" gives "COMPRA" and "LIDER".
  A piece without a letter is left out and equal pieces count once. When no piece could tell the movement from others, or there are more than the 20 conditions a rule takes, it answers the whole description (an empty text when there is none). The scope is "Solo en este Mac" for a personal or private account, or while a row's isn't known. It writes nothing.
- **`rule_apply_preview`** lists only the values this rule decides and that would change, replacing what is there. Transfers,
  settlements, reimbursements, exchanges and opening balances are left out. Transactions with any part reconciled and purchases in
  installments that would have changed are counted, not listed.
- **The token** is opaque. It holds the rule tried, the change log's clock and which rules were being applied. For another rule it is
  refused (`VALIDATION` on `token`). On `rule_apply`, a listed
  transaction stamped after that clock is skipped, as is one the rule would no longer change; if any rule was added, edited, moved, deleted, suspended or
  brought back, or a backup from before the preview was restored, the answer is `rule_changed`. A rule that was deleted is `NOT_FOUND`. Everything is written in one transaction
  or nothing is. Sync (M7) must look at this again: an edit made on another device can arrive with an older stamp.
- **`import_mapping_update`** takes an expense category for a statement's name, or either kind when its side is `credits`.
  A workbook's name keeps the kind it has: income, expense, or a savings or investment account, which must be `shared_full`
  in a "Hogar" format. Archived targets are refused. Forgetting a name changes no transaction and no row under review.
- **A rule saved without a name** is named from its first condition, or from all its "contiene" ones when the first is "contiene" (DEC-538), with the texts of `reglas.md` in `RuleInput.language` (the app's, which only the device knows; omitted, the household's), cut at 80 characters
  (DEC-528). It is written once: the name does not follow a later change of language or of the account's name.
- **What a rule's category leaves alone** when applied to saved transactions (DEC-528): income never becomes a refund, nor a
  refund income, and a transaction that pays a recurring item keeps the item's category. A shared one does change category, and
  its split stays. The note and the status still apply to all of them. The preview's `categoryKeptCount` says how many keep
  their category for this (DEC-544). Reconciled ones and purchases in installments are never in it: they have their own counts,
  of those the rule would otherwise change.
  A payment whose item was deleted after the preview is skipped.
- **An expression** ("coincide con") keeps the spaces it starts or ends with; every other text is trimmed.
- **Using a new rule on a review** leaves the category of a row that pays a recurring item (N-531): it takes the note and status.
- **`suggestion_ignore`** takes the file's text, not the user's edit of it. One with no word to compare is refused (`VALIDATION`, `description`). That category is not suggested again for the same
  text, whatever its numbers, and no second guess takes its place. It is also taken off the open review rows that had it as a
  suggestion, in the same transaction; a category from the file, a rule or the user stays.

### CSV export (M9)

`tx_export_csv` writes every transaction the list shows for its lens and filters, for a spreadsheet in es-CL (M9/DEC-902 Q5, DEC-911). It is not a backup: no command restores from it.

- **File:** UTF-8 with a BOM, columns separated by `;`, lines ended by CRLF. The words are always in Spanish, whatever the app's language.
- **Columns, in order:** `Fecha`, `Tipo`, `Descripción`, `Cuenta`, `Categoría`, `Otra cuenta`, `Monto`, `Moneda`, `Mi parte`, `Estado`, `Cuotas`, `Compartido`, `Pagó`, `Atribuido a`, `Monto en otra cuenta`, `Moneda en otra cuenta`.
- **Values:** dates are `YYYY-MM-DD`. Amounts have a decimal comma and no symbol, and `Monto` is the full amount in every lens. A category is its whole path, joined with ` › `.
- **Formulas:** in a text a person wrote, `=`, `+`, `-`, `@`, a tab or a carriage return gets a `'` before it wherever a reader could start a cell there: at the start, or after a comma, a `;`, a tab or a line break, past any quotes and spaces (M9/DEC-923).
- **Quotes:** a field with `;`, a quote or a line break is quoted, and so is a text with a comma (M9/DEC-918).

### Pairing (M8)

- **Progress by asking again.** A command only starts something. The screen asks `sync_pairing` twice a second while its dialog is open; there is no event, and the code never travels in one. Starting a window ends the one before.
- **`PairingDto`, by `step`.** The Mac that shows the code: `preparing`, `showingCode { code, secondsLeft, triesLeft, hasFailedTry, computerName, network }`, `codeGone { why }`, `waitingForOther`. The one that types it: `preparing`, `searching { macs, network, isChecking, lastTry }`, `confirm { computerName }`, `confirming`. Both: `paired { computerName }`, `ended { why }`.
- **Cancelling** while a code is being tried ends that try only, and it stays counted. At any other step it ends the window. Once the other Mac has accepted it is too late: the window says `paired`.
- **How it ends is a state, not an error:** `ended.why`. Nothing was paired. After `noAnswer` the other Mac may list this one, which can't be known from here. If the save can't be undone, as with a full disk, the reason stays the same and this Mac lists the other with `keyMissing`: it has no key left to connect with.
- **`state`:** `upToDate` (connected, and neither Mac has anything left to send), `syncing`, `unreachable` (not connected), `needsYou` (there is a `problem`; `readingKey` goes with `unreachable`), or `null` when no Mac is paired and nothing is wrong. With no sync engine, as in both shells today, a paired Mac is always `unreachable` or `needsYou`.
- **`lastSyncAt`:** when the two were last brought up to date, in UTC; it doesn't move while nothing changes. It stays on this Mac, outlives the app and goes with a new pairing.
- **`problem`:** one at a time, the first of this list. It holds until what failed works, also while the two are apart, or until something else fails on a later connection; closing the app forgets those of the connection.

| `problem` | What happened |
|---|---|
| `pairAgain` | A backup was restored or the database is another Mac's, and no Mac is listed then; or this database went back to an earlier copy, and the Mac is still listed |
| `unpairedByOther` | The other Mac unpaired this one |
| `updateThisMac`, `updateOtherMac` | The two versions don't understand each other |
| `otherHousehold` | The other Mac's ledger is another household's |
| `otherMustPairAgain` | The other Mac's database went back to an earlier copy |
| `clocksApart` | The other Mac's changes are dated over a day ahead |
| `tooLarge` | Something doesn't fit in a batch. When it is a transaction of this Mac, `tooLarge { description, date }` says which, with its category's name if it has no description |
| `unreadable` | What the other Mac sent can't be read or breaks the rules, or its answers don't move |
| `thisMacsData` | This Mac couldn't read or save its own data, or can't merge the two Macs' changes yet ([05](05-sync.md)). It doesn't mean that anything is damaged |
| `stoppedThere` | The other Mac stopped, and only it knows why |
| `keyRefused` | The key store didn't give the key |
| `keyMissing` | No key, or an entry that isn't one; or the other Mac's saved key can't be read |
| `readingKey` | The key store hasn't answered yet |

- **Trying again:** after a problem of one direction the other goes on. A connection that isn't up to date for 15 minutes is closed, whatever the cause, and the next one tries again. The other Mac learns only what its person has to act on ([05](05-sync.md)).
- `commands::dispatch` runs `sync_pair_changes` only. The rest outlive a call, so they go through `SyncService::dispatch`, which runs every other command too.
- **Devserver:** it pairs over loopback only, with its key in memory, so after a restart it says `keyMissing`. `MRK_COMPUTER_NAME` and `MRK_SYNC_PORT` tell two of them apart and let them meet.

### Events (Rust → React)

Only `import:progress` is emitted today; the others are planned with sync (M7, M8).

| Event | Payload | Typical UI reaction |
|---|---|---|
| `ledger:changed` | `{ entities: string[], accountIds: string[] }` | invalidate affected queries |
| `import:progress` (M5, desktop only) | the step, numbers and `cancellable` of `import_progress`, nothing from the file | progress bar; the page also asks `import_progress` |
| `sync:status` | `SyncStatusDto` | status pill |
| `sync:conflict` | `{ count }` | badge |

## Example

```rust
// apps/desktop/src-tauri/src/lib.rs
#[tauri::command]
fn tx_create(core: State<'_, Core>, input: NewTxInput) -> Result<TxDetailDto, ApiError> {
    with_core_mut(&core, |app| app.tx_create(input))
}
```

```ts
// packages/api-client/src/index.ts, inside createApi
create: (input: NewTxInput) => invoke<TxDetailDto>("tx_create", { input }),
```

## Frontend conventions
- `features/<area>/` holds pages, components, hooks; components receive DTOs and callbacks only.
- Components are defined in [MASTER.md §7](../design-system/mr-krabs/MASTER.md#7-components). In short: TanStack Table + Virtual for long lists, `Dialog` for forms, a toggle group for the Mío / Hogar / Todo switcher, and shadcn `Chart` (Recharts) fed with pre-computed series.
- Routing with TanStack Router (hash history, so Tauri and Vite serve the same `index.html`); route components in `src/routes/`.
- Form state with `react-hook-form` + `zod`. Zod checks **shape only** (required, non-empty, enum values); amounts are validated in Rust (`ApiError.fields`), optionally pre-checked via `money_parse`.
- Toasts via shadcn `Sonner`. All UI strings come from `react-i18next` resources (`src/i18n/`), never inline.
