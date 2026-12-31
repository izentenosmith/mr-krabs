# Page: Resumen (dashboard)

Overrides and extends [MASTER.md](../MASTER.md) for the dashboard (FR-RP-02, FR-RP-03; DEC-29
Q6–Q8). Data: `report_cash_flow` → `CashFlowDto` (monthly) and `report_spending` →
`BreakdownDto` (C0 contract as of #37 `69f7842`).
Charts follow MASTER §8 and §8.1; rules marked **(shared)** are budget.md's report-grid rules.

## Layout

```
Resumen                                              ‹ Noviembre 2026 ›
┌──────────────────────────────────────────────────────────┐
│ Flujo libre                                              │
│ $1.020.670                                               │
│ $85.300 más que en octubre                               │
│ ──────────────────────────────────────────────────────── │
│ Ingresos          Gastos              Ahorro e inversión │
│ $2.650.000        $1.379.330          $250.000           │
│ Igual que en      $85.300 menos       9,4 % de los       │
│ octubre           que en octubre      ingresos           │
└──────────────────────────────────────────────────────────┘
┌ Presupuesto del mes · noviembre 2026 ──────────────────────────────┐
│ below, "Presupuesto del mes"                                       │
└────────────────────────────────────────────────────────────────────┘
┌ Próximos · 30 días ────────────────────────────────────────────────┐
│ below, "M4: Próximos"                                              │
└────────────────────────────────────────────────────────────────────┘
┌ Flujo de caja · dic 2025 – nov 2026 ──────────── [Gráfico | Tabla] ┐
│ ⓘ other-currency notes for dic 2025 – nov 2026, if any              │
│ ■ Ingresos  ■ Gastos  ■ Ahorro e inversión  ─● Flujo libre         │
│   ▮   ▮   ▮   ▮ …                                       above zero │
│ ──────────────────────────────────────────────────── 0             │
│   ▮   ▮   ▮   ▮ …   (gastos next to zero, ahorro below) below zero │
└────────────────────────────────────────────────────────────────────┘
┌ Gastos por grupo · noviembre 2026 ──────────────────────────────────┐
│ Comida          ████████████  $655.000   27,2 %                    │
│ Gastos fijos    █████████     $520.000   21,6 %                    │
└─────────────────────────────────────────────────────────────────────┘
```

- **Header row:** MASTER §5.4 with the period stepper (months; default the current month).
  The page reads the lens (MASTER §5.1). This page has no primary button (MASTER §5).
- The **shown month** (the stepper's) drives everything: the tiles and "Gastos por grupo" show
  it (`report_spending {from: m, to: m}`); the chart shows the 12 months ending with it
  (`report_cash_flow {from, to}`, the window from the period helper, MASTER §5.4).
- Sections stack vertically, 24px apart, each a `Card` (border, no shadow, `p-4`); title
  `text-base font-semibold`, the period after it, its dot included, in `text-sm text-muted-foreground`
  *(approved, Design/DEC-1065)*.
- **Other-currency notes (shared, budget.md):** the cash-flow card shows its DTO's notice naming its
  12-month window; "Gastos por grupo" shows its own, naming the month. The tiles show none (the
  cash-flow DTO's count spans 12 months, not the tile's month).

## Stat tiles

*(One card with a main figure, and the change: approved by the owner, 2026-12-31; not built. Until then, four equal cards.)*

One card. **Flujo libre** is the main figure, first and alone on its row (§3 hero figure). Under it, after a `border`
line, Ingresos, Gastos and Ahorro e inversión share one row in three equal columns, each a caption
(`text-xs text-muted-foreground`) over its amount (`text-xl font-semibold tabular-nums`). An amount never truncates: when
three don't fit, the columns stack.

Every value is in `foreground`: the shown month's `CashFlowMonthDto` `display` as received (no sign added or removed).
The caption names the kind, so tiles follow MASTER §2's "Report grids" rule: no income color.

| Tile | Value | Extra |
|---|---|---|
| Ingresos | `income` | — |
| Gastos | `expense` | a negative `minor` is a credit (shared rule: visible "crédito") |
| Ahorro e inversión | `saved` | second line `text-xs text-muted-foreground` "{tasa} de los ingresos" with `savingsRate.display` (a `PercentDto`); when `savingsRate` is `null` (no income) the whole line is "—" |
| Flujo libre | `freeCashFlow` | negative `minor`: `destructive` + `CircleAlert` + visible "déficit" |

- **Change:** one `text-xs text-muted-foreground` line under Flujo libre, Ingresos and Gastos. It has no colour and no
  arrow, because more spending isn't always bad. Ahorro e inversión keeps its share of income instead.
- **The current month isn't over**, so it is compared with the whole of last month only once it ends. Until then the line
  isn't shown.
- With no movements in the month before, the line isn't shown.
- The existing rules for "déficit", "crédito" and a missing share of income don't change.

| Key | es-CL | en |
|---|---|---|
| more | {monto} más que en {mes} | {amount} more than in {month} |
| less | {monto} menos que en {mes} | {amount} less than in {month} |
| same | Igual que en {mes} | Same as in {month} |

The change arrives from Rust for each month of `report_cash_flow`: the unsigned amount, and whether it is more, less or
the same. It is absent when there is nothing to compare. The UI subtracts nothing.

Percentages arrive as `PercentDto {bp, display}` formatted in Rust (X-17); the UI shows
`display` in the active language (MASTER §9) and never formats `bp`. FR-RP-02's "net" (income − expense) is not a tile: DEC-29 Q7
defines free cash flow as the month's bottom line; a separate net is an M2 follow-up for the
nexus if the owner wants it.

## Presupuesto del mes

*(approved by the owner, 2026-12-31; not built)*

**Presupuesto del mes** is a `SectionCard` after the tiles and before Próximos. It follows the stepper and the lens.

```
┌ Presupuesto del mes · diciembre 2026 ─────────────────────┐
│ Quedan $240.000 de $1.137.000                             │
│ ███████████████████████░░░░░░░                            │
│ Supermercado                        ⊘ −$38.200 excedido   │
│ Luz                                 ⊘ −$3.800 excedido    │
│ Ver presupuesto                                           │
└───────────────────────────────────────────────────────────┘
```

- **It counts only categories with a budget**, so spending nobody planned doesn't use up the rest. A line says how much was
  spent outside it, when there is any: "{monto} en categorías sin presupuesto".
- **First line** (`text-sm`): "Quedan {resto} de {planificado}". Over the total: "Excedido en {monto} de {planificado}", in
  `destructive` with `CircleAlert`.
- **Bar:** 8px, `rounded-full`, `primary` on a `muted` track with a border; `destructive` when over. It is decorative
  (`aria-hidden`), because the line above says the same. Its length comes from Rust's percentage, as in "Gastos por grupo".
- **Rows:** up to three categories over budget, largest excess first, in Rust's order. The amount is drawn by
  `VarianceCell`. A name opens that category's movements in the month. With more than three, "y {n} más".
- "Ver presupuesto" is a ghost small link, as "Ver recurrentes". It opens Presupuesto on the same month.
- **No budget in the month:** "Aún no hay presupuesto para {mes}." and the same link. Other states follow MASTER §7.2.
- **Focus:** the card never takes it; its links follow R13. **Scrolling:** window scroll. **Late results:** a step or a lens
  switch swaps the body to "Cargando…" (R9 c); a refetch keeps the data.

| Key | es-CL | en |
|---|---|---|
| title | Presupuesto del mes | This month's budget |
| left | Quedan {resto} de {planificado} | {left} left of {planned} |
| over | Excedido en {monto} de {planificado} | Over by {amount} of {planned} |
| unplanned | {monto} en categorías sin presupuesto | {amount} in categories with no budget |
| more | y {n} más | and {n} more |
| see budget | Ver presupuesto | See budget |
| empty | Aún no hay presupuesto para {mes}. | There is no budget for {month} yet. |

**Data:** a report for one month and one view, not written yet: the planned total, what is left or exceeded, the percentage
used, the spending with no budget, and the categories over budget, sorted and counted. It never counts a group and its
children twice.

## Cash flow chart

- **Form:** one bar group per month on a shared zero baseline (MASTER §8): **Ingresos**
  (`chart-1`), **Gastos** (`chart-2`) and **Ahorro e inversión** (`chart-3`) share one stack with
  **sign-split stacking** (Recharts `stackOffset="sign"`): positive coordinates stack up from
  zero, negative ones down, so Gastos sits next to the baseline below zero with Ahorro under
  it, and a positive Ahorro (a net withdrawal) stacks above Ingresos instead of overlapping
  Gastos. Stacked segments are square (no end radius, an exemption from MASTER §8's 4px), so
  no sign is read to place a radius; the 2px `card` gap still separates them. **Flujo libre** is a line in `foreground`
  (2px) with 8px dot markers ringed 2px in `card`: a different mark, so it never depends on
  color.
- **Plot values (X-17):** each month's `plot: CashFlowPlotDto {income, expense, saved,
  freeCashFlow}` carries Rust-computed signed coordinates (inflows positive, outflows
  negative, so a net withdrawal from savings rises above zero as money coming in). The UI
  passes `Number(plot.<series>.minor)` to the chart library as an opaque coordinate and does
  nothing else with it; every number a person reads is the month's display amounts.
- **Marks:** MASTER §8; bar width 60% of the band.
- **Axes:** x = short month names from the i18n catalogue (`text-xs text-muted-foreground`),
  the **shown** month `font-semibold`. No y-axis tick labels (MASTER §8). The zero baseline is
  1px `muted-foreground`.
- **Focused month vs shown month.** The shown month is the stepper's (bold label). The
  **focused** month is the keyboard cursor. The guide (a 1px dashed vertical line in
  `muted-foreground` through the band, MASTER §8's one guide) and the tooltip are drawn on one
  band: the hovered band while the pointer is over the plot, else the focused month while the
  plot has focus, else none. No fill is drawn behind marks.
- **Keyboard and screen reader:** the plot is `role="group"` with `aria-roledescription` and
  `aria-label` from the i18n catalogue (es-CL "gráfico"), one tab stop (`tabindex="0"`, focus
  ring). On focus the focused month is the shown month. ← → move the focused month,
  Home/End (⌘←/⌘→) jump to the ends, Esc hides the tooltip. Enter makes the focused month the
  shown month (as the stepper would): the card keeps the previous data on screen while the new
  window loads (no "Cargando…" swap), focus stays on the plot, and the focused month stays the
  same month (now the last band). The tiles keep their values with `aria-busy` meanwhile.
  If the new window fails (`ErrorAlert` or the Hourglass block replaces the plot), focus moves
  to the card's "Reintentar" button, or for `NOT_IMPLEMENTED` to the stepper. A stepper change
  shows "Cargando…" as usual (focus is not in the plot). A visually hidden `aria-live="polite"` region announces the
  tooltip's text on every keyboard move (the stepper's live region stays silent for this
  change). The `aria-label` describes the shown month: "Flujo de caja de
  {mes inicial} a {mes final}. {mes}: ingresos {x}, gastos {y}, ahorro e inversión {z}, flujo
  libre {w}. Usa las flechas para recorrer los meses o abre la vista de tabla." Hover shows the
  tooltip for the hovered band without moving the keyboard's focused month and without
  announcing. If a screen reader keeps the arrow keys, the table view is the path.
- **Tooltip** (`bg-popover`, border, `shadow-md`, `text-xs`): month and year, then the four
  values with their swatches, and the savings rate (or "—").
- **Legend:** always visible above the plot, left-aligned: 10px rounded swatch (a short line
  with a dot for Flujo libre) + label in `text-xs text-foreground`.
- **Table view:** a `ToggleGroup` "Gráfico | Tabla" in the card header swaps the plot for a
  table of the same series, with a visually hidden `<caption>` "Flujo de caja, {mes inicial} a
  {mes final}": rows = months (oldest first, `th scope="row"`), columns Mes ·
  Ingresos · Gastos · Ahorro e inversión · Flujo libre · Tasa de ahorro; amounts right-aligned
  per MASTER §3; the choice is per window.

## Gastos por grupo

- The rows of `BreakdownDto` whose `category.depth` is 0 (top-level expense groups, rolled up,
  FR-BU-08), in the DTO's order: largest amount first (X-17). One series, every value directly
  labelled, so no legend and no tooltip (MASTER §8 exemptions).
- A `<table>` with a visually hidden `<caption>` "Gastos por grupo, {mes}", column headers
  (visually hidden) Grupo · Monto · Porcentaje:
  - **Grupo:** `<th scope="row">`, `text-sm`, 180px, truncate with the full name in DEC-247's tooltip;
    its content is a link (shared drill-down, `month`) whose text is the group name and whose
    accessible name adds ", ver gastos de {mes}" — a stated departure from the shared
    amount-first name, because here the amount has its own cell.
  - **Monto:** the bar, then `amount.display` (right-aligned, `tabular-nums`), plus "crédito"
    when negative (shared rule).
  - **Porcentaje:** `share.display` (a `PercentDto`) in the active language, or "—" when `share` is `null`
    (`text-muted-foreground`).
- **The bar** (decorative, `aria-hidden`) is `chart-2` (the "Gastos" color, so color follows the
  entity across the page), 12px tall, 4px radius at its end, no track, in a fixed-width track
  area at the start of the Monto cell. Its length is `share.bp` set as a CSS variable:
  `width: min(calc(var(--share-bp, 0) * 0.01%), 100%)`. CSS draws it; TS does no arithmetic.
  A `null` share or a negative amount (a credit, shared) renders **no bar element**.

## States (MASTER §7.2)

Per card: "Cargando…" with `aria-busy`. **No amounts** (every amount in that card's DTO has
`minor` 0 **and** its `excluded` is empty): the `Inbox` block "No hay montos en este período."
with an outline small link-button "Ir a Transacciones" (there is no page primary to point at).
`NOT_IMPLEMENTED`: the Hourglass block. Load error: `ErrorAlert` + "Reintentar". One card
failing does not hide the others; the tiles follow the cash-flow card's state.

---

# M4: "Próximos" (report_upcoming)

> **Status:** approved (M4/DEC-115; DEC-104 Q11). Builder: U2
> `feat/ui-recurring` (DEC-105).

DEC-103 Q7. Data: `report_upcoming {days}` → C0's upcoming DTO (field names are C0's). Kit:
`usePeriodNames`, `notAvailableToast`. Amount text follows `pages/recurring.md` ("Amount text":
exact, "≈ … ± …", "{mín} – {máx}", all Rust `display`).

## Layout

```
┌ Próximos · 30 días ───────────────────────────────────────────────┐
│ ⏱ Atrasado  5 nov   Arriendo             Gasto fijo  $650.000      │
│             12 dic  Luz                  Gasto fijo  $35.000 – $60.000 │
│             15 dic  Visa Banco — pago    Tarjeta     $412.300      │
│             15 dic  Refrigerador 3 de 6  Cuota       $104.500      │
│             20–25 dic Sueldo             Ingreso   ≈ $3.000.000 ± 5,0 % │
│                                              Ver recurrentes →     │
└────────────────────────────────────────────────────────────────────┘
```

- A `Card` placed **after Presupuesto del mes and before the cash-flow chart** (it is about what to do
  now) *(approved, M4/DEC-115)*. Title "Próximos" + `text-sm text-muted-foreground` "· {n} días".
- `days` = 30 *(approved, M4/DEC-115)*; the card does not follow the period stepper
  (it is always "from today"), and says so by its title.
- Rows (36px, or at least 52px when a Cuota row has its second line, MASTER §4; `text-table`), in Rust's order (overdue first, then by date, DEC-103 Q7): date
  (a window shows "{d1}–{d2} {mes}", or "{d1} {mes1}–{d2} {mes2}" across months). An occurrence
  whose date has passed but whose window is still open is **due**, not overdue: it is listed with
  its window, after the overdue rows (a requirement on P1's `report_upcoming`, matching
  Recurrentes' overdue rule); name, kind (icon + label: Gasto fijo `Receipt`, Suscripción
  `RefreshCw`, Ingreso `Banknote` (Design/DEC-1008), Transferencia `ArrowLeftRight` (DEC-108), Tarjeta
  `CreditCard` for a card's next due date with what is left to pay of that statement,
  Cuota `CalendarClock` for an installment due — named "{compra} {k} de {n}"), amount right-aligned `tabular-nums`. Overdue rows: `Clock` + "Atrasado" in `warning`, as
  Recurrentes.
- **A card's overdue debt is one row of its own** (X-116, owner ruling 2026-12-23; replaces
  M4/DEC-133's amount): "Atrasado", dated on the due date of the oldest statement still unpaid,
  with everything unpaid on the statements past their due date. It has the same name and kind as
  the next payment, which shows only its own part, so no debt is listed twice. A card and its
  linked USD section each have their own row, in their own currency. An archived card has none
  (M4/DEC-135).
- **A card installment is part of that card's payment** (the billed amount includes the
  installments due that month, DEC-102 Q4), so a Cuota row whose card's payment is also listed
  shows, under its name, `text-xs text-muted-foreground` "Incluida en el pago de {tarjeta}." and
  its amount in `muted-foreground` (an override of MASTER §2's report rule below, approved with
  the rest of this bullet), so the list is not read as two debts. Which card a Cuota
  belongs to and whether its payment is in the list come from P1's item (a requirement on P1);
  the UI never compares amounts or dates. *(approved, M4/DEC-115)*
- At most 8 rows *(approved, M4/DEC-115)*; when Rust returns more items, a last line `text-xs text-muted-foreground` "y {n}
  más", n being the items not shown (a count of list items, not money).
- Each row's name is a link: rules → Recurrentes, a card's due date and installments → that
  card's page (`pages/cards.md`). Under the list, a ghost small link "Ver recurrentes".
- **Not money in a report grid:** amounts are `foreground` as MASTER §2's report rule; income is
  not colored.

## States (MASTER §7.2)

- Loading: "Cargando…" with `aria-busy` in the card. Empty: `text-sm text-muted-foreground`
  "Nada pendiente en los próximos {n} días." (no Inbox block: the card is not the page's main
  content). `NOT_IMPLEMENTED`: the Hourglass block in the card. Load error: `ErrorAlert` +
  "Reintentar". One card failing never hides the others (as M2's cards).

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title | Próximos | Upcoming |
| days | · {n} días | · {n} days |
| overdue | Atrasado | Overdue |
| kind card / installment / transfer | Tarjeta / Cuota / Transferencia | Card / Installment / Transfer |
| installment in card payment | Incluida en el pago de {tarjeta}. | Included in the {card} payment. |
| kind bill / subscription / income | Gasto fijo / Suscripción / Ingreso | Bill / Subscription / Income |
| window date | {d1}–{d2} {mes} / {d1} {mes1}–{d2} {mes2} | {month} {d1}–{d2} / {month1} {d1}–{month2} {d2} |
| card due name | {tarjeta} — pago | {card} — payment |
| installment name | {compra} {k} de {n} | {purchase} {k} of {n} |
| more | y {n} más | and {n} more |
| see recurring | Ver recurrentes | See recurring |
| empty | Nada pendiente en los próximos {n} días. | Nothing pending in the next {n} days. |

## Keyboard

- Plain list: each row's link is a tab stop, then "Ver recurrentes". No roving focus.

## Focus (MASTER §7.3)

- The card never takes focus by itself. A refetch (after a post on Recurrentes, sync) keeps focus
  on the same row's link by its item id if focus was inside the card, else the nearest row, else
  "Ver recurrentes" (R10, R11 a); with no rows left, "Ver recurrentes" stays and takes it.
- Its links navigate from content: focus lands on the new page's title (MASTER §7.3 R13).
- When the card swaps to "Reintentar" while focus was in it, focus moves to "Reintentar" (as
  dashboard.md's chart rule).

## Scrolling

- Window scroll, as the rest of Resumen (R1); the card never scrolls inside (8 rows at most).

## Late results

- The card is independent of the stepper, so a step never refetches it; every refetch has the same
  input (`days`), so the previous rows stay under `aria-busy` while it loads (R9 a), and only the
  latest answer is shown.

## M3

- **Lens (M3):** every card reads the lens (MASTER §5.1) as its report's `view`; a switch follows
  MASTER §5.1 (focus stays on the switcher; each card drops the previous lens's answer, R9).
  Próximos asks `report_upcoming {view}` (C0's `UpcomingQuery.view`, default `combined`) and lists
  the items whose account is in the lens (DEC-202 Q7). *(approved, M3/DEC-219)*
- **Member filter on spending** (DEC-201 Q6): with two members, the spending card's header gains a
  native `<select>` "Miembro" ("Todos" and each member; en "Member", "Everyone") sending
  `report_spending {memberId}` (C0's `SpendingQuery.memberId`: entries attributed to that member,
  as K1 defines it). It is the card's own input: changing it keeps focus on the select and the
  plot keeps its data with `aria-busy` until the answer (R9 b); an answer for a previous member is
  dropped. Not URL state. *(approved, M3/DEC-219)*
- **Member filter: details** (X-203; builder U2) *(approved, M3/DEC-219)*:
  - The spending card is "Gastos por grupo". The select sits at the end of the card's header row,
    after the title, `h-8`, named by a visually hidden `<label>` "Miembro"; its options come from
    `app_bootstrap`'s `members` (no dot: a native `<option>` has no colour), "Todos" first and
    selected by default.
  - With one member, or while `app_bootstrap` is pending or failed, the select is not rendered and
    the card asks without `memberId` (today's behaviour).
  - The choice survives a lens switch and a month change (the card's state while the page is
    mounted); leaving Resumen resets it to "Todos".
  - While a member is chosen: the table's caption reads "Gastos por grupo de {miembro}, {mes}";
    each group's drill-down link also carries the member (`memberId=`, the Transacciones member
    filter), so its total matches the row; the "No amounts" state reads "No hay gastos atribuidos
    a {miembro} en este período." with the same "Ir a Transacciones" link-button, carrying
    `memberId`.
  - The tiles and the cash-flow chart are never filtered by member: only this card reads
    `memberId`.
- **Copy (M3)** *(approved, M3/DEC-219)*:

| Key | es-CL | en |
|---|---|---|
| member filter | Miembro | Member |
| all members | Todos | Everyone |
| caption by member | Gastos por grupo de {miembro}, {mes} | Spending by group for {member}, {month} |
| empty by member | No hay gastos atribuidos a {miembro} en este período. | No spending attributed to {member} in this period. |

- **Focus (M3):** *(approved, M3/DEC-219)* a switch from the switcher keeps focus there. Each card
  swaps only its body to "Cargando…"; its header (title, and on spending the member select)
  stays. A ⌘1–3 press from a card's body follows MASTER §5.1 (focus moves to the page title); from
  a header control it does not move focus. The member select keeps focus on change.
- **Scrolling (M3):** *(approved, M3/DEC-219)* a lens switch keeps the window's scroll position (R1), clamped.
- **Late results (M3):** *(approved, M3/DEC-219)* each card drops an answer for a previous lens or member (R9); the
  member select's answer keeps the plot with `aria-busy` (R9 b).
- **Accessibility (axe, M3):** *(approved, M3/DEC-219)* the dashboard's Vitest tests include an axe check with two
  members and the member select shown (M9/DEC-903 Q8).
