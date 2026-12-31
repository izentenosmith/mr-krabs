# Pattern: Accounts sidebar and account dialog

Part of [MASTER.md](../MASTER.md), §5.1. "§" numbers are MASTER's, and `pages/` files override this one. Read it to change the account list or the account dialog.

## The list

- Section header "Cuentas" (`text-xs font-medium text-muted-foreground`) with a ghost icon
  button `Plus` (`aria-label` "Nueva cuenta"). Not a primary button (the view's primary is
  the view's own, §5).
- Accounts are grouped by kind, in this order, empty groups hidden; group caption `text-xs
  text-muted-foreground`:
  1. Bancos y efectivo — checking, cuenta_vista, savings, cash
  2. Tarjetas de crédito — credit_card
  3. Créditos — loan, mortgage
  4. Inversiones — investment
  5. Otros — other_asset, other_liability
  Within a group, rows keep the order `account_list` returns.
- **Folding a group** *(not built)*: each group's caption is a button with a `ChevronDown` (12px; `ChevronRight` when folded)
  and `aria-expanded`, the full row wide and 28px high. Folded, the group shows only its caption with the number of
  accounts after it: "Inversiones · 3" (accessible name "Inversiones, 3 cuentas"). It shows no total: balances can be
  in several currencies.
  - Every group starts open. What is folded is kept on this Mac, as the lens is, and never synced.
  - A group opens by itself when its card's page is opened or an account is created in it, so the active row and a
    saved account are always seen.
  - **Focus:** folding keeps focus on the caption. **Scrolling:** nothing scrolls by itself. **Late results:** a refetch
    doesn't fold or open a group.
- Row (32px): name left (`text-sm`, truncate), balance right (`MoneyDto.display`
  as received, `tabular-nums`, `foreground`; no sign styling — a balance is not an expense).
  A personal account shows the `User` icon in `scope-personal` with a visually hidden
  "Personal" label. An edit button (ghost icon `Pencil`, `aria-label` "Editar {name}") is
  in the tab order and visible on row hover or focus.
- **Card rows (M4, `pages/cards.md`):** a `credit_card` row's name is a link to its card page
  (`/cards/{accountId}`), `text-foreground`, underline on hover and focus, with §5's active style
  on the row while that page is shown. A card's USD section (its own USD `credit_card` account,
  the two linked by `linkedAccountId`) keeps its own row, right under its card; its
  link opens **the CLP card's page** (`/cards/{clpAccountId}`), where the section is shown.
  While that card is archived it has no page, so the row opens the section's own. A
  USD card linked to no CLP card is a card of its own and opens its own page. Other account rows
  are unchanged (they have no page in M4). While the CLP card's page is shown only the CLP row
  takes the active style and `aria-current="page"`; the USD row stays plain.
- Archived toggle: ghost small button at the end of the section, "Mostrar archivadas" /
  "Ocultar archivadas"; its text is its state, so it has no `aria-pressed`. Archived rows: name in `muted-foreground` plus the
  `Archive` icon with a visually hidden "Archivada" label.
- **Desarchivar**: the
  account dialog of an archived account shows "Desarchivar" ("Unarchive") in Archivar's place, a
  ghost button in the default text colour (it is not destructive). It brings back that account
  only, without confirmation. An archived card takes no payment until then.
- Empty: "Crea tu primera cuenta" text and an outline small button "Nueva cuenta".
- Editar cuenta opens on Nombre, once the account arrives, unless the user moved focus meanwhile.
- **Focus after the account dialog**: a cancel returns to the button that
  opened it (§7.3 R11 b). After a save, once the list shows the result, focus goes to that
  account's edit button (R6); after an archive that hides the row, to the next row's, else the
  previous row's, else the header's "Nueva cuenta" (R11 a). While a save or an archive is in
  flight, all the dialog's buttons are locked and it cannot close (R4).
- **Accounts follow the lens**: the list asks `account_list` for the
  active lens's `view` (Mío: my personal accounts and my "Por cobrar"; Hogar: household accounts;
  Todo: every account on this Mac). With two members, a personal row shows the owner's mark
  before the `User` icon: the member dot (Member colours, §2), then the owner's initial as text
  (`text-xs font-medium text-muted-foreground`, never in the member colour; `aria-hidden`), then
  a visually hidden (`sr-only`) "de {nombre}", so identity is never colour alone (§2). The
  initial is the first letter of `displayName` as typed, upper-cased; when both members' initials
  are the same, both rows show the first two letters. With one member there is no mark. Receivable
  accounts ("Por cobrar", `AccountDto.systemRole = receivable`) are listed under Otros like any
  `other_asset` and have no edit button (core creates and names them).

**Copy**

| Key | es-CL | en |
|---|---|---|
| folded group, accessible name one | {grupo}, {n} cuenta | {group}, {n} account |
| folded group, accessible name other | {grupo}, {n} cuentas | {group}, {n} accounts |

## Account dialog: Ámbito and Visibilidad (M3)

FR-PV-01. Data: `account_create` / `account_update` with `AccountInput.scope?` and
`AccountInput.visibility?` (omitted: Rust's defaults, household `shared_full`, personal
`shared_summary`); `AccountDto.scope` / `AccountDto.visibility`.

- **Order:** in the M1 account dialog, after Moneda: Ámbito → Dueño (below) → Visibilidad. Each is
  a native `<select>` (§7.1: short fixed list), label above.
- **Ámbito:** "Hogar" (`household`) | "Personal" (`personal`), preset "Hogar" on a new account.
  Edit shows the stored scope. Changing it on an account with shared entries is Rust's
  `CONFLICT`, shown as the form-level message with the copy of
  `pages/transactions.md` ("account scope conflict"); archiving stays possible.
- **Visibilidad:** shown only while Ámbito is "Personal": "Privada" (`private`) | "Resumen
  compartido" (`shared_summary`) | "Completa" (`shared_full`), preset "Resumen compartido" on a new
  account (FR-PV-01's default, Rust's). Edit shows the stored visibility; changing it is allowed
  (what leaves the device is decided at send time, ADR-0012). Under it, a `text-xs
  text-muted-foreground` line (the select's `aria-describedby`) explains the chosen option. With
  Ámbito "Hogar" the field is not rendered and `visibility` is omitted (a household account is
  `shared_full`).
- Shown with one member or two (the setting matters once a second Mac joins, M7/M8).
- Receivable ("Por cobrar") accounts never open this dialog.

**Focus**

- Changing Ámbito to "Hogar" removes Dueño and Visibilidad while focus stays on Ámbito; to
  "Personal" adds them after it, focus staying on Ámbito. `CONFLICT`: as Dueño below (focus stays
  on Guardar, message announced).

**Scrolling**

- §7.4's rule, so "Guardar" is visible at 1024×700.

**Late results**

- Nothing is asked while the fields change; save in flight: R4, R5.

**Accessibility (axe):** the account dialog's Vitest tests include an axe check with Ámbito
"Personal" and Visibilidad shown.

| Key | es-CL | en |
|---|---|---|
| scope | Ámbito | Scope |
| scope household / personal | Hogar / Personal | Household / Personal |
| visibility | Visibilidad | Visibility |
| visibility options | Privada / Resumen compartido / Completa | Private / Shared summary / Full |
| private hint | Tu pareja no ve esta cuenta. | Your partner doesn't see this account. |
| summary hint | Tu pareja ve solo el saldo. | Your partner sees the balance only. |
| full hint | Tu pareja ve el saldo y los movimientos. | Your partner sees the balance and the transactions. |

## Account dialog: Dueño (M3)

With two members the account form has an owner, because I
enter my partner's accounts. Data: `account_create` / `account_update` with
C0's `AccountInput.ownerMemberId?` (personal accounts; omitted means me); `AccountDto.ownerMemberId`.

- **Dueño:** in the M1 account dialog, after Ámbito, a native `<select>` "Dueño" listing both
  members (me first, "(tú)" after my name), preset to me on a new account. Shown only with two
  members and only while Ámbito is personal; a household account has no owner field.
- **Edit:** shows the stored owner. Changing the owner or the scope of an account with shared
  entries is Rust's `CONFLICT`, shown as the form-level message with the copy of
  `pages/transactions.md` ("account scope conflict"); archiving stays possible.
- Receivable ("Por cobrar") accounts never open this dialog (they cannot be edited by hand).

**Focus**

- Dueño is one tab stop after Ámbito; changing Ámbito to household removes it while focus stays
  on Ámbito. `CONFLICT`: focus stays on Guardar and the message is announced (`role="alert"`).
  Save and cancel follow the M1 dialog (R6, R11 b).

**Scrolling**

- As Ámbito and Visibilidad above.

**Late results**

- Members load with `app_bootstrap`; until it answers the field is not rendered
  and Guardar is `aria-disabled` (as the split editor, `pages/transactions.md`). Save in
  flight: R4, R5.

**Accessibility (axe):** the account dialog's Vitest tests include an axe check with two members
and Dueño shown.

| Key | es-CL | en |
|---|---|---|
| owner | Dueño | Owner |
| me suffix | (tú) | (you) |

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| The list | Card rows (M4, `pages/cards.md`) | DEC-102 Q4, X-119, Design/DEC-1004, M4/DEC-115 |
| The list | Archived toggle: ghost small button at the end… | M9/DEC-967 |
| The list | Desarchivar | X-118, Design/DEC-1004 |
| The list | Editar cuenta opens on Nombre, once the account… | Design/DEC-1071 |
| The list | Focus after the account dialog | X-109, Design/DEC-1004 |
| The list | Accounts follow the lens | M3/DEC-219, DEC-214, DEC-201 Q5 |
| Account dialog: Ámbito and Visibilidad (M3) | The whole section, unless a row below says otherwise | M3/DEC-219, X-205, DEC-204, DEC-203 |
| Account dialog: Ámbito and Visibilidad (M3) | Ámbito | DEC-203 Q11.4 |
| Account dialog: Ámbito and Visibilidad (M3) | §7.4's rule, so "Guardar" is visible at 1024×700.… | DEC-222 |
| Account dialog: Ámbito and Visibilidad (M3) | Accessibility (axe) | M9/DEC-903 Q8 |
| Account dialog: Dueño (M3) | The whole section, unless a row below says otherwise | M3/DEC-219, DEC-201 Q4, DEC-203 Q11.4., DEC-204 |
| Account dialog: Dueño (M3) | Edit | DEC-203 Q11.4 |
| Account dialog: Dueño (M3) | As Ámbito and Visibilidad above.… | DEC-222 |
| Account dialog: Dueño (M3) | Accessibility (axe) | M9/DEC-903 Q8 |
| The list | Folding a group | Owner, 2026-12-31 |
