# 07 · Implementation Roadmap

Principle: **thin vertical slices**, each shippable and usable by the household. Sync comes only after the single-device ledger is trustworthy.

```mermaid
gantt
    dateFormat  YYYY-MM-DD
    axisFormat  %b
    section Foundation
    M0 Repo, Docker, CI, guardrails  :m0, 2026-12-01, 7d
    section Single device
    M1 Vertical slice (money+ledger+UI) :m1, after m0, 14d
    M2 Categories, budgets, plan vs real :m2, after m1, 14d
    M3 Household (members, scopes, shared, settle-up) :m3, after m2, 10d
    M4 Credit cards, cuotas, recurring, upcoming :m4, after m3, 14d
    M5 Import: CSV/XLSX + staging + dedup :m5, after m4, 14d
    M6 Optional AI extraction        :m6, after m5, 14d
    section Two devices
    M7 Sync core (HLC, change log, merge) :m7, after m4, 14d
    M8 Sync network (mDNS, pairing, Noise) :m8, after m7, 14d
    section Polish
    M9 Backups, export, security, packaging :m9, after m8, 10d
```
*(Dates are indicative; milestones are ordered by dependency, not deadlines.)*

## Status

As of 2026-12-30, on `dev`. Details and open follow-ups are under each milestone.

| Milestone | Status |
|---|---|
| M0 Foundation | ✅ Done |
| M1 Vertical slice | ✅ Done |
| M2 Categories, budgets, plan-vs-real | ✅ Done |
| M3 Household features | ✅ Done |
| M4 Credit cards and recurring | ✅ Done |
| M5 Import I | In progress: bank files are read, reviewed, recorded and undone by the commands, and the app does it in Importar and its review page; a bank month, a card's statement and the workbook's year are proved end to end over HTTP; the household's workbook is read, prepared and reviewed in the app, and the commands also record and undo it; the app's screens for that are not finished |
| Reconciliation | Not scheduled |
| M6 Optional AI extraction | Not started |
| M7 Sync core | In progress: the exchange between two databases is built, and no screen or network uses it yet; conflicts, what each person may see, equal names, imports and restoring a backup are to come |
| M8 Sync network | In progress: two Macs can be paired and unpaired by commands; the app's key store, the sync loop and the screens are to come |
| M9 Hardening and release | In progress: encrypted backup and restore with a reminder, CSV export, the `.dmg` build, the translations and most of the accessibility pass are merged; encryption at rest is to come |
| Design alignment | In progress: the docs, the design system and every page but Importar were brought into line and checked; the fixes from that check, Importar's own check and two checks by the owner are to come |

`main` received M2, M3, M4, M9's backup and M5's merged slices on 2026-12-24 (#57). No version has been tagged yet.

---

### M0 · Foundation ✅
- Cargo workspace with all crates, pnpm workspace, Tauri v2 app scaffold, Vite + React + TS + Tailwind + shadcn/ui.
- **Docker development environment**: `docker compose up` runs `back` (Rust core behind the dev-only HTTP shell `mrk-devserver`), `front` (Vite) and `db` (read-only SQLite browser on the shared data volume); `test` profile runs all unit tests ([08-development](08-development.md), [ADR-0007](adr/0007-devserver-http-shell.md)).
- `@mr-krabs/api-client` with Tauri IPC and HTTP transports behind one typed API.
- First real code with unit tests: `mrk-money` (exact CLP/USD/UF parsing, formatting, allocation), `mrk-domain` (balanced double entry, transfer ≠ expense), `mrk-sync` (HLC), `mrk-store` (embedded migrations, no triggers), core command catalogue, devserver endpoints, React components.
- CI (GitHub Actions, free for public repos): branch policy, `cargo fmt`/`clippy -D warnings`/`cargo test`, ESLint (no `@tauri-apps` in UI), `tsc`, Vitest, Vite build, Tauri check on macOS, Docker build, SQL-logic guard, gitleaks.
- Guardrails: clippy bans `f32`/`f64` and float arithmetic workspace-wide.
- Repo process: MIT license, `dev → main` branching with protected branches ([CONTRIBUTING](../CONTRIBUTING.md)); committed lockfiles, CI installs locked/frozen.
- UI [design system](../design-system/mr-krabs/MASTER.md) with semantic light/dark tokens; shared agent memory in `.memory/`.
- **Done when:** `docker compose up` shows the UI talking to the core; `pnpm tauri dev` opens the app on macOS; CI green.

### M1 · Vertical slice — "record an expense and see the balance" ✅
- **Delivered** (PRs #17–#34 into `dev`, then the end-to-end journey; design review 2026-11-22):
  - `mrk-sync` persisted HLC clock and a local device (UUIDv7) created at first open; device key and member nullable until pairing (migration 0003); `Store::record_change` writes `change_log` + `field_clock` (changed fields `{old,new}`) in the same SQL transaction as every replicated mutation ([ADR-0010](adr/0010-change-log-from-m1.md)); seeded rows are deterministic and never logged ([ADR-0008](adr/0008-deterministic-ids-for-seeded-rows.md)).
  - `mrk-domain`: `JournalEntry::validate` (balanced per currency, archived accounts, account currency, transfer has no category leg), expansion of expense/income/transfer/opening balance into postings, in-place leg edits by role, `account_balances`, civil-date validation. Opening balances balance against an FX-trading leg ([ADR-0011](adr/0011-opening-balance-fx-leg.md)).
  - `mrk-money`: every built-in currency's display string parses back; a currency marker must match the target currency.
  - Core: 15 M1 commands behind one `commands::dispatch` shared by Tauri and the devserver — `app_bootstrap`, `household_create`, `settings_get`, `account_list` (with balances computed in Rust) / `account_get` / `account_create` (with opening balance) / `account_update` / `account_archive`, `category_tree`, `tx_create` / `tx_get` / `tx_list` (keyset paging) / `tx_update` / `tx_delete` / `tx_restore`. DTOs derive `specta::Type`; `packages/api-client/src/bindings.ts` is generated and checked for staleness. One synchronous `App` behind the shells' `Mutex`, one SQL transaction per command.
  - UI: app shell with accounts sidebar (grouped by kind, balances), onboarding (household, base currency CLP), account create/edit, transactions table (TanStack Table + Virtual, filters, keyset paging), add/edit expense/income/transfer dialog with the category picker, delete with an 8 s undo toast, per-device ES/EN toggle (REQ-14, brought forward from M9), server field errors mapped to `errors.field.*` copy.
  - Tooling: compose `test-back` applies migrations in order like CI; the schema guardrail fails when `foreign_key_check` itself errors.
  - **Done-when proved:** `apps/devserver/src/journey.rs` (`jrn1_m1_done_when_over_http_on_a_file_db`) runs the whole journey over HTTP on a file-backed database — household in CLP, checking with 1.000.000, expenses 45.990 and 12.500, transfer 100.000 to savings → checking $841.510, savings $100.000, the transfer unsigned with no category, a change-log row for every mutation from the local device with increasing HLC, the same balances after reopening the file.
- **Follow-ups moved to M2:**
  - Process (X-10): the stage-ledger checker can't express "confirmed, routed to another PR"; a `routed: X-n` closure goes to the skills repo, not this one.
  - Account query key (X-11): later UI keeps the single `["accounts"]` namespace and invalidates it after every transaction write.
  - Transaction dialog (#33): F18, a stale form-level message after a server error is resolved; F19, a fail-then-recover path re-sends the transaction's stored category (an archived one is refused with a visible field error).
  - Transactions table and dialog minors (#31): refetch every loaded page after a write (F8); a missing account yields an empty currency (F22); an unknown `accountId` in the URL (F33); a row hint for assistive tech (F35); Cancel during a write (F42); dotted field paths map to the form root (F48); test gaps (F20, F21, F36); and F37–F39, F51, F52 (listed in #31).
- **Progress (before the slices):** libraries adopted ahead of the slice: `thiserror`, `proptest`, `insta`, `tracing-appender` file logs, `uuid` v7 + `jiff` declared; TanStack Router/Table/Virtual, `react-i18next`, `react-hook-form` + `zod`, shadcn Sonner/Command/Dialog/Chart.
- `mrk-money`: `Money`, `CurrencyCode`, parse/format es-CL, `allocate`; property tests. ✅
- `mrk-domain`: `JournalEntry::validate` (balanced per currency), `account_balances`. ✅
- `mrk-store`: migration runner, `0001_init.sql`, account + entry + posting repositories; WAL. ✅ (writer actor + read pool arrive with M7, see [02](02-architecture.md))
- `mr-krabs-core`: `App` façade, whose methods are the commands; every mutation writes `change_log` + `field_clock` in the same transaction, stamped by the local device's HLC ([ADR-0010](adr/0010-change-log-from-m1.md)). ✅
- Tauri: `app_bootstrap`, `household_create`, `account_*`, `tx_create/list/update/delete`, `money_parse`; specta bindings. ✅
- UI: onboarding (household, base currency CLP), accounts sidebar with balances, transactions table, add/edit expense/income/transfer dialog. ✅
- **Done when:** create a checking account, add expenses & a transfer to savings, balances correct; transfer not counted as expense; 100% of money logic covered by Rust tests. ✅ (every money path is in Rust with unit, property or acceptance tests; no coverage tool measures the percentage yet)
- **Slices** (one PR each into `dev`; design review 2026-11-22):
  - Wave 1, in parallel: `fix/compose-schema-step` (compose test profile applies migrations in order, like CI) · `feat/sync-stamps` (HLC clock, local device, change-log writer, device-key migration) · `feat/ledger-domain` (`JournalEntry::validate`, transaction expansion, in-place leg edits, `account_balances`) · `feat/api-contract` (specta bindings, all M1 DTOs and commands as `NOT_IMPLEMENTED` stubs).
  - Wave 2: `feat/household-accounts` (after sync-stamps, ledger-domain, api-contract) · `feat/ui-onboarding-accounts` and `feat/ui-transactions` (after api-contract).
  - Wave 3: `feat/transactions` (after household-accounts) · `feat/m1-journey` (end-to-end check through the devserver, docs status; last). All merged.

### M2 · Categories, budgets, plan-vs-real (replaces the spreadsheet) ✅
- Seed category tree (see [01](01-requirements.md#default-category-tree-seed-es-cl)) as ordinary, editable rows; savings/investments seeded as accounts.
- Category management: create, rename, move (any depth), archive, delete-with-merge; roll-up through the tree in reports and budgets (FR-BU-01, FR-BU-07, FR-BU-08).
- `budget_set`, `budget_copy_month`, `budget_matrix` (annual plan vs real, group subtotals, monthly cash flow, total expenses).
- `report_month_calendar` (day grid), `report_cash_flow`, `report_spending`.
- UI: Budget matrix page, Month calendar page, Dashboard (cash flow, spending by group).
- **Done when:** the household can run a month entirely in Mr Krabs instead of the spreadsheet. ✅ (every M2 command and page is on `dev`, and the month is proved end to end over HTTP by the journey below). No M2 command recorded a refund, so the journey writes that one entry into the file; `tx_create` records one since M5 F1 (DEC-501).
- **Delivered** (PRs #37–#50 into `dev`, except #44, which is not M2; design review 2026-11-23, DEC-29–DEC-31):
  - Contract (#37): every M2 DTO and command in the specta bindings; `TxQuery.categoryId`; percentages as `PercentDto { bp, display }` and chart coordinates as signed `plot` money values, all from Rust (X-17). ✅
  - `mrk-domain` reports (#40): one category tree for every report (orphans and cycles placed as roots, X-16), additive roll-up, actual = net of category legs, saved = net transfers into savings/investment accounts, free cash flow, base currency only with other currencies counted in `excluded` (DEC-29); `budget_matrix`, `month_calendar`, `cash_flow`, `spending` (largest-remainder shares summing to 10000 bp); property tests. ✅
  - Categories (#38, #43): `category_create` / `update` / `move` (any depth, root index per kind, X-20) / `archive` (cascades at read time, X-19) / `delete` with merge, each with its change-log row. ✅
  - Budgets (#41): `budget_set` (one live line per slot, zero deletes) and `budget_copy_month` (fills empty slots only). ✅
  - Report commands (#42): `budget_matrix`, `report_month_calendar`, `report_cash_flow`, `report_spending`, and `tx_list` drill-down by category with descendants. ✅
  - UI: M2 design-system pages and chart palette (#39); report kit — period stepper, treegrid keyboard, virtual rows, `ReportGrid`, drill-down (#46); grid pages scroll in their own bounded region (#47, DEC-48); Presupuesto with in-cell budgets and copy month (#45); Calendario and Resumen, with M1's transaction follow-ups (#48); Categorías — tree by kind with create, rename, move, archive and delete-with-merge, merges into an archived-in-effect target refused (X-29), and M1's S6 smells N1–N4 (#50). ✅
  - **Journey (#49):** `apps/devserver/src/journey_m2.rs` (`jrn2_m2_month_over_http_on_a_file_db`) runs a month over HTTP on a file-backed database — household in CLP; rename Supermercado, create Mascota under Gastos variables, move Restaurantes under Ocio; November budgets (one on the Comida group) copied into December around a pre-filled slot (5 lines); salary 2.450.000, expenses on leaves and on the group, a 10.500 refund, 300.000 to savings, one USD expense → matrix Comida 450.000 planned / 210.000 actual / 240.000 left, expenses 960.990, saved 300.000, free cash flow 1.189.010, the USD expense counted in `excluded`; calendar day totals; savings rate 12,2 %; spending shares 72,8 / 21,9 / 3,3 / 2,0 % summing to 10000 bp; the group drill-down lists its descendants' entries; the same matrix after reopening the file. A refund has no command in M2, so the journey writes that one entry into the file.
- **Follow-ups (all closed):**
  - Categories (U1), closed by #56: merging an archived category keeps its subcategories archived (DEC-63), a wording fix (Q-13), and #50's minors F19, F21 and F34.
  - Transactions and calendar (U3), closed by #51 and #54: the drill-down filter line "Filtrado por … · Quitar filtro" with the budget page's focus rule made spec (#51; X-22, DEC-61, DEC-60); then quick-add keeping its input when a category-tree refetch fails (F32, DEC-64), with "Quitar filtro" replacing the history entry (DEC-65) and the focused page title showing no ring (DEC-66).
  - Queries and saves no longer pause while the Mac is offline (#55; X-32, DEC-69).
- **Closed in M5 F1:** a refund listed as "income +" under an expense category in `tx_list` / `tx_get` while every report netted it as a negative expense (X-30); it now lists as a refund (DEC-501).

### M3 · Household features ✅
- Members, scopes (personal/household), visibility settings, view switcher (Personal / Household / Combined).
- Shared expenses with splits, attribution to member, external participants + receivables, settle-up.
- **Done when:** a month of shared expenses yields a correct "who owes whom". ✅ (proved end to end over HTTP by the journey below)
- **Delivered** (PRs #75–#80, #83–#85, #90–#96, #100, #101, #108, #114, #117 and #118 into `dev`; design review 2026-12-21, DEC-200–DEC-204):
  - Contract (#75, #78): every M3 DTO and command in the specta bindings, registered as stubs first. Design system (#79, #80): lens switcher, member colours, settle-up page, ADR-0015 and ADR-0016. ✅
  - `mrk-domain` (#76): exact equal, percent and fixed splits, share rules, the running settle-up balance per currency. Reports (#77, #83): Personal, Household and Combined in every report and in Próximos. ✅
  - Household commands (#91): members, account owners, shared expenses, friends outside the household with their "Por cobrar", attribution to a member. Settle-up (#94): summary, settlements between members, friends' reimbursements. Recurring rules carry split weights (#100). ✅
  - UI: lens switcher, budget per lens and Ajustes "Hogar" (#84, #85); split editor, attribution and member filters (#90); Liquidar cuentas with its payment and reimbursement dialogs (#95); amounts never truncate and cut names show in a tooltip (#93, #96, #108); "Copiar mes anterior" in Mío and Hogar (#114); a shared expense with no description reads "Gasto compartido" (#118). ✅
  - **Journey (#101):** `apps/devserver/src/journey_m3.rs` (`jrn200_m3_household_month_over_http_on_a_file_db`) runs a two-member November over HTTP on a file-backed database — rent 50/50, a 60/40 bill the partner paid, a fixed split, two 3-way splits with a friend, one attributed and one unshared expense → the partner owes 275.502; spending is 784.828 in Todo, 772.828 in Hogar and 390.665 in Mío; the settlement brings the balance to 0 without changing any spending; the friend's reimbursement closes their share; the same numbers after reopening the file.
- **Follow-ups (open):**
  - Re-saving a percent rule unchanged after a member joins writes a 0 % share row; needs a design ruling (X-216).
  - For M7: the visibility label written on split rows is not ADR-0016's rule, so the sender must derive it (X-209).
  - Closed since: Transacciones fits the window at 1024 px (#157; X-217), a failed re-read keeps the app on screen (#159; X-207), and each page's title is its `h1` (#167; X-215).

### M4 · Credit cards & recurring ✅
- Card accounts (limit, cycle, due day, national/international sections), installment plans + schedule, budget mode.
- Recurring rules (bills with expected, approximate or ranged amounts, salaries with pay-day window, subscriptions), `report_upcoming`, recurring-pattern detection and the "since last run" list (FR-TX-09).
- FX rates (manual + CSV), USD/UF support, `fx_exchange` entries; net worth report.
- **Done when:** for a month, the household records card purchases (cuotas, national and international), sees each card's cycle, due date and limit, gets its bills and salaries listed as upcoming or "since last run" and posts them in one click, sees out-of-range bills flagged, enters USD/UF rates by hand or CSV, records an FX exchange, and every report (matrix, calendar, cash flow, spending, net worth) converts other currencies into CLP. ✅ (every M4 command and page is on `dev`, and the month is proved end to end over HTTP by the journey below).
- **Delivered** (PRs #58–#74 and #82 into `dev`, except #71, which is not M4; design review 2026-12-06, DEC-100–DEC-105):
  - Contract (#60): every M4 DTO and command in the specta bindings, registered as stubs first; none answers `NOT_IMPLEMENTED` now. Money (#59): exact `rust_decimal` rates, `convert` half to even, the `fecha;valor` parser. ✅
  - Cards (#63): card fields, cycles, billed/used/available, `card_summary`, installment purchases with interest legs and their preview. Recurring (#62): rules, occurrences, post/skip/link with candidates, since last run, detection, the FR-BU-06 flag. FX (#64): rates, CSV import, FX exchange. ✅
  - Reports: `report_upcoming` (#69), listing a card payment by what is left to pay (#74, DEC-126 item 1); budget mode per installment or at purchase in every month report (#70); conversion in every report and `report_net_worth` by kind (#73, DEC-125). ✅
  - UI and design system: MASTER §7.3, the M4 page specs, ADR-0013/0014 and the glossary (#58, #61); card fields, card page and the "En cuotas" / "Cambio de moneda" dialog types (#68); Recurrentes, the launch banner and Resumen "Próximos" (#65, focus fixes #66); Tasas de cambio, Patrimonio, Ajustes and the report currency notes (#67); the missing copy and rules (#72, DEC-127), wired into the UI with the report notes naming the UF (#82, X-106, X-110). ✅
  - **Card payments:** a payment pays the oldest unpaid statement first, only the excess lowers the next cycle (#87, X-111, DEC-132). Debt past its due date is one overdue row per card in Próximos, on the oldest unpaid due date; the next payment shows only its own part (#115, X-116, replacing DEC-133's amount). A card row in Próximos opens the card's page (#116). Every statement has its own due month, also in short months (#89, X-115). ✅
  - **Journey:** `apps/devserver/src/journey_m4.rs` (`jrn3_m4_month_over_http_on_a_file_db`) runs a month over HTTP on a file-backed database, today fixed at 2026-12-03 — household in CLP; checking, USD savings, a CLP Visa (statement 25, due 5) with a linked USD section, a UF mortgage, a personal account; USD rates from a `fecha;valor` file (3 added, then 3 unchanged) and by hand, UF rates by hand; 470.000 CLP exchanged for 500,00 USD; Pasajes in 3 cuotas at purchase and Refrigerador in 6 × 105.000 per installment (30.000 interest); rent posted, electricity linked to its 11-12 payment and flagged out of range (52.000 vs 30.000–45.000), streaming skipped, salary posted in its window; detection finds the monthly Internet bill → Próximos lists the overdue rent, November's unpaid 100.000 of the Visa as an overdue row due 11-05, the Visa's payment of 285.000 due 12-05 with the two cuotas it includes, its USD section's unpaid 20,00 USD, and the next occurrences; payments of 200.000 and 85.000 pay the oldest statement first and leave 185.000, then 100.000 (DEC-132); matrix expenses 25.990 / 325.990 / 807.990 / 181.514 for September–December with the per-installment parts (100.000 + 5.000) in December and the at-purchase 300.000 in October, calendar totals equal to the matrix, one USD purchase converted (33,33 USD → 31.514) and one before any rate excluded; card used 775.424 of 2.000.000 with the USD section converted; net worth −93.643.990 / −94.200.380 / −94.018.770 / −94.212.144 by kind, the personal view 200.000; the same matrix and net worth after reopening the file.
- **Follow-ups (open; M4 is done without them):**
  - Owner check #1: a real rate export, the Tauri file picker and Patrimonio in `pnpm tauri dev` (DEC-126 item 3).
  - Tracked minors: #60 the write-nothing helper should count the recurring and share tables; #62 F1 (since last run has no cap), F3 (detection's rule cover matches by name only), F6 (no reconciliation lock on `recurring_link`); #64 F32, F35, F39; #65 F42–F45, F47, F50, F54; #66 F55, F57, F61, F62, F70, F71; #67 F72, F73, F75, F76, F78, F80, F74-c, F74-e, F90, F69; #68 the scroll-in focus retry and the kept-row spacer test; #70 F18, F20–F23; #73 F4 (no cap on the net-worth and cash-flow month range), F13, F29, F30.
  - `report_upcoming` keeps each item in its own currency and counts other currencies in `excluded`, never `converted`: by design (Q-fx-reports-3).
  - Closed since: a last cuota in 9999-12, focus in the account editor and the hidden rule error (#98; X-108, X-109, X-113), two flaky tests (#97; X-114, X-117), and unarchiving an account and the page of an archived card's live section (#110; X-118, X-119).
  - M7 builds the merge rule for natural-key rows (`fx_rate`, `budget_line`): `docs/05-sync.md` rule 12 (X-104). Still to decide there: budget lines that meet through a category merge.

### M5 · Import I
- CSV/XLSX mapping profiles (with optional category column), staging tables, review UI, dedup with match scores, transfer matching, batch revert.
- Category resolution by name with the unknown-categories panel (FR-IM-07).
- **Household workbook import** (FR-IM-06): bring the spreadsheet's history in through staging, without its planned budgets (DEC-559) or savings transfers (DEC-565).
- Rules engine with one ordered list (stages stored, not shown; DEC-508) + "create rule" learning (FR-TX-10), local learned categorizer (FR-TX-12), learned-mappings screen (FR-IM-08). The Reglas page (rules, remembered categories, ignored suggestions; REQ-517) ✅
- Synthetic fixtures generator (statements and a synthetic workbook).
- The Importar page: choosing a CSV, Excel or PDF file, matching its columns beside a preview, a PDF's password and account, past and unfinished imports, saved formats and the undo dialog (REQ-515) ✅.
- The review page of a bank file: its rows, transfers and unknown categories, up to recording it (U2) ✅
- Refunds: worked out from the entry and shown as "Devolución", `+` in the normal text color, created and edited by hand (DEC-501; F1, closes X-30). ✅
- **Not in M5:** reconciliation (its own item below, DEC-503), payees and tags in rules (DEC-503), a file whose amounts have no sign and whose own column says "Cargo" or "Abono" (DEC-501 has two ways of giving amounts), AI (M6), sync (M7).
- **Done when:** a month is imported from a file, reviewed, committed and undone end to end through the devserver, with no movement counted twice and nothing written before the user confirms it.
- **Slices** (one PR each into `dev`; DEC-506): D0 page specs and docs · C0 commands, types and the one migration · G1 synthetic files · F1 refunds · P1 file reading and profiles · M1 duplicate, transfer and card-line matching · L1 rules and suggestions · K1 staging and review commands · K2 Commit and undo · W1 workbook commands · U1 Importar and column matching · U2 the review · U3 Reglas · U4 workbook screens · J1 journeys and time budgets.
- **Progress (2026-12-24):**
  - Merged: D0 (#102), C0 with migration `0005_import` (#104), G1 (#105), F1 with migration `0006_entry_recurring_date` (#107). ✅
  - P1, the reader, answers `import_detect`, `import_preview` and the three `import_profile_*` commands. ✅
  - M1 (#119), L1 (#120), U3 (#121), U1 (#130) and U2, the review page (#147, #151). ✅
  - K1, staging and the review, answers `import_stage`, `import_list`, `import_get`, `import_account_set`, `import_rows`, `import_rows_update`, `import_rows_share`, `import_unknown_categories`, `import_category_resolve` and `import_discard`.
  - P2, the reader of four PDF layouts (REQ-521), answers through the same commands as P1 and K1. The review keeps the file's sums (`checks`); the review page shows them.
  - K2, Commit and undo, answers `import_commit`, `import_undo_preview` and `import_undo`. Undoing opening balances comes with W1.
  - W1 in three PRs: the workbook's reader first, in `mrk-import`; it lists the headings and reads the rows only once each has the user's answer (DEC-576 to DEC-580). Then its commands: the headings, preparing the review and its page, and last recording and undoing it, which give each account's opening balance back what they move (DEC-509, DEC-510) ✅
  - U4 in two PRs: the workbook's dialog, its page and its review first. The review's button and the list's "Deshacer" already call W1's commands; what the app says of recording and undoing a workbook, and four small fixes of the review, come next.
  - J1, the journeys, in three PRs. The first: JRN-500, a bank month with its transfer in two files, and JRN-502, a card's statement with cuotas and payments, each recorded and undone over HTTP with sums worked out by hand (`apps/devserver/src/journey_m5.rs`); and a test of a bank file's times that counts only in a release build (`journey_m5_times.rs`, REQ-519). Then the desktop's commands off the window's thread. The last: JRN-501, the workbook's year recorded and undone, with two months of the budget worked out by hand (`journey_m5_workbook.rs`), and the workbook's times beside the bank file's.
  - No M5 command answers `NOT_IMPLEMENTED`.

### Reconciliation (after M5, not scheduled)
- FR-AC-06: mark a statement balance at a date as reconciled, flag differences, and lock its transactions until they are unlocked. Taken out of M5 by DEC-503; M5's review only compares the file's closing balance with the app's. An import with a reconciled transaction cannot be undone (DEC-502).

### M6 · Optional AI extraction
- The four PDF layouts of the household moved to M5 (REQ-521, DEC-548).
- `mrk-ai` behind a cargo feature, `ai`, which this milestone adds ([ADR-0006](adr/0006-ai-optional-extractor-only.md)): Ollama/OpenAI-compatible + Anthropic providers, JSON-schema validation, totals reconciliation, consent dialog, Keychain-stored keys.

### M7 · Sync core (no network yet)
- HLC, version vectors, change batching, merge rules, visibility filtering, conflicts table + UI.
- Simulation property tests with 2–3 in-process peers.

### M8 · Sync network
- mDNS discovery, SPAKE2 pairing (typed code), Noise XX transport (`snow`), live push while connected, unpair/revoke.
- **Done when:** two Macs edited offline for a week converge after one sync, with zero lost edits and duplicates flagged.

### M9 · Hardening & release
- Encrypted backups/restore, CSV export, optional SQLCipher at rest, Touch ID app lock.
- Signed & notarized `.dmg` (needs an Apple Developer account — the only potential cost, **optional**: unsigned builds work locally), GitHub Releases for distribution (free).
- es-CL / en translations, accessibility pass.
- **Progress (2026-12-30):** started before M5–M8 because these parts don't depend on them.
  - Merged: encrypted backup and restore from Ajustes → Respaldo (#88, [ADR-0017](adr/0017-backup-file-format.md)); refusing a restored database whose schema is not the app's (#109); "Exportar CSV…" in Transacciones (#112, [format](04-command-boundary.md#csv-export-m9)). ✅
  - Merged: the universal `.dmg` release build, ad-hoc signed until Developer ID secrets exist (#86, [ADR-0018](adr/0018-release-signing.md)). No tagged release has been run yet.
  - Merged: a notice when the last backup is over 30 days old, and its date in Ajustes → Respaldo (REQ-910, #166); a fixed scrypt cost for backup passwords (#164). ✅
  - Merged: the translations pass. The app checks its own copy in es-CL and en (REQ-907, #137), Respaldo says what a backup keeps of an import under review (#144), and percentages follow the active language (#149). ✅
  - Merged, from the accessibility pass: axe tests on the pages and dialogs that had none (REQ-908, #165), and fixes for screen readers and the keyboard in the frame, forms, lists and grids (REQ-1010, #167, #168). Importar's own check is still to come.
  - Not built: encryption at rest with Touch ID. Its engine's plan is approved, and it waits for M5's last migration.
  - Owner checks on a real Mac are still open: the app window and file picker, a backup and restore round trip, and VoiceOver.

### Design alignment (alongside M5 and M9)
Makes the docs, the [design system](../design-system/mr-krabs/MASTER.md) and the app agree.
- Merged: the palette, aqua, celadon, rose and orchid on a white base (#113, [MASTER.md §2](../design-system/mr-krabs/MASTER.md#2-color)); the design system brought up to date with the owner's rulings (#133); the docs and ADRs, with the code and the rulings (#134). ✅
- Merged, in the app (between #135 and #168; the other numbers in that range are other milestones'):
  - Shared pieces: buttons, dialogs, toasts, form controls and the report grid (#148). The sidebar stays in view, the open card is marked and ⌘N opens a new transaction (#152). ✅
  - Pages that follow their specs: Presupuesto, Calendario and Categorías (#154); Resumen, Patrimonio, Tasas de cambio, Ajustes and the first screen (#155); Transacciones and its dialog (#157); card pages, Recurrentes, Liquidar cuentas and Reglas (#159). ✅
  - Texts that match their copy tables (#162). ✅
  - Accessibility: headings, focus and announcements of the frame and shared pieces (#167); forms, lists and grids for screen readers and the keyboard (#168). ✅
  - Two faults found on the way: an archived "Por cobrar" comes back when its reimbursement is deleted (#135), and the app reads everything again when the day changes (#160). ✅
- Next: the fixes from the final check of 2026-12-30; the same check for Importar, once M5's pages are in; and the owner's checks, with VoiceOver and in the Mac app.
- Approved by the owner on 2026-12-31 and not built, in this order (each is marked *not built* in the design system):
  1. One date rule, Calendario opening on today, and one category picker; one minus sign, which also needs Rust to write and accept it.
  2. Shared section card, select, loading line and empty block; tokens for the dialog overlay and two text sizes, with lint.
  3. The menu in three groups, account groups that fold, and no Estado column in Transacciones.
  4. Resumen's main figure with the change from last month, and "Presupuesto del mes". Both need Rust first.

## After v1
Wanted, but not in v1 (Design/DEC-1013):
- Splitting a transaction across several categories (FR-TX-03).
- Payees and tags on a transaction (FR-TX-13).
- Spending by payee (FR-RP-09).
- Adding currencies to the built-in ones (FR-CU-06).
- Larger text in the app, at 125% and 150%, with layouts that fit it (Design/DEC-1059).
- Search in Transacciones, with ⌘F. Its [design is proposed](../design-system/mr-krabs/proposals/transactions-search.md); it needs a requirement and a milestone first.
- Command palette (⌘K).

## Later, not scheduled
"Should" and "could" requirements that no milestone has:
- Contribution targets per member (FR-HH-06).
- Assets valued by hand (FR-AC-07).
- Attachments (FR-TX-11).
- Rollover of unused budget (FR-BU-04).
- Savings goals (FR-BU-05).
- Year-over-year comparison (FR-RP-05).
- Cash-flow Sankey diagram (FR-RP-08).
- Fetching exchange rates from a public source (FR-CU-05).
- Reconciliation (FR-AC-06) has [its own entry](#reconciliation-after-m5-not-scheduled).

## Parallel tracks after M1
Milestones above are listed in dependency order, but not all of them depend on each other. Once M1 is done, three tracks can run side by side (starting each is the owner's call):
- **Ledger:** M2 → { M3 ‖ M4 } → M5. M3 (members, scopes, settle-up) doesn't need budgets; M4 needs M2's categories and budget mode; M5 needs M2 and M4.
- **Sync:** M8's transport (mDNS, pairing, Noise) needs only M1's device identity; M7's merge engine can start on M1's change log and add per-entity rules as M2–M4 add tables. Starting sync before M4 relaxes the principle at the top of this page, so it needs the owner's go.
- **Edges:** M6's `mrk-ai` provider is pure and can start after M1 (what it proposes goes through M5's review); M9's packaging and backups are independent (restoring an older backup migrates it forward); encryption at rest waits for the schema to settle after M5.

## Definition of done (every milestone)
- Rust tests for all new domain behavior; no money math outside Rust.
- No triggers/views/procedures; no secrets or personal data in the repo.
- Docs updated (requirements status, ADR if a decision changed).
