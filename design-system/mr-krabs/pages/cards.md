# Page: Tarjeta (card page) and the card fields of the account form

> **Status:** approved (M4/DEC-115; DEC-104 Q11). Builder: U1
> `feat/ui-cards-dialog` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for credit cards (FR-AC-02, FR-AC-04; DEC-102
Q4, DEC-100 Q2, DEC-102 Q5). Data: `account_get` / `account_create` / `account_update` with the
card fields of `AccountInput` (`creditLimit`, `statementDay`, `dueDay`, `linkedAccountId`),
`card_summary {accountId, asOf?}`, `settings_get` (C0 contract; field names are C0's). Everything
the card page shows is derived in Rust and arrives as `display` strings (nothing is stored,
DEC-102 Q4; no money or date arithmetic in TS, CLAUDE.md rule 5). Kit pieces used:
`ReportAmount`, `notAvailableToast`, `usePeriodNames`.

## Account form: card fields

Shown only while **Tipo** is "Tarjeta de crédito"; hidden fields are not sent (an account of
another kind has none, schema CHECK). Under the M1 fields, a `text-sm font-medium` caption
"Tarjeta de crédito", then (MASTER §7.1):

```
Tarjeta de crédito
Cupo total            [   2.000.000] CLP
Si es la sección en dólares de otra tarjeta, déjalo vacío: se usa el cupo de la tarjeta en pesos.
Día de facturación [20 ▾]      Día de pago [ 5 ▾]
Sección en dólares [Visa Banco USD ▾]
```

- **Cupo total** — `MoneyInput` in the account's currency, optional (empty = no limit). The hint
  above shows only when the currency is not the base currency.
- **Día de facturación** and **Día de pago** — native `<select>`s: "—" (not set) and 1–31. A day
  past a month's end means that month's last day (Rust clamps, DEC-102 Q4); the hint under them
  reads "Si el mes es más corto, se usa su último día."
- **Sección en dólares** — shown only when the account's currency is the base currency: a native
  `<select>` of the household's live USD `credit_card` accounts (other than this one), plus
  "Ninguna" (default). It sends `linkedAccountId` on the CLP card, pointing at the USD account.
  A USD card that is already some card's section is still listed; Rust rejects a second link
  with `VALIDATION` under this field. *(approved, M4/DEC-115: the link lives on the
  CLP card and the USD section uses the CLP card's limit and days; DEC-102 Q4 left the
  direction open and DEC-115 fixes it — cross-slice requirement on K1/C0.)*
- `VALIDATION` on a card field shows under it (`statementDay`/`dueDay` outside 1–31, limit < 0,
  link to itself or to a non-card), as MASTER §7.1. Changing **Tipo** away from card clears the
  four fields.

## Layout — card page

Route `/cards/{accountId}` for a CLP card or a USD card linked to no CLP card, reached from the
card's row in the sidebar (MASTER §5.1; a linked USD section's row opens its CLP card's page).
Links to a card page carry the CLP card's id (a requirement on K1/P1: an item on a linked USD
section names its CLP card). As a fallback for an old or hand-typed URL, `/cards/{id}` with the
id of a linked USD section redirects, replacing history, to its CLP card's page. *(approved,
M4/DEC-115)*
Not a grid page: the window scrolls.

```
Visa Banco · ••4242                         [Ver movimientos] [Editar tarjeta] [+ Nueva compra en cuotas]
┌ Facturado ─────────────────┬ Ciclo actual ───────────────┐
│ $412.300                   │ $96.000                     │  tiles
│ Pagar hasta el 5 de dic.   │ 21 nov – 20 dic · cierra    │
│ Ciclo 21 oct – 20 nov      │ el 20 de dic.               │
├ Cupo utilizado ────────────┼ Cupo disponible ────────────┤
│ $1.240.000                 │ $760.000                    │
│ ▇▇▇▇▇▇▇▇▇▇▇▇░░░░░░  62 %   │ de $2.000.000               │
└────────────────────────────┴─────────────────────────────┘
┌ Sección en dólares · Visa Banco USD ────────────────────────┐
│ Facturado US$120,00 · Ciclo actual US$35,00                  │
│ ⓘ Incluida en el cupo utilizado, convertida con la última tasa hasta hoy.│
└──────────────────────────────────────────────────────────────┘
┌ Cuotas pendientes ───────────────────────────────────────────┐
│ Compra              Categoría  Cuota    Valor cuota  Restante │
│ Refrigerador 12 nov Hogar      2 de 6   $104.500     $418.000 │
│ …                                                            │
└──────────────────────────────────────────────────────────────┘
```

- **Header row** (MASTER §5.4): the page title is the account's name (`h2`, `tabIndex=-1`), then
  `text-sm text-muted-foreground` institution and "••{numberMask}" when set. Controls: outline
  "Ver movimientos" (a link to Transacciones with this `accountId`), outline "Editar tarjeta"
  (the M1 account dialog in edit mode), and the page's one primary button "Nueva compra en
  cuotas" (`Plus`): the transaction dialog in create mode with type "En cuotas" and Tarjeta =
  this card (`pages/transactions.md`; the dialog's create preset gains `type` and `accountId`,
  U1).
- **Tiles** (`Card`s, 16px gap, two columns, as Resumen's tiles; value MASTER §3 hero figure,
  `foreground`, `display` as received; caption `text-xs text-muted-foreground`; extra lines
  `text-xs text-muted-foreground`):

| Tile | Value | Extra lines |
|---|---|---|
| Facturado | the last closed cycle's billed amount, as Rust computes it (DEC-102 Q4) | "Pagar hasta el {fecha de pago}"; "Ciclo {desde} – {hasta}" |
| Ciclo actual | the open cycle's billed amount so far, as Rust computes it | "{desde} – {hasta} · cierra el {fecha}" |
| Cupo utilizado | used: everything the card owes, future installments included | a meter (below) and its `PercentDto.display` |
| Cupo disponible | available = limit − used | "de {cupo}" |

  Dates and percentages are Rust's `display`/i18n names (`usePeriodNames`), never formatted in TS.
  Which payments reduce which cycle (a closed cycle's bill paid during the open one) is K1's rule,
  open with the M4 nexus; the tiles show whatever `card_summary` answers and do no arithmetic.
- **Meter:** as Resumen's "Gastos por grupo" bar (CSS width from the `bp` of Rust's used share,
  capped at 100 %, no TS arithmetic), 8px tall, track `bg-muted`, fill `primary`. Near or over
  the limit (Rust's state on the DTO, C0): **near** — fill and text `warning`, `TriangleAlert`
  icon, visible "Cerca del límite" (MASTER §2 "card near limit"); **over** (available < 0) —
  `destructive`, `CircleAlert`, visible "Sobre el cupo". *(approved, M4/DEC-115: the
  near threshold is 90 % of the limit, computed in Rust.)*
- **Sección en dólares** (only when a USD section is linked): one `Card` with its own Facturado
  and Ciclo actual (`display` in USD), and one note line chosen by the section's state on
  `card_summary` (a requirement on C0/K1; DEC-102 Q4): **not included** (before FX conversion
  lands) "No está incluida en el cupo utilizado hasta que haya conversión de monedas.";
  **included** "Incluida en el cupo utilizado, convertida con la última tasa hasta hoy." (DEC-102
  Q4's today's rate is the latest rate on or before today, DEC-100 Q3); **no rate** "Sin tasa
  hasta hoy: no está incluida en el cupo utilizado." + "Agregar tasas" link (budget.md
  notes). The UI never infers the state from amounts.
- **Cuotas pendientes:** a `Card` with a table (`text-[13px]`, rows 36px, amounts right-aligned
  `tabular-nums`) of the card's installment plans with installments still due, **including
  those of its linked USD section** (their amounts in USD, as received), in Rust's order (next
  due first). *(approved, M4/DEC-115; a requirement on K1's plan list)* Columns: **Compra** (description, then the purchase date `text-xs
  text-muted-foreground`; a button whose name is "Ver compra {descripción}, {fecha}" opening the
  purchase's read-only summary, `pages/transactions.md` Edit), **Categoría**, **Cuota** ("{k} de
  {n}", the next one due, and its month `text-xs`), **Valor cuota**, **Restante** (what is left,
  Rust's `display`). Imputation mode is not shown here (it is a budget matter).

## States (MASTER §7.2)

- **Loading:** one "Cargando…" line with `aria-busy` where the tiles go; the header shows the
  name once `account_get` answers.
- **Account form, `settings_get` not answered or failed:** the base currency is unknown, so the
  "Sección en dólares" field and the non-base limit hint are hidden; every other field works
  (the page itself does not read `settings_get`).
- **No statement day:** the Facturado and Ciclo actual tiles show "—" with "Configura el día de
  facturación para ver el ciclo." and a ghost small "Editar tarjeta"; Cupo tiles still show.
- **No limit:** Cupo utilizado shows the amount without a meter; Cupo disponible shows "—" with
  "Sin cupo definido".
- **No installments:** the Cuotas card shows the `Inbox` block "No hay compras en cuotas
  pendientes." pointing at "Nueva compra en cuotas" (no second primary).
- **Not yet available** (`card_summary` answers `NOT_IMPLEMENTED`): the Hourglass block replaces
  the tiles and the Cuotas card; "Nueva compra en cuotas" stays enabled (the dialog shows its own
  message).
- **Not a card / not found** (`VALIDATION` or `NOT_FOUND` for this id, or the account is archived
  and gone from `account_list`): the content is one block "Esta tarjeta ya no está disponible."
  with an outline "Ir a Resumen"; the controls are hidden.
- **Load error:** `ErrorAlert` + outline "Reintentar".

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| section | Tarjeta de crédito | Credit card |
| limit | Cupo total | Credit limit |
| limit hint (non-base) | Si es la sección en dólares de otra tarjeta, déjalo vacío: se usa el cupo de la tarjeta en pesos. | If this is another card's dollar section, leave it empty: the peso card's limit applies. |
| statement day | Día de facturación | Statement day |
| due day | Día de pago | Due day |
| day hint | Si el mes es más corto, se usa su último día. | In shorter months, the last day is used. |
| not set | — | — |
| usd section | Sección en dólares | Dollar section |
| none | Ninguna | None |
| see transactions | Ver movimientos | See transactions |
| edit card | Editar tarjeta | Edit card |
| new installment purchase | Nueva compra en cuotas | New installment purchase |
| billed | Facturado | Billed |
| pay before | Pagar hasta el {fecha} | Pay by {date} |
| cycle | Ciclo {desde} – {hasta} | Cycle {from} – {to} |
| current cycle | Ciclo actual | Current cycle |
| closes | {desde} – {hasta} · cierra el {fecha} | {from} – {to} · closes on {date} |
| used | Cupo utilizado | Limit used |
| available | Cupo disponible | Available |
| of limit | de {cupo} | of {limit} |
| near limit | Cerca del límite | Near the limit |
| over limit | Sobre el cupo | Over the limit |
| usd not included | No está incluida en el cupo utilizado hasta que haya conversión de monedas. | Not included in the limit used until currency conversion is available. |
| usd included | Incluida en el cupo utilizado, convertida con la última tasa hasta hoy. | Included in the limit used, converted at the latest rate up to today. |
| usd no rate | Sin tasa hasta hoy: no está incluida en el cupo utilizado. | No rate up to today: not included in the limit used. |
| installments | Cuotas pendientes | Pending installments |
| col purchase | Compra | Purchase |
| col category | Categoría | Category |
| col installment | Cuota | Installment |
| k of n | {k} de {n} | {k} of {n} |
| col amount | Valor cuota | Installment amount |
| col remaining | Restante | Remaining |
| see purchase | Ver compra {descripción}, {fecha} | See purchase {description}, {date} |
| no cycle | Configura el día de facturación para ver el ciclo. | Set the statement day to see the cycle. |
| no limit | Sin cupo definido | No limit set |
| no installments | No hay compras en cuotas pendientes. | No pending installment purchases. |
| gone | Esta tarjeta ya no está disponible. | This card is no longer available. |
| go home | Ir a Resumen | Go to Overview |
| add rates | Agregar tasas | Add rates |

## Keyboard

- No page shortcuts. Tab order: header controls, the tiles' links ("Editar tarjeta" in the
  no-cycle tile, "Agregar tasas"), each "Ver compra" button in list order.
- The installments table is a plain `<table>` (no roving focus): its only controls are the
  "Ver compra" buttons.

## Focus (MASTER §7.3)

- Arriving from the sidebar link: focus stays on the link (MASTER §7.3 R13: sidebar links keep
  focus). "Ver movimientos", "Ir a Resumen" and "Agregar tasas" navigate from content: focus
  lands on the new page's title (R13).
Dialog targets (MASTER §7.3 R6, M4/DEC-112: after a success focus moves once the refetch shows
the result, unless the user moved focus meanwhile, R10; a cancel returns to the opener):
- **Editar tarjeta saved:** the header's "Editar tarjeta" (whichever of the two opened it: the
  no-cycle tile's button unmounts once a statement day is saved). If the save makes the page leave
  the card view (Tipo changed away from a card, or the account archived), the "Not a card / not
  found" block replaces the content and focus goes to the page title (R11 d). **Cancelled:** the button that
  opened it (R11 b). The page refetches `card_summary` (a changed day or limit changes every
  tile).
- **Nueva compra en cuotas saved:** the new plan's "Ver compra" button in Cuotas pendientes,
  found by the entry id Rust returned; if the plan is not listed (nothing still due), "Nueva
  compra en cuotas". **Cancelled:** that button.
- **Ver compra closed** (Cerrar, Esc): its "Ver compra" button. **Eliminar** (M1's undoable delete,
  no confirmation, `pages/transactions.md` Edit): once the refetch drops the plan, the next row's
  "Ver compra", else the previous, else "Nueva compra en cuotas" (R11 c). "Deshacer" brings the row
  back and moves no focus (R10).
- **Rows that vanish without a dialog** (a USD section unlinked on the other device takes its
  plans out of Cuotas pendientes): focus on one of them goes to the next remaining row's "Ver
  compra", else the previous, else "Nueva compra en cuotas" (R11 a, c).
- The card disappears while the page is open (archived on the other device): the "no longer
  available" block replaces the content; if focus was inside the content it goes to the page
  title (R11 d; with the controls hidden there is no primary).

## Scrolling

- Window scroll (R1: not a grid page). The Cuotas table virtualizes with the window above 50
  rows (R3); the row whose button has focus stays rendered.
- The account dialog with the card section is bounded to the window and scrolls between its
  header and footer (as `pages/transactions.md`'s dialog), so "Guardar" is visible at 1024×700.

## Late results

- **Another card chosen before this one answered:** the answer for the previous `accountId` is
  dropped (R9); the page shows only the current card's data.
- **Refetch after a write:** tiles and list keep their values with `aria-busy` until the new
  answer arrives (R9); nothing flashes to "Cargando…".
- **Account dialog save in flight:** the dialog cannot close (R4); the sidebar and the page
  refetch on success; a `VALIDATION` keeps it open with the field errors.
- **A USD section unlinked or archived elsewhere while the page is open:** the next refetch
  removes the Sección en dólares card; focus inside it goes to "Nueva compra en cuotas" (R11 c).

## M3

- **Lens (M3):** lens-independent — a card page belongs to one account and shows it whatever
  the lens. Its movement rows show the shared and attributed markers of `pages/transactions.md`;
  a shared purchase counts at full amount on the card (the card owes all of it). With two
  members, the page title is followed by the owner's member dot and name (`text-sm
  text-muted-foreground`). *(proposed, DEC-203)*
- **Focus (M3):** *(proposed, DEC-203)* a lens switch changes nothing on a card page
  (lens-independent): focus stays where it was, except on a sidebar row the switch removes,
  where MASTER §5.1 sends it to the page title.
- **Scrolling (M3):** *(proposed, DEC-203)* unchanged; a lens switch scrolls nothing.
- **Late results (M3):** *(proposed, DEC-203)* no card read is dropped on a lens switch (it does not read the lens).
- **Accessibility (axe, M3):** *(proposed, DEC-203)* the card page's Vitest tests include an axe check with a shared
  and an attributed movement row and the owner's dot (M9/DEC-903 Q8).
