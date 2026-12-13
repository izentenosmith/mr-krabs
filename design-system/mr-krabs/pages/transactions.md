# Page: Transacciones — drill-down filter line (DEC-61); category picker (DEC-55); M4 dialog types

> **Status:** the filter line is approved (DEC-61, X-22) and built; the category picker is
> approved (DEC-55). The M4 sections ("En cuotas", "Cambio de moneda", their list rows) are
> pending the owner's content approval (DEC-104 Q11); their single builder is U1
> `feat/ui-cards-dialog` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for the transactions page. Everything not
stated here follows MASTER and the M1 transactions page as built.

## Why

A report cell's drill-down (budget.md "Drill-down", calendar.md, dashboard.md) opens
Transacciones with `categoryId` and one period (`day`, `month` or `year`). Without this line the
list would be silently filtered: a user who arrives from "Comida, noviembre 2026" would see fewer
rows with no way to tell why, or to widen the list again, except by leaving the page.

## The filter line

- **Where:** directly under the page header row (MASTER §5.4), above the table, only while
  the URL carries `categoryId` or a period. One line, 32px, `text-sm`.
- **Content:** Lucide `Filter` (14px, `muted-foreground`, `aria-hidden`) + text in
  `text-muted-foreground`: "Filtrado por {categoría} · {período}". Either part alone when the
  link carries only one of them: "Filtrado por Comida" or "Filtrado por noviembre 2026".
  - `{categoría}`: the category's name from `category_tree` (with descendants, as `tx_list`
    filters). An id that neither tree (expense, income) contains, once both have answered,
    reads "una categoría que ya no existe". While either tree can't answer (failed or not
    available) and the other doesn't name it, it reads "una categoría", and the line still
    shows the period and "Quitar filtro" (Q-u3-filterline-1, answered A under M1/DEC-6). On a
    tree's first load the whole line waits, period included, so it never shows words the tree
    is about to change; a tree being fetched again keeps the line it showed.
  - `{período}`: a month "noviembre 2026", a day "12 de noviembre de 2026", a year "2026".
    Names come from the i18n catalogue (MASTER §5.4), never hand formatting.
- **Action:** a ghost small button "Quitar filtro" (MASTER §5: ghost for secondary actions;
  not the page primary) right after the text. It removes `categoryId` and the period from the
  URL and keeps `accountId`, so the account filter the user chose survives. It replaces the
  current history entry instead of adding one, so Back skips the cleared list: straight from a
  drill-down, Back goes to the page the user came from (DEC-65); an account chosen on the
  drill-down was its own entry, so Back returns there. Focus moves to the page title (`h2`,
  `tabIndex=-1`) so it isn't lost when the line disappears; the title shows no focus ring
  (`focus-visible:outline-hidden`; forced-colors mode still draws its outline), as MASTER §5 says
  (DEC-66).
- **Account filter:** the account select keeps working with the line shown; choosing an
  account narrows within the drill-down (the line stays).
- **Not a warning:** information, like budget.md's other-currency notes: never `warning` or
  `destructive`.
- **Screen readers:** the line is plain text above the table (no live region): it is read in
  order when the page opens. "Quitar filtro" has no extra name.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| filtered by both | Filtrado por {categoría} · {período} | Filtered by {category} · {period} |
| filtered by one | Filtrado por {categoría o período} | Filtered by {category or period} |
| unknown category | una categoría que ya no existe | a category that no longer exists |
| category unreadable (Q-u3-filterline-1) | una categoría | a category |
| clear | Quitar filtro | Clear filter |

## Category picker (DEC-55, approved)

- In the transaction dialog's "Categoría" select, each live root group with live children is
  an `<optgroup>` whose **first option is the group itself**, named after it, then its
  descendants; any category takes transactions (FR-BU-01), so a group is pickable and a
  transaction stored on one opens with it selected.

---

# M4: transaction dialog types "En cuotas" and "Cambio de moneda"

DEC-100 Q2, DEC-102 Q5 (installment purchases), DEC-104 Q10 (FX exchange); ADR-0013. Data:
`tx_create` with `NewTxInput::InstallmentPurchase` and `NewTxInput::FxExchange`,
`installment_plan_preview`, `settings_get` (`budgetMode`), `account_list`, `category_tree`
(C0 contract; field names are C0's). Everything not stated here is the M1 dialog as built
(`TxDialog`): fields, MASTER §7.1 errors, `NOT_IMPLEMENTED` as the dialog's form-level message.

## Layout

```
Nueva transacción
[ Gasto | Ingreso | Transferencia | En cuotas | Cambio de moneda ]

En cuotas                                    Cambio de moneda
Tarjeta        [Visa Banco ▾]                Desde            [Cuenta USD ▾]
Categoría      [Hogar ▾]                     Monto que sale   [     100,00] USD
Precio         [   600.000] CLP              Hacia            [Cuenta corriente ▾]
Cuotas [ 6]    Valor cuota [ 104.500] CLP    Monto que entra  [     95.000] CLP
               Como aparece en tu estado de cuenta.
Categoría de intereses [Intereses ▾]         Fecha            [2026-11-12]
Imputación  [En cada cuota ▾]                Descripción      [           ]
Fecha de compra [2026-11-12]                 Nota             [           ]
Descripción [           ]
┌ Cuotas ─────────────────────────────┐
│ 1  dic 2026          $104.500       │  preview region (scrolls inside)
│ 2  ene 2027          $104.500       │
│ …                                   │
└─────────────────────────────────────┘
Total $627.000 · Intereses $27.000
                                  [Cancelar] [Guardar]
```

- **Type group:** the M1 segmented radio group gains two items, "En cuotas" and "Cambio de
  moneda", in that order after "Transferencia". The dialog is `sm:max-w-xl` (576px) so the five
  labels fit on one line at 1024×700 *(proposed, pending owner approval)*. Both types are **create only** (see Edit below).
- **En cuotas** fields, in this order (MASTER §7.1):
  - **Tarjeta** — native `<select>` of live `credit_card` accounts (CLP or USD sections). With
    none, the select is empty and a `text-xs text-muted-foreground` line under it reads "Crea una
    tarjeta de crédito para registrar compras en cuotas." (no link: the dialog stays the task).
  - **Categoría** — the expense picker (DEC-55 groups included).
  - **Precio** (`MoneyInput`, the card's currency) and, on one row, **Cuotas** (text input,
    `inputMode="numeric"`, width 5rem; the allowed count is Rust's check, C0) and **Valor cuota** (`MoneyInput`)
    with the hint "Como aparece en tu estado de cuenta." (DEC-102 Q5: typed from the bank).
    Cuotas × Valor cuota below the price is Rust's `VALIDATION` on Valor cuota (interest is never
    negative, ADR-0013; a requirement on C0's `fields`).
  - **Categoría de intereses** — the expense picker, preset to the last interest category used
    (C0's field, DEC-102 Q5), else empty. Rust decides whether it is required (interest > 0).
  - **Imputación** — native `<select>`: "En cada cuota" (`per_installment`) / "Al comprar"
    (`at_purchase`), preset to the household's `budgetMode` (`settings_get`, pages/settings.md).
    Hint: "Cómo se reparte en el presupuesto; el saldo de la tarjeta no cambia." While
    `settings_get` has not answered, or has failed, the select shows a first option "Como en
    Ajustes" (no value) and a purchase saved with it is sent **without** `budgetMode`, so Rust
    applies the household's setting (a requirement on C0: `budgetMode` optional, defaulting to
    the household's; DEC-100 Q2). TS holds no default. When `settings_get` answers, the select
    takes the household's value only if the user has not touched it (a touched flag set by any
    choice, including choosing the value already shown); a choice of the user's is never
    overwritten. *(proposed, pending owner approval)*
  - **Fecha de compra**, **Descripción**, **Nota** as M1.
  - **Preview** (below the fields): a bordered region titled "Cuotas" listing
    `installment_plan_preview`'s rows — number, due month (`usePeriodNames().shortWithYear`),
    amount `display` — then one `text-sm` line "Total {total} · Intereses {interés}" from the
    same DTO's `display` strings (no arithmetic in TS, CLAUDE.md rule 5). The first due month
    is Rust's (derived from the card's cycle, DEC-102 Q4); the dialog has no field for it.
- **Cambio de moneda** fields: **Desde** (account), **Monto que sale** (`MoneyInput` in Desde's
  currency), **Hacia** (account), **Monto que entra** (`MoneyInput` in Hacia's currency),
  **Fecha**, **Descripción**, **Nota**. Both selects list every live account; equal currencies
  or a non-positive amount are Rust's `VALIDATION` (shown under the field Rust names). No rate
  is shown: it would be TS arithmetic, and the rates page owns rates.
- Switching type never clears what was typed: fields both types share (Fecha, Descripción, Nota;
  the account → Tarjeta/Desde when it is allowed there) carry over, and a field the new type
  hides keeps its value in the form and shows it again on switching back (as M1 keeps a
  transfer's hidden category, F41). Only the visible fields are sent. So arrowing across the
  type group loses nothing. (This replaces M1's F15 clearing for the two M4 types; M1's rule that
  a category the new list doesn't offer is dropped still holds.)

## Preview (installment_plan_preview)

- Asked when Tarjeta, Precio, Cuotas, Valor cuota and Fecha de compra all have text, 300ms after
  the last change to any of them; never on each keystroke. When one of them is emptied, the
  region goes back to the "Completa…" line at once (no stale schedule is shown).
- **Before the first answer** the region shows `text-sm text-muted-foreground` "Completa
  tarjeta, precio, cuotas, valor cuota y fecha para ver el calendario." `VALIDATION` on the
  preview (all filled, but Rust rejects a value) shows "Revisa los datos de la compra para ver el
  calendario." (the
  fields show their errors only on Guardar); `NOT_IMPLEMENTED` shows "Vista previa aún no
  disponible." with the Hourglass icon (MASTER §7.2, never an error); other errors show "No se
  pudo calcular el calendario." with `CircleAlert` in `muted-foreground` (it is not the user's
  form error) and do not block Guardar.
- It is information: Guardar never waits for it, and Rust recomputes the schedule on save.

## Edit (DEC-109)

Opening an `installment_purchase` or `fx_exchange` transaction from the list shows the dialog in
a read-only summary: the type's fields as text (no inputs), the preview from the stored
installments for a purchase, one `text-sm text-muted-foreground` line "Para cambiar este
movimiento, elimínalo y regístralo de nuevo.", and the footer "Eliminar" (ghost destructive, left) + "Cerrar" (outline).
Eliminar is M1's delete with its undo toast. To change one, the user deletes it and enters it
again (DEC-109: there is no update path for these kinds in M4).

## List rows

- **Installment purchase:** as an expense row (MASTER §2) on the card, category = the purchase
  category, amount = the card leg's `display` (what the card owes for it: price + interest; a
  drill-down row shows the matched leg instead, budget.md Drill-down); after the description a
  `text-xs text-muted-foreground` "{n} cuotas". The interest leg is in the same entry; the row does not
  split it. When the list is filtered by a category (a drill-down), the row shows the leg that
  matched — the purchase category with the price leg, or the interest category with the interest
  leg — through `TxRowDto`'s existing category and amount fields; choosing that leg is K1's
  `tx_list` behaviour. A requirement on K1/C0: in such a row `amount` is that leg signed as an
  expense (negative, as any expense row) and `accountId` stays the card; C0's doc comment on
  `TxRowDto.amount` is updated to say so.
- **FX exchange:** as a transfer between own accounts (MASTER §2: `muted-foreground`, `⇄`, no
  sign), description defaulting to "Cambio de moneda", the amount cell "{sale} → {entra}" with
  both `display` strings as received. A requirement on C0's `TxRowDto`: an FX exchange carries
  both amounts **unsigned**, the amount that left and the amount that arrived, the same whichever
  account the list is filtered by; the UI never strips a sign.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| type installment | En cuotas | Installments |
| type fx | Cambio de moneda | Currency exchange |
| card | Tarjeta | Card |
| no card | Crea una tarjeta de crédito para registrar compras en cuotas. | Create a credit card to record installment purchases. |
| price | Precio | Price |
| count | Cuotas | Installments |
| installment amount | Valor cuota | Installment amount |
| installment hint | Como aparece en tu estado de cuenta. | As it appears on your statement. |
| interest category | Categoría de intereses | Interest category |
| budget mode | Imputación | Budget mode |
| per installment | En cada cuota | Each installment |
| at purchase | Al comprar | At purchase |
| budget mode hint | Cómo se reparte en el presupuesto; el saldo de la tarjeta no cambia. | How it is spread in the budget; the card balance is the same. |
| purchase date | Fecha de compra | Purchase date |
| preview title | Cuotas | Installments |
| preview empty | Completa tarjeta, precio, cuotas, valor cuota y fecha para ver el calendario. | Fill in card, price, installments, installment amount and date to see the schedule. |
| budget mode unknown | Como en Ajustes | As in Settings |
| preview n/a | Vista previa aún no disponible. | Preview not available yet. |
| preview error | No se pudo calcular el calendario. | The schedule could not be calculated. |
| preview total | Total {total} · Intereses {interés} | Total {total} · Interest {interest} |
| from | Desde | From |
| out amount | Monto que sale | Amount out |
| to | Hacia | To |
| in amount | Monto que entra | Amount in |
| read-only hint | Para cambiar este movimiento, elimínalo y regístralo de nuevo. | To change this transaction, delete it and record it again. |
| close | Cerrar | Close |
| n installments | {n} cuotas | {n} installments |
| fx default description | Cambio de moneda | Currency exchange |
| fx amounts | {sale} → {entra} | {out} → {in} |
| preview invalid | Revisa los datos de la compra para ver el calendario. | Check the purchase details to see the schedule. |

## Keyboard

- The type group is one radio group (← → move and select, as M1); the new items are part of it.
- The preview region is `role="region"` with `aria-label` "Cuotas" and `tabIndex=0` only when
  its content overflows, so a keyboard user can scroll it with the arrow keys.
- ⌘Enter is not a submit shortcut (M1); Enter in a field submits as M1.

## Focus (MASTER §7.3)

- **Cancel** (Cancelar, Esc, overlay): focus returns to the opener (Nuevo, the calendar cell, the
  row) (R11 b). **Save** follows MASTER §7.3 R6 (M4/DEC-112) for every type, M1's included: focus
  rests on the opener, and once the refetch shows the entry it moves to the saved entry's row in
  the list the dialog was opened from — on Transacciones, that row by the id Rust returned (an
  edit whose date left the filter: the next row, else the previous, else "Nuevo"); from a
  Calendario cell, the cell stays focused (the cell is the entry's place there); from the card
  page, cards.md's target. If the user moved focus meanwhile, nothing moves (R10). This replaces
  M1's opener-return on save for new entries (a change for U1, which owns the dialog).
- Switching type keeps focus on the type radio; fields that appear or disappear never take it.
- Late presets never move focus and never overwrite a value the user already set: if the last
  interest category or the household's `budgetMode` arrives after the user chose a value in that
  field, the user's value stays (R9).
- A preview answer never moves focus and never announces (it is read when the user reaches it).
- Guardar with a required field empty: the first such field takes focus (the form's shape
  check, as M1). Rust's `VALIDATION`: the fields it names show their errors (MASTER §7.1) and
  focus stays on Guardar, as M1.
- Read-only summary: focus starts on "Cerrar"; after Eliminar the dialog closes and, once the
  refetch shows the row gone (R6, DEC-112), focus goes to the next row of the list it was opened
  from, else the previous, else that page's primary
  ("Nuevo" on Transacciones, "Nueva compra en cuotas" on the card page) (R11 a, c). The dialog
  takes that fallback from its opener; it has none of its own.

## Scrolling

- The window scrolls the page (R1, Transacciones is not a grid page; its list virtualizes with
  the window, R3).
- The dialog is bounded to the window (`max-h-[calc(100vh-4rem)]`): header and footer stay, the
  fields scroll between them. At 1024×700 the En cuotas form scrolls; Guardar stays visible.
- The preview region has `max-h-36` (about five rows) and scrolls inside; a 72-installment plan
  never grows the dialog.

## Late results

- **Preview out of order:** only the answer for the current field values is shown; the previous
  preview stays visible with `aria-busy` until it arrives — an override of MASTER §7.3 R9
  *(proposed, pending owner approval)*: the
  fields are outside the region, but swapping to "Cargando…" after every debounce would flash
  the schedule while the user types.
- **Save in flight:** the dialog cannot be closed and Guardar is `aria-disabled` + `aria-busy`
  (R4); a second Guardar does nothing (R5).
- **A list the dialog uses changes while it is open** (a card or category archived on the other
  device, a tree refetched): the chosen value is kept and sent; Rust's `VALIDATION`
  `errors.field.archived` shows under that field (as M1 / DEC-55).
- **Delete from the read-only summary** answers after the list refetched without the row: the
  undo toast still shows (M1); focus follows R11 as above.
