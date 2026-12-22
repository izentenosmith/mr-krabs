# Page: Presupuesto (plan-vs-real matrix)

Overrides and extends [MASTER.md](../MASTER.md) for the budget page (FR-BU-02, FR-BU-03,
FR-BU-08, FR-RP-07; DEC-29, DEC-30). Data: `budget_matrix` → `BudgetMatrixDto`, `budget_set`,
`budget_copy_month` (C0 contract, `packages/api-client/src/bindings.ts` as of #37 `69f7842`). Everything not stated here follows MASTER.

Sections marked **(shared)** are the report-grid rules that `calendar.md`, `dashboard.md` and
`categories.md` reuse; a page that departs from one says so.

## Layout

```
Presupuesto                     [Mes | Año]   ‹ Noviembre 2026 ›   [Copiar mes anterior]
ⓘ 3 movimientos en USD convertidos a CLP con la última tasa a su fecha en noviembre 2026.
┌──────────────────────────┬─────────────┬──────────────────┬──────────────────────┐
│ Categoría                │ Planificado │             Real │           Diferencia │
├──────────────────────────┼─────────────┼──────────────────┼──────────────────────┤
│ ▾ Ingresos               │             │                  │                      │  section
│   ▾ Ingresos             │ $3.200.000  │       $3.150.000 │ ↓ $50.000            │  group
│       Sueldo             │ $3.000.000  │       $3.000.000 │ $0                   │
│ ▾ Gastos                 │             │                  │                      │  section
│   ▾ Comida               │   $600.000  │         $655.000 │ ⊘ -$55.000 excedido  │  group
│       Supermercado       │   $450.000  │         $520.000 │ ⊘ -$70.000 excedido  │
│       Delivery           │    $80.000  │ -$12.000 crédito │ ↓ $92.000            │  credit
├──────────────────────────┼─────────────┼──────────────────┼──────────────────────┤
│ Total ingresos           │ $3.200.000  │       $3.150.000 │ ↓ $50.000            │  summary
│ Total gastos             │ $2.300.000  │       $2.410.000 │ ⊘ -$110.000 excedido │
│ Ahorro e inversión       │           — │         $400.000 │                    — │
│ Flujo libre              │           — │         $340.000 │                    — │
└──────────────────────────┴─────────────┴──────────────────┴──────────────────────┘
```

(`⊘` stands for Lucide `CircleAlert`, `↓` for `ArrowDown`. Values are `display` strings as Rust
formats them, sign included.)

- **Header row:** MASTER §5.4. Controls: the mode `ToggleGroup` "Mes | Año", the period
  stepper, and in month mode the outline button "Copiar mes anterior". This page has no
  primary button (MASTER §5).
- **View and scope.** The page reads `view: "combined"` (as MASTER §5.1) and in-cell edits
  write `scope: "household"`. M2 has no way to write a personal line, so in M2 every planned
  cell equals the household line it edits. From M3 the page reads the lens (MASTER §5.1) and
  edits the lens's own lines: see "Per lens (M3)" *(proposed, DEC-203)*.
- The matrix scrolls inside its own region (both axes); the header row and the notice stay put.

## Report grid (shared)

### Structure

- TanStack Table rendering a `role="treegrid"` (the calendar and categories pages use the same
  structure). Rows 36px, cells `text-[13px] tabular-nums`, amounts right-aligned.
- **Row order:** category rows keep the DTO's order, which has one run of rows per
  `category.kind` (cross-slice ask to R0/R1: order roots by kind first, so a user-created root
  never starts a second run). Before each run the grid inserts a **section row** ("Ingresos"
  or "Gastos").
- **Levels:** section rows are `aria-level="1"`, parents of their run; a category row is
  `aria-level` = `category.depth + 2`. `aria-setsize` and `aria-posinset` count the row's
  visible siblings (rows under the same parent row). Summary and day-total rows are
  `aria-level="1"` rows after the sections.
- **Cells:** every row has the grid's full set of cells, so the column count never changes.
  The first is `role="rowheader"`. A section row's other cells are empty (its label, `text-xs
  font-medium text-muted-foreground`, sits in the sticky first cell, so it never scrolls away).
- **Expand and collapse:** section rows and groups (`category.isGroup`) carry `aria-expanded`
  on the row and start expanded; the state is per window and not persisted. The chevron
  (`ChevronDown` / `ChevronRight`, 16px) is decorative (`aria-hidden`); clicking it or the
  row header cell toggles.
- **Indentation:** `12px + 16px × (aria-level − 1)` in the row header cell; min width 240px;
  the name truncates with the full name in `title`.
- **Sticky:** the header row and the first column, z 10 (`border-r` on the column); the
  corner cell z 11. A sticky cell takes its row's background (`bg-card`, or `bg-muted` on a
  group row). The scroll container sets `scroll-padding` to the sticky header height, first
  column width and (calendar) last column and bottom rows, so a focused cell is never hidden
  under a sticky one (WCAG 2.4.11). Sticky cells are always in view, so focusing one never
  scrolls. Focusing a row scrolls only vertically (`focus({ preventScroll: true })`, then
  scroll the row into view on the block axis): the horizontal position never jumps.
- **Group rows** (`category.isGroup`): `bg-muted`, `font-medium`; their amounts are roll-ups
  (own line + every descendant, DEC-30 Q9).
- **Archived categories:** a row whose `category.isArchived` is true is shown archived: name
  in `muted-foreground` + Lucide `Archive` (14px) with a visually hidden "Archivada" (MASTER
  §5.1). Report rows treat `isArchived` as *effective* (true when the category or an ancestor
  is archived) — cross-slice ask to C0/R1 to define it so.

### Amounts and credits

- Every amount is `MoneyDto.display` as received, sign included (MASTER §3), never
  recomputed or re-signed. In a report grid every amount is `foreground`: the section row
  names the kind, so the income/expense colors of MASTER §2 do not apply here (MASTER §2,
  "Report grids").
- **Credit:** an **actual** in an expense row (`category.kind = "expense"`: Real, a month or
  day cell, Total) — and any expense total (calendar "Gastos del día", "Total gastos" actuals,
  the dashboard's Gastos tile and group rows) — whose `minor` is negative (refunds larger than
  spending) shows its `display` followed by a visible
  `text-xs text-muted-foreground` "crédito", with the tooltip "Las devoluciones superaron los gastos".
  It is neither `success` nor `destructive`: nothing is wrong and it is not income. In an
  income row a negative actual is shown as received, with no label. Planificado and Diferencia
  never take it: a negative Diferencia is `VarianceCell`'s "excedido".

### Drill-down

- Only the cells a page names drill down. Each is a **link** (TanStack Router `Link`, so it is
  in the VoiceOver rotor's links list), `text-foreground` (an override of MASTER's `primary`
  links: these are amounts, MASTER §2), underline on hover and focus.
- Its target is Transacciones with `categoryId` (with descendants, `TxQuery.categoryId`) and a
  period: `month=YYYY-MM`, `day=YYYY-MM-DD` or `year=YYYY`. The transactions page builds
  `from`/`to` with the period helper (MASTER §5.4, X-17).
- Its accessible name starts with what the cell shows: "{display}[ crédito], ver movimientos
  de {categoría}, {periodo}". A page that names a link differently says so.
- Transacciones lists every entry, transfers and other currencies included; a drill-down
  total can therefore differ from the cell.
- **Installment purchases (M4, ADR-0013):** in `per_installment` mode a report places a purchase's
  category amounts in each installment's month (and, on Calendario, on the purchase's day of
  that month), where no transaction exists; the entry itself is dated on the purchase day. So a
  cell's drill-down list may be empty, or show the purchase's matched leg in its own month, and
  its total differs from the cell. A drill-down row shows **the leg that matched** the filter, its
  category and amount, through `TxRowDto`'s existing category and amount fields (choosing that
  leg is K1's `tx_list` behaviour): from the purchase category, the price leg; from the interest
  category, the interest leg; a zero-interest purchase has no interest leg. Unfiltered, the row
  shows the card leg (price + interest, `pages/transactions.md` List rows). A drill-down total
  can still differ from its cell in either mode: when both legs fall under the drilled category
  (an interest category equal to, or inside, the purchase's), the row shows one leg while the
  cell counts both; a purchase on a USD card shows its USD leg while the cell counts the converted
  amount; and, as above, transfers and other currencies are listed. This is expected and not
  marked in the cell.

### Other currencies: converted and no-rate notes (shared; DEC-100 Q3, ADR-0014)

**M2 meaning (DEC-29 Q8), live until F2 lands:** reports total the base currency only; every
non-base posting is left out and counted in `excluded`. **M4 meaning (from F2):** every non-base
posting is converted with the latest rate on or before its date, then summed (ADR-0014);
`excluded` now counts only those with **no rate** on or before their date, and `converted`
counts the ones converted. Both lists are `{currency, count}`; `count` is a number of
**movimientos** as Transacciones lists them (entries, not legs: a cross-slice requirement on F2's
counting). Before F2, `converted` is always empty.

One notice block above the region it covers, at most two lines, each Lucide `Info` (14px) +
`text-xs text-muted-foreground`, entries for several currencies joined with " · ", then the
period the DTO covers ("en noviembre 2026", "en 2026", "de dic 2025 a nov 2026"):

| Line | When | es-CL | en |
|---|---|---|---|
| Not converted *(corrected to the shipped M2 string, X-105, DEC-127)* | `excluded` not empty | "{n} movimientos en {moneda} sin convertir en {período} · No se incluyen en los totales." + link "Agregar tasas" | "{n} entries in {currency} not converted in {period} · Not included in the totals." + link "Add rates" |
| Converted | `converted` not empty | "{n} movimientos en {moneda} convertidos a {base} con la última tasa a su fecha {período}." | "{n} entries in {currency} converted to {base} at the latest rate on or before their date {period}." |

- The not-converted wording is M2's and stays true in both meanings (before F2 nothing is
  converted; after F2 what is left out has no rate), so the kit ships one string and nothing
  switches when F2 lands. Singular: "1 movimiento … sin convertir", "1 movimiento … convertido".
  `{base}` is the household's base currency code as `settings_get` returns it.
- "Agregar tasas" is a TanStack `Link` to Tasas de cambio (`pages/rates.md`) with the currency
  preselected (`/rates?currency={moneda}`; the first currency when several), `text-foreground`,
  underlined, no extra name. Before F2 it leads to a page where rates can be entered but do not
  yet change the totals; that interim exists only on `dev`, since M4 is released with F2.
- Both lines are information, never `warning` or `destructive`. The not-converted line comes
  first.
- No live region: the notice is read in order above the region.
- Kit: `ExcludedNotice` gains the converted line and the link (one owner: U3's
  `feat/ui-fx-networth`, DEC-105); its call sites keep passing the DTO and the period text.
- Calendario, Resumen (each card), Patrimonio and Presupuesto use this block; a page that
  places it differently or words it differently says so (Patrimonio counts accounts).

#### Focus (MASTER §7.3)
- "Agregar tasas" is an ordinary tab stop between the page header row and the region. Following
  it navigates from content, so focus lands on Tasas de cambio's title (R13). Back returns to the
  report with its period.
- When a refetch removes the notice while its link has focus (rates were added on another device,
  sync), focus goes to the page title without a ring (R11 d; the report pages have no primary
  button, so R11 c does not apply).

#### Scrolling
- On grid pages the notice sits outside the `GridRegion`, so it stays put while the grid
  scrolls (R1, as M2's line). On window-scrolled pages it scrolls with its card.

#### Late results
- The notice belongs to the DTO it is drawn from: it appears, changes or disappears only with the
  data its region shows, and describes that data's period. While a region keeps old data under
  `aria-busy` (R9), its notice is kept with it; an answer for inputs no longer current is
  dropped (R9).

### Keyboard (MASTER §5, NFR-11, WAI-ARIA treegrid)

The grid follows the APG treegrid with **row and cell focus**; it is one tab stop (roving
`tabindex`), and Tab leaves it.
- **Rows:** a focused row announces its level, position and expanded state. On a row, →
  expands a collapsed row or else moves to its first cell; ← collapses an expanded row, else
  moves to its parent row, and on a level-1 row does nothing.
- **Cells:** ← on a row's first cell moves to the row; otherwise ← → move to the previous/next
  cell that can take focus. **Empty cells never take focus** (a section row's cells after its
  label, a page's empty action cells): ← → skip them, and ↑ ↓ move to the same column in the
  nearest previous/next visible row whose cell there can take focus, skipping rows whose cell
  is empty, so walking down a column never drifts. With no such row in that direction, focus
  stays.
- **Header row:** part of the roving set with **cell focus only** (it has no level or
  expanded state, so it never takes row focus; ← on its first cell does nothing): ↑ from the
  first body row reaches it, so buttons inside column headers (calendar quick-add) are
  reachable. A grid without a header row (categories) stops ↑ at the first body row. Jumps to
  "the first row" mean the first body row; after a refetch a focused header cell keeps its
  column.
- **Jumps:** Home/End or ⌘←/⌘→ to the row's first/last cell; Ctrl+Home/Ctrl+End or ⌘↑/⌘↓ to
  the first/last row (macOS keyboards have no Home/End without Fn).
- **Enter:** follows a link; on a row or row header toggles it. Pages add their own Enter
  actions on their cells.
- The focus ring is MASTER §5's, inset (`ring-inset`) so sticky cells don't clip it.
- **After a refetch:** only if focus was inside the grid and no edit is open, focus returns to
  the same row (by category id; section and summary rows by kind and label) and column, or the
  nearest remaining row. A refetch triggered elsewhere (another card, sync) never moves focus
  into the grid.
  - **"Focus was inside the grid"** *(DEC-60; implemented by the kit under SO-3)*: the last
    element in the page to take focus was a row, a cell, or an element inside one (a cell's button
    or link, a widget). Focus that lands inside a cell by any route (a click on its button, a menu
    handing focus back) also moves the grid's roving focus to that cell. Focus counts as having
    **left** the grid when it moves to an element outside it, or to the page body while that
    element is still on the page (a click on blank page area). A window blur (switching apps) is
    not leaving: the element stays the active element. Focus only returns when the element that
    held it was removed by the grid's own re-render.
  - **⌘/Ctrl+Enter** in the grid does nothing (no link, no page action, no row toggle, no
    widget action); it is not stopped, so outer shortcuts still see it.

## The matrix

- **Summary rows** after a 2px `border-t`, from `BudgetMatrixDto.summary` (each a `BudgetSummaryRowDto {months, year}`):
  "Total ingresos" (`income`), "Total gastos" (`expense`; there is no separate total-expenses
  field), "Ahorro e inversión" (`saved`) and "Flujo libre" (`freeCashFlow`). `font-medium`, read-only,
  no drill-down. Budgets are per category (DEC-30 Q9), so "Ahorro e inversión" and "Flujo
  libre" have no plan: their Planificado and Diferencia cells show "—" in `muted-foreground`
  with a visually hidden "Sin presupuesto". A negative "Flujo libre" actual uses `destructive`
  + `CircleAlert` + visible "déficit".

### Month mode ("Mes", default)

Columns: Categoría · Planificado · Real · Diferencia (136px each; Real grows to fit
"crédito"), from `rows[i].months[m]` (`planned`, `actual`, `diff`) for the shown month (summary rows: `summary.<row>.months[m]`). The
stepper steps months; default the current month. Real cells drill down (`month`).

### Year mode ("Año")

- Columns: Categoría · Ene … Dic · Total — **actuals only** (DEC-30 Q11), 112px per month,
  Total 128px `font-medium`. Short month names from the i18n catalogue, with the full name as
  the column header's `aria-label`. Total is `rows[i].year.actual` (summary rows: `summary.<row>.year.actual`), from Rust (X-17);
  the UI never adds months.
- The stepper steps years and keeps the shared month (MASTER §5.4): the year shown is that
  month's year.
- When the shown year is the current year, the current month's header has `bg-accent` and
  `aria-current="date"`. "Copiar mes anterior"
  is hidden.
- Month cells drill down (`month`), Total cells too (`year`). Credits, archived styling and the
  summary rows (actuals only, "déficit" per month) work as in month mode. The "no plan yet"
  line is not shown in year mode.
- At 1024×700 the table scrolls horizontally behind the sticky column.

FR-BU-03's "% used" is not a column of this page (DEC-30 Q11 fixed the columns); it is an M2
follow-up for the nexus.

## Planificado cells (editing)

- A gridcell holding a button. On a leaf it shows `months[m].planned` (blank when `minor` is
  0). On a group it shows the roll-up (blank when its `minor` is 0) but edits the group's
  **own** line, `ownPlanned[m]`, with
  a `text-xs text-muted-foreground` hint under the input: "Monto propio del grupo; el total
  suma sus subcategorías." Archived rows are editable too; if Rust rejects a line on an
  archived category, that is its `VALIDATION`.
- **Accessible name:** "{display, or 'Sin monto'}, editar planificado de {categoría},
  {mes}" (on a group: "{roll-up display, or 'Sin monto'}, editar monto propio de {categoría},
  {mes}"): 'Sin monto' whenever the cell is blank.
- **Start:** Enter, double-click or typing a digit. The cell becomes a `MoneyInput` (MASTER
  §7.1, `h-8`) seeded with the line it edits — `months[m].planned.display` on a leaf,
  `ownPlanned[m].display` on a group, blank when that `minor` is 0 — text selected; typing a
  digit replaces it. While editing, every key goes to the input (arrows, Home and End move the
  caret).
- **Commit:** Enter, Tab / Shift+Tab (an override of "Tab leaves the grid" while editing) or
  blur sends `budget_set {period, categoryId, scope, amount}` with the text as typed; empty or 0
  deletes the line (DEC-30 Q9). Text unchanged from the seed sends nothing and closes the input
  (focus moves as on success). Esc cancels.
- **Saving:** the input keeps focus, read-only with `aria-busy`; no spinner, and no other cell
  can start an edit until Rust answers. Saved: the matrix refetches, the cell shows the new
  value, no toast, and **only then** focus moves: after Enter to this column's cell in the
  next editable row (the next visible category row: section and summary rows and the rows of
  a collapsed group are skipped); after Tab / Shift+Tab to the next/previous visible
  Planificado cell. Where there is none (the last or first editable row), focus stays on this
  cell. After a blur commit focus is wherever the user put it.
- **`VALIDATION`:** the input stays open with the typed text and has focus (it gets focus back
  after a blur commit), `aria-invalid`, `border-destructive`, and MASTER §7.2's cell error
  popover. Committing the same text again sends nothing and leaves the input, its error and
  the popover as they are; editing the text clears the error and closes the popover.
- **`NOT_IMPLEMENTED`:** the cell returns to its old value and MASTER §7.2's not-available
  toast shows; never `toast.error`.
- **Any other error:** the cell returns to its old value and `toast.error` (MASTER §7.2).

## Per lens (M3)

*(proposed, DEC-203)* — ruled by DEC-202 Q7 (each lens edits its own lines; Todo's planned cells
are read-only sums) on M2/DEC-30 Q9's views. Builder: U1 `feat/ui-lens-members` (DEC-204).

- **Two groups, two names** (X-205): the sidebar's lens switcher keeps the accessible name "Vista"
  (MASTER §5.1); this page's "Mes | Año" mode `ToggleGroup` is renamed "Periodo" ("Period"), so a
  screen reader never hears two "Vista" groups on Presupuesto *(proposed, DEC-203)*.
Everything not stated here is the matrix as above.

- **Reads:** `budget_matrix {year, view}` with the lens's view: Mío → `personal`, Hogar →
  `household`, Todo → `combined`. Real is that view's actual (DEC-200 Q2: in Mío a shared
  entry counts at my share, scaled in Rust); the page does no arithmetic.
- **Mío** — Planificado shows and edits **my personal lines**: `budget_set` with
  `scope: "personal"`. The partner's personal lines are never shown or edited ("my" is the
  member linked to this Mac, DEC-200 Q1).
- **Hogar** — Planificado shows and edits **household lines**: `budget_set` with
  `scope: "household"` (the M2 behaviour).
- **Todo** — Planificado shows the sum of household lines and my personal lines as Rust sends it
  (`combined`), **read-only**: the cell is a plain gridcell, not a button; Enter, double-click
  and digits do nothing on it; it keeps its place in the grid's arrow-key navigation. Its
  accessible name is "{display, or 'Sin monto'}, planificado de {categoría}, {mes}, solo lectura
  en Todo". Above the matrix (both modes), the notice line: ⓘ "En Todo, Planificado suma tus
  montos personales y los del hogar. Para editarlo, cambia a Mío (⌘1) u Hogar (⌘2)." —
  `text-sm text-muted-foreground`, Lucide `Info`, information (never `warning`), placed with the
  other-currency notes and staying put like them (R1).
- **Group own line:** in Mío and Hogar a group's cell edits that lens's own line, with the
  existing hint; in Todo the group shows its roll-up, read-only.
- **"No plan yet"** speaks of the lens's lines: in Mío "Aún no tienes presupuesto personal para
  {mes}…", in Hogar the M2 sentence, in Todo the M2 sentence without "Escribe un monto en
  Planificado" (nothing is editable there): "Aún no hay presupuesto para {mes}. Cambia a Mío u
  Hogar para escribir montos o copiar el mes anterior."
- **Copiar mes anterior** depends on C0b's `BudgetCopyInput.view` (Q-m3-design-system-4 → A;
  the merged contract has no such field and would drop it silently):
  - **Until C0b merges**, the page sends no `view` and keeps M2's Copiar as it is in Mío and
    Hogar: it copies household lines and my personal lines, and its toast counts every copied
    line (M2's text).
  - **Once C0b merges**, it copies only the lens's own lines (DEC-202 Q7: each lens edits its own
    lines), in Mío my personal lines, in Hogar household lines, sending `budget_copy_month
    {view}`, and its toast counts the lens's copied lines. If Rust answers `NOT_IMPLEMENTED`
    (C0b merged, K1 not yet), the not-available toast shows (MASTER §7.2) and nothing is copied. In Todo, where
  nothing is editable, it is `aria-disabled` (R4: never native `disabled`), described by
  (`aria-describedby`, MASTER §5.1 "Disabled with a reason") a visible `text-xs
  text-muted-foreground` reason line, "Cambia a Mío u Hogar para copiar." The line sits on its own
  row under the header row, its end aligned with Copiar's end edge, on one line
  (`whitespace-nowrap`): beside the button it wrapped to three lines at 1024 wide. Nothing in the
  header row moves when the line appears (DEC-223) *(proposed, DEC-203)*.
- **Diferencia** in each lens is Rust's `diff` for that view, rendered by the table below.

#### Focus (MASTER §7.3)

- A lens switch from the switcher keeps focus on the switcher (MASTER §5.1). A ⌘1–3 press from
  a Planificado or Real cell: the matrix swaps to "Cargando…" (R9 c), so focus moves to the page
  title (MASTER §5.1, "⌘1–3 with focus inside a region that swaps") and the cell is not restored
  *(proposed, DEC-203)*.
- **An edit open when the lens switches:** a click on the switcher blurs the input, which
  commits in the lens it was opened in (blur commit, as above); ⌘1–3 inside the input do nothing
  (the input holds the keys, MASTER §5.1). The commit's answer follows Late results.

#### Scrolling

- Grid page as above (R1): the matrix scrolls inside its region; the Todo notice line stays put
  above it; a switch keeps the region's scroll position, clamped.

#### Late results

- A matrix answer for the previous lens is dropped (MASTER §5.1, R9); the region shows
  "Cargando…" until the current lens answers (R9 c: changed from a control outside it).
  The lens is part of the cell identity R7 uses: an answer to a `budget_set` sent in another lens never
  lands on a cell of the current lens, even when category and month match *(proposed, DEC-203)*.
- A `budget_set` committed by the blur of a lens switch answers after the matrix it came from is
  gone: R7 — success changes nothing but the refetch (in the new lens); `VALIDATION` shows its
  field message as `toast.error` and no input reopens; focus does not move.
- One write at a time (R4, R5) holds across lenses: while a `budget_set` is in flight no cell of
  the new matrix can start an edit.

#### Accessibility (axe)

- The budget page's Vitest tests include an axe check in Mío (editable cells) and in Todo
  (read-only cells and the notice) (M9/DEC-903 Q8).

#### Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| read-only name | {monto o 'Sin monto'}, planificado de {categoría}, {mes}, solo lectura en Todo | {amount or 'No amount'}, planned for {category}, {month}, read-only in All |
| combined notice | En Todo, Planificado suma tus montos personales y los del hogar. Para editarlo, cambia a Mío (⌘1) u Hogar (⌘2). | In All, Planned adds up your personal amounts and the household's. To edit it, switch to Mine (⌘1) or Household (⌘2). |
| no plan (Mío) | Aún no tienes presupuesto personal para {mes}. Escribe un monto en Planificado o copia el mes anterior. | You have no personal budget for {month} yet. Type an amount in Planned or copy last month. |
| copy disabled (Todo) | Cambia a Mío u Hogar para copiar. | Switch to Mine or Household to copy. |
| mode group | Periodo | Period |
| no plan (Todo) | Aún no hay presupuesto para {mes}. Cambia a Mío u Hogar para escribir montos o copiar el mes anterior. | There is no budget for {month} yet. Switch to Mine or Household to type amounts or copy last month. |

## Diferencia cells — `VarianceCell`

Δ = planned − actual, computed in Rust (`diff`), shown as its `display` (signed: over budget is
negative). Icons are 12px Lucide; `ArrowDown`/`ArrowUp` stand for MASTER §7's ▼/▲ and mean
*actual below / above plan*. The state reads the row's `category.kind` and the **signs** of
`diff.minor` and `planned.minor` — sign checks only, no arithmetic. **First match wins:**

| # | State | When | Rendering |
|---|---|---|---|
| 1 | Unplanned | `planned.minor` is 0 | `muted-foreground`, no icon, visually hidden "sin presupuesto" |
| 2 | On plan | `diff.minor` is 0 | `muted-foreground`, no icon |
| 3 | Over budget | expense, `diff` negative | `destructive`, `CircleAlert`, visible `text-xs` "excedido" (MASTER §2) |
| 4 | Under budget | expense, `diff` positive | `success`, `ArrowDown`, visually hidden "bajo el presupuesto" |
| 5 | Income above plan | income, `diff` negative | `success`, `ArrowUp`, visually hidden "sobre lo planificado" |
| 6 | Income below plan | income, `diff` positive | `muted-foreground`, `ArrowDown`, visually hidden "bajo lo planificado" (not an error: pay may still arrive) |

"Total ingresos" and "Total gastos" use the same table with their kind. The sign is always
planned − actual, so an income row above plan reads "-$X" next to ▲; how that reads is an open
R1 item (X-18 F31/F32) and the page does not re-sign it. Every state has an
icon, a sign or a label besides color (MASTER §1.3).

## Copiar mes anterior

Outline button, month mode only: `budget_copy_month {from: <previous month>, to: <shown
month>, overwrite: false}` (the previous month comes from the period helper). It fills only
empty slots, so no confirmation (DEC-30 Q9). While running: disabled with `aria-busy`. The
command answers the number of lines written; Sonner default toast (no undo in M2): "Se
copiaron {n} montos de {mes anterior}" (singular "Se copió 1 monto…"), or "No había montos
nuevos para copiar" for 0. `NOT_IMPLEMENTED` → the not-available toast; other errors →
`toast.error` (MASTER §7.2).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` on the matrix region.
- **No plan yet** (month mode; every planned cell of the shown month has `minor` 0): the matrix
  still renders (it is the input) with one `text-sm text-muted-foreground` line above it: "Aún
  no hay presupuesto para {mes}. Escribe un monto en Planificado o copia el mes anterior."
- **Not yet available** (the read answers `NOT_IMPLEMENTED`): the region shows the Hourglass
  block; the mode toggle, stepper and "Copiar mes anterior" are disabled.
- **Load error:** `ErrorAlert` with the per-code copy and an outline "Reintentar".
