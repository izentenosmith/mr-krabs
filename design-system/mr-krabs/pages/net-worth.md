# Page: Patrimonio (net worth)

> **Status:** approved (M4/DEC-115; DEC-104 Q11). Builder: U3
> `feat/ui-fx-networth` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for net worth (FR-RP-04; DEC-103 Q9, DEC-100 Q3,
ADR-0014). Data: `report_net_worth {from, to, view}` → C0's net-worth DTO (field names are C0's):
one point per month end (today for the current month) with assets, liabilities and net worth as
`MoneyDto`s, Rust-computed plot values (X-17), and the `converted` / `excluded` lists. Charts
follow MASTER §8 and §8.1; the plot's keyboard and the table toggle are `pages/dashboard.md`'s
cash-flow chart rules, reused. Kit: `PeriodStepper`, `usePeriodNames`, `ExcludedNotice` (budget.md
notes), `notAvailableToast`.

## Layout

```
Patrimonio                                            ‹ Noviembre 2026 ›
┌ Activos ─────────────┬ Pasivos ─────────────┬ Patrimonio neto ─────┐
│ $48.200.000          │ $31.900.000          │ $16.300.000          │  tiles (shown month)
└──────────────────────┴──────────────────────┴──────────────────────┘
┌ Patrimonio neto · dic 2025 – nov 2026 ─────────────── [Gráfico | Tabla] ┐
│ ⓘ 2 cuentas en USD convertidas con la última tasa a cada fecha.        │
│        ●───●───●──●───●───●───●──●───●───●───●───●                    │
│ ───────────────────────────────────────────────────── 0               │
│ dic  ene  feb  mar  abr  may  jun  jul  ago  sep  oct  nov             │
└────────────────────────────────────────────────────────────────────────┘
```

- **Header row** (MASTER §5.4) with the period stepper (months; the shared shown month, default
  the current month). No primary button.
- **Lens (M3):** the page reads the lens (MASTER §5.1) as `report_net_worth {view}`
  *(approved, M3/DEC-219)*: net worth counts the accounts in view at full balance (DEC-202 Q7) —
  Mío: my personal accounts, my "Por cobrar" included; Hogar: household accounts; Todo: every
  account, both members' "Por cobrar" included. What one member owes the other is not net worth
  in any lens: it lives on Liquidar cuentas (`pages/settle-up.md`). A lens switch follows MASTER
  §5.1 (focus stays on the switcher; the previous lens's answer is dropped, R9).
- **Range:** the 12 month-end points ending with the shown month (`from`/`to` from the period
  helper's `monthWindow`, MASTER §5.4). *(approved, M4/DEC-115: 12 points, as
  Resumen's cash flow.)*
- **Tiles** (three `Card`s on Resumen's tile grid: two columns while the content area is under
  1280px wide, so two + one at 1024×700; three in one row from 1280px):
  Activos, Pasivos, Patrimonio neto of the shown month's point, MASTER §3 hero figure,
  `foreground`, `display` as received. Liabilities arrive as Rust signs them; the UI adds no sign.
  A negative net worth is shown as received in `foreground` (it is a fact, not an error: MASTER
  §1.2).
- **Chart card** "Patrimonio neto · {mes inicial} – {mes final}", the period in `text-sm
  text-muted-foreground` as on Resumen's cards *(approved, Design/DEC-1016)*, with the "Gráfico | Tabla"
  `ToggleGroup` (the page's view switcher; per window).
  - **Plot:** one line, Patrimonio neto, `chart-1`, 2px, 8px markers with a 2px `card` ring
    (MASTER §8 net worth → line). A single series: no legend (§8 exemption; the card title names
    it). Coordinates are the DTO's plot values passed as `Number(minor)` and nothing else (§8,
    X-17). A 1px `muted-foreground` zero reference line at coordinate 0 when the chart's domain
    includes it (the library's domain, no arithmetic in TS); no y-axis tick labels.
  - **x-axis:** short month names (`usePeriodNames().short`), the shown month `font-semibold`; the
    current month's point is "hoy" in the tooltip.
  - **Tooltip** (`bg-popover`, border, `shadow-md`, `text-xs`): "{mes} {año}" (or "Hoy, {día}"),
    then Activos, Pasivos, Patrimonio neto.
  - **Keyboard and screen reader:** exactly dashboard.md's plot rules (one tab stop, ← → / Home /
    End move the focused month, Enter makes it the shown month and keeps the data while the new
    window loads, Esc hides the tooltip, the polite live region announces the tooltip). The
    `aria-label`: "Patrimonio neto de {mes inicial} a {mes final}. {mes}: activos {x}, pasivos
    {y}, patrimonio neto {z}. Usa las flechas para recorrer los meses o abre la vista de tabla."
  - **Table:** visually hidden `<caption>` "Patrimonio, {mes inicial} a {mes final}"; rows =
    months oldest first (`th scope="row"`), columns Mes · Activos · Pasivos · Patrimonio neto,
    amounts right-aligned (MASTER §3).
- **Notes:** budget.md's other-currency notes, above the plot, in their **account** wording (net
  worth converts balances, not postings, DEC-103 Q9), each `{n}` being the DTO's count of
  accounts for that currency over the whole range: "{n} cuentas en {moneda} sin convertir en
  algunos meses del período (sin tasa). No se incluyen en esos totales." + "Agregar tasas", and
  "{n} cuentas en {moneda} convertidas con la última tasa a cada fecha." One wording each; the
  table view shows which months they affect only through their totals.
- What counts (shown nowhere as text; for the reviewer): archived accounts keep their history;
  cards owe their future installments (DEC-103 Q9).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in the tiles and the chart card.
- **No accounts with a balance** (Rust's empty flag on the DTO, a requirement on C0/F2; the UI
  never compares amounts): `Inbox` block "Aún no hay saldos para mostrar. Crea una cuenta con su saldo inicial."
  with an outline small "Nueva cuenta" (opens the M1 account dialog; there is no page primary).
- **Not yet available:** the Hourglass block replaces tiles and chart; the stepper is disabled.
- **Load error:** `ErrorAlert` + outline "Reintentar".

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav | Patrimonio | Net worth |
| assets / liabilities / net | Activos / Pasivos / Patrimonio neto | Assets / Liabilities / Net worth |
| chart title | Patrimonio neto · {desde} – {hasta} | Net worth · {from} – {to} |
| chart / table | Gráfico / Tabla | Chart / Table |
| today | Hoy, {día} | Today, {day} |
| aria label | Patrimonio neto de {desde} a {hasta}. {mes}: activos {x}, pasivos {y}, patrimonio neto {z}. Usa las flechas para recorrer los meses o abre la vista de tabla. | Net worth from {from} to {to}. {month}: assets {x}, liabilities {y}, net worth {z}. Use the arrow keys to move between months or open the table view. |
| caption | Patrimonio, {desde} a {hasta} | Net worth, {from} to {to} |
| col month | Mes | Month |
| not converted (accounts) | {n} cuentas en {moneda} sin convertir en algunos meses del período (sin tasa). No se incluyen en esos totales. | {n} {currency} accounts not converted in some months of the period (no rate). They are not in those totals. |
| converted (accounts) | {n} cuentas en {moneda} convertidas con la última tasa a cada fecha. | {n} {currency} accounts converted at the latest rate on or before each date. |
| add rates | Agregar tasas | Add rates |
| empty | Aún no hay saldos para mostrar. Crea una cuenta con su saldo inicial. | No balances to show yet. Create an account with its opening balance. |
| new account | Nueva cuenta | New account |

## Keyboard

- dashboard.md's plot keyboard (above). The stepper as MASTER §5.4. No page shortcuts.

## Focus (MASTER §7.3)

- Enter on the plot: as dashboard.md (focus stays on the plot; on failure it moves to
  "Reintentar"). For `NOT_IMPLEMENTED` the stepper is disabled here, so focus goes to the page
  title (R11 d) — an override of dashboard.md's "to the stepper", which stays enabled on Resumen.
- Enter on the plot into a window that answers empty (Rust's empty flag, the "No accounts with
  a balance" state) *(approved, DEC-127; F80)*: the empty block replaces the plot, so focus moves
  to the page title (R11 d), as built — not to the block's "Nueva cuenta" (Enter asked to see a
  month, not to create an account) and not to the stepper (it stays enabled, but R11 has no
  stepper step).
- "Agregar tasas" navigates from content: focus lands on Tasas de cambio's title (R13).
- Toggling Gráfico / Tabla keeps focus on the toggle.
- "Nueva cuenta" from the empty state: cancel → back to it (R11 b). Saved (R6, DEC-112): once
  the refetch answers, the page title when the page left the empty state (R11 d: the new account
  has no row here), else back to "Nueva cuenta".
- A refetch (sync, a new rate) never moves focus (R10); with focus on the plot, the focused month
  stays the same month.

## Scrolling

- Window scroll (R1: not a grid page). The table view has at most 12 rows: no virtualization.

## Late results

- **Stepper moved again before the answer:** only the shown month's window is drawn (R9). A new
  window asked by Enter on the plot (inside the region) keeps the previous data with `aria-busy`
  until it arrives (R9 b), and so do the tiles, which follow the same shown month: one Enter
  changes both, and neither flashes *(an override of MASTER §7.3 R9 for the tiles, which are
  outside the plot; approved, M4/DEC-115)*; a month asked by the stepper (outside)
  shows "Cargando…" in both (R9).
- **Rates added while the page is open** (Tasas de cambio in another window, sync): the next
  refetch moves accounts from the no-rate line to the converted one and changes the totals;
  nothing else moves (R10).
