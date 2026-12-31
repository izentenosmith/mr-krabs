# Pattern: Two Macs

Part of [MASTER.md](../MASTER.md), §5.5. "§" numbers are MASTER's, and `pages/` files override this one. Read it for anything that shows a conflict, a hidden account or a balance-only account.

What the other Mac may see is ruled by ADR-0012; this file says how it looks.
{nombre} is always the other member's name.

## Conflictos in the sidebar

- **Place:** the last nav item, after Tasas de cambio (added to §5.4's order; its page is lens-independent, as those §5.1 lists), so nothing above it moves when it comes or goes. **Icon:** `TriangleAlert` in
  `warning` (§2: "sync conflict"), the only coloured icon in the nav. The label is ordinary text and the active style is §5's.
- **Shown only while a conflict is open**. When the last one is resolved it goes at once, also from its own page, which stays
  (`pages/conflictos.md`). If it held focus, focus moves to the page title (§7.3 R11 d).
- **Count:** at the right end of the row, `text-xs font-medium tabular-nums text-foreground` in a pill with a border (`rounded-full border
  px-1.5`), no fill; over 99 it reads "99+". Each possible duplicate counts as one. The link's accessible name is "Conflictos, {n} sin
  resolver". A change of the count announces nothing.

## An account the viewer can't see

A shared expense or a payment between members can use an account the other one may not see. With two members it is always the
other one's, so its label says whose it is: "Cuenta de {nombre}".

- **Look:** `EyeOff` (14px, `aria-hidden`) and the label, both `muted-foreground`, wherever an account name shows. It truncates as any
  account name. Its hint: "Solo {nombre} ve cuál es." (§5.1 explanatory hints).
- **It never says which account it is,** not even when this Mac shows that account's balance in the sidebar.
- **Transacciones:** in Cuenta, or as the other side of a transfer. The account filter doesn't list it; the entry shows under "Todas las
  cuentas" and the other filters. In the CSV, Rust writes "Cuenta de {nombre}" in Cuenta or Otra cuenta.
- **The dialog of a shared expense:** a `text-sm text-muted-foreground` line at the top says what can be changed here. Fecha, Descripción,
  Nota and Categoría are the usual fields. Cuenta, Monto and Partes are plain text, not disabled fields. There is no type
  group, Compartir or "Eliminar": none of them could be saved.
- **Only the friends' part hidden**: the partner shared an expense with a friend and paid from an account this Mac
  has, but their "Por cobrar" isn't here. The dialog is the same, with the same four fields; Cuenta shows the account's name, and the line at
  the top is "Lo que deben los amigos de este gasto se lleva en el Mac de {nombre}. Aquí puedes cambiar la fecha, la descripción, la nota y la
  categoría; lo demás se cambia en el Mac de {nombre}." Its row in Transacciones doesn't change.
- **The read-only summary** (a purchase in cuotas, a reimbursement): no "Eliminar", and a line that says where it can be deleted. **A payment between
  members** can be deleted from any Mac that sees one of its accounts: it keeps "Eliminar" and says it moves both balances.
  A deleted one is recorded again, never restored, so its toast has no "Deshacer".
- **Liquidar cuentas** names people, not accounts, so its cards don't change. A friend's group under the partner has "Registrar reembolso"
  `aria-disabled`, described by a line under it, as that page does, once this Mac no longer has that member's accounts whole; until then it works as before.
- **Próximos** (`pages/dashboard.md`): a cuota on a hidden card isn't listed in any lens. That list is of what is paid from the accounts seen here; the
  purchase itself is in Transacciones.
- **Undoing an import** (`pages/importar.md`): an entry that now uses a hidden account blocks the undo, with its reason among that preview's.

## The partner's balance-only account

A partner's account of which this Mac has only the name, the balance and that balance's date. **Rust says which accounts these are; the setting
alone doesn't**. "Resumen compartido" is the default of every personal account, and until the partner's Mac has confirmed it has the whole account (or with no second Mac
at all) this one still has everything: such an account keeps its row, its edit button, its place in pickers and Patrimonio, as before M7. The partner's
"Por cobrar" is `shared_summary` too and follows the same rule: as before, both members' count in Patrimonio while this Mac has them whole, and once it has only
the balance it is one of the accounts left out (an override of `pages/net-worth.md`).

- **Row** (§5.1), in its usual group, in the lenses that show the partner's accounts (Todo): two lines, 52px (§4). First line: name, owner's mark, `User` and the balance,
  as any personal row. Second line, `text-xs text-muted-foreground`, right-aligned under the balance: "al {día}", with the year when it isn't this one.
- **Nothing opens:** the name is plain text also for a card, and there is no edit button: its owner edits it on their Mac.
- **Cards**: a balance-only card has no page here. Its address, also when its page was open as it became balance-only, shows "Esta tarjeta ya no está
  disponible." (`pages/cards.md`). A section in dollars follows its own state:
  - with its CLP card balance-only, this Mac doesn't have the link between them, so it is a card of its own: its row opens its own page (§5.1);
  - when only the section is balance-only, the CLP card's page keeps the block "Sección en dólares" with the balance and "al {día}" in the place of Facturado and Ciclo actual, and
    the block's usual note on whether the limit used includes it. Cuotas pendientes lists none of its plans.
- "al {día}" is a tab stop with the hint "{nombre} comparte solo el saldo de esta cuenta." (§5.1 explanatory hints).
- It is in no account picker or filter, because there is no movement of it here to choose or to find. Whether "Registrar pago" may use it is
  not settled here.
- **Patrimonio** leaves it out and says so, in Todo only: a line with `Info` above the plot, beside the page's other notes and in their style,
  "{n} cuentas de {nombre} no están incluidas: comparte solo el saldo." No button: there is nothing to fix. When those are the only accounts, the line
  shows above the empty block.

## Making an account less visible

In the account dialog (§5.1 "Ámbito and Visibilidad"), with two members, while editing and only when what is chosen shows less than what is saved
(also Hogar changed to Personal): the line under Visibilidad gives way to a warning (`text-xs text-warning`, `TriangleAlert`, `role="status"`, and the
select's `aria-describedby`). It never blocks Guardar, and it goes when the choice goes back.

- It says what the next sync removes, what stays, and what it can't reach: backups, and what was already seen.
- **When the owner is the partner,** it is this Mac that loses it: their Mac always has the whole account, and this one removes its copy once theirs has confirmed it. The warning says that instead.
- **A rule or an import format** changed from "Hogar" to "Solo en este Mac" shows the same kind of warning under Alcance.

**Focus:** choosing keeps focus on the select. **Scrolling:** the warning is taller than the line it replaces; the dialog's body scrolls and
Guardar stays in view (§7.4). **Late results:** nothing is asked. **Accessibility (axe):** the account dialog's axe check adds the warning, and the
sidebar's adds the Conflictos item and a balance-only row.

| Key | es-CL | en |
|---|---|---|
| conflicts nav label | Conflictos | Conflicts |
| conflicts accessible name one / other | Conflictos, {n} sin resolver | Conflicts, {n} unresolved |
| hidden account | Cuenta de {nombre} | {name}'s account |
| hidden account, members not loaded | Cuenta de tu pareja | Your partner's account |
| hidden account hint | Solo {nombre} ve cuál es. | Only {name} sees which one it is. |
| dialog line | {nombre} pagó con una cuenta que no ves. Aquí puedes cambiar la fecha, la descripción, la nota y la categoría; lo demás se cambia en el Mac de {nombre}. | {name} paid from an account you don't see. Here you can change the date, description, note and category; the rest is changed on {name}'s Mac. |
| summary, cuotas or reimbursement | Usa una cuenta de {nombre} que no ves. Solo se puede eliminar en el Mac de {nombre}. | It uses an account of {name}'s that you don't see. It can only be deleted on {name}'s Mac. |
| summary, payment between members | Para cambiar este pago, elimínalo y regístralo de nuevo. Eliminarlo cambia también el saldo de {nombre}. | To change this payment, delete it and record it again. Deleting it changes {name}'s balance too. |
| became hidden while editing | No se guardó: ahora solo {nombre} puede cambiar el monto, la cuenta o el reparto, en su Mac. | Not saved: only {name} can change the amount, account or split now, on their Mac. |
| import that can't be undone, reason | Ahora usa una cuenta de {nombre} que no ves. | It now uses an account of {name}'s that you don't see. |
| reimbursement on the other Mac | Este reembolso se registra en el Mac de {nombre}. | This reimbursement is recorded on {name}'s Mac. |
| balance date | al {día} | as of {day} |
| balance-only hint | {nombre} comparte solo el saldo de esta cuenta. | {name} shares only this account's balance. |
| left out of net worth one | {n} cuenta de {nombre} no está incluida: comparte solo el saldo. | {n} of {name}'s accounts is not included: only its balance is shared. |
| left out of net worth other | {n} cuentas de {nombre} no están incluidas: comparte solo el saldo. | {n} of {name}'s accounts are not included: only their balance is shared. |
| less visible, to "Resumen compartido" | Al sincronizar, sus movimientos se quitan del Mac de {nombre}; seguirá viendo el saldo. Los gastos compartidos se quedan, sin decir la cuenta. No alcanza a sus respaldos ni a lo que ya vio. | On the next sync, its transactions are removed from {name}'s Mac; they will still see the balance. Shared expenses stay, without naming the account. It doesn't reach their backups or what they already saw. |
| less visible, to "Privada" | Al sincronizar, esta cuenta se quita del Mac de {nombre}. Los gastos compartidos se quedan, sin decir la cuenta. No alcanza a sus respaldos ni a lo que ya vio. | On the next sync, this account is removed from {name}'s Mac. Shared expenses stay, without naming the account. It doesn't reach their backups or what they already saw. |
| less visible, partner's, to "Resumen compartido" | La cuenta es de {nombre}. Cuando su Mac la tenga completa, sus movimientos se quitan de este; aquí seguirás viendo el saldo. Los gastos compartidos se quedan, sin decir la cuenta. | The account is {name}'s. Once their Mac has all of it, its transactions are removed from this one; you will still see the balance here. Shared expenses stay, without naming the account. |
| less visible, partner's, to "Privada" | La cuenta es de {nombre}. Cuando su Mac la tenga completa, se quita de este. Los gastos compartidos se quedan, sin decir la cuenta. | The account is {name}'s. Once their Mac has all of it, it is removed from this one. Shared expenses stay, without naming the account. |
| rule or format less visible | Al sincronizar, se quita del Mac de {nombre}. No alcanza a sus respaldos. | On the next sync, it is removed from {name}'s Mac. It doesn't reach their backups. |

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| All | The whole section, unless a row below says otherwise | M7/DEC-713 to DEC-715, DEC-717, M7/DEC-704, DEC-706 to DEC-708 |
| Conflictos in the sidebar | Shown only while a conflict is open | DEC-708 |
| An account the viewer can't see | A shared expense or a payment between members… | DEC-704 Q4, M7/DEC-713, DEC-715 |
| An account the viewer can't see | The dialog of a shared expense | DEC-706 Q8 |
| An account the viewer can't see | Only the friends' part hidden | M7/DEC-722 |
| An account the viewer can't see | The read-only summary | DEC-712 |
| The partner's balance-only account | A partner's account of which this Mac has… | DEC-707 Q11, M7/N-703, DEC-211 |
| The partner's balance-only account | It is in no account picker or filter,… | M7/X-703 |
| Making an account less visible | It says what the next sync removes, what… | DEC-704 Q6 |
| Making an account less visible | When the owner is the partner, | DEC-708 Q12 |
| Making an account less visible | A rule or an import format | DEC-704 Q6 |
