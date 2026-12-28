# Page: Liquidar cuentas (settle-up)

> **Status:** *(approved, M3/DEC-219)* — ruled by DEC-201 Q4/Q5 (settlements between members'
> personal accounts; external participants and "Por cobrar"), DEC-202 Q7 (per currency, never
> converted; inter-member debt is not net worth), DEC-203 Q10/Q11 (screens; running balance;
> failure modes). Builder: U3 `feat/ui-settle-up`; data from K2 `feat/settle-up` (DEC-204).

Overrides and extends [MASTER.md](../MASTER.md). Data (C0's names): `settle_up_summary` →
`SettleUpDto {balances[], entries[], receivables[]}`; `settlement_create {input: {fromAccountId,
toAccountId, amount, date, description?}}` and `reimbursement_create {input: {participantId,
shareIds[], toAccountId, date, description?}}` → `TxDetailDto`; `account_list {view: "combined"}`
(both members' personal accounts and their owners, whatever the lens; Q-9 a), `app_bootstrap` → `members`, `me`. Every amount is a `display` from
Rust; the page adds, subtracts and converts nothing (CLAUDE.md rule 5).

## Layout

```
Liquidar cuentas                                                   [Registrar pago]
┌ Entre ustedes ─────────────────────────────────────────────────────────────────┐
│ CLP   ● Pedro le debe a ● Ana                    $45.000          [Saldar]     │
│ USD   Están a mano                                                             │
└────────────────────────────────────────────────────────────────────────────────┘
┌ Movimientos desde que quedaron a mano ─────────────────────────────────────────┐
│ CLP                                                                            │
│ 20 dic   Supermercado Líder      Compartido · ● Pagó Ana            $30.000    │
│ 18 dic   Pago entre miembros     ● Pedro → ● Ana                    $15.000    │
└────────────────────────────────────────────────────────────────────────────────┘
┌ Lo que te deben ───────────────────────────────────────────────────────────────┐
│ Javiera · CLP                                $10.000    [Registrar reembolso]  │
│   20 dic   Supermercado Líder                $10.000                           │
│   02 dic   Cena                               $8.000                           │
└────────────────────────────────────────────────────────────────────────────────┘
```

- **Route** `/settle-up`, nav item "Liquidar cuentas" (`HandCoins`, MASTER §5.4). Not a grid
  page. Header row: the title and the page's primary "Registrar pago" (shown with two members;
  with one member there is no one to pay, and the page has no primary).
- **Lens (M3):** lens-independent — settle-up is household data (DEC-202 Q9), the same in Mío,
  Hogar and Todo; a lens switch does nothing here *(approved, M3/DEC-219)*.
- **Entre ustedes** (`Card`): one row per currency in `balances` (Rust's order), each never converted
  (DEC-202 Q7): the currency code (`text-xs text-muted-foreground`, 40px column),
  then "{deudor} le debe a {acreedor}" with both member dots (MASTER §2), the amount `display`
  right-aligned (`tabular-nums`, `foreground`: a debt between members is neither income nor an
  expense), and an outline small "Saldar" button (accessible name "Saldar {moneda}") that opens
  "Registrar pago" prefilled for that currency. A currency whose running balance is zero reads
  "Están a mano" (no amount, no button). With `balances` empty (two members who have shared
  nothing yet) the card shows one row "Están a mano" without a currency *(approved, M3/DEC-219)*.
  When either member lacks a live personal account in a row's currency (DEC-203 Q11.6 needs one
  of each), "Saldar" is `aria-disabled`, described by (`aria-describedby`) a `text-xs
  text-muted-foreground` line under the row that names who: "{nombre} no tiene una cuenta
  personal activa en {moneda}; crea una para registrar el pago.", "No tienes una cuenta personal
  activa en {moneda}…" when it is me, or "Ninguno de los dos tiene una cuenta personal activa en
  {moneda}…" when both lack one (a household or archived account does not count, and the line
  says personal) *(approved, M3/DEC-219)*. The running balance is Rust's (DEC-203 Q11.1: owed to payers of shared entries minus
  settlements); the page never marks individual shares as settled for members.
- **Movimientos desde que quedaron a mano** (`Card`): for each currency with a non-zero balance,
  a `text-xs font-medium text-muted-foreground` currency caption, then the `entries` since that
  currency's balance last reached zero, newest first: date (`usePeriodNames` short day), the
  description, a `text-xs text-muted-foreground` marker — shared entries: "Compartido · " + the
  payer's dot + "Pagó {nombre}"; settlements: "{de} → {a}" with both dots — and the amount
  `display` as Rust sends it (C0's field). A row's description is a link to Transacciones'
  dialog for that entry (`/transactions?entryId=`; on arrival focus goes to that dialog's title,
  `pages/transactions.md`, an override of MASTER §7.3 R13 *(approved, M3/DEC-219)*). With every currency at zero
  the card shows one `text-sm text-muted-foreground` line: "No hay gastos compartidos pendientes."
- **Lo que te deben** (`Card`, DEC-201 Q5): one group per participant, owner and currency in
  `receivables` (each "Por cobrar" account is per owner and currency, so one group maps to one
  account — `ReceivableDto.ownerMemberId`, a C0b field, Q-m3-design-system-4 → A): "{participante} ·
  {moneda}", with the owner's member dot and name when there are two members, the group's amount
  `display`, and an outline small "Registrar reembolso" button (accessible name "Registrar
  reembolso de {participante} en {moneda}", with " para {dueño}" appended when there are two
  members) *(approved, M3/DEC-219)*; under it, the group's open shares (date, description, amount).
  With none: "Nadie te debe nada." The "Por cobrar" account balances themselves are in the
  sidebar (MASTER §5.1) and Patrimonio; this card shows the shares behind them. A "Por cobrar"
  account is `shared_summary` (DEC-211); in M3 both members live on one Mac, so no account is a
  snapshot and either member can record a reimbursement into any group (Q-8 b). How a snapshot
  group shows on the partner's own Mac is M7's *(approved, M3/DEC-219; DEC-211)*. When the group owner has no live personal account in the group's currency (Hacia
  would be empty), "Registrar reembolso" is `aria-disabled`, described by (`aria-describedby`) a
  `text-xs text-muted-foreground` line "{dueño} no tiene una cuenta personal activa en {moneda};
  crea una para registrar el reembolso." ("No tienes…" when the owner is me)
  *(approved, M3/DEC-219)*.
- **One member** (DEC-203 Q10): "Entre ustedes" shows "Agrega a tu pareja en Ajustes para dividir
  gastos entre los dos." and an outline small button "Ir a Ajustes" (to `/settings?section=hogar`,
  `pages/settings.md`); "Movimientos…" is not rendered; "Lo que te deben" works as with two.

### Registrar pago (dialog)

- `Dialog` `sm:max-w-md`, title "Registrar pago", fields (MASTER §7.1):
  - **Desde** — native `<select>` of the live personal accounts of both members, grouped by
    member (`<optgroup label="{nombre}">`), "Por cobrar" accounts excluded
    (`systemRole = receivable`).
  - **Hacia** — the same list.
  - **Monto** — `MoneyInput` in Desde's currency.
  - **Fecha** — today by default. **Descripción** — optional, placeholder "Pago entre miembros".
- From a balance row's "Saldar": Desde is preset to the debtor's first personal account in that
  currency, Hacia to the creditor's, Monto to the balance's `display` text (seeded as typed text,
  as budget.md seeds a cell; Rust parses it). From the primary: nothing preset but Fecha.
- Under Monto, `text-xs text-muted-foreground`: "Puedes pagar una parte. Si pagas más de lo que
  se debe, el saldo se invierte." (DEC-203 Q11.6: partial and overpay allowed).
- Rust's `VALIDATION` (DEC-203 Q11.6) shows under the field it names: two accounts of the same
  member, not personal, different currencies, amount ≤ 0.
- Footer: "Cancelar", "Guardar" (primary).

### Registrar reembolso (dialog)

- `Dialog` `sm:max-w-md`, title "Registrar reembolso de {participante}" (with two members
  "Registrar reembolso de {participante} para {dueño}") (DEC-201 Q5: closes whole
  shares of one participant and one currency; partial reimbursement is not in M3). One
  reimbursement settles shares of one "Por cobrar" account only: the dialog lists one group's
  shares *(approved, M3/DEC-219)*.
- **Partes** — a checkbox list of the group's open shares (date, description, amount), all
  checked. When all are checked the line under it reads "Total {monto}" with the group's
  `display` from `SettleUpDto`; with a subset it reads "{n} partes seleccionadas" (copy keys
  "n selected one" / "n selected other"; no sum is
  computed in TS; Rust records the reimbursement's amount from the shares).
- **Hacia** — native `<select>` of the group owner's live personal accounts in the group's
  currency, "Por cobrar" excluded, preset to the first (a reimbursement moves money between the
  owner's own accounts; another member's or a household account would move money between
  members outside settle-up). Rust refuses any other account with `VALIDATION` on Hacia
  *(approved, M3/DEC-219)*.
- **Fecha** — today. **Descripción** — optional, placeholder "Reembolso de {participante}".
- A note under Partes: "Solo partes completas; los reembolsos parciales no están disponibles."
- No share checked: Guardar shows the form-level message "Elige al menos una parte." (the
  form's shape check, no request).
- Footer: "Cancelar", "Guardar" (primary).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card.
- **Not yet available** (`settle_up_summary` answers `NOT_IMPLEMENTED`): the
  Hourglass block in each card; "Registrar pago" and the row buttons are not rendered.
- **Load error:** `ErrorAlert` + outline "Reintentar" (one for the page: one read feeds all
  three cards).
- **All settled:** every balance "Están a mano", "No hay gastos compartidos pendientes.", "Nadie
  te debe nada." — information, never `success` or `warning`.
- **Dialogs:** saving locks the dialog (R4, R5); `VALIDATION` under its field; `CONFLICT` and
  other errors as the form-level message with `CircleAlert`; `NOT_IMPLEMENTED` as the
  form-level "Aún no disponible" (Hourglass).

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav label | Liquidar cuentas | Settle up |
| between you | Entre ustedes | Between you |
| owes | {deudor} le debe a {acreedor} | {debtor} owes {creditor} |
| even | Están a mano | You're even |
| settle row | Saldar | Settle |
| since zero | Movimientos desde que quedaron a mano | Since you were last even |
| shared marker | Compartido · Pagó {nombre} | Shared · Paid by {name} |
| settlement marker | {de} → {a} | {from} → {to} |
| nothing pending | No hay gastos compartidos pendientes. | No shared expenses pending. |
| owed to you | Lo que te deben | Owed to you |
| nobody owes | Nadie te debe nada. | Nobody owes you anything. |
| one member | Agrega a tu pareja en Ajustes para dividir gastos entre los dos. | Add your partner in Settings to split expenses between the two of you. |
| go to settings | Ir a Ajustes | Go to Settings |
| record payment | Registrar pago | Record payment |
| from / to | Desde / Hacia | From / To |
| amount / date / description | Monto / Fecha / Descripción | Amount / Date / Description |
| payment default | Pago entre miembros | Payment between members |
| shared default (a shared entry with a blank description: Movimientos, DEC-261; Lo que te deben and the Registrar reembolso share list, DEC-273) | Gasto compartido | Shared expense |
| partial hint | Puedes pagar una parte. Si pagas más de lo que se debe, el saldo se invierte. | You can pay part of it. If you pay more than is owed, the balance flips. |
| record reimbursement | Registrar reembolso | Record reimbursement |
| reimbursement title | Registrar reembolso de {participante} | Record reimbursement from {participant} |
| shares | Partes | Shares |
| total | Total {monto} | Total {amount} |
| n selected one | {n} parte seleccionada | {n} share selected |
| n selected other | {n} partes seleccionadas | {n} shares selected |
| reimburse for owner | para {dueño} | for {owner} |
| settle name | Saldar {moneda} | Settle {currency} |
| reimburse name | Registrar reembolso de {participante} en {moneda} | Record reimbursement from {participant} in {currency} |
| no account (one) | {nombre} no tiene una cuenta personal activa en {moneda}; crea una para registrar el pago. | {name} has no active personal account in {currency}; create one to record the payment. |
| no account (both) | Ninguno de los dos tiene una cuenta personal activa en {moneda}; crea una para registrar el pago. | Neither of you has an active personal account in {currency}; create one to record the payment. |
| balance changed | El saldo cambió. Ahora: {saldo}. | The balance changed. Now: {balance}. |
| direction flipped | Revisa Desde y Hacia. | Check From and To. |
| even (in a sentence) | están a mano | you're even |
| no account (me) | No tienes una cuenta personal activa en {moneda}; crea una para registrar el pago. | You have no active personal account in {currency}; create one to record the payment. |
| no owner account | {dueño} no tiene una cuenta personal activa en {moneda}; crea una para registrar el reembolso. | {owner} has no active personal account in {currency}; create one to record the reimbursement. |
| whole shares only | Solo partes completas; los reembolsos parciales no están disponibles. | Whole shares only; partial reimbursements are not available. |
| none chosen | Elige al menos una parte. | Choose at least one share. |
| reimbursement default | Reembolso de {participante} | Reimbursement from {participant} |
| cancel / save | Cancelar / Guardar | Cancel / Save |

## Keyboard

- No grid: Tab moves through the header's primary, each balance row's "Saldar", each entry's
  description link, each group's "Registrar reembolso".
- Dialogs: fields in the order listed; the Partes checkboxes are each a tab stop (Space
  toggles); Enter in a field submits; Esc cancels (not while saving).

## Focus (MASTER §7.3)

- **Cancel** (Cancelar, Esc, overlay): focus returns to the opener — "Registrar pago", the row's
  "Saldar" or the group's "Registrar reembolso" (R11 b).
- **Registrar pago saved** (R6, M4/DEC-112): focus rests on the opener while
  `settle_up_summary` refetches; once it shows the result, focus moves to **that currency's
  "Saldar"** (by currency code); if the currency is now even (no button), to the primary
  "Registrar pago" (R11 c). If the user moved focus meanwhile, nothing moves (R10).
- **Registrar reembolso saved:** once the refetch shows it, focus moves to the same group's "Registrar reembolso" when the group remains (a subset was
  reimbursed); else the **same participant's next group's "Registrar reembolso"** (another
  currency or owner), else the next participant's, else the previous one's, else "Registrar pago"
  (R11 c), else the page title (R11 d) — the group it came from is gone when all its shares were
  closed *(approved, M3/DEC-219)*.
- `VALIDATION`: focus goes to the first field Rust names; form-level messages are `role="alert"`
  and focus stays on Guardar.
- "Ir a Ajustes" navigates from content: R13 (the new page's title). An entry's description
  link opens Transacciones' dialog for that entry, whose title takes focus (override of R13,
  `pages/transactions.md`) *(approved, M3/DEC-219)*.

## Scrolling

- Window scroll (R1). Three stacked cards; nothing scrolls inside. "Movimientos…" over 50 rows
  virtualizes with the window and keeps the focused row rendered (R3); in practice it is short
  (it restarts at every zero).
- Dialogs: MASTER §7.4. A long Partes list scrolls with the dialog's body
  *(approved, Design/DEC-1019)*. "Cancelar" and
  "Guardar" stay in view *(approved, Design/DEC-1006)*.

## Late results

- **One read for the page** (R9): a `settle_up_summary` answer is shown only while the page is
  still shown; a refetch after a save keeps the cards with `aria-busy` (R9 a) — they never flash
  to "Cargando…".
- **Changed elsewhere** (sync, another window records a settlement): the next refetch may remove
  the row or group that held focus: R11 with the targets above (the R11 note on refetches the user
  did not cause applies).
- **The balance changes while a Saldar-prefilled dialog is open** (a refetch from another window
  or sync): no field changes. A polite status line under Monto (`role="status"`) reads "El saldo
  cambió. Ahora: {saldo}." where {saldo} is the balance row's own sentence built from the "owes"
  copy key with the new `amount.display` (or "están a mano"); when the direction flipped it
  adds "Revisa Desde y Hacia." The user decides; Guardar still sends what the dialog shows
  *(approved, M3/DEC-219)*.
- **A dialog's save answers after the refetch already removed its row's balance** (settled
  elsewhere meanwhile): the dialog is still open, so its answer is shown in it (R7 does not apply
  to an open dialog): success closes it and focus follows the save targets above; `VALIDATION`
  stays in the dialog.
- **Save in flight:** the dialog cannot be closed; Guardar is `aria-disabled` + `aria-busy`
  (R4); a second Guardar does nothing (R5).
- **Lens switch while here:** nothing refetches (lens-independent); answers are never dropped
  for a lens.

## Accessibility (axe)

- U3's Vitest tests include an axe check on the page with balances in two currencies, with one
  member (the invite), with "Nadie te debe nada.", and with each dialog open (M9/DEC-903 Q8).
  Debtor and creditor are names in text, not colours (MASTER §2 "Member colours").
