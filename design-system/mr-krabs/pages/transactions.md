# Page: Transacciones — drill-down filter line (DEC-61); category picker (DEC-55); M4 dialog types

> **Status:** the filter line is approved (DEC-61, X-22) and built; the category picker is
> approved (DEC-55; the owner, 2026-12-31). The M4 sections ("En cuotas", "Cambio de moneda", their list rows) are
> approved (M4/DEC-115; DEC-104 Q11); their single builder is U1
> `feat/ui-cards-dialog` (DEC-105).
> The M3 section (split editor, attribution, members) is *(approved, M3/DEC-219)*; its builder is
> U2 `feat/ui-split-editor` (DEC-204).
> The M9 section ("Exportar CSV…") is approved (M9/DEC-913); its builder is E1
> `feat/csv-export`.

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
  drill-down was its own entry, so Back returns there. Focus moves to the page title (`h1`,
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

## Category picker

*(approved by the owner, 2026-12-31; not built. It replaces the native list of DEC-55, which also ruled that a
group can be chosen and comes first.)*

- "Categoría" is a `SearchSelect`. Each root group with live children is a heading, and its **first option is
  the group itself**, then its descendants. Any category takes transactions (FR-BU-01), so a group can be
  chosen, and a transaction stored on one opens with it selected.
- Typing filters by name, without accents. The first match is highlighted and Enter chooses it.
- **Focus:** choosing, or Esc, returns to the field; Esc closes the list and not the dialog. **Scrolling:** the
  list scrolls inside its popover, which never leaves the window (§4). **Late results:** as today, until the
  list answers the field shows the category it has.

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
  labels fit on one line at 1024×700 *(approved, M4/DEC-115)*. Both types are **create only** (see Edit below).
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
    overwritten. *(approved, M4/DEC-115)*
  - **Fecha de compra**, **Descripción**, **Nota** as M1.
  - **Preview** (below the fields): a bordered region with the visible title "Cuotas"
    *(approved, Design/DEC-1011)* listing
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

- **For a screen reader** *(approved, M9/DEC-967)*: the table is named "Transacciones", and says no
  total while there are rows left to load. A row is named by its own cells, in this order: date,
  description with its marks, category, account, amount; a status that shows is read with the description's marks.
- **Status** *(approved by the owner, 2026-12-31; not built)*:
  - The list has no Estado column. **Liquidado** is the usual state and isn't shown.
  - **Pendiente** and **Conciliado** are a mark after the description, with §2's icon, word and colour, before the shared and
    attributed marks. Like those it never truncates.
  - In a narrow list only its icon shows. The word moves to the row's tooltip and is still read by screen readers
    (as "Compartido", Design/DEC-1040).
  - The freed width goes to the description, category and account columns, in their present proportions.
- **Fecha** follows MASTER §9's date rule (not built).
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
| preview columns, heard only *(approved, Design/DEC-1060)* | Cuota / Mes / Monto | Installment / Month / Amount |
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
  check, as M1). Rust's `VALIDATION`: the fields it names show their errors and the first of them
  takes focus (MASTER §7.1) *(approved, M9/DEC-967)*.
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
  *(approved, M4/DEC-115)*: the
  fields are outside the region, but swapping to "Cargando…" after every debounce would flash
  the schedule while the user types.
- **Save in flight:** the dialog cannot be closed and Guardar is `aria-disabled` + `aria-busy`
  (R4); a second Guardar does nothing (R5).
- **A list the dialog uses changes while it is open** (a card or category archived on the other
  device, a tree refetched): the chosen value is kept and sent; Rust's `VALIDATION`
  `errors.field.archived` shows under that field (as M1 / DEC-55).
- **Delete from the read-only summary** answers after the list refetched without the row: the
  undo toast still shows (M1); focus follows R11 as above.

# M3: split editor, attribution and members

*(approved, M3/DEC-219)* — ruled by DEC-200 Q2/Q3 (what can be shared, how a split is entered and
stored), DEC-201 Q5/Q6 (external participants, attribution), DEC-203 Q10/Q11 (screens, failure
modes). Data (C0's names): `tx_create` / `tx_update` with `CategoryTxInput.split?`
(`SplitInput {mode, parts[{memberId? | participantId? | newParticipantName?, value?}]}`) and
`.attributedMemberId?`; `split_preview {input: {accountId, amount, split}}` →
`SplitPreviewDto {total, parts[], remainder, isValid}`; `participant_list`; `tx_get` →
`TxDetailDto.split`, `.payerMemberId`, `.attributedMemberId`; `tx_list {memberId?}` →
`TxRowDto.isShared`, `.isSettlement`, `.payerMemberId`, `.attributedMemberId`; `app_bootstrap`
→ `members`, `me`. Builder: U2 `feat/ui-split-editor`, sole owner of the dialog (DEC-204).
Everything not stated here is the dialog and list as specified above. **No arithmetic in TS**
(CLAUDE.md rule 5): every amount, percentage and remainder on screen is a `display` from Rust.

## Layout

```
Nueva transacción
[ Gasto | Ingreso | Transferencia | En cuotas | Cambio de moneda ]
Cuenta        [Visa Ana ▾]          ● Pagó Ana
Categoría     [Supermercado ▾]
Monto         [     30.000] CLP
Fecha         [2026-12-20]
Descripción   [Supermercado Líder ]
[■] Compartir
┌ Partes ─────────────────────────────────────────────────────────────┐
│ ( Partes iguales | Porcentaje | Montos fijos )                       │
│ [✓] ● Ana (pagó)                                          $10.000    │
│ [✓] ● Pedro                                               $10.000    │
│ [✓]   Javiera  Por cobrar                          [×]    $10.000    │
│ [+ Agregar a alguien]                                                │
│ Total $30.000 · Cuadra                                               │
└──────────────────────────────────────────────────────────────────────┘
Atribuir a    [Nadie ▾]            (only while Compartir is off)
                                                  [Cancelar] [Guardar]

Porcentaje:   ● Ana (pagó)   [ 50   ] %   $15.000      Montos fijos:  ● Ana (pagó) [ 12.000] CLP  40,0 %
              ● Pedro        [ 30   ] %    $9.000                     ● Pedro      [ 10.000] CLP  33,3 %
              Faltan $6.000                                           Faltan $8.000
```

- **Where it shows:** on the **Gasto** type only, when the chosen **Cuenta** is a **personal**
  account (DEC-200 Q2: only entries paid from a personal account can be shared). Ingreso,
  Transferencia and Cambio de moneda never show it (DEC-203 Q11.2). **En cuotas** shows it too,
  after the cuotas fields, and sends `split` on the installment purchase (DEC-202 Q7: my share is
  scaled after budget mode spreads the purchase) *(approved, M3/DEC-219)*. On En cuotas, Compartir follows the cuotas fields
  in tab order; the shares sum to price plus interest (the card leg, C0b), so the split preview
  is asked only after `installment_plan_preview` answers, with its `total` as the amount (the
  text Rust returned, sent back as typed: no TS arithmetic). The split preview is asked again
  each time the installment preview answers with a new `total` (Precio, Cuotas, Valor cuota or
  the first due month changed). While the installment preview has no answer or answers an error
  or `NOT_IMPLEMENTED`, the split preview is not asked and the Partes region shows, in place of
  the remainder line, "Corrige las cuotas para repartirlas."; installments are create-only
  (M4/DEC-109), so the Edit bullet below does not apply to them *(approved, M3/DEC-219)*.
- **Pagó** (payer, derived, never chosen — DEC-200 Q3): `text-xs` member dot + "Pagó {nombre}"
  after the Cuenta field, from the account's owner (`AccountDto.ownerMemberId` → `members`).
  Shown with two members on every Gasto from a personal account, shared or not. With one member
  it is not shown.
- **Compartir:** a `Switch` labelled "Compartir", below Descripción,
  shown on every Gasto from a personal account, with one member or two (a friend can share an expense with a one-member
  household, DEC-203 Q10). Off by default on a new entry. 
  With one member, turning it on shows my row and "Agregar a alguien", so the first participant can be added *(approved, M3/DEC-219)*.
  Guardar with Compartir on and no row but mine sends the split; Rust's `VALIDATION` on `shares`
  (a split needs a second person — a requirement on K1 if S1 does not already refuse it) shows
  as the form-level message "Agrega a alguien para compartir o apaga Compartir." *(approved,
  M3/DEC-219; Q-5 e: Rust VALIDATION)*.
- **Partes** region (only while Compartir is on), a bordered group labelled "Partes":
  - **Mode** — a segmented `ToggleGroup` "Partes iguales | Porcentaje | Montos fijos"
    (`equal`, `percent`, `fixed`), default Partes iguales.
  - **One row per person:** the members first (the payer first, then the other member), then
    external participants in the order added. A member row: member dot + name, "(pagó)" after
    the payer's name. A participant row: name + `text-xs text-muted-foreground` "Por cobrar"
    (their part goes to the payer's receivable, DEC-201 Q5) + a ghost icon button `X`
    (`aria-label` "Quitar a {nombre}").
  - **Accessible names** *(approved, DEC-276)*: a row's controls name its person in full,
    whatever the row cuts: the checkbox "Participa: {nombre}", the value field "Porcentaje de
    {nombre}" or "Monto de {nombre}" (en "Takes part: {name}", "{name}'s percentage", "{name}'s
    amount"). These are accessible names only; focus on them opens no tooltip (DEC-275).
  - **Partes iguales:** each **member** row has a checkbox "Participa" (named in full, DEC-276; checked by default); a
    participant row has none: a person added takes an equal piece, and its `X` takes them out.
    The amount column shows Rust's part (`parts[].amount.display`) for checked member rows and
    every participant row, "—" for an unchecked member. Checked member rows and every participant
    row are sent, without `value` (C0: omitted for `equal`); an unchecked member row is not sent
    (a member may take no part, DEC-203 Q11.5). Nothing about the rows is checked in TS (Q-5 e)
    *(approved, M3/DEC-219)*.
  - **Porcentaje:** each row has a text input (`inputMode="decimal"`, width 5rem, suffix "%",
    es-CL text as typed: "33,33") and shows Rust's amount beside it. An empty input is sent as
    no value (0 %).
  - **Montos fijos:** each row has a `MoneyInput` in the account's currency and shows Rust's
    percentage beside it (`parts[].percent.display`). An empty input is sent as no value (0).
  - **Agregar a alguien:** a ghost small button with `UserPlus` under the rows. It adds a row
    whose name is a combobox (`role="combobox"`, label "Nombre"): typing filters
    `participant_list` by name for suggestions (the list is the household's participants);
    picking one sends `participantId`; free text sends `newParticipantName`, and Rust matches it
    case- and accent-insensitively to an existing participant on save (DEC-201 Q5). A name
    already on another row is not offered again. Members are never offered here.
  - **Remainder line** (`role="status"`, `aria-live="polite"`, `text-sm`): "Total {total}" from
    the preview, then: **"Cuadra"** (`success`, `Check`) when Rust says the parts sum to the
    total (`isValid`); **"Faltan {monto}"** when parts are short; **"Sobran {monto}"** when they
    exceed it (`warning`, `CircleAlert` for both); **"Revisa las partes."** (`warning`,
    `CircleAlert`) when `isValid` is false and the remainder is zero (a part Rust rejects, such
    as a participant at 0). Which word applies is the sign of
    `remainder.minor` (a sign check, as `VarianceCell`); `{monto}` is an unsigned display from
    Rust — a requirement on C0 (`SplitPreviewDto` carries the remainder's unsigned display beside
    the signed one; the UI never strips a sign), sent to the nexus as a cross-slice finding.
- **Atribuir a** (DEC-201 Q6): a native `<select>` "Atribuir a" with "Nadie" and each member,
  shown on Gasto with two members **only while Compartir is off**; sends `attributedMemberId`
  (or none for "Nadie").
- **Edit:** opening a shared entry shows Compartir on and the mode Rust returns
  (`TxDetailDto.split.mode`: "equal" when equal parts reproduce the stored amounts, else
  "fixed", DEC-200 Q3), with the stored parts. An attributed entry shows its member in
  Atribuir a.

## Split editor: the preview (split_preview)

- Asked while Compartir is on and Cuenta and Monto have text, 300 ms after the last change to
  Cuenta, Monto, the mode, a checkbox, a value or a participant row — never on each keystroke.
  Rust computes every part, percentage and the remainder with `Money::allocate`, the payer first
  in allocate's order (DEC-200 Q3); the dialog shows them as received.
- Before the first answer, or with Monto empty, the amount column shows "—" and the remainder
  line reads "Completa el monto para repartirlo."
- `VALIDATION` on the preview (a value Rust cannot parse): the row Rust names shows its message
  under the input (MASTER §7.1); every part's amount shows "—" and the remainder line reads
  "Revisa las partes." No earlier answer stays on screen *(approved, Design/DEC-1009, replacing
  M3/DEC-219's line)*. `NOT_IMPLEMENTED`: the remainder line reads "Vista previa aún no disponible."
  (Hourglass); other errors: "No se pudo calcular el reparto." (`CircleAlert`,
  `muted-foreground`). None of these blocks Guardar: Rust validates again on save.
- It is information: Guardar never waits for it, and Rust recomputes the split on save.

## Split editor: edge cases

- **Account changes to a household account** (or to an account whose kind cannot pay an
  expense) while Compartir is on: the switch and the Partes region **stay**, and under Cuenta a
  `text-xs text-muted-foreground` line reads "Los gastos de una cuenta del hogar ya son del
  hogar; no se comparten." "Pagó" and the "(pagó)" marker hide (a household account has no
  owner), no preview is asked, the remainder line is hidden and every row's amount column shows
  "—" (the sentence shows once, under Cuenta) *(approved, M3/DEC-219)*. Guardar sends
  the split as shown, and Rust's `VALIDATION` on `shares`
  (DEC-203 Q11.2) shows under Cuenta; the user turns Compartir off or picks a personal account.
  A split is never dropped silently *(approved, M3/DEC-219)*. With Compartir off, the switch hides
  on a household account.
- **Account changes to another personal account:** "Pagó" follows the new owner and the preview
  is asked again; the payer row moves first. Editing a shared entry onto the other member's
  account is allowed: Rust recomputes the payer and moves any friend's part to the new owner's
  "Por cobrar" (DEC-210). It is `CONFLICT` only when a friend's share is already reimbursed:
  the form-level message "No se puede cambiar de dueño: ya hay un reembolso de una de sus
  partes." and focus goes to Cuenta *(approved, M3/DEC-219; DEC-210)*.
- **Type changes to Ingreso** while Compartir is on: the switch and region stay and Guardar sends
  the split (`CategoryTxInput.split`); Rust's `VALIDATION` (sharing an income, DEC-203 Q11.2)
  shows under the type group. **To Transferencia or Cambio de moneda** while Compartir is on: their inputs have no `split` (a transfer cannot be
  shared), so Guardar is the
  form's shape check of the contract (no request): under the type group "Solo los gastos se
  comparten; apaga Compartir para guardar." and focus goes to the type group (Tipo). Once
  Compartir was on, the switch stays rendered on those types until the type changes back or the
  dialog closes, so turning it off never removes the focused control *(approved, M3/DEC-219)*.
  With Compartir off from the start the switch does not show on those types.
- **Amount edit** (the amount changes on a new entry or an edit, DEC-203 Q11.2): Partes iguales and Porcentaje are
  recomputed by Rust over the new total; Montos fijos keep their typed values and the remainder
  line shows the gap ("Faltan" / "Sobran"); saving a fixed split that does not sum is Rust's
  `VALIDATION` on `shares`, shown as the form-level message "Las partes no suman el total;
  revisa la línea de total." (the figure is the remainder line's, from the preview; the message
  carries no value). Editing an entry **resends the split** every
  time (C0: `tx_update` replaces split and attribution; omitted means none), so the dialog always
  sends what it shows.
- **Shared and attributed are exclusive** (DEC-201 Q6): turning Compartir on hides Atribuir a
  and clears it; a `text-xs text-muted-foreground` line under the switch says so once
  ("Al compartir, se quita la atribución.") when an attribution was set. Turning Compartir off
  shows Atribuir a again on "Nadie".
- **External participant rules** (DEC-203 Q11.5): a participant row with 0 in Porcentaje or
  Montos fijos (empty or 0) is Rust's `VALIDATION` on that row — "Quita a esta persona o
  asígnale un monto." under the row. In Partes iguales a participant row always takes an
  equal piece (it has no "Participa" checkbox; its `X` takes the person out), so it has no zero
  case; no split rule is checked in TS (Q-5 e). A member row may be 0 *(approved, M3/DEC-219)*.
- **Reimbursed external share** (DEC-203 Q11.3): deleting the entry is Rust's `CONFLICT`:
  `toast.error` "No se puede eliminar: ya hay un reembolso de una de sus partes. Elimina primero
  el reembolso." and the row stays. The delete of an entry with shares is not optimistic: its
  undo toast shows only after `tx_delete` succeeds *(approved, M3/DEC-219)*. From the dialog,
  Eliminar keeps the dialog open, `aria-busy`, until the answer: success closes it (R6); the
  `CONFLICT` shows as the form-level message and focus stays on Eliminar. The M4 read-only summary of a
  shared installment purchase deletes the same way, overriding its optimistic delete for
  entries with shares (override of M4/DEC-109's undo-first delete) *(approved, M3/DEC-219)*. Editing such an entry: whatever Rust answers (`VALIDATION` or
  `CONFLICT` on `shares`) shows as the form-level message; the dialog does not pre-check.
- **Unknown member** in a part (a member removed by sync — not possible in M3) is Rust's
  `VALIDATION`, shown as the form-level message.
- **Account scope or owner change with shared entries** (DEC-203 Q11.4) is the account form's
  `CONFLICT`: "Esta cuenta tiene gastos compartidos; no se puede cambiar su ámbito ni su dueño.
  Puedes archivarla." (form-level, the account form).

## Attribution, list rows and the member filter

- **List rows** (Transacciones and every list built on `TxRowDto`):
  - **Shared** (`isShared`): after the description a `text-xs text-muted-foreground` Lucide
    `Users` (12px) + "Compartido", and the payer's mark (`payerMemberId`) before it: the member dot
    and the initial, as the sidebar's owner mark (MASTER §5.1), with a visually hidden "Pagó
    {nombre}" in place of "de {nombre}" (DEC-214) *(approved, M3/DEC-219)*. The amount is the entry's full amount in every lens.
    In Mío a shared row adds, under the amount, `text-xs text-muted-foreground` "mi parte {monto}"
    with my share's `display` as Rust computes it for `tx_list {view: "personal"}` (DEC-200 Q2);
    list rows never compute a share *(approved, DEC-207)* — the row field is a requirement on C0
    (cross-slice X-200). The row stays 36px, an exception to MASTER §4's two-line rows
    *(approved, Design/DEC-1017)*.
  - **Attributed** (`attributedMemberId`): the member dot + `text-xs text-muted-foreground`
    "{nombre}" after the description.
  - **Narrow rows:** only the description gives way: it truncates with "…" and its full text as
    a tooltip (DEC-247); the shared and attributed marks after it never truncate, so a payer is
    never told by colour alone *(approved, DEC-248)*. In a narrow list, whose description column is
    under 256px, the shared mark is the payer's mark and the icon alone; "Compartido" moves to the
    row's tooltip, by hover on the mark and by keyboard focus after the row's cut names, and a screen
    reader still hears it. In a wide list the word stays *(approved, Design/DEC-1040)*.
  - **Blank shared description:** a shared row saved with no description reads "Gasto compartido"
    ("Shared expense"), the settle-up page's copy, before its marks *(approved, DEC-261, DEC-273)*.
  - **Settlement or reimbursement** (`isSettlement`): rendered as a transfer between own
    accounts (MASTER §2: `muted-foreground`, no sign) with Lucide `HandCoins` instead of `⇄` and
    the description defaulting to "Pago entre miembros" or "Reembolso de {nombre}" (Rust's
    description). It opens the M4 read-only summary (Eliminar + Cerrar): settlements and
    reimbursements are changed by deleting and recording again; deleting a reimbursement
    reopens its shares (DEC-203 Q11.3).
- **Opening one entry by id** (`/transactions?entryId=`, the link from Liquidar cuentas): the page
  opens that entry's dialog (or the M4 read-only summary for a settlement or reimbursement) over
  the list at once, in one dialog shell whose title node ("Movimiento" while loading, then the
  entry's own title, the summary included) is never replaced. Its body is "Cargando…" with
  `aria-busy` until `tx_get` answers. Focus moves once on arrival, to that title
  (`tabIndex=-1`) — override of MASTER §7.3 R13 (the dialog, not the page, is what the link
  opens) and of the M4 summary's "focus starts on Cerrar" (focus is already in the dialog) — and
  does not move when the body renders *(approved, M3/DEC-219)*. A `tx_get` answer that arrives after the user has opened another dialog or left the page is
  dropped (R9). Saving follows the dialog's rule (R6, M4/DEC-112: the saved row by id); closing
  or cancelling removes the param, replacing history (R12), and focus goes to the page's
  primary "Nuevo" (R11 c: the opener, a link on another page, is gone). An unknown id
  (`NOT_FOUND`) closes the dialog, removes the param (R12), shows `toast.error` "No se encontró
  el movimiento." and sends focus to "Nuevo" *(approved, M3/DEC-219)*.
- **Attribution in the dialog:** "Atribuir a" (Layout above) labels an unshared expense with a
  member; it never changes views, budgets or settle-up (DEC-201 Q6). An attributed row shows it
  as below.
- **Member filter** (DEC-201 Q6; C0's `TxQuery.memberId`, entries attributed to that member as
  K1 defines it): with two members, a native `<select>` "Miembro" in the page header row after
  the account select — "Todos" and each member. It is URL state (`?memberId=`) like the account
  filter; while set, the filter line (above) reads "Filtrado por {miembro}" (joined with " · "
  to the other parts) and "Quitar filtro" clears it with the rest, replacing history (R12). It
  works inside every lens.
- **Lens (M3):** the list reads the lens (MASTER §5.1) as `tx_list {view}`: Mío lists entries on
  my personal accounts and every shared entry of the household, each with "mi parte" ($0 when I
  have no share, whatever the split mode) (DEC-200 Q2, DEC-207) *(approved, M3/DEC-219)*; Hogar, household accounts and
  shared entries from personal accounts; Todo, everything (DEC-200 Q2). The lens is not shown in
  the filter line.

## States (MASTER §7.2)

- Members not loaded yet (`app_bootstrap` pending): Compartir, Pagó, Atribuir a and the member
  filter are not rendered until it answers; nothing reflows under the user's focus (they sit
  below the focused field or in the header). Guardar is `aria-disabled` while `app_bootstrap`
  is pending on a Gasto or En cuotas, so an edit never resends without its split
  *(approved, M3/DEC-219)*. If `app_bootstrap` fails, Guardar stays `aria-disabled` on every Gasto
  and En cuotas except a **new** Gasto from a household account: an edit's `tx_update` replaces
  split and attribution, so saving without the fields would clear what is stored, and a new
  personal Gasto could be shared — and the dialog shows the form-level `ErrorAlert` "No se pudieron cargar los miembros." with an
  outline "Reintentar"; when the retry answers, focus stays where it is (on Reintentar, which
  then unmounts → Guardar, R11 a) *(approved, M3/DEC-219)*.
- Partes region states: see "the preview" above. Saving: as the M1 dialog (R4).
- `participant_list` failing: the combobox offers no suggestions and still accepts a new name.
- A category, period or member filter with no matching entries: the list's empty state "No hay
  movimientos con este filtro." with "Quitar filtro" *(approved, Design/DEC-1011)*.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| share switch | Compartir | Share |
| parts group | Partes | Shares |
| mode group (accessible name) *(approved, Design/DEC-1060)* | Forma de dividir | How to split |
| mode equal | Partes iguales | Equal parts |
| mode percent | Porcentaje | Percentage |
| mode fixed | Montos fijos | Fixed amounts |
| paid by | Pagó {nombre} | Paid by {name} |
| payer suffix | (pagó) | (paid) |
| participates (accessible name, DEC-276) | Participa: {nombre} | Takes part: {name} |
| percentOf (accessible name, DEC-276) | Porcentaje de {nombre} | {name}'s percentage |
| amountOf (accessible name, DEC-276) | Monto de {nombre} | {name}'s amount |
| receivable hint | Por cobrar | To collect |
| add someone | Agregar a alguien | Add someone |
| participant name | Nombre | Name |
| remove participant | Quitar a {nombre} | Remove {name} |
| total | Total {total} | Total {total} |
| balanced | Cuadra | Balanced |
| missing | Faltan {monto} | {amount} left to assign |
| excess | Sobran {monto} | {amount} over the total |
| fill amount | Completa el monto para repartirlo. | Enter the amount to split it. |
| fix installments | Corrige las cuotas para repartirlas. | Fix the installments to split them. |
| preview n/a | Vista previa aún no disponible. | Preview not available yet. |
| preview error | No se pudo calcular el reparto. | The split could not be calculated. |
| household account | Los gastos de una cuenta del hogar ya son del hogar; no se comparten. | Expenses from a household account already belong to the household; they are not shared. |
| fixed mismatch | Las partes no suman el total; revisa la línea de total. | The shares don't add up to the total; check the total line. |
| participant zero | Quita a esta persona o asígnale un monto. | Remove this person or give them an amount. |
| nobody to share with | Agrega a alguien para compartir o apaga Compartir. | Add someone to share with, or turn Share off. |
| type cannot share | Solo los gastos se comparten; apaga Compartir para guardar. | Only expenses can be shared; turn Share off to save. |
| members failed | No se pudieron cargar los miembros. | Members could not be loaded. |
| owner change refused | No se puede cambiar de dueño: ya hay un reembolso de una de sus partes. | The owner can't change: one of its shares has already been reimbursed. |
| loading title | Movimiento | Transaction |
| check parts | Revisa las partes. | Check the shares. |
| my share | mi parte {monto} | my share {amount} |
| entry not found | No se encontró el movimiento. | Transaction not found. |
| clears attribution | Al compartir, se quita la atribución. | Sharing removes the attribution. |
| attribute to | Atribuir a | Attribute to |
| nobody | Nadie | Nobody |
| shared marker | Compartido | Shared |
| settlement default | Pago entre miembros | Payment between members |
| reimbursement default | Reembolso de {nombre} | Reimbursement from {name} |
| reimbursed conflict | No se puede eliminar: ya hay un reembolso de una de sus partes. Elimina primero el reembolso. | Can't delete: one of its shares has been paid back. Delete the reimbursement first. |
| account scope conflict | Esta cuenta tiene gastos compartidos; no se puede cambiar su ámbito ni su dueño. Puedes archivarla. | This account has shared expenses; its scope and owner can't change. You can archive it. |
| member filter | Miembro | Member |
| all members | Todos | Everyone |
| filtered by member | Filtrado por {miembro} | Filtered by {member} |
| no rows filtered | No hay movimientos con este filtro. | No transactions match this filter. |

## Keyboard

- Tab order in the dialog: Cuenta → Categoría → Monto → Fecha → Descripción → Compartir →
  (mode group → each row: Participa (member rows) or the value input, then its `X` → Agregar a alguien) →
  Atribuir a (when shown) → Nota → Cancelar → Guardar. The remainder line is not a tab stop.
- The mode group is one tab stop (Radix ToggleGroup single: ← → move focus, Space or Enter
  selects). Space toggles Compartir and Participa.
- In the participant combobox: ↑ ↓ move through suggestions, Enter picks one (or accepts the
  typed name), Esc closes the list first and the dialog only on a second Esc.
- Enter in a value input submits the dialog, as every field (M1); it never adds a row.

## Focus (MASTER §7.3)

- Turning Compartir on keeps focus on the switch; the region appears after it in tab order.
  Turning it off keeps focus on the switch.
- Changing mode keeps focus on the mode group. Every row's value input starts empty in
  Porcentaje and Montos fijos, except when the dialog opened on a stored split in that mode.
- "Agregar a alguien" moves focus to the new row's name combobox. Picking or accepting a name
  moves focus to that row's value input (Porcentaje, Montos fijos) or keeps it on the name
  (Partes iguales).
- `X` on a participant row removes it and moves focus to the next row's first control, else the
  previous row's, else "Agregar a alguien" (R11 a).
- A preview answer never moves focus and never announces except through the remainder line's
  polite live region (one announcement per answer, only when its text changed).
- Guardar with a `VALIDATION` on a row: focus goes to that row's input; on `shares` as a whole:
  focus stays on Guardar and the form-level message is announced; on `shares` for a household
  account or a type that cannot be shared (Rust's, or the contract shape check): focus goes to
  Cuenta or Tipo, where the message shows; the Compartir switch is never the target.
  This overrides the M1/M4 dialog's `VALIDATION` focus for split errors only. Save success and cancel follow
  the dialog's existing Focus rules (R6, M4/DEC-112; R11 b).
- Member filter: choosing a member keeps focus on the select; "Quitar filtro" follows the
  filter line's rule (the page title).

## Scrolling

- Window scroll for the page (R1; the list virtualizes with the window, R3). The dialog is
  bounded to the window as above; the Partes region is part of the dialog's scrolling body — it
  has no scroll of its own up to 6 rows, and `max-h-64` with its own scroll beyond that (two
  members + participants rarely exceed it). At 1024×700 with Compartir on, the dialog body
  scrolls and Guardar stays visible.
- A row added by "Agregar a alguien" is scrolled into view when it takes focus.

## Late results

- **Preview out of order** (R9, with the same override as the installment preview,
  *(approved, M4/DEC-115)*): only the answer for the current Cuenta, Monto, mode and rows is
  shown; a **stale** answer (for values changed since) is dropped; the last answer stays with
  `aria-busy` until the current one arrives, so the amounts do not flash while typing.
  On En cuotas the answer is also keyed on the installment preview's `total` it was asked with:
  an answer for a previous total (Precio, Cuotas or Valor cuota changed since) is dropped
  *(approved, M3/DEC-219)*.
- **Members or participants change while the dialog is open** (sync, another window): the rows
  already on screen stay as they are and are sent; Rust answers `VALIDATION` if one is no longer
  valid (shown on that row).
- **Save in flight:** as the M1 dialog (R4, R5).
- **Member filter answer for a previous member** (the select changed again): dropped (R9).
- **A delete's `CONFLICT`** for an entry with shares: no undo toast showed (the delete is not
  optimistic, above), so only the `toast.error` shows and the row stays.

## Accessibility (axe)

- U2's Vitest tests include an axe check on the dialog with Compartir on in each mode, with a
  participant row and with a `VALIDATION` shown; and on the list with shared, attributed and
  settlement rows (M9/DEC-903 Q8). Rows carry names and text markers, so no state is colour
  alone (MASTER §2).

---

# M9: "Exportar CSV…" (CSV export of the list)

*(approved, M9/DEC-913)* — ruled by M9/DEC-902 Q5 (the file: `;`, UTF-8 BOM, ISO dates, signed
amount with a decimal comma and no thousands separator, a currency column, one row per
`tx_list` row under the list's filter, category as its path), M9/DEC-911 (the columns, M3's
share columns included), M9/DEC-912 (text columns neutralised against formula injection).
Data: `tx_export_csv {input: {query, path}}` → `{rows}` (the list's own `TxQuery` without
`cursor`/`limit`) and the shell's save dialog (`dialog.saveFile`, capability
`dialog:allow-save`). Rust formats and writes the file; TS sends the query and the path and
shows the answer. Builder: E1 `feat/csv-export`. MASTER §7.3 applies by rule number.

## Layout (page header row, MASTER §5.4)

```
Transacciones          [Todas las cuentas ▾] [Miembro: Todos ▾] [⤓ Exportar CSV…] [+ Nuevo]
Filtrado por Comida · noviembre 2026 · Ana  [Quitar filtro]
```

- An `outline` button, default size (h-9), Lucide `Download` (16px, `aria-hidden`) + "Exportar CSV…". The ellipsis says a dialog follows.
- It sits after the header's filters (the account select, then M3's "Miembro" select when there are two members) and before "Nuevo", which stays the page's single primary, last (§5.4). The gap is the header's existing `gap-3`. At 1024×700 the row holds title + two selects + this button + Nuevo in its 44px (checked in the browser pass; if it doesn't fit, that is a question, never a wrap).
- There is no second toolbar and no menu: one control, which exports what the list shows.

## What it exports

The rows the list shows, **all** of them, not only the pages already loaded (M9/DEC-902 Q5): the current lens (Mío / Hogar / Todo, MASTER §5.1, sent as `view`) and every filter the list has (account, member, the drill-down's category and period). It is the same query the list sends, minus paging, read at click time. In Mío, shared rows carry "mi parte" as their own column, as the list shows it under the amount (columns: M9/DEC-911). The file name the save dialog proposes is `transacciones.csv` (en: `transactions.csv`), filtered to `*.csv`.

## States

| State | Looks | Does |
|---|---|---|
| Ready | as above | opens the native save dialog |
| List loading, not available (`NOT_IMPLEMENTED`), failed with no rows, or empty ("Aún no hay transacciones", or, with a filter, "No hay movimientos con este filtro.") | same button, `aria-disabled` (never native `disabled`, which drops focus; §5.4, R4), styled as the existing `LockedButton` (`aria-disabled:opacity-50`) | a click does nothing |
| Exporting (after a path was picked) | label "Exportando…", icon unchanged (no spinner: the kit has none in buttons and MASTER adds none); `aria-disabled` + `aria-busy`; it keeps focus (R4) | further clicks do nothing (R5: one export at a time); the rest of the page stays usable |
| Done | back to Ready | a plain toast (MASTER §7.2) "Se exportaron {n} transacciones a {archivo}." Only the file name (last path segment), never the folder; `n` is Rust's `rows`, with a plural form for 1 |
| Error | back to Ready | `toast.error` with the per-code copy (MASTER §7.2, action outside a form): `VALIDATION` on `path` → "No se pudo guardar el archivo. Elige otra carpeta o nombre."; any other code → the generic error copy |

- A cancelled save dialog does nothing: no toast, and focus stays on the button.
- An export with 0 rows can't start (empty state above), so no "0 transacciones" toast exists.

## Focus

- Before and after the dialog, focus stays on "Exportar CSV…": the native dialog returns it there, and no refetch follows an export (R6 has nothing to wait for).
- In flight: focus stays on the button (R4).
- R11: the button never disappears while it holds focus. If the page unmounts mid-export (sidebar navigation), the new page's focus rule applies (R13).

## Scrolling

Window scroll (R1), unchanged. The button adds no height: the header row is 44px.

## Late results

- **R7 (the origin is gone):** when the answer arrives after the user left Transacciones, the toast still shows (success or error), because the file was or wasn't written and the user needs to know. Focus does not move, and nothing else happens. This is the toast-only reading of R7: no input or dialog reopens.
- **R9:** a lens switch or a filter change while an export is in flight doesn't affect it. The file holds the lens and filter at click time, and the toast's count says what was written. The button stays "Exportando…" across a lens switch (it isn't unmounted by one) and returns to Ready when the answer arrives.
- Reads and writes never pause offline (M2/DEC-69). The export is local.

## In the browser (devserver)

The HTTP transport has no native save dialog. As with the rates import (`createPromptOpenFile`), the dev build prompts for a path on the devserver's machine, and an empty answer is a cancel. The flow is proven over HTTP and on the Mac (owner check #2).

## Screen readers

The button's name is its label. "Exportando…" with `aria-busy` is read on focus. The toast is announced by Sonner's live region as the page's other toasts are. No extra live region.

---

# M5: refunds ("Devolución")

DEC-501 Q1, closing M2/X-30. Money that comes back on an expense category is a refund. It is worked out from the entry, not
stored, and every report already nets it. Data (C0's names): `tx_create` / `tx_update` with the `refund` type (`RefundInput`
{account, category, amount, date, description, memo}); `TxKind` gains `refund` in `tx_list` and `tx_get`. Builder: F1. Approved by the owner; a detail no
earlier ruling settled is marked *(DEC-513)*.

## Layout: the dialog

```
[ Gasto | Ingreso | Transferencia | En cuotas | Cambio de moneda ]
Cuenta        [Cuenta corriente ▾]
Categoría     [Ropa ▾]
Monto         [     12.000] CLP
[■] Es una devolución
    Te devolvieron dinero de un gasto: baja lo gastado en esa categoría.
```

- **"Es una devolución"** is a `Switch` under Monto, in Monto's column beside Fecha (N-522), on **Gasto** only, off by default *(DEC-513)*. A refund uses an expense category and an amount typed without a sign, so everything else in Gasto stays as it is.
  The line under it (`text-xs text-muted-foreground`, its `aria-describedby`) shows while it is on.
- With it on, the title reads "Nueva devolución", or "Editar devolución", and Guardar sends the `refund` type.
- **It cannot be shared or attributed** (DEC-501; DEC-201 Q6). Turning it on hides "Atribuir a" and clears it, with "Al
  marcarla como devolución, se quita la atribución." when one was set. Compartir hides when it was off from the start; once it was
  on, it stays rendered until the refund switch or the type changes or the dialog closes, so turning it off as the message asks
  never removes the focused control. When Compartir is **on**, both
  stay as they are, nothing is dropped silently, and Guardar shows under the switch "Una devolución no se comparte; apaga
  Compartir para guardar." (the form's shape check; Rust refuses it as well). Turning Compartir off then keeps "Atribuir a" hidden, on "Nadie" (override of "Shared and
  attributed are exclusive" above); it comes back when the refund switch goes off.
- **"Pagó {nombre}"** does not show on a refund: nobody paid. Its line keeps its height, so the switch below never moves.
- **An expense that paid a recurring item** (M4) stops paying it when it becomes a refund: "Al marcarla como devolución, {recurrente}
  vuelve a quedar pendiente." shows under the switch before Guardar, when it paid the date just before the item's next one
  *(DEC-513, DEC-523)*. For an older date it only stops paying: "Al marcarla como devolución, deja de pagar {recurrente}."
  While the item's name isn't loaded, {recurrente} reads "un pago recurrente". Deleting an entry or clearing its link moves no
  date (M4/DEC-118).
- **Changing type:** to Ingreso, Transferencia, En cuotas or Cambio de moneda the switch hides and keeps its value in the
  form, as every hidden field (M4 above).
- **Editing:** a refund opens on Gasto with the switch on. An expense can become a refund and the other way round; a shared
  expense stops being shared and becomes a refund in one save, once Compartir is off (DEC-524). A reconciled one is refused as any other.
- A refund is not linked to the purchase it returns (DEC-501).

## List rows

- As an expense row, on every list built on `TxRowDto` (today only Transacciones): the category, then after the description
  a `text-xs text-muted-foreground` "Devolución", which never truncates (as DEC-248's marks). The amount is `+` in
  `foreground` (MASTER §2), never `success`.
- Reports do not change: a refund still lowers its category, and one larger than the spending still reads "crédito".
- Under a category's drill-down it shows in its expense category.
- "Eliminar" and its undo toast ("Transacción eliminada") are M1's.

## States (MASTER §7.2)

- `VALIDATION` under the field Rust names; an income category sent by an old form reads "Elige una categoría de gasto."
- Loading, load error and empty are the dialog's and the list's own.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| button | Exportar CSV… | Export CSV… |
| in flight | Exportando… | Exporting… |
| done (one) | Se exportó 1 transacción a {archivo}. | Exported 1 transaction to {file}. |
| done (other) | Se exportaron {n} transacciones a {archivo}. | Exported {n} transactions to {file}. |
| unwritable / invalid path | No se pudo guardar el archivo. Elige otra carpeta o nombre. | The file couldn't be saved. Choose another folder or name. |
| default file name | transacciones.csv | transactions.csv |
| dialog filter name | CSV | CSV |
| refund switch | Es una devolución | It is a refund |
| refund hint | Te devolvieron dinero de un gasto: baja lo gastado en esa categoría. | You got money back from an expense: it lowers what you spent in that category. |
| refund new | Nueva devolución | New refund |
| refund edit | Editar devolución | Edit refund |
| refund marker | Devolución | Refund |
| refund clears attribution | Al marcarla como devolución, se quita la atribución. | Marking it as a refund removes the attribution. |
| refund frees recurring | Al marcarla como devolución, {recurrente} vuelve a quedar pendiente. | Marking it as a refund makes {recurring} unpaid again. |
| refund stops paying recurring | Al marcarla como devolución, deja de pagar {recurrente}. | Marking it as a refund means it no longer pays {recurring}. |
| refund recurring unnamed | un pago recurrente | a recurring payment |
| refund cannot share | Una devolución no se comparte; apaga Compartir para guardar. | A refund can't be shared; turn Share off to save. |
| refund category | Elige una categoría de gasto. | Choose an expense category. |

Glossary: Export ⇄ Exportar (M9 design Records).

## Keyboard

- Tab order: … Monto → "Es una devolución" → Fecha …; Space toggles it.

## Focus (MASTER §7.3)

- Turning it on or off keeps focus on the switch; what appears or hides comes after it. Refused with Compartir on: focus goes
  to "Es una devolución", where the message shows. Save and cancel are the dialog's (R6, R11 b).

## Scrolling

- As the dialog: bounded to the window, Guardar in view at 1024×700. The page scrolls with the window (R1).

## Late results

- Save in flight: R4, R5. A category tree that arrives late never changes the switch (R9). An entry shared in another window
  while this dialog is open: the refund is saved and that sharing is lost, as saving an expense without one does (DEC-524). If a
  friend already paid their part back, Rust's `CONFLICT` shows as the form-level message and nothing changes.

## Accessibility (axe)

- F1's Vitest tests include an axe check (M9/DEC-903 Q8) on the dialog with the switch on, with the sharing message, and on
  the list with a refund row. "Devolución" and the `+` are text, so the kind is never told by color.

## After changing a category

A saved change of category offers "Crear regla" in a toast: `pages/reglas.md` ("Crear regla"), built by U3.
