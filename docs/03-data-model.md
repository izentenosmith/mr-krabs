# 03 · Data Model

The authoritative schema is the migrations in [`crates/mrk-store/migrations/`](../crates/mrk-store/migrations/), applied in order, `0001_init.sql` to `0014_entry_conflicts.sql`. 0002 implements the accepted schema review in [`db-review/proposal/proposal.md`](db-review/proposal/proposal.md). This document explains the schema (v12) and the Rust domain types that sit on top.

## Principles

1. **Ledger is the source of truth.** Balances, budget actuals, net worth and cash flow are **derived** in Rust from postings; nothing derived is stored as truth (caches, if ever added, are disposable).
2. **Double entry.** A user-facing *transaction* is a `journal_entry` with ≥ 2 `posting`s. Category legs act as nominal (income/expense) accounts. Per currency, postings sum to **zero** — enforced in Rust before every write.
3. **Integer money.** `amount_minor: i64` + `currency_code`. CLP has 0 minor units, USD 2, UF (`CLF`) 4. What is typed or imported is at most 10^15 minor units on either side of zero (M7/DEC-771), but a row from before that limit may hold more.
4. **SQLite is dumb storage.** Only `PRIMARY KEY`, `FOREIGN KEY`, `UNIQUE`, `NOT NULL` and simple `CHECK` guards. No triggers/views/procedures.
5. **Sync-ready from day one.** UUIDv7 IDs (UUIDv5 for seeded rows and remembered category names, [ADR-0008](adr/0008-deterministic-ids-for-seeded-rows.md)), `hlc`/`hlc_device`/`deleted` on every replicated row, append-only `change_log`.
6. **User data vs code-owned lists.** Categories, tags, payees and rules are user data (synced tables). Account kinds and entry kinds are code-owned lists stored in `account_kind` / `entry_kind`: installed by migrations, identical on every device at the same schema version, never synced. Closed domains (leg type, statuses, sources) are `CHECK` lists.

## Entity–relationship diagram

```mermaid
erDiagram
    HOUSEHOLD ||--o{ MEMBER : has
    MEMBER ||--o{ DEVICE : uses
    MEMBER ||--o{ ACCOUNT : "owns (personal)"
    CURRENCY ||--o{ ACCOUNT : denominates
    CURRENCY ||--o{ FX_RATE : "base/quote"
    ACCOUNT_KIND ||--o{ ACCOUNT : classifies
    ACCOUNT ||--o{ POSTING : "account leg"
    CATEGORY ||--o{ POSTING : "category leg"
    CATEGORY |o--o{ CATEGORY : "parent → child (any depth)"
    CATEGORY |o--o{ CATEGORY : "merged into"
    ENTRY_KIND ||--o{ JOURNAL_ENTRY : classifies
    JOURNAL_ENTRY ||--|{ POSTING : "has ≥2 legs (account | category | fx)"
    RECONCILIATION |o--o{ POSTING : "clears account legs"
    JOURNAL_ENTRY ||--o{ ENTRY_SHARE : "split between"
    MEMBER ||--o{ ENTRY_SHARE : bears
    EXTERNAL_PARTICIPANT ||--o{ ENTRY_SHARE : bears
    JOURNAL_ENTRY }o--o| PAYEE : "paid to"
    JOURNAL_ENTRY }o--o{ TAG : tagged
    INSTALLMENT_PLAN ||--|{ INSTALLMENT : schedules
    ACCOUNT ||--o{ INSTALLMENT_PLAN : "credit card"
    RECURRING_RULE ||--o{ JOURNAL_ENTRY : generates
    RECURRING_RULE ||--|{ RECURRING_RULE_POSTING : "template legs"
    RECURRING_RULE ||--o{ RECURRING_RULE_SHARE : "template shares"
    IMPORT_PROFILE |o--o{ IMPORT_BATCH : "reads with"
    IMPORT_PROFILE ||--o{ IMPORT_CATEGORY_MAPPING : remembers
    CATEGORY |o--o{ IMPORT_CATEGORY_MAPPING : "means"
    RULE ||--|{ RULE_CONDITION : "applies when"
    RULE ||--|{ RULE_ACTION : sets
    CATEGORY |o--o{ RULE_ACTION : "sets category"
    IMPORT_BATCH ||--o{ IMPORT_ROW : stages
    IMPORT_BATCH ||--o{ JOURNAL_ENTRY : committed
    CATEGORY ||--o{ BUDGET_LINE : budgets
    ACCOUNT ||--o{ RECONCILIATION : reconciles
```

No command fills these tables yet: `payee`, `tag`, `entry_tag`, `reconciliation`, `attachment` and `savings_goal`. The first four are in the diagram and the last two are not. Code touches a `payee` in two places: to show its name in an old rule, and to count or move its default category when a category is deleted or merged.

Not in the diagram:
- **For sync** ([docs/05](05-sync.md)): `change_log` and `field_clock`, written since M1, and `peer_state`, by the exchange. Two more keep what a merge leaves ([ADR-0024](adr/0024-the-money-of-an-entry-is-one-value.md)):
  - `sync_conflict` is replicated and travels with its entry. It keeps the version that lost, whole, as JSON (`lost_json`), the change that made it (`lost_*`), the version in force when it was raised (`against_*`) and the change that answered it (`answered_*`). Its kinds are `entry_money` and `edit_vs_delete`, and for later slices of M7 `possible_duplicate`, `duplicate_name` and `tree_cycle`. Whether it is open isn't stored.
  - `entry_seen` is local: the last change of each entry that this Mac has known, per device.
- **Local import tables:** under [Import and rules](#import-and-rules-m5).

## How common transactions are recorded

All amounts below in CLP (0 decimals). Positive = debit (increase of assets/expenses), negative = credit.

| Situation | Postings | Notes |
|---|---|---|
| Supermarket paid with debit card | `checking −45 000` · `cat:Supermercado +45 000` | Expense. |
| Salary | `checking +1 000 000` · `cat:Sueldo −1 000 000` | Income (credit to income category). |
| Move money to emergency fund | `checking −100 000` · `savings +100 000` | **Transfer**: no category leg → never counted as expense (FR-TX-02). Reported as "saved". |
| Credit card purchase, 6 *cuotas* of 20 000 | `card −120 000` · `cat:Compras casa +120 000` + `installment_plan` (6 rows) | Liability grows by total (as banks do). Budget impact per installment month if `budget_mode = per_installment` (computed in Rust). |
| Refund of an expense | `checking +12 000` · `cat:Ropa −12 000` | Derived: money in on an expense category. Lowers that category; not income (DEC-501, ADR-0009). |
| Pay credit card | `checking −300 000` · `card +300 000` | Transfer (FR-TX-05). |
| Card interest | `card −3 500` · `cat:Intereses +3 500` | Expense. |
| Shared rent paid by A from personal account, 50/50 | `A.checking −600 000` · `cat:Arriendo +600 000`; `payer=A`, shares: A 300 000, B 300 000 (an entry is shared when it has shares) | Settle-up: B owes A 300 000 (computed in Rust). |
| B settles with A | `B.checking −300 000` · `A.checking +300 000`, `kind=settlement` | Clears the balance; not an expense. |
| Subscription split 3-way with a friend outside the household | `card −15 000` · `cat:Streaming +10 000` · `Por cobrar +5 000` | Only the household's share is an expense. The friend's share goes to a system *receivable* account (`kind = other_asset`, `account.system_role = 'receivable'`, named "Por cobrar"; one per owner and currency, owned by the payer and created on first use, DEC-201 Q5) and is linked through `entry_share.participant_id`; their reimbursement (`checking +5 000` · `Por cobrar −5 000`) sets `settled_entry_id`. |
| USD purchase on card's international section | `card_usd −2 500` (USD minor = 25.00) · `cat:Software +2 500` (USD) | Reports convert to CLP with the rate of the date (Rust). |
| Pay USD card section in CLP | `checking −23 750 (CLP)` · `fx:CLP +23 750` · `fx:USD −2 500` · `card_usd +2 500 (USD)` | `fx_exchange` entry balances per currency through an FX trading pair (`posting.leg = 'fx'`, no target row: the leg's currency is the target); both amounts are recorded, the rate is implied and auditable. FX legs are never income or expense, so this is a transfer. |

**Legs and status** ([ADR-0009](adr/0009-posting-legs-and-per-leg-status.md)). Each posting has a `leg`: `account`, `category`, `fx` or, from M7, `hidden`. An account leg's currency must equal its account's (composite FK). Status (`pending`, `cleared`, `reconciled`) lives on **account legs**, because a statement reconciles one account: a transfer can be reconciled on the checking statement and still pending on the card's. A reconciled leg points at the `reconciliation` of that same account. An entry's status, and the FR-AC-06 lock, are derived from its legs. `journal_entry.kind` records intent only (`regular`, `opening_balance`, `adjustment`, `settlement`, `installment_purchase`, `fx_exchange`); expense, income and transfer are derived by `classify()`.

**A hidden account** (M7, DEC-704 Q4, DEC-712). A shared expense or a payment between members can use an account of the other member that isn't on this Mac. Its leg is `hidden`: an amount and a currency, with no account, status or reconciliation. It balances like an account leg and plays its part in `classify()`, in every report's lens (in a shared expense it is a personal account of the member who paid) and in settle-up; it changes no account's balance. With two members it is always the other one's, so nothing stores whose it is. A purchase in *cuotas* on such a card keeps its `installment_plan` with `account_id` NULL. A friend's part of the partner's expense is a hidden leg too, beside its `entry_share`, also when the account it was paid with is here: "Por cobrar" is never shared whole.

## Categories are data

- A category is a row in `category`, referenced everywhere by its ID; **no code path names a specific category**. The seed tree is inserted as ordinary rows on household creation and can be edited or deleted like anything else (FR-BU-01). The default tree lives in one place, `crates/mr-krabs-core/src/seed.rs`. Seeded rows get `id = UUIDv5(namespace, seed_key)`, `hlc = 0`, and no change-log entry, so both devices seed identical rows and any user edit wins ([ADR-0008](adr/0008-deterministic-ids-for-seeded-rows.md)).
- `parent_id` forms a tree of **any depth**. A child's `kind` must equal its parent's. Schema v2 declares this as a composite foreign key `(parent_id, kind) → category(id, kind)`, which is a plain constraint, not SQL logic. `mrk-domain` also checks it, and keeps `kind` immutable. Cycles are rejected by `mrk-domain` before every write.
- Any node can be a posting leg or carry a budget line. Reports roll a node's amounts up through its descendants in Rust (FR-BU-08).
- `kind` is only `income` or `expense`. Savings and investments are **accounts**, so money moved there is a transfer with no category leg (FR-TX-02).
- Delete = merge (FR-BU-07), in one transaction:
  - postings, sub-categories, payee defaults, rules, recurring templates, staged rows and, from M5, workbook labels, remembered categories, staged budgets and ignored suggestions (equal ones become one) move to a chosen target of the same kind;
  - budget lines move too, and two lines for the same month and scope are **summed** (in Rust);
  - the category is soft-deleted with `merged_into_id` set, so references that arrive later from the other device follow it.

  A category nothing uses can be deleted without a target. Archive sets `is_archived` and keeps history intact.
- Imports resolve categories by normalized name (case- and accent-insensitive) in Rust; unresolved names stay in staging until the user maps or creates them (FR-IM-07). The normalized name is stored as `category.name_key` by `mrk_domain::normalize_name`. Live siblings can't share a `name_key`, so a name in a file matches exactly one category. `ñ` stays a letter of its own.

Planned schema additions (shapes tested in [`db-review/design/schema-planned.sql`](db-review/design/schema-planned.sql)): `account_valuation` for manual asset values and partner summaries. M5's tables are listed under [Import and rules](#import-and-rules-m5). Recurring templates are already rows in v2 (`recurring_rule_posting`, `recurring_rule_share`). A template leg's `amount_minor` is ±1, its direction only (DEC-117): the rule's `amount_mode` / `expected_*` columns hold what it expects, and a posted occurrence carries the amount a person confirmed. Deleting a rule leaves the entries that paid it untouched; a link to a deleted rule reads as no link (DEC-118). `journal_entry.recurring_date` is the rule's date an entry paid, not the entry's own (DEC-525): posting, linking an existing entry and creating one with a link store it; an edit of the entry's date or amount keeps it; unlinking, linking to another rule or becoming a refund clears it. It is null, and worked out from the entry's date and the rule as it is now, for links older than the column and for links made while editing a transaction. The local categorizer (FR-TX-12) needs **no table**: its word → category model is derived in Rust from the categorized entries already in the ledger (principle 1), so it is rebuilt on demand, both devices learn from synced history, and there are no counters to conflict.

## Rust domain model

Ids are plain `String`s. The code is the reference; this is where to look:

| Module | Holds | Main entry points |
|---|---|---|
| `mrk-money` | `Money`, `CurrencyCode`, `FxRate`, es-CL text | `Money::allocate` (exact splits), `parse_es_cl`, `format_es_cl`, `convert` |
| `mrk-domain::ledger` | `Posting`, `Leg` (`Account`, `Category`, `FxTrading`) | `validate_balanced`, `classify` |
| `mrk-domain::entry` | `NewTx`, `JournalEntry` (an account leg and its counter leg) | `NewTx::expand`, `JournalEntry::validate`, `plan_update` |
| `mrk-domain::balance` | balances | `account_balances` |
| `mrk-domain::category`, `budget` | the tree, merges, budget lines | `normalize_name`, `plan_merge`, `plan_set`, `plan_copy` |
| `mrk-domain::card` | cycles, billed and used, installments | `installment_plan`, `billed`, `used` |
| `mrk-domain::recurring`, `upcoming` | occurrences, detection, Próximos | `Recurrence::occurrences`, `detect` |
| `mrk-domain::share` | splits and settle-up | `split`, `settle_up` |
| `mrk-domain::report` | every report | `budget_matrix`, `month_calendar`, `cash_flow`, `spending`, `net_worth` |
| `mrk-domain::import_match`, `rules`, `suggest` | what an imported row already is, rules, learned categories | `match_lines`, `check_pattern`, `text_key` |

Pure report functions take rows loaded by `mrk-store` (simple `SELECT … WHERE date BETWEEN` queries); SQL never aggregates money with business meaning. `SUM()` in SQL is **not** used for money results shown to users — Rust performs aggregation so rounding, FX and scope rules live in one place.

### Scope / view resolution (Rust)

| View (UI lens) | Included accounts | Shared entries count as |
|---|---|---|
| **Personal (me)** — Mío | my personal accounts (my "Por cobrar" included) | my share only, also when the partner paid |
| **Household** — Hogar | household accounts + shared entries from personal accounts | full amount |
| **Combined** — Todo | everything visible to me | full amount |

Accounts kept on the partner's own Mac as `private` never exist on my device (filtered at sync, see [05](05-sync.md)). Accounts I enter for my partner live on my Mac like mine (DEC-201 Q4) *(approved, DEC-219)*.

Clarified for M3 *(approved, DEC-219; rules from DEC-200 Q2 and DEC-202 Q7)*:
- Only entries paid from a **personal** account can be shared — an **expense** (`classify` gives
  `Expense`: no negative category leg) paid from one personal account (its account leg) (a
  friend's part posts to "Por cobrar" as well); a mixed entry with a refund leg, an income or a
  transfer is `VALIDATION` (S1's `NotAnExpense`, Q-10 a); an entry on a household account is
  already household data.
- In Personal, the **category legs** of a shared entry are scaled to my share **together**
  (Q-5 d, as V1's `Portion::apply` does): their total is split among the members by weight with
  `Money::allocate`, and each member's amount is spread over the legs, so my pieces add up
  exactly to my allocation (two legs of 1 shared 1 / 1 give each member 1). A refund (negative)
  leg, possible only on unshared data scaled by attribution or a rule's weights, falls back to
  allocating each leg by weight; every member weight 0 gives me 0 on every leg.
  **Balances are never scaled** — an account's
  balance is its balance in every view. With other currencies, each leg is converted once
  (ADR-0014), then scaled.
- Budget lines keep M2/DEC-30 Q9: Personal edits my personal lines, Household household lines;
  Combined shows their sum read-only.
- Settlements are `settlement` entries with two account legs: `classify()` makes them transfers,
  so they never count as income or spending in any view (no special "elimination" is needed);
  only balances and net worth see them. What one member owes the other is never net worth: it is
  the settle-up balance.
- Attribution (`journal_entry.attributed_member_id`) is a label on **unshared** expenses only; it
  feeds the member filter on spending and the transaction list and never changes a view.

## Household sharing (M3)

*(approved, DEC-219; rules from DEC-200 Q1/Q3, DEC-201 Q4/Q5, DEC-202 Q8, DEC-203 Q11)* Schema v3
already held these tables; M3 added one column (`account.system_role`, migration 0004).

- **Members.** Exactly two per household; the second is added on one Mac with no device (ADR-0015).
  `member.color` holds a token name (`member-a` / `member-b`), never hex; the hyphenated name
  maps to the wire value `member_a` / `member_b` (C0). household_create gives me member_a;
  `member_add` takes a colour not in use (the form presets it and disables the taken one; a
  colour in use is `VALIDATION`, Q-m3-contract-2-3); `member_update` with the other member's colour swaps both in one write
  (`pages/settings.md`); the two never share a colour (a `null` from before M3 is read as
  `member_a`) *(approved, DEC-219)*.
- **Shares** (`entry_share`). A shared entry's split is stored **only as amounts**: one row per
  member (`member_id`) or external participant (`participant_id`), `amount_minor` in the entry's
  currency, ≥ 0, summing exactly to the amount paid from the paying account (its leg): the
  category legs plus any "Por cobrar" leg — in the friend example below, 5 000 × 3 = 15 000. The input mode (equal | percent in
  basis points | fixed) is not stored: Rust computes the amounts with `Money::allocate`, the payer
  first in allocate's order, and reports "equal" on read when equal parts reproduce them, else
  "fixed". The **payer** (`journal_entry.payer_member_id`) is derived from the paying account's
  owner. An entry is shared when it has shares; shared and attributed are exclusive.
- **Recurring rule shares** (`recurring_rule_share`). `amount_minor` holds a **weight in basis
  points** (10 000 = 100 %), not money: posting an occurrence splits its confirmed amount by the
  weights with `allocate` (DEC-202 Q8; template legs store direction only, M4/DEC-117). The row's
  `currency_code` stores the currency of the rule's account template leg
  (`recurring_rule_posting.currency_code`, always set; `recurring_rule.currency_code` may be null),
  since a weight has no currency of its own. A shared rule has exactly one `account` template leg
  (a Gasto rule; a transfer or FX rule cannot be shared, `VALIDATION`), and when that leg's
  account changes, the shares' `currency_code` is rewritten with it
  *(approved, DEC-219)*. A person's row is kept across edits and rewritten in place; a removed
  person's row is soft-deleted, and deleting the rule soft-deletes its rows. Rows read back in the
  order they were added (UUIDv7 ids). A rule whose weights are an equal split posts as Partes
  iguales (REQ-216, DEC-264).
- **Receivable accounts** (`account.system_role = 'receivable'`, migration
  `0004_account_system_role`). Core creates one "Por cobrar" `other_asset` account on first
  need **per owner + currency**, with the paying account's scope and owner, and is always
  `shared_summary` (DEC-211): one account collects shares paid from accounts of any visibility,
  so it cannot take each one's; the partner's device gets its balance as snapshots and the
  shares behind it (ADR-0016), never its postings
  *(approved, DEC-219)*; it cannot be created,
  renamed or chosen by hand. A split with a friend outside the household posts the friend's part to
  it: `card −15 000` · `cat:Streaming +10 000` · `Por cobrar +5 000`, shares A 5 000, B 5 000,
  friend 5 000. In Personal, the category legs are scaled together by my share over the **members'**
  shares (A: 5 000 of 10 000 → `cat:Streaming` 5 000); the "Por cobrar" leg is an account leg and
  never scaled. In Household and Combined the category legs count in full (10 000); the friend's
  5 000 is a receivable, never spending *(approved, DEC-219)*.
- **Usual split** (`account.usual_split_json`, REQ-511, DEC-550). How the purchases imported into a
  personal account arrive shared: the mode and each person's part, as typed. NULL: unshared. It is
  one column, so a merge takes one Mac's split whole and never a part of each. Core checks it again
  at every import, and shares nothing when it no longer holds.
- **Reimbursement.** "Registrar reembolso" posts `checking +x` · `Por cobrar −x` and closes **whole
  shares** of one participant and one currency by setting their `entry_share.settled_entry_id` to
  the reimbursement. `settled_entry_id` is used **for external shares only**. Deleting a
  reimbursement reopens its shares (clears their `settled_entry_id`: non-null means closed), and
  a deleted reimbursement is recorded again, never restored (`CONFLICT`, DEC-244); an entry with
  a reimbursed share cannot be deleted (`CONFLICT`). Neither a reimbursement nor a settlement is
  edited: it is deleted and recorded again. A reimbursement on an archived "Por cobrar"
  unarchives it in the same write, as a new split reusing it does. Partial reimbursement is not
  in M3.
- **Settle-up between members** is a **running net balance per currency**, never converted: for
  each currency, what each member is owed by the other on shared entries they paid, minus the
  settlements between them. No member share is ever marked settled. A settlement is a
  `settlement` entry from the debtor's personal account to the creditor's (two members, one
  currency, amount > 0), with `journal_entry.payer_member_id` = the debtor, the from account's
  owner; paying more than is owed flips the balance. The page lists the entries
  since the currency's balance last reached zero.
- **Failure modes** (DEC-203 Q11): a fixed split that no longer sums after an edit, shares on a
  household account, on an income or a transfer → `VALIDATION`; scope or owner change of an
  account with shared entries or a live settlement leg → `CONFLICT` (renaming and archiving
  allowed, DEC-243); a third member → `CONFLICT`; shares
  on an unknown member or an external participant at 0, a split with no second person, and a
  split whose category legs net 0 (every part a friend's) → `VALIDATION`; deleting an entry with
  a reimbursed share, or a `tx_update` that removes or changes one → `CONFLICT`. A `tx_update`
  that moves a shared entry to the other member's personal account is allowed: Rust recomputes
  the payer and moves the friends' parts to the new owner's "Por cobrar"; it is `CONFLICT` only
  when a friend's share is already reimbursed (DEC-210). A `tx_update` keeps
  each share row's id for the same person (member or participant), so an unchanged reimbursed
  share keeps its `settled_entry_id` *(approved, DEC-219)*.
- **Sync** (ADR-0016): shared and settlement entries are household data; the account
  leg's account reaches the partner only when it is `shared_full`; otherwise its leg arrives
  `hidden` (M7, DEC-704 Q4), so the entry never arrives without a leg. How reimbursements and an entry's other references reach the
  partner is M7's design, bound by one invariant: the receiving device never gets an unbalanced
  or dangling entry (DEC-212).
- **Logging** (DEC-202 Q9): amounts, descriptions, member and participant names are
  never logged at `info`, `warn` or `error` — only at `debug` or `trace`; errors carry member ids
  and participant ids, never names. An error message may carry an amount (the remainder of a
  fixed split), so error messages are never logged at `info` or above either (CLAUDE.md and
  docs/02 forbid `info`; this narrows it) *(approved, DEC-219)*.

## Import and rules (M5)

A workbook's budgets and savings transfers are not part of M5 (DEC-559, DEC-565): `import_budget_row`, `import_label.savings_account_id` and `import_batch.budget_count` are there and nothing writes them.

Migrations:
- `0005_import`: the tables below.
- `0006_entry_recurring_date`: `journal_entry.recurring_date`, the recurring date an entry paid.
- `0007_import_review`: rebuilds `import_row` and `import_row_candidate`, and adds `import_name`.
- `0008_usual_split`: `account.usual_split_json`, and the one a review arrived with.
- `0009_import_checks`: a PDF's own sums (`checks_json`).
- `0010_import_row_item`: what a row took from the recurring item it pays (`item_json`).
- `0011_hidden_leg`: a posting on an account this Mac doesn't have, and a purchase in *cuotas* with no card here (M7, REQ-704).
- `0012_import_label_asks`: a workbook's label can wait for its type, have no part of the sheet, and keeps the file's order; how many rows of sums were left out (`sums_left_out`).
- `0013_account_creator` (M7, DEC-766): `account.created_by_member_id`, the member who created the
  account, written once.
- `0014_entry_conflicts` (M7, REQ-710, REQ-711): makes `sync_conflict` again, which nothing had
  written, and adds `entry_seen`.

"Synced" tables carry `hlc`, `hlc_device` and `deleted`; local ones never enter the change log (DEC-504). What is deleted is overwritten with zeros in the database file (`secure_delete`), and the write-ahead log is emptied after a review is discarded, so its texts don't stay behind; copies made before, such as backups, keep them (DEC-549).

| Table | | Holds |
|---|---|---|
| `rule`, `rule_condition`, `rule_action` | synced by scope | Replace `payee_rule`, which is dropped once its rows are carried over. A rule has a name, priority (its place in the one list the user orders), a stage that is stored but not shown (DEC-508), on/off and a scope: `household` ("Hogar") or `device` ("Solo en este Mac"). Conditions all have to hold; amounts compare without sign. "Es" on an amount or a date is one value with no upper end; "es una de" is one row per value, so a rule has at most one per field. A new rule takes a priority below the first one's, and moving one keeps the priorities of the places and writes only the rules that change place. A rule and its conditions and actions are logged `private` when its scope is `device`, and deleted together. A payee carried from `payee_rule` stays stored, also when the rule is edited, and is not run (DEC-503) |
| `import_profile` | synced by scope | How to read a file: `mapping_json` holds the column mapping and the titles that recognise it. An `.xls` format has `xlsx` in `format` and its own in `mapping_json`. A PDF layout's has none: `format` is `pdf`, `parser_kind` `builtin`, and `bank` names the layout, not a bank. The account last chosen for it is in `local_setting` (`import_last_account.<id>`), which isn't synced |
| `import_category_mapping` | synced with its profile | A name in the file → a category, or an account for a workbook savings label. `applies_to` says for which rows: `charges`, `credits` or `both`. A workbook's name also carries its part of the sheet (`income`, `expense` or `savings`; none for a statement's) and always applies to `both`. One live row per format, name, part and side, and `both` never beside another (N-511, DEC-511). Written at Commit, by the account the import has then; a discarded review leaves none. A `household` profile takes no name from an import whose account (for a workbook, the label's account or its savings account) is not `shared_full` |
| `import_batch` | synced from Commit on, by its own account and those it wrote to ([docs/05](05-sync.md#visibility-filtering)) | One import: file name and hash, period, counts (new, merged and skipped), when it was committed and undone. Under review or discarded, it is not in the change log |
| `import_batch_local` | local | What only the importing Mac knows: the workbook's year, how many of its rows only add others up and were not read (`sums_left_out`), whether its rows were matched and its review opened (`is_prepared`), whether the user has chosen anything in the review (`has_choices`), the usual split its purchases arrived with (`arrived_split_json`), a PDF's own sums beside those of its rows (`checks_json`, cleared at Commit), and the HLC of its record at Commit, or at its undo (`committed_hlc`); a transaction stamped after it was edited since. No row means the import was made elsewhere and cannot be undone here |
| `import_row`, `import_row_share` | local | The staged rows, each with its decision, and their splits. A row keeps the category text the file had (`source_category`) while under review, and the description the user typed apart from the file's (`edited_description`). `is_share_edited` says that the user set or removed its split (N-516), `seen_before` what an earlier import did with the line, `is_set_aside` that it arrived omitted as no movement (DEC-519, DEC-553), and `is_flipped` that the user turned its sign. `item_json` is the category and the split that the row took from the recurring item it pays, when it started to pay it: the review and Commit read them from here, not from the item (N-549). A value that can't be read sends its row back to the user. Commit clears it and their text, and keeps a hash of the line, its day, the decision and the links, which is how a line already imported is recognised. A line that was omitted does not count as imported, nor one whose transaction no longer exists or whose import was undone |
| `import_row_candidate` | local | Possible matches with their score and kind: duplicate, recorded transfer, convertible transaction, one that can't be converted (with its reason), whole purchase, staged row, installment, recurring item. Each says whether another row or an earlier import already uses it |
| `import_name` | local | What a review took each category name of its file to mean, and for which side. The format learns them only at Commit (DEC-509) |
| `import_label` | local | One row per workbook label, which is its name and the part of the sheet it is in (DEC-511), with its place in the file. The part is empty for one whose heading was answered "Depende de la fila" (DEC-581). Its type (expense, income or not imported) is empty until the user says it, when the sheet doesn't (DEC-577). Both are said by the empty value and not by a column of their own: a label without a part can already have its type, and a made-up part could repeat a real one in the key (N-564); then its category once chosen, and its account. `savings` and `savings_account_id` are no longer written (DEC-565). Deleted at Commit and on discard, as it is text from the file (DEC-504 Q12) |
| `import_month`, `import_budget_row` | local | The workbook's months: whether each comes in, which stays after Commit so that a statement of that month warns, and its sheet's total (`sheet_total_minor`), which Commit clears. `import_budget_row` is not used |
| `import_change` | local | What an import changed outside its own transactions: one row per field with its old and new value (`op` = `updated`), or per row it added there, such as a leg or a missing opening balance (`created`). Rows of one `unit` go back together or not at all, last unit first, and only if every value is still the one the import left (DEC-502). An opening balance is the exception, in amount and date. Its amount is always recorded, from 0 when the import created it or brought it back and to 0 when it took it to zero; undo gives back new minus old, whatever changed since (DEC-509), and a result of zero removes the opening balance. The date moves back toward the original one, but never past the first movement of a workbook import that stays; with none left, it is the original date (DEC-510). For that each account that received movements from a workbook has one unit, also when its opening balance stayed as it was, except one whose side of a transfer a row of an open statement brings: `opening_minor`, `opening_date` (null for none) and `first_movement`, the day of the first movement it received. A category kept as an old value counts as in use until the undo, and follows a category merge (DEC-553). These rows stay after an undo, so that date can be found |
| `ignored_suggestion` | local | Suggestions the user does not want again (DEC-503): a category and a text, compared by its words: numbers, case, accents (ñ included) and word order don't count; one row for each pair |

## Indexing strategy
- Postings by `(account_id, entry_id)` and `(category_id, entry_id)` partial indexes on `deleted = 0`.
- Entries by `entry_date` for period scans; `fingerprint` has an index, but nothing writes it: a line already imported is recognised by `import_row.line_key`; `import_batch_id` for undo.
- `change_log(device_id, hlc)` for "send me everything after X from device D".
- Expected scale: ~5 000 entries/year/household → 100k postings over 10 years. The time limits are in [NFR-05](01-requirements.md#non-functional-requirements).

## Migrations
- Embedded SQL files `NNNN_name.sql`, applied in order, each in its own transaction, `PRAGMA user_version = N`.
- CI check rejects `CREATE TRIGGER`, `CREATE VIEW`, `CREATE PROCEDURE`, `create_function` (see `tools/check-no-sql-logic.sh`).
- Sync handshake exchanges `user_version`; peers with different schema versions sync only after both upgrade.
