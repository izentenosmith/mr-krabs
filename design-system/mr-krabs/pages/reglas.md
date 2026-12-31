# Page: Reglas (rules, remembered categories, ignored suggestions)

> **Status:** approved by the owner (DEC-513). The behaviour is ruled by
> DEC-503 Q9, DEC-504 Q11 and DEC-505 Q15; a detail no earlier ruling settled is marked *(DEC-513)*. Builder: U3,
> which also owns the rule dialog other screens open and lands before U2 (N-503).
> A workbook's budgets and savings transfers are not part of M5 (DEC-559, DEC-565): what this page still says of them comes out when the workbook's commands are built.

Overrides and extends [MASTER.md](../MASTER.md). FR-TX-10, FR-TX-12, FR-IM-08. Data (C0's names): `rule_list`,
`rule_save`, `rule_move`, `rule_delete`, `rule_apply_preview`, `rule_apply`, `import_mapping_list`,
`import_mapping_update`, `import_mapping_delete`, `suggestion_ignored_list`, `suggestion_restore`,
`rule_propose` (the texts, category and scope a new rule starts with, and whether a rule already covers it, N-506).

**Lens (M3):** lens-independent.

A category comes from the file first, then from a rule, then from a suggestion learned on this Mac (DEC-503). This page
is where the user sees and corrects all three. Nothing on it changes a saved transaction except "Aplicar a
movimientos…", which shows what it will change first.

## Layout

```
Reglas de movimientos
         [ Reglas | Categorías recordadas | Sugerencias ignoradas ]      [Nueva regla]
┌──────────────────────────────────────────────────────────────────────────────────┐
│ 1  Supermercados                                          [House] Hogar       ⋯  │
│    Descripción contiene «SUPERMERCADO» → Supermercado                            │
│ 2  Arriendo                                    [Laptop] Solo en este Mac      ⋯  │
│    Descripción contiene «ARRIENDO» y monto de $400.000 a $600.000 → Arriendo     │
│ 3  Farmacia    Desactivada                                [House] Hogar       ⋯  │
└──────────────────────────────────────────────────────────────────────────────────┘
```

- **Route** `/rules`, opened from Importar's "Reglas" and Categorías' "Reglas" (DEC-505 Q15). It has no sidebar item, and
  no sidebar item is active while it shows.
- **Not Recurrentes' rules.** `recurring.md` has its own "Reglas", "Nueva regla" and "Crear regla" for payments that repeat; they
  open that page's editor and nothing here changes them. So the two are not confused, this page's title is "Reglas de
  movimientos" *(DEC-513)*; the buttons that lead here still say "Reglas" (DEC-505).
- **Header row:** the title, a `ToggleGroup` with the three sections *(DEC-513)*, kept in the URL
  (`?section=mappings`, `?section=ignored`), and the primary "Nueva regla", shown on the first section only.
- `/rules?rule={id}` (the review's "Regla" link) opens the page with that rule's dialog over it.

### Reglas

- One row per rule: its position, its name, its scope ("Hogar" with `House` in `scope-household`, Design/DEC-1002; "Solo en este
  Mac" with `Laptop` in `muted-foreground`: MASTER §2), and
  below a sentence with its conditions and what it sets. A rule turned off is `text-muted-foreground` and says
  "Desactivada". Conditions are joined by commas and a last "y", results by commas: "Descripción contiene «X», cuenta Visa y monto
  de $5.000 a $20.000 → Hogar, nota «Y», estado Pendiente".
- **Order** (DEC-508): the user orders one list; for each of category, note and status the first
  rule that matches and sets it wins. Stages are stored but not shown. A hint above the list says "La primera regla que calza gana."
  A new rule goes first (DEC-509); one that is edited keeps its place. The row menu has
  "Subir" and "Bajar", also ⌥↑ and ⌥↓ (as Categorías).
- **Row menu:** "Editar…", "Subir", "Bajar", "Activar" or "Desactivar", "Aplicar a movimientos…", "Eliminar…".
- A rule kept from an older version that sets a payee shows "Beneficiario: {nombre} (no se usa)" and keeps it when
  edited (N-500).
- **Editing** a rule never changes a review that is open, also when it was opened from the review's "Regla" link: the toast says "Regla
  guardada. Se usa desde la próxima importación." The review's row is corrected there.
- **Eliminar…** asks: "¿Eliminar «{nombre}»?" / "Deja de usarse en las próximas importaciones. Tus movimientos no cambian."
  (DEC-505). After it, the message "Regla eliminada" (MASTER §7.2), as in Recurrentes *(approved, M9/DEC-967)*.

### Rule dialog

Used by "Nueva regla", "Editar…" and "Crear regla…" in the review and in Transacciones; not by Recurrentes.

```
Nueva regla
Nombre       [Contiene «FARMACIA SUR»    ]
Cuando se cumple todo esto
 [Descripción ▾] [contiene ▾] [FARMACIA SUR      ]  [×]
 [Monto       ▾] [entre    ▾] [5.000] y [20.000] [CLP ▾] [×]
 [+ Agregar condición]
Entonces
 Categoría   [Salud ▾]
 Nota        [            ]
 Estado      [No cambiar ▾]
Alcance      (•) Hogar  ( ) Solo en este Mac
                                       [Cancelar] [Guardar]
```

- **Condiciones** — at least one; all must hold. Descripción: contiene, empieza con, es, es una de, coincide con (expresión
  regular). Monto: es, entre; without sign (N-500), with a currency `<select>` after the value: the app's currencies, preset to the
  currency of a Cuenta condition when there is one, else the base currency. Cuenta: es, es una de. Fecha: es, entre.
  Text is compared ignoring case and accents, with ñ as n *(DEC-532)*, except "coincide con". "Es una de" takes values separated with Enter as
  removable chips.
- **Entonces** — at least one of Categoría, Nota and Estado (DEC-503: no payees or tags). Estado: "No cambiar", "Liquidado",
  "Pendiente". Categoría offers both kinds under "Gastos" and "Ingresos". An expense category also fits money coming in,
  which becomes a refund; a rule with an income category does not match money going out.
- **Nombre** — optional; empty, Rust names it from its first condition *(DEC-513)*, or from all its "contiene" ones when the first is "contiene" *(DEC-538)*, with the copy table's "default name" texts, cut at 80 characters with "…" (DEC-528).
- **Place** — for a new rule, the dialog's footer says on its left, always in view, "Quedará primera en la lista: se usa antes que las demás."
  (`text-xs text-muted-foreground`); "Editar…" has no such line.
- **Alcance** — "Hogar" syncs, "Solo en este Mac" does not. Preset to "Solo en este Mac" when the rule comes from a row or a
  transaction of a personal or `private` account, or names one in any condition ("es una de" included), else "Hogar" (DEC-504 Q11). The
  preset follows the conditions until the user touches it. The line under it: "Hogar: tu
  pareja también la usa y ve su texto." While "Hogar" is chosen and a condition names a `private` account, this warning takes that line's
  place, also when editing: "Esta regla nombra una cuenta privada ({cuenta}). Con «Hogar», tu pareja podrá ver esta regla y el nombre de la cuenta." *(DEC-544)*
  (`TriangleAlert`, `warning`, `role="status"`; several accounts are joined by commas). It does not block (DEC-509).
- `VALIDATION` shows under the condition or field Rust names: "Escribe un texto.", "La expresión no es válida.", "El
  primer monto debe ser menor.", "Está archivada; elige otra opción". No condition: "Agrega al menos una condición."; nothing
  to set: "Elige al menos una cosa que cambiar." More than 20 conditions: "Una regla admite hasta 20 condiciones."; more than 50
  values in "es una de": "Se admiten hasta 50 valores." *(DEC-544)*

### "Crear regla"

A rule is only made when the user says so (DEC-503). There are two ways in, both opening the dialog filled in with
one "Descripción contiene «{texto}»" condition for each text and the category chosen; nothing is saved until Guardar.

- **In the review:** the row menu's "Crear regla…" (importar.md). Once saved, the rule is used at once on that review's rows,
  separately for category, note and status (DEC-508): the category on rows that have none or only a suggested one, the note and the
  status where no rule and no user set one. A toast says "Regla creada. Se usó en {n} filas de esta revisión.", or only "Regla creada." when it was used on none
  *(DEC-513)*. What came from the file, another rule or the user does not
  change, and a row counts once.
- **In Transacciones:** after saving an expense, income or refund whose category was changed, a toast says "Categoría cambiada a
  {categoría}" with "Crear regla" *(DEC-513)*. It is not an undo toast, so ⌘Z ignores it.
  It shows only when no rule already gives that category to that transaction.
- The texts are `rule_propose`'s: one for each piece of the description without a number, and all must hold *(DEC-537)*. "COMPRA 1234 LIDER"
  opens with contiene «COMPRA» and contiene «LIDER».

### Aplicar a movimientos

"Aplicar a movimientos…" opens a `Dialog` (`sm:max-w-2xl`) with `rule_apply_preview`'s list:

- "{n} movimientos cambiarían:" and one row each with a checkbox (all ticked; the list has only what this rule decides, so what an earlier rule in the
  order already gives is not in it, DEC-508), date, description, amount (money in with no category yet as MASTER §2,
  Design/DEC-1002), and what changes:
  "Salud → Farmacia". Reconciled transactions are not listed, and "{n} conciliados no se tocan." says so. Nor
  are transfers, exchanges, opening balances and purchases in cuotas (saved ones can't be edited, M4/DEC-109): "{n} compras en
  cuotas no se pueden cambiar." shows when there are any. A third line counts the others whose category the rule would change but leaves
  alone (DEC-528), listed or not: "{n} movimientos mantienen su categoría: pagan un recurrente, o un ingreso pasaría a ser devolución o al revés." *(DEC-544)* A rule that sets a note or a status shows "Nota: {antes} → {después}" or
  "Estado: {antes} → {después}"; an empty note reads "sin nota".
- Primary "Aplicar a {n} movimientos", sending the ticked ids, so exactly what was listed changes (REQ-509). Below:
  "No se puede deshacer de una vez." because no undo covers it. With none ticked it is `aria-disabled`, described by "Elige al menos un
  movimiento."
- On a rule that is off or whose category or account is archived, the menu item is `aria-disabled`, described by "Activa la regla para
  aplicarla." or "Edítala para aplicarla."
- The request carries the preview's token, so Rust knows what the list was made from. One changed since then is left alone: the toast reads "Regla aplicada a {n} movimientos. {m} habían cambiado y
  quedaron igual." When none was left to change: "No se cambió nada: los movimientos habían cambiado."
- **The rule itself changed since the preview:** Rust refuses, nothing is written, the list is asked again and the line "La regla cambió;
  revisa de nuevo." shows above it (`role="alert"`), with focus on the dialog's title. If it was deleted, "Esa regla ya no existe."
- Nothing to change: "Ningún movimiento cambiaría." and only "Cerrar".

### Categorías recordadas

- Grouped by saved format (`text-xs font-medium text-muted-foreground` caption with its scope): "«{nombre en el archivo}» →
  {categoría}", with "cargos" or "abonos" after the name when what is remembered is for one side only ("«Varios» (cargos) → Ropa"), or, for a workbook name, always its part of the sheet, "Ingresos", "Gastos" or "Ahorro" ("«Otros» (Ingresos) → Otros ingresos", DEC-544), or the savings account for the workbook. "Cambiar" (a `SearchSelect` in a `sm:max-w-md` dialog titled "Cambiar «{nombre}»", the side included, with "Guardar" / "Cancelar"; for a statement's name it lists
  expense categories only unless the side is "abonos", which takes both kinds; for a workbook's, the same kind as
  what it goes to now, whatever its part of the sheet: income categories, expense categories, or savings and investment accounts, in a "Hogar" format only fully shared ones, DEC-509) and "Olvidar"
  (row menu, no confirmation: next time the name is asked again). Deleting affects future imports only (DEC-505).

### Sugerencias ignoradas

- "No sugerir {categoría} para «{texto}»", with an outline small "Volver a permitir" (`suggestion_restore`). A line above the
  list: "Las sugerencias se calculan en este Mac con tus movimientos; solo se guarda lo que ignoras." (DEC-503).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in the section's card.
- **Empty:** Reglas: "Aún no hay reglas. Crea una con «Nueva regla» o al revisar una importación."; Categorías recordadas: "Aquí
  quedan las categorías que asocies al importar."; Sugerencias ignoradas: "No has ignorado ninguna sugerencia." The first with
  `Inbox`, the other two as one `text-sm text-muted-foreground` line.
- **Not yet available:** the Hourglass block in the card; "Nueva regla" disabled.
- **Load error:** `ErrorAlert` with an outline "Reintentar" in the card; "Nueva regla" is disabled, as while it
  loads *(approved, Design/DEC-1071)*.
- **A rule whose category or account was archived:** the sentence adds "Archivada" (`Archive`) after its name and
  "No se aplica hasta que la edites." in `text-xs text-muted-foreground`.
- **`?rule=` that no longer exists:** the page shows with `toast.error` "Esa regla ya no existe."

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title | Reglas de movimientos | Transaction rules |
| button to this page | Reglas | Rules |
| sections | Reglas / Categorías recordadas / Sugerencias ignoradas | Rules / Remembered categories / Ignored suggestions |
| new | Nueva regla | New rule |
| edit title | Editar regla | Edit rule |
| order hint | La primera regla que calza gana. | The first rule that matches wins. |
| off | Desactivada | Off |
| menu | Editar… / Subir / Bajar / Activar / Desactivar / Aplicar a movimientos… / Eliminar… | Edit… / Move up / Move down / Turn on / Turn off / Apply to transactions… / Delete… |
| moved | {nombre}: posición {n} de {m} | {name}: position {n} of {m} |
| old payee | Beneficiario: {nombre} (no se usa) | Payee: {name} (not used) |
| sentence join | {condición}, {condición2} y {condición3} → {resultado}, {resultado2} | {condition}, {condition2} and {condition3} → {result}, {result2} |
| sentence text | Descripción {operador} «{texto}» | Description {operator} “{text}” |
| sentence one of | Descripción es una de «{texto}», «{texto2}» | Description is one of “{text}”, “{text2}” |
| sentence amount | monto {monto} / monto de {a} a {b} | amount {amount} / amount from {a} to {b} |
| sentence account | cuenta {cuenta} / cuenta es una de {cuenta}, {cuenta2} | account {account} / account is one of {account}, {account2} |
| currency name | Moneda del monto | Currency of the amount |
| sentence date | fecha {fecha} / fecha del {a} al {b} | date {date} / date from {a} to {b} |
| change mapping title | Cambiar «{nombre}» | Change “{name}” |
| sentence note | nota «{nota}» | note “{note}” |
| sentence status | estado {estado} | status {status} |
| delete title | ¿Eliminar «{nombre}»? | Delete “{name}”? |
| delete body | Deja de usarse en las próximas importaciones. Tus movimientos no cambian. | It stops being used in future imports. Your transactions don't change. |
| name | Nombre | Name |
| when | Cuando se cumple todo esto | When all of this is true |
| fields | Descripción / Monto / Cuenta / Fecha | Description / Amount / Account / Date |
| operators | contiene / empieza con / es / es una de / coincide con (expresión regular) / entre | contains / starts with / is / is one of / matches (regular expression) / between |
| and | y | and |
| add condition | Agregar condición | Add condition |
| remove condition | Quitar condición {n} | Remove condition {n} |
| then | Entonces | Then |
| results | Categoría / Nota / Estado | Category / Note / Status |
| no change | No cambiar | Don't change |
| goes first | Quedará primera en la lista: se usa antes que las demás. | It will be first in the list: it is used before the others. |
| private account | Esta regla nombra una cuenta privada ({cuenta}). Con «Hogar», tu pareja podrá ver esta regla y el nombre de la cuenta. | This rule names a private account ({account}). With “Household”, your partner will be able to see this rule and the account's name. |
| scope | Alcance: Hogar / Solo en este Mac | Scope: Household / Only on this Mac |
| scope hint | Hogar: tu pareja también la usa y ve su texto. | Household: your partner uses it too and sees its text. |
| text missing | Escribe un texto. | Enter some text. |
| bad regex | La expresión no es válida. | The expression isn't valid. |
| bad range | El primer monto debe ser menor. | The first amount must be the smaller one. |
| bad dates | La primera fecha debe ser anterior. | The first date must be earlier. |
| no condition | Agrega al menos una condición. | Add at least one condition. |
| no result | Elige al menos una cosa que cambiar. | Choose at least one thing to change. |
| too many (DEC-544) | Una regla admite hasta 20 condiciones. / Se admiten hasta 50 valores. | A rule can have up to 20 conditions. / Up to 50 values are allowed. |
| add an account to "es una de" (DEC-544) | Agregar cuenta… | Add account… |
| default name | Contiene «{texto}» / Contiene «{texto}» y «{texto2}» / Contiene «{texto}», «{texto2}» y «{texto3}» | Contains “{text}” / Contains “{text}” and “{text2}” / Contains “{text}”, “{text2}” and “{text3}” |
| default name, other text conditions (DEC-528) | Empieza con «{texto}» / Es «{texto}» / Coincide con «{texto}» / Es una de «{texto}», «{texto2}» | Starts with “{text}” / Is “{text}” / Matches “{text}” / Is one of “{text}”, “{text2}” |
| default name, amount (DEC-528) | Monto {monto} / Monto de {a} a {b} | Amount {amount} / Amount from {a} to {b} |
| default name, account (DEC-528) | Cuenta {cuenta} / Cuenta es una de {cuenta}, {cuenta2} | Account {account} / Account is one of {account}, {account2} |
| default name, date (DEC-528) | Fecha {fecha} / Fecha del {a} al {b} | Date {date} / Date from {a} to {b} |
| created in review | Regla creada. Se usó en {n} filas de esta revisión. | Rule created. Used on {n} rows of this review. |
| created | Regla creada. | Rule created. |
| category changed | Categoría cambiada a {categoría} | Category changed to {category} |
| create rule | Crear regla | Create rule |
| apply title | Aplicar «{nombre}» | Apply “{name}” |
| apply count | {n} movimientos cambiarían: | {n} transactions would change: |
| apply change | {antes} → {después} | {before} → {after} |
| apply reconciled | {n} conciliados no se tocan. | {n} reconciled are left alone. |
| apply category kept (DEC-544) | {n} movimientos mantienen su categoría: pagan un recurrente, o un ingreso pasaría a ser devolución o al revés. | {n} transactions keep their category: they pay a recurring item, or income would become a refund or the other way round. |
| apply button | Aplicar a {n} movimientos | Apply to {n} transactions |
| apply no undo | No se puede deshacer de una vez. | It can't be undone in one go. |
| applied | Regla aplicada a {n} movimientos. | Rule applied to {n} transactions. |
| applied partly | Regla aplicada a {n} movimientos. {m} habían cambiado y quedaron igual. | Rule applied to {n} transactions. {m} had changed and were left as they were. |
| apply nothing | Ningún movimiento cambiaría. | No transaction would change. |
| mapping | «{nombre}» → {destino} | “{name}” → {target} |
| mapping, one side | «{nombre}» (cargos) → {destino} / «{nombre}» (abonos) → {destino} | “{name}” (charges) → {target} / “{name}” (credits) → {target} |
| one side in titles and names | {nombre} (cargos) / {nombre} (abonos) | {name} (charges) / {name} (credits) |
| rule saved | Regla guardada. Se usa desde la próxima importación. | Rule saved. It is used from the next import on. |
| none ticked | Elige al menos un movimiento. | Choose at least one transaction. |
| can't apply | Activa la regla para aplicarla. / Edítala para aplicarla. | Turn the rule on to apply it. / Edit it to apply it. |
| apply all skipped | No se cambió nada: los movimientos habían cambiado. | Nothing was changed: the transactions had changed. |
| rule changed | La regla cambió; revisa de nuevo. | The rule changed; check again. |
| change / forget | Cambiar / Olvidar | Change / Forget |
| ignored | No sugerir {categoría} para «{texto}» | Don't suggest {category} for “{text}” |
| allow again | Volver a permitir | Allow again |
| ignored hint | Las sugerencias se calculan en este Mac con tus movimientos; solo se guarda lo que ignoras. | Suggestions are worked out on this Mac from your transactions; only what you ignore is saved. |
| empty rules | Aún no hay reglas. Crea una con «Nueva regla» o al revisar una importación. | No rules yet. Create one with “New rule” or while reviewing an import. |
| empty mappings | Aquí quedan las categorías que asocies al importar. | The categories you match while importing are kept here. |
| empty ignored | No has ignorado ninguna sugerencia. | You haven't ignored any suggestion. |
| archived | Archivada | Archived |
| archived rule | No se aplica hasta que la edites. | It isn't applied until you edit it. |
| rule gone | Esa regla ya no existe. | That rule no longer exists. |
| archived value | Está archivada; elige otra opción | It is archived; choose another option |
| status values | Liquidado / Pendiente | Cleared / Pending |
| apply installments | {n} compras en cuotas no se pueden cambiar. | {n} purchases in installments can't be changed. |
| apply note / status | Nota: {antes} → {después} / Estado: {antes} → {después} | Note: {before} → {after} / Status: {before} → {after} |
| empty note (DEC-544) | sin nota | no note |
| format this version can't read (DEC-544) | Formato no disponible | Format not available |
| workbook parts (DEC-544) | Ingresos / Gastos / Ahorro | Income / Expenses / Savings |
| close | Cerrar | Close |
| names | Más acciones para {nombre} / Quitar {valor} / Volver a permitir {categoría} para {texto} / Cambiar la categoría de {nombre} | More actions for {name} / Remove {value} / Allow again: {category} for {text} / Change the category of {name} |

### Copy: singular forms (n = 1)

| Key | es-CL | en |
|---|---|---|
| created in review | Regla creada. Se usó en {n} fila de esta revisión. | Rule created. Used on {n} row of this review. |
| apply count | {n} movimiento cambiaría: | {n} transaction would change: |
| apply reconciled | {n} conciliado no se toca. | {n} reconciled is left alone. |
| apply installments | {n} compra en cuotas no se puede cambiar. | {n} purchase in installments can't be changed. |
| apply category kept | {n} movimiento mantiene su categoría: paga un recurrente, o un ingreso pasaría a ser devolución o al revés. | {n} transaction keeps its category: it pays a recurring item, or income would become a refund or the other way round. |
| apply button | Aplicar a {n} movimiento | Apply to {n} transaction |
| applied | Regla aplicada a {n} movimiento. | Rule applied to {n} transaction. |
| applied partly, second part | {m} había cambiado y quedó igual. | {m} had changed and was left as it was. |

## Keyboard

- The lists are plain lists, not grids: each row's name is a button that opens it, then its menu button. ⌥↑ and ⌥↓ on either
  move the rule; the new position is announced politely.
- In the dialog, Tab goes name → each condition (field, operator, value, a Monto's currency, `X`) → "Agregar condición" → results → Alcance →
  footer. Enter in a field saves, except in "es una de", where it adds the value.

## Focus (MASTER §7.3)

- Arriving: the page title (R13). With `?rule=`: the dialog's title, as `transactions.md` does for `?entryId=` (override of
  R13); closing it removes the parameter (R12) and focuses that rule's name button.
- Changing section: focus stays on the `ToggleGroup`.
- **Rule dialog** opens on the first condition's value. "Agregar condición": the new row's field select. `X`: the next
  condition's field, else the previous, else "Agregar condición" (R11 a).
- Cancelled: its opener (R11 b); from the toast in Transacciones, where focus was. Saved here: the rule's name button, by id
  (R6). Saved from the review: the row it came from; from the toast in Transacciones, where focus was.
- **"Cambiar" in Categorías recordadas:** cancelled or saved, that row's "Cambiar" (R11 b, R6).
- **Subir / Bajar:** the menu closes and focus stays with the rule (R6). At either end the item is `aria-disabled`.
- **Eliminar, Olvidar, Volver a permitir:** the next row, else the previous, else "Nueva regla" when shown, else the page title
  (R6, R11). Eliminar cancelled: the row's menu button.
- **Aplicar:** opens on the dialog's title; cancelled or done, the rule's menu button.
- `VALIDATION`: the first field Rust names.

## Scrolling

- Window scroll (R1); each list virtualizes over 50 rows and keeps the focused row rendered (R3).
- Widths at 1024×700 (704px inside the card): position 24 · name and sentence the rest · scope 152 · menu 32 *(approved,
  Design/DEC-1011)*. The sentence
  wraps to two lines, then truncates with its tooltip (DEC-247), which opens below it: above, it would hide
  the rule's name, which has the focus *(approved, M5/DEC-545)*.
- The dialogs are bounded to the window and scroll between header and footer; the apply list scrolls with the body and
  virtualizes over 50 rows (R3).

## Late results

- **Saving:** the dialog stays open and locked until the answer (R4). A second move or toggle waits for the first (R5).
- **Section changed while loading:** the earlier section's answer is dropped (R9).
- **Apply preview answered after its dialog closed:** dropped (R9). **Apply answered after leaving the page:** the toast only (R7).
- **A rule changed or deleted elsewhere** (sync, another window) while its dialog is open: the fields stay; saving a deleted one
  answers `NOT_FOUND`, shown as "Esa regla ya no existe." in the dialog.
- **A long import is running:** this page waits like any other (importar.md, "Other pages wait").

## Accessibility (axe)

- U3's Vitest tests include an axe check (M9/DEC-903 Q8) on each section, full and empty; the rule dialog with each kind of
  condition and with errors; and the apply preview.
