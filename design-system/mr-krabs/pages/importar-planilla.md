# Page: Importar planilla (the household workbook)

> **Status:** approved by the owner (DEC-513), without budgets since DEC-559 and without savings transfers since DEC-565, and with
> unsure rows since DEC-571. The user confirms each heading since DEC-576; its step and texts are DEC-577, DEC-579 and DEC-581. The
> behaviour is ruled by DEC-503 Q8 as those changed it, and FR-IM-06; a detail no earlier ruling settled is marked *(DEC-513)*. Builder: U4.

Overrides and extends [MASTER.md](../MASTER.md) and [importar.md](importar.md): choosing the file, refusals,
progress, cancelling, the review, Commit, discard and undo are specified there and only the differences are
here. Data (C0's names): `import_workbook_headings`, `import_workbook_stage`, `import_workbook_get`, `import_workbook_update`, then
`import_rows` and the review's commands. Every amount and balance is Rust's.

**Lens (M3):** lens-independent, as importar.md.

The workbook is one import: its movements and its opening-balance changes are committed together and undone together
(DEC-503 Q8). Its planned budgets and planned savings are not read, and nothing here mentions them (DEC-559). The user prepares it here, reviews its rows in the review, and commits there.

## Layout

When `import_detect` recognises the workbook, Importar opens a dialog first, because everything else depends
on it:

```
Importar planilla del hogar
Año                 [2026        ]
Cuenta por defecto  [Cuenta del hogar ▾]
                              [Cancelar] [Continuar]
```

"Continuar" (primary) calls `import_workbook_headings` with the year; the button is `aria-busy` and the fields ignore input
meanwhile. The same dialog then shows its second step *(DEC-577, DEC-579)*:

```
Importar planilla del hogar
Confirma qué hay bajo cada encabezado.

INGRESOS                                 [Ingresos ▾]
  Sueldo, Bono · 14 montos en 12 meses · $9.600.000
GASTOS FIJOS                             [Gastos   ▾]
  Luz, Agua, Gas y 2 más · 60 montos en 12 meses · $2.400.000
PLANTA                                   [Elige    ▾]
  Horas extra · 3 montos en 3 meses · $180.000
Sin encabezado                           [Elige    ▾]
  Arriendo · 1 monto en 1 mes · $300.000

Sin montos en el año: Gas, Varios · Es un encabezado
                                  [Volver] [Confirmar]
```

"Confirmar" (primary) calls `import_workbook_stage` with the year, the account and an answer for each heading, in one request. The dialog
closes at once, its fields kept in memory, and the progress block takes Importar's cards. Ready, it opens
`/import/{batchId}/workbook`. Refused, the dialog comes back at the step the message belongs to, with its fields and the message; if the user left meanwhile, it does so
when they return to Importar, after the toast "Falta un paso para importar {archivo}.". Cancelled, Importar stays.

```
Planilla 2026                                             ⋯  [Revisar movimientos]
hogar-2026.xlsx                                      Falta 1 fila por asociar.
┌ Filas de la planilla ────────────────────────────────────────────────────────┐
│ Fila              Tipo          Va a                      Cuenta             │
│ Feria             [Gasto   ▾]   [Elige una categoría ▾]   [Por defecto ▾]    │
│ Gastos                                                                       │
│ Otros             [Ingreso ▾]   [Otros ingresos ▾]        [Por defecto ▾]    │
│ Ingresos                                                                     │
│ Otros             [Gasto   ▾]   [Varios ▾]                [Por defecto ▾]    │
│ Gastos                                                                       │
│ Fondo emergencia  [No importar ▾]                                            │
│ Ahorro                                                                       │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Meses ───────────────────────────────────────────────────────────────────────┐
│ [✓] Enero       84 movimientos                                               │
│ [ ] Noviembre   91 movimientos    Ya tienes 37 movimientos en este mes       │
│ [✓] Diciembre   60 movimientos    ⚠ No cuadra con el total de la hoja        │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Saldos ──────────────────────────────────────────────────────────────────────┐
│ Cuenta              Saldo inicial antes   Saldo inicial después   Saldo hoy  │
│ Cuenta del hogar      Sin saldo inicial              $1.840.000           $0 │
│                                                      1 ene 2026              │
│ El saldo de hoy no cambia: se ajusta el saldo inicial.                       │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Dialog:** Año is text, preset by Rust from the file when it finds one. Cuenta por defecto lists live
  accounts in the base currency, "Por cobrar" excluded; the history is meant for one of the
  household's with a balance of 0 today, so it shows whole in Hogar and creates no debt between the two (DEC-559). An empty Año says "Escribe un año."; no account chosen, "Elige una cuenta."; no accounts at all,
  importar.md's "Crea una cuenta para importar.". The account can be changed later from the page's
  "Más acciones" → "Cambiar cuenta…", this same dialog without Año, titled "Cuenta por defecto", with "Guardar". It sends the change
  in one `import_workbook_update`; a failure shows in the dialog, which stays open. A changed account prepares the rows again: the choices on this page stay, those made in the
  review are lost, and when there are any (`hasChoices`) the dialog says "La revisión se prepara de nuevo y se pierde lo que elegiste."
  under Cuenta. "Cambiar año…" asks for the
  year and the file (importar.md, "Reading an open review again"), and "Cambiar encabezados…" for the file. Both show the headings again,
  proposed as the first time, with "La revisión se prepara de nuevo y se pierde lo que elegiste." above them *(DEC-579)*.
- **Encabezados** *(DEC-576 to DEC-580)*, the dialog's second step. Nothing is saved before it is confirmed, and Rust refuses to prepare a
  review while a heading has no answer.
  - One line per heading of the year, in the file's order, all from Rust: its name with its remarks in brackets *(DEC-582)*, its select, and under them (`text-xs
    text-muted-foreground`) its first three names and how many more, its amounts, its months and their total, as the cells say it: no sign is added,
    because its direction is what is being asked, and one that adds up to less than zero keeps its minus. docs/06 says which names are listed.
  - **Choices:** Ingresos, Gastos, Ahorro and "No es un encabezado". It starts with what Rust proposes, or empty, showing "Elige".
    A heading that is twice in one month, and "Sin encabezado", also have "Depende de la fila": each of its rows then
    starts with Tipo empty. "Sin encabezado" has no "No es un encabezado".
  - "Sin encabezado" is there only when some rows have no heading: above the first one, or after a line that adds others up.
  - **The last line** names those without amounts all year that are not on the list, each with "Es un encabezado" *(DEC-579)*.
    It isn't there when there are none, and needs no answer.
  - "No es un encabezado" and "Es un encabezado" ask Rust for the list again, because the counts of the others change. The answers
    already given stay. One that was said to be none stays on the list while something is under it, so it can be changed back. A name
    that the user made a heading goes back to the last line instead: its answer is taken out, not sent as "No es un encabezado".
  - "Volver" goes to the first step and keeps the answers; with another year they are asked again. Closing the dialog loses them, and
    nothing is remembered for next year's file.
  - The file changed since the list was read (`headingsChanged`): the new list, with "La planilla cambió. Confirma los encabezados
    de nuevo." above it (`role="alert"`).
- **Header row:** title "Planilla {año}", the actions menu ("Cambiar cuenta…", "Cambiar encabezados…", "Cambiar año…" and "Descartar…"), and the primary
  "Revisar movimientos", `aria-disabled` while a row without a target has movements in a ticked month, described by the visible line "Falta {n} fila por asociar.".
- Three cards *(DEC-513, DEC-559)* in that order. Every change is saved at once with
  `import_workbook_update`; there is no save button. The page opens again as it was left, with a Tipo whose Va a is not chosen yet included. The page can be left and is in "Sin terminar", where
  "Continuar" returns to it, or to the review once "Revisar movimientos" was pressed (saved with `import_workbook_update`).
  Until then its line says "Planilla {año}" without counts *(DEC-589)*, because Rust gives the review no rows before it is opened.
- **A row without a target closes the review again.** When a change here leaves one that blocks, or its category or account is
  archived elsewhere (States), Rust takes that mark back:
  "Continuar" and the review's address lead to this page until every row is matched and "Revisar movimientos" is pressed, and
  `import_commit` is refused meanwhile. The choices made in the review stay.

### Filas de la planilla

- One row per label of the workbook, unmatched ones first, then the file's order. A label is its name and the part of the sheet it is
  in (DEC-511), so "Otros" can be there twice, each row with its own Tipo, Va a and Cuenta. Every row says its part under the name:
  "Ingresos", "Gastos" or "Ahorro" (`text-xs text-muted-foreground`). The part is the one confirmed for its heading. A label
  without one, under "Depende de la fila", shows "Depende de la fila" in its place *(DEC-581)*. It never changes here, also when
  the user picks another Tipo. Wherever else a label is named (control names, "¿Cambiar «{nombre}»?", Reglas), the
  part follows in parentheses when the name is in more than one: "Otros (Ingresos)". **Tipo** (Gasto, Ingreso,
  No importar) is preset by Rust and can be changed (FR-IM-06). A row of Ahorro starts as "No importar": there are no savings transfers
  in M5 (DEC-565). **Va a** is a category of that kind (DEC-55 groups, with
  "Crear categoría…" as the list's last option, opening importar.md's dialog with "Tipo" fixed to the row's; created, it is chosen); "No importar" has
  none. What Va a says is remembered at Commit for next year's file, and with it Tipo; "No importar" and Cuenta are not. It is kept in a saved
  format named "Planilla del hogar" that Importar lists with the others *(DEC-513)*. It starts as "Hogar", or as "Solo en este Mac" when
  Cuenta por defecto is personal (DEC-504 Q11), and its scope is changed there.
  While it is "Hogar", a label is not remembered when its Cuenta, or any account in the transaction of one of its rows (the other one of a transfer too), is not fully shared (`shared_full`): the
  choice serves this import only (DEC-509), and "Solo en esta importación" shows under Va a (`text-xs text-muted-foreground`).
- **Cuenta** is "Por defecto" or another account in the same currency (DEC-503: changeable per row). It applies to
  every movement of that label; a single movement's account is changed in the review (below).
- "No importar" leaves the label out *(DEC-513)*.
- **A row that asks** *(DEC-571, DEC-577)*: only one that could count twice, or that the sheet doesn't place (docs/06 lists them), and
  those under "Depende de la fila". The rows around it don't ask. Its label starts with Tipo empty,
  showing "Elige un tipo" *(DEC-572)*, and counts as a row without a target. The user picks Gasto, Ingreso or No importar before going on.
  An empty Tipo goes before any other start: also in Ahorro, which otherwise starts as "No importar", and also when last year's Tipo is
  remembered, because the doubt is about this file.
- **Rows that add others up** *(DEC-571)* are left out. When there are any, a line under the list says how many: "Se dejaron fuera {n} filas
  que solo suman otras.", or for one "Se dejó fuera {n} fila que solo suma otras." (`text-xs text-muted-foreground`) *(DEC-572)*.
  {n} counts each one in each month, a heading's own subtotal included.
- Changing Tipo empties Va a when its choice no longer fits.
- Because every label is matched here, the review's unknown-categories panel does not show for a workbook.

### Meses

- Twelve rows with a checkbox and Rust's count. A month with no movements in the file reads "Sin movimientos" and
  has no checkbox.
- A month that already has transactions starts unticked and says how many (DEC-503). Ticking it brings its rows to
  the review, where the duplicate rule applies row by row (DEC-501 Q3), and shows "Solo se buscan
  duplicados en la cuenta de cada fila.": what is recorded in another account is not found (DEC-565).
- A month with rows under "Depende de la fila" has no total to compare: the file doesn't say their direction.
- A month whose rows do not add up to its sheet's total shows `TriangleAlert` in `warning` with "No cuadra con el
  total de la hoja" and, below, "Las filas suman {filas}; la hoja dice {hoja}." It does not block.

### Saldos

- Every account that receives rows, or the other side of a transfer that no row of an open statement brings: its opening balance before and after, with its date under each amount
  (`text-xs text-muted-foreground`) because it moves to before the first movement, and today's balance, the same before and
  after (DEC-503 Q8, X-503). An account without an opening balance shows "Sin saldo inicial" before. The amounts are
  asked again after each change to Filas or Meses, keeping the old ones `aria-busy` (R9 a).
- They count the rows Commit would create: those of the ticked months, without the ones omitted or merged in the review. The card
  shows that each time it is read, and the review of a
  workbook shows "Saldo inicial de {cuenta}: {antes} → {después}" as one of its notices, or "Cambian {n} saldos
  iniciales" with the link "Ver planilla" when there are several. An account that had none reads "Saldo inicial nuevo de {cuenta}: {después}".
  The three carry the `Info` icon in `muted-foreground` *(DEC-589)*.
- While no account changes, the card says "Aún no cambia ningún saldo inicial." *(DEC-589)*

### The review of a workbook

importar.md's, with these differences:

- The summary line names the year instead of the period: "Planilla 2026"; its "Cambiar" is "Ver planilla", a link back
  to this page. Going back loses nothing by itself. A change here affects only the rows of that label or month: unticked, or with
  "No importar", they leave the review. With another Tipo or another Cuenta they are prepared again as if they
  had just been read, and nothing chosen for them in the review stays. With another
  category in Va a, they take it unless the user chose theirs ("Elegida por ti").
- **Asked first** *(DEC-513)*: while the review has choices (`hasChoices`), a change that prepares rows
  again or takes them out opens a `Dialog` with `role="alertdialog"`: "¿Cambiar «{nombre}»?" / "Se pierde lo que elegiste en sus filas en la revisión.", with
  "Cancelar" and "Cambiar". {nombre} is the label or the month. Until "Cambiar", nothing is sent and the control keeps its value. A Tipo
  already confirmed does not ask again when its empty Va a is chosen.
- The table adds the account to Descripción's second line when it is not the default one, and the row dialog has "Cuenta" for a
  new transaction, so one movement can go to another account than its label's (DEC-503). Its duplicates are looked for again.
- There is no closing balance to compare, and no notice about rows before the opening balance; the opening-balance notice takes its place.
- The primary names no account, because a workbook can write to several: "Importar {n} movimientos". While no row is ready to be
  recorded and some are unresolved it says "Importar" alone, with importar.md's "Faltan {n} por resolver." beside it *(DEC-589)*. The
  toast is importar.md's.
- **Nothing to import** *(DEC-589)*: with every month unticked or every label "No importar", the review says "No hay movimientos para
  importar. Marca un mes o elige un tipo en «Ver planilla»." in place of its rows. The primary is `aria-disabled` and described by that line;
  pressing it focuses "Ver planilla".
- **Rows that go to an archived account** that is not the default one, by a transfer or by their own Cuenta: "Hay filas que van a {cuenta},
  que está archivada. Reactívala o elige otra cuenta en esas filas.", with importar.md's "Ver" *(DEC-589)*.
- **Recording refused because a label's category or account was archived** *(DEC-589)*: the review closes and the user is on this page, with
  importar.md's toast "No se importó nada." and focus on the first control that says "Está archivada; elige otra opción.".
- **An account that isn't fully shared with the user** *(DEC-593, DEC-594)* is treated as an archived one, in the same places and with its own
  texts (Copy). It is not offered for the workbook. Recording refused for it says why: in the review with the way out, and as a toast
  elsewhere with the first two sentences only. When the user's own list no longer shows the account, the sentence without a name is used.
  Where it is already chosen, the control keeps its name until another is chosen.
- In Importar's history the period is the year.
- **Undo** (importar.md's preview) adds the line "A {n} saldos iniciales se les devuelve lo que movió esta importación."
- **Opening balances on undo:** the amount goes back whatever changed since, in any order of undoing (DEC-509). The date moves back toward
  the original one, but never past the first movement of a workbook import that stays; with none left, it is the original date (DEC-510).
  The preview only counts them.

**Later statements:** importing a bank statement for a month that came from here shows importar.md's workbook warning
before Commit (DEC-503).

## States (MASTER §7.2)

- **Loading:** "Cargando…" in each card with `aria-busy`; the header shows at once with the primary `aria-disabled`.
- **Empty:** a workbook with no movements is refused: the dialog comes back with "La planilla no
  tiene datos para {año}." under Año.
- **Workbook not as expected** (a missing monthly sheet, or two for one month): the dialog's form-level message "No
  encontramos las hojas de los doce meses. Revisa que sea la planilla del hogar." Nothing is kept.
  When the months that are there all have their year ("Enero 2026"), it is taken for a statement instead (docs/06).
- **Days or names not understood** *(DEC-571)* (a row of days that can't be read, no sheet that says its days, or an amount with neither a
  name nor a heading): the dialog's form-level message "No pudimos leer los días de la planilla. Cada mes necesita una fila con los días 1, 2,
  3… y un nombre en cada fila con montos." Nothing is kept.
- **Not yet available:** the Hourglass block replaces the cards; the primary is disabled.
- **Load error:** `ErrorAlert` with an outline "Reintentar", one for the page (one read feeds the three cards).
- **Archived elsewhere after it was chosen:** a label whose category is archived counts as a row without a target
  (it blocks, and is listed with the unmatched ones), still names it and says "Está archivada; elige otra opción." under Va a. An archived
  Cuenta says the same under Cuenta. An archived default account shows above the cards "La cuenta {cuenta} está archivada. Reactívala o
  elige otra en «Cambiar cuenta…»." (`role="alert"`). Choosing another, or reactivating it, clears the text.
- **A change refused** (a category archived meanwhile): the select goes back to its last saved value and its message
  shows under it (MASTER §7.1).

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| dialog title | Importar planilla del hogar | Import household workbook |
| year | Año | Year |
| default account | Cuenta por defecto | Default account |
| continue | Continuar | Continue |
| page title | Planilla {año} | Workbook {year} |
| to review | Revisar movimientos | Review transactions |
| change account / year | Cambiar cuenta… / Cambiar año… | Change account… / Change year… |
| headings lead | Confirma qué hay bajo cada encabezado. | Confirm what is under each heading. |
| headings choices | Ingresos / Gastos / Ahorro / No es un encabezado | Income / Expenses / Savings / Not a heading |
| headings depends, and a label without a part | Depende de la fila | It depends on the row |
| headings empty | Elige | Choose |
| headings counts | {n} montos en {m} meses | {n} amounts in {m} months |
| headings rows | {nombres} y {n} más | {names} and {n} more |
| headings none | Sin encabezado | No heading |
| headings last line | Sin montos en el año: {nombres} · Es un encabezado | No amounts this year: {names} · It's a heading |
| headings changed | La planilla cambió. Confirma los encabezados de nuevo. | The workbook changed. Confirm the headings again. |
| headings missing | Falta decir qué hay bajo algún encabezado. | Say what is under each heading. |
| headings buttons | Volver / Confirmar | Back / Confirm |
| change headings | Cambiar encabezados… | Change headings… |
| year missing | Escribe un año. | Enter a year. |
| pick account | Elige una cuenta. | Choose an account. |
| format name | Planilla del hogar | Household workbook |
| parts of the sheet | Ingresos / Gastos / Ahorro | Income / Expenses / Savings |
| label with its part | {fila} ({parte}) | {row} ({part}) |
| control names | Tipo de {fila} / Va a de {fila} / Cuenta de {fila} | Type of {row} / Target of {row} / Account of {row} |
| missing one | Falta {n} fila por asociar. | {n} row left to match. |
| missing other | Faltan {n} filas por asociar. | {n} rows left to match. |
| rows card | Filas de la planilla | Workbook rows |
| rows columns | Fila / Tipo / Va a / Cuenta | Row / Type / Goes to / Account |
| types | Gasto / Ingreso / No importar | Expense / Income / Don't import |
| by default | Por defecto | Default |
| choose category | Elige una categoría | Choose a category |
| choose type | Elige un tipo | Choose a type |
| months card | Meses | Months |
| month count | {n} movimientos | {n} transactions |
| month empty | Sin movimientos | No transactions |
| month in use | Ya tienes {n} movimientos en este mes | You already have {n} transactions this month |
| month in use ticked | Solo se buscan duplicados en la cuenta de cada fila. | Duplicates are only looked for in each row's account. |
| month mismatch | No cuadra con el total de la hoja | Doesn't add up to the sheet's total |
| month mismatch detail | Las filas suman {filas}; la hoja dice {hoja}. | The rows add up to {rows}; the sheet says {sheet}. |
| balances card | Saldos | Balances |
| balances columns | Cuenta / Saldo inicial antes / Saldo inicial después / Saldo hoy | Account / Opening balance before / Opening balance after / Balance today |
| no opening | Sin saldo inicial | No opening balance |
| balances hint | El saldo de hoy no cambia: se ajusta el saldo inicial. | Today's balance doesn't change: the opening balance is adjusted. |
| one balance notice | Saldo inicial de {cuenta}: {antes} → {después} | Opening balance of {account}: {before} → {after} |
| one balance notice, none before | Saldo inicial nuevo de {cuenta}: {después} | New opening balance of {account}: {after} |
| several balances notice | Cambian {n} saldos iniciales | {n} opening balances change |
| balances empty | Aún no cambia ningún saldo inicial. | No opening balance changes yet. |
| review empty | No hay movimientos para importar. Marca un mes o elige un tipo en «Ver planilla». | There are no transactions to import. Tick a month or choose a type in “See workbook”. |
| rows to an archived account | Hay filas que van a {cuenta}, que está archivada. Reactívala o elige otra cuenta en esas filas. | Some rows go to {account}, which is archived. Reactivate it or choose another account on those rows. |
| archived default account, in the review | La cuenta {cuenta} está archivada. Reactívala o elige otra en «Ver planilla». | The account {account} is archived. Reactivate it or choose another in “See workbook”. |
| commit, no row ready | Importar | Import |
| see workbook | Ver planilla | See workbook |
| not remembered | Solo en esta importación | For this import only |
| commit transactions only | Importar {n} movimientos | Import {n} transactions |
| change account title | Cuenta por defecto | Default account |
| undo balances | A {n} saldos iniciales se les devuelve lo que movió esta importación. | {n} opening balances get back what this import moved. |
| redo title | ¿Cambiar «{nombre}»? | Change “{name}”? |
| redo body | Se pierde lo que elegiste en sus filas en la revisión. | What you chose for its rows in the review is lost. |
| redo confirm | Cambiar | Change |
| archived target | Está archivada; elige otra opción. | It's archived; choose another option. |
| archived default account | La cuenta {cuenta} está archivada. Reactívala o elige otra en «Cambiar cuenta…». | The account {account} is archived. Reactivate it or choose another in “Change account…”. |
| not fully shared, under Cuenta | No se comparte completa contigo; elige otra opción. | It isn't fully shared with you; choose another option. |
| not fully shared, default account | La cuenta {cuenta} no se comparte completa contigo. Elige otra en «Cambiar cuenta…». | The account {account} isn't fully shared with you. Choose another in “Change account…”. |
| the same, no name *(proposed)* | La cuenta por defecto no se comparte completa contigo. Elige otra en «Cambiar cuenta…». | The default account isn't fully shared with you. Choose another in “Change account…”. |
| not fully shared, default account, in the review | La cuenta {cuenta} no se comparte completa contigo. Elige otra en «Ver planilla». | The account {account} isn't fully shared with you. Choose another in “See workbook”. |
| the same, no name *(proposed)* | La cuenta por defecto no se comparte completa contigo. Elige otra en «Ver planilla». | The default account isn't fully shared with you. Choose another in “See workbook”. |
| rows to one not fully shared | Hay filas que van a {cuenta}, que no se comparte completa contigo. Elige otra cuenta en esas filas. | Some rows go to {account}, which isn't fully shared with you. Choose another account on those rows. |
| the same, no name *(proposed)* | Hay filas que van a una cuenta que no se comparte completa contigo. Elige otra cuenta en esas filas. | Some rows go to an account that isn't fully shared with you. Choose another account on those rows. |
| rows that convert a transaction of one not fully shared, a notice of its own with "Ver" *(proposed)* | Hay filas que convierten en transferencias movimientos de {cuenta}, que no se comparte completa contigo. Elige otra opción en esas filas. | Some rows turn transactions in {account} into transfers, and it isn't fully shared with you. Choose another option on those rows. |
| the same, no name *(proposed)* | Hay filas que convierten en transferencias movimientos de una cuenta que no se comparte completa contigo. Elige otra opción en esas filas. | Some rows turn transactions into transfers in an account that isn't fully shared with you. Choose another option on those rows. |
| recording refused, not fully shared | No se importó nada. Cambiaría el saldo inicial de {cuenta}, que no se comparte completa contigo. Elige otra cuenta en «Ver planilla». | Nothing was imported. It would change the opening balance of {account}, which isn't fully shared with you. Choose another account in “See workbook”. |
| the same, no name *(proposed)* | No se importó nada. Cambiaría el saldo inicial de una cuenta que no se comparte completa contigo. Elige otra cuenta en «Ver planilla». | Nothing was imported. It would change the opening balance of an account that isn't fully shared with you. Choose another account in “See workbook”. |
| year empty | La planilla no tiene datos para {año}. | The workbook has no data for {year}. |
| sheets missing | No encontramos las hojas de los doce meses. Revisa que sea la planilla del hogar. | We couldn't find the twelve monthly sheets. Check that it is the household workbook. |
| days unreadable | No pudimos leer los días de la planilla. Cada mes necesita una fila con los días 1, 2, 3… y un nombre en cada fila con montos. | We couldn't read the workbook's days. Each month needs a row with the days 1, 2, 3… and a name on every row with amounts. |
| sums left out | Se dejaron fuera {n} filas que solo suman otras. | {n} rows that only add others up were left out. |

### Copy: singular forms (n = 1)

| Key | es-CL | en |
|---|---|---|
| headings counts, one amount | {n} monto en {m} mes | {n} amount in {m} month |
| headings counts, one month | {n} montos en {m} mes | {n} amounts in {m} month |
| month count | {n} movimiento | {n} transaction |
| month in use | Ya tienes {n} movimiento en este mes | You already have {n} transaction this month |
| commit transactions only | Importar {n} movimiento | Import {n} transaction |
| sums left out | Se dejó fuera {n} fila que solo suma otras. | {n} row that only adds others up was left out. |
| undo balances | A {n} saldo inicial se le devuelve lo que movió esta importación. | {n} opening balance gets back what this import moved. |

**Year empty:** the screen shows the text above, with the year. `errors.import.yearEmpty` says "ese año" / "that year" because an error carries no year; it is only the general message.

## Keyboard

- No grid: Tab goes through the header, then each card in order. In Filas, each row's Tipo, Va a and Cuenta are tab
  stops named with the label ("Tipo de Supermercado"). Months are checkboxes (Space).
- From file to Commit: dialog → Enter → the headings → "Confirmar" → the first unmatched row's Va a → Meses → "Revisar movimientos" → the review's
  own path (importar.md).

## Focus (MASTER §7.3)

- The dialog opens with focus on Año when it is empty, else on Cuenta por defecto. Cancelled: "Elegir archivo" (R11 b),
  and nothing is kept.
- The dialog back after a refusal: Año when the message is under it, else "Continuar". While the block shows and when cancelled:
  importar.md's rules.
- The headings' step opens on the first empty select, else on "Confirmar". "Confirmar" is `aria-disabled` while one is empty; pressing it then
  moves focus to the first. "Volver": Año. A list made again keeps focus on the select that asked, or on the new heading's.
- "Crear categoría…" cancelled or created: that row's Va a. "¿Cambiar «{nombre}»?" cancelled or confirmed: the control that opened it.
- Arriving from "Ver planilla" with a target archived or deleted: the first control that has to be chosen again.
- Arriving at the page: its title (R13). Arriving at the review from it: the review's title (R13); "Ver planilla" back
  to this page's title (R13).
- Choosing Tipo, Va a or Cuenta keeps focus on that select. A row that is no longer unmatched keeps its place until
  the page is opened again, so it never moves under the user.
- A month's checkbox keeps focus (R4: it ignores input while saving).
- "Revisar movimientos" is `aria-disabled` while rows are missing; pressing it then moves focus to the first
  unmatched row that blocks: to its Tipo when that is empty, else to its Va a.
- "Cambiar cuenta…" opens on Cuenta por defecto. It, "Cambiar encabezados…" and "Cambiar año…" cancelled: the actions menu button (R11 b);
  saved: the page title.

## Scrolling

- The headings' list scrolls inside the dialog; its lead and its buttons stay in view.
- Window scroll (R1); the cards do not scroll inside. Filas virtualizes with the window over 50 rows and keeps the
  focused row rendered (R3).
- Widths at 1024×700 (704px inside a card): Fila the rest (min 9rem) · Tipo 128 · Va a 192 · Cuenta 176. Saldos: Cuenta
  the rest, the three amounts at least 144 each and growing to their widest. Names truncate with their tooltip; amounts never do (DEC-247).
- A saved change scrolls nothing.

## Late results

- **Two quick changes to different rows:** one `import_workbook_update` at a time (R5); the second select is `aria-busy`
  and sent when the first ends, so nothing the user chose is lost *(DEC-513)*. This is
  an override of R5, which would ignore the second.
- **"Revisar movimientos" waits for the changes still being saved** *(approved, M5/DEC-591)*. From the press until the
  review opens, or until something that couldn't be saved keeps the page here, the rows, the months and the "⋯" menu can't be
  changed: they keep their look, value and focus, and only the button is dimmed (R4). This is an override of MASTER §7.3 R4,
  which leaves the rest of the page usable: a change made meanwhile could miss the review. The sidebar and Atrás stay free, and
  coming back during the wait finds the page still locked until the wait ends; the page then stays, for the user to press again.
- **Balances and counts** always belong to the latest answer; an older one is dropped (R9).
- **Transactions changed elsewhere meanwhile:** a refetch updates "Ya tienes…". If they change after the last read, Commit
  answers `needs_review` (importar.md).
- **Leaving with a save in flight:** it is saved; on failure a `toast.error` says so (R7).
- **Preparing the workbook** uses importar.md's progress block, leaving and coming back included.

## Accessibility (axe)

- U4's Vitest tests include an axe check (M9/DEC-903 Q8) on both steps of the dialog; the page with unmatched rows, a month in use and a
  month that doesn't add up; and the review of a workbook.
- U4 records real-browser numbers at 1024×700 with more than 50 rows (DEC-500).
