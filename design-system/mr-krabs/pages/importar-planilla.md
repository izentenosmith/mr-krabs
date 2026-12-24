# Page: Importar planilla (the household workbook)

> **Status:** proposed; needs the owner's approval before any UI work (DEC-500). The behaviour is
> ruled by DEC-503 Q8 and FR-IM-06; what no ruling settles is marked *(proposed)* with a short name. Builder: U4.

Overrides and extends [MASTER.md](../MASTER.md) and [importar.md](importar.md): choosing the file, refusals,
progress, cancelling, the review, Commit, discard and undo are specified there and only the differences are
here. Data (C0's names): `import_workbook_stage`, `import_workbook_get`, `import_workbook_update`, then
`import_rows` and the review's commands. Every amount and balance is Rust's.

**Lens (M3):** lens-independent, as importar.md.

The workbook is one import: its movements, its opening-balance changes and its budgets are committed together
and undone together (DEC-503 Q8). The user prepares it here, reviews its rows in the review, and commits there.

## Layout

When `import_detect` recognises the workbook, Importar opens a dialog first, because everything else depends
on it:

```
Importar planilla del hogar
Año                 [2026        ]
Cuenta por defecto  [Cuenta corriente ▾]
Presupuestos para   (•) Hogar  ( ) Personal
                              [Cancelar] [Continuar]
```

"Continuar" (primary) calls `import_workbook_stage` with the year, the account and the budgets' scope, in one request. The dialog
closes at once, its fields kept in memory, and the progress block takes Importar's cards. Ready, it opens
`/import/{batchId}/workbook`. Refused, the dialog comes back with its fields and the message; if the user left meanwhile, it does so
when they return to Importar, after the toast "Falta un paso para importar {archivo}.". Cancelled, Importar stays.

```
Planilla 2026                                             ⋯  [Revisar movimientos]
hogar-2026.xlsx                                      Falta 1 fila por asociar.
┌ Filas de la planilla ────────────────────────────────────────────────────────┐
│ Fila              Tipo          Va a                      Cuenta             │
│ Fondo emergencia  [Ahorro  ▾]   [Elige una cuenta ▾]      [Por defecto ▾]    │
│ Ahorro                                                                       │
│ Otros             [Ingreso ▾]   [Otros ingresos ▾]        [Por defecto ▾]    │
│ Ingresos                                                                     │
│ Otros             [Gasto   ▾]   [Varios ▾]                [Por defecto ▾]    │
│ Gastos                                                                       │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Meses ───────────────────────────────────────────────────────────────────────┐
│ [✓] Enero       84 movimientos                                               │
│ [ ] Noviembre   91 movimientos    Ya tienes 37 movimientos en este mes       │
│ [✓] Diciembre   60 movimientos    ⚠ No cuadra con el total de la hoja        │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Saldos ──────────────────────────────────────────────────────────────────────┐
│ Cuenta              Saldo inicial antes   Saldo inicial después   Saldo hoy  │
│ Cuenta corriente               $500.000              $1.840.000   $1.250.000 │
│                              1 nov 2026              1 ene 2026              │
│ El saldo de hoy no cambia: se ajusta el saldo inicial.                       │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Presupuestos ─────────────────────────────────────── Hogar ──────────────────┐
│ 96 montos llenan meses vacíos. 2 ya tienen un presupuesto:                   │
│ Mes       Categoría      En Mr Krabs   En la planilla   Usar                 │
│ dic 2026  Supermercado      $450.000         $480.000   [Mr Krabs|Planilla]  │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Ahorro planificado ──────────────────────────────────────────────────────────┐
│ No se importa: en Mr Krabs el ahorro es una cuenta y no lleva presupuesto.   │
│ Fondo emergencia    12 meses    $1.200.000                                   │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Dialog:** Año is text, preset by Rust from the file when it finds one. Cuenta por defecto lists live
  accounts in the base currency, "Por cobrar" excluded. "Presupuestos para" is one scope for the whole file,
  Hogar preset (DEC-503). An empty Año says "Escribe un año."; no account chosen, "Elige una cuenta."; no accounts at all,
  importar.md's "Crea una cuenta para importar.". The account and the budgets' scope can be changed later from the page's
  "Más acciones" → "Cambiar cuenta o ámbito…", this same dialog without Año, titled "Cuenta y ámbito", with "Guardar". It sends what
  changed in one `import_workbook_update`; a failure shows in the dialog, which stays open. A changed account prepares the rows again: the choices on this page stay, those made in the
  review are lost, and when there are any (`hasChoices`) the dialog says "La revisión se prepara de nuevo y se pierde lo que elegiste."
  under Cuenta. "Cambiar año…" asks for the
  year and the file (importar.md, "Reading an open review again").
- **Header row:** title "Planilla {año}", the actions menu (those two and "Descartar…"), and the primary
  "Revisar movimientos", `aria-disabled` while a row has no target and either has movements in a ticked month or, unless its
  Tipo is Ahorro, has planned amounts, described by the visible line "Falta {n} fila por asociar.".
- Five cards *(proposed: workbook page layout)* in that order. Every change is saved at once with
  `import_workbook_update`; there is no save button. The page opens again as it was left, with a Tipo whose Va a is not chosen yet included. The page can be left and is in "Sin terminar", where
  "Continuar" returns to it, or to the review once "Revisar movimientos" was pressed (saved with `import_workbook_update`).
- **A row without a target closes the review again.** When a change here leaves one that blocks, or its category or account is
  archived elsewhere (States), Rust takes that mark back:
  "Continuar" and the review's address lead to this page until every row is matched and "Revisar movimientos" is pressed, and
  `import_commit` is refused meanwhile. The choices made in the review stay.

### Filas de la planilla

- One row per label of the workbook, unmatched ones first, then the file's order. A label is its name and the part of the sheet it is
  in (DEC-511), so "Otros" can be there twice, each row with its own Tipo, Va a and Cuenta. Every row says its part under the name:
  "Ingresos", "Gastos" or "Ahorro" (`text-xs text-muted-foreground`). The part is what the sheet says and never changes, also when
  the user picks another Tipo. Wherever else a label is named (control names, "¿Cambiar «{nombre}»?", the added-up line, Reglas), the
  part follows in parentheses when the name is in more than one: "Otros (Ingresos)". **Tipo** (Gasto, Ingreso,
  Ahorro) is preset by Rust and can be changed (FR-IM-06). **Va a** is a category of that kind (DEC-55 groups, with
  "Crear categoría…" as the list's last option, opening importar.md's dialog with "Tipo" fixed to the row's; created, it is chosen) or, for Ahorro, a savings or investment account: those rows become
  transfers from the row's account and never expenses. What Va a says is remembered at Commit for next year's file, and with it Tipo; "No importar" and Cuenta are not. It is kept in a saved
  format named "Planilla del hogar" that Importar lists with the others *(proposed: the workbook is a saved format)*. It starts as "Hogar", or as "Solo en este Mac" when
  Cuenta por defecto is personal (DEC-504 Q11), and its scope is changed there.
  While it is "Hogar", a label is not remembered when its Cuenta, or the account in its Va a, is not fully shared (`shared_full`): the
  choice serves this import only (DEC-509), and "Solo en esta importación" shows under Va a (`text-xs text-muted-foreground`).
- **Cuenta** is "Por defecto" or another account in the same currency (DEC-503: changeable per row). It applies to
  every movement of that label; a single movement's account is changed in the review (below).
- A fourth Tipo, "No importar", leaves the label out, planned amounts included *(proposed: leave a workbook row out)*.
- Changing Tipo empties Va a when its choice no longer fits.
- Because every label is matched here, the review's unknown-categories panel does not show for a workbook.

### Meses

- Twelve rows with a checkbox and Rust's count. A month with no movements in the file reads "Sin movimientos" and
  has no checkbox.
- A month that already has transactions starts unticked and says how many (DEC-503). Ticking it brings its rows to
  the review, where the duplicate rule applies row by row (DEC-501 Q3), and shows "Se buscarán duplicados."
- A month whose rows do not add up to its sheet's total shows `TriangleAlert` in `warning` with "No cuadra con el
  total de la hoja" and, below, "Las filas suman {filas}; la hoja dice {hoja}." It does not block.
- Unticking a month leaves out its movements only; its budgets have their own rule.

### Saldos

- Every account that receives rows: its opening balance before and after, with its date under each amount
  (`text-xs text-muted-foreground`) because it moves to before the first movement, and today's balance, the same before and
  after (DEC-503 Q8, X-503). An account without an opening balance shows "Sin saldo inicial" before. The amounts are
  asked again after each change to Filas or Meses, keeping the old ones `aria-busy` (R9 a).
- They count the rows Commit would create: those of the ticked months, without the ones omitted or merged in the review. The card
  shows that each time it is read, and the review of a
  workbook shows "Saldo inicial de {cuenta}: {antes} → {después}" as one of its notices, or "Cambian {n} saldos
  iniciales" with the link "Ver planilla" when there are several.

### Presupuestos

- "{n} montos llenan meses vacíos.", not shown at zero. Then only the conflicts, both amounts side by side; Mr Krabs' own is chosen until
  the user changes it (DEC-503). Equal amounts are not a conflict.
- **Labels with the same Va a are added up**, month by month: the sum is the one planned amount of that category, both to fill a month and
  beside Mr Krabs' own (DEC-509). Each such category has a line after the "llenan meses vacíos" one and before the conflicts, with Rust's total: "{categoría}: se suman
  {filas} ({total} en {n} meses)."
- With more than one conflict, "Usar en todos:" with "Mr Krabs" and "Planilla" above the table sets every row
  *(proposed: choose one side for all)*.
- With none: "Ningún presupuesto se repite." With no planned amounts in the file the card is not rendered.

### Ahorro planificado

Listed as not imported, with the months it covers and its total from Rust (DEC-503). Not rendered when there is none.

### The review of a workbook

importar.md's, with these differences:

- The summary line names the year instead of the period: "Planilla 2026"; its "Cambiar" is "Ver planilla", a link back
  to this page. Going back loses nothing by itself. A change here affects only the rows of that label or month: unticked, or with
  "No importar", they leave the review. With another Tipo, another Cuenta or another savings account they are prepared again as if they
  had just been read, and nothing chosen for them in the review stays: a label changed to Ahorro leaves no expense behind. With another
  category in Va a, they take it unless the user chose theirs ("Elegida por ti").
- **Asked first** *(proposed: ask before redoing reviewed rows)*: while the review has choices (`hasChoices`), a change that prepares rows
  again or takes them out opens an `AlertDialog`: "¿Cambiar «{nombre}»?" / "Se pierde lo que elegiste en sus filas en la revisión.", with
  "Cancelar" and "Cambiar". {nombre} is the label or the month. Until "Cambiar", nothing is sent and the control keeps its value. A Tipo
  already confirmed does not ask again when its empty Va a is chosen.
- The table adds the account to Descripción's second line when it is not the default one, and the row dialog has "Cuenta" for a
  new transaction, so one movement can go to another account than its label's (DEC-503). Its duplicates are looked for again.
- There is no closing balance to compare, and no notice about rows before the opening balance; the opening-balance notice takes its place.
- The primary names no account, because a workbook can write to several: "Importar {n} movimientos y {m} presupuestos", or
  without the part that is zero. The toast does the same: "Se
  importaron {n} movimientos y {m} presupuestos" or "Se importaron {m} presupuestos".
- In Importar's history the counts add "{n} presupuestos"; the period is the year.
- **Undo** (importar.md's preview) adds the lines "A {n} saldos iniciales se les devuelve lo que movió esta importación." and
  "{n} presupuestos vuelven a como estaban, salvo los que cambiaste después."
- **Opening balances on undo:** the amount goes back whatever changed since, in any order of undoing (DEC-509). The date moves back toward
  the original one, but never past the first movement of a workbook import that stays; with none left, it is the original date (DEC-510).
  The preview only counts them.

**Later statements:** importing a bank statement for a month that came from here shows importar.md's workbook warning
before Commit (DEC-503).

## States (MASTER §7.2)

- **Loading:** "Cargando…" in each card with `aria-busy`; the header shows at once with the primary `aria-disabled`.
- **Empty:** a workbook with no movements and no planned amounts for the year is refused: the dialog comes back with "La planilla no
  tiene datos para {año}." under Año.
- **Workbook not as expected** (a missing monthly sheet, a renamed column): the dialog's form-level message "No
  encontramos las hojas de los doce meses. Revisa que sea la planilla del hogar." Nothing is kept.
- **Not yet available:** the Hourglass block replaces the cards; the primary is disabled.
- **Load error:** `ErrorAlert` with an outline "Reintentar", one for the page (one read feeds the five cards).
- **Archived elsewhere after it was chosen:** a label whose category or savings account is archived counts as a row without a target
  (it blocks, and is listed with the unmatched ones), still names it and says "Está archivada; elige otra opción." under Va a. An archived
  Cuenta says the same under Cuenta. An archived default account shows above the cards "La cuenta {cuenta} está archivada. Reactívala o
  elige otra en «Cambiar cuenta o ámbito…»." (`role="alert"`). Choosing another, or reactivating it, clears the text.
- **A change refused** (a category archived meanwhile): the select goes back to its last saved value and its message
  shows under it (MASTER §7.1).

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| dialog title | Importar planilla del hogar | Import household workbook |
| year | Año | Year |
| default account | Cuenta por defecto | Default account |
| budgets for | Presupuestos para: Hogar / Personal | Budgets for: Household / Personal |
| continue | Continuar | Continue |
| page title | Planilla {año} | Workbook {year} |
| to review | Revisar movimientos | Review transactions |
| change setup / year | Cambiar cuenta o ámbito… / Cambiar año… | Change account or scope… / Change year… |
| year missing | Escribe un año. | Enter a year. |
| pick account | Elige una cuenta. | Choose an account. |
| format name | Planilla del hogar | Household workbook |
| parts of the sheet | Ingresos / Gastos / Ahorro | Income / Expenses / Savings |
| label with its part | {fila} ({parte}) | {row} ({part}) |
| control names | Tipo de {fila} / Va a de {fila} / Cuenta de {fila} | Type of {row} / Target of {row} / Account of {row} |
| conflict name | Usar para {categoría}, {mes} | Use for {category}, {month} |
| missing one | Falta {n} fila por asociar. | {n} row left to match. |
| missing other | Faltan {n} filas por asociar. | {n} rows left to match. |
| rows card | Filas de la planilla | Workbook rows |
| rows columns | Fila / Tipo / Va a / Cuenta | Row / Type / Goes to / Account |
| types | Gasto / Ingreso / Ahorro / No importar | Expense / Income / Savings / Don't import |
| by default | Por defecto | Default |
| choose category | Elige una categoría | Choose a category |
| choose account | Elige una cuenta | Choose an account |
| months card | Meses | Months |
| month count | {n} movimientos | {n} transactions |
| month empty | Sin movimientos | No transactions |
| month in use | Ya tienes {n} movimientos en este mes | You already have {n} transactions this month |
| month in use ticked | Se buscarán duplicados. | Duplicates will be looked for. |
| month mismatch | No cuadra con el total de la hoja | Doesn't add up to the sheet's total |
| month mismatch detail | Las filas suman {filas}; la hoja dice {hoja}. | The rows add up to {rows}; the sheet says {sheet}. |
| balances card | Saldos | Balances |
| balances columns | Cuenta / Saldo inicial antes / Saldo inicial después / Saldo hoy | Account / Opening balance before / Opening balance after / Balance today |
| no opening | Sin saldo inicial | No opening balance |
| balances hint | El saldo de hoy no cambia: se ajusta el saldo inicial. | Today's balance doesn't change: the opening balance is adjusted. |
| one balance notice | Saldo inicial de {cuenta}: {antes} → {después} | Opening balance of {account}: {before} → {after} |
| several balances notice | Cambian {n} saldos iniciales | {n} opening balances change |
| see workbook | Ver planilla | See workbook |
| budgets card | Presupuestos | Budgets |
| budgets filled | {n} montos llenan meses vacíos. | {n} amounts fill empty months. |
| budgets conflicts | {n} ya tienen un presupuesto: | {n} already have a budget: |
| budgets added up | {categoría}: se suman {filas} ({total} en {n} meses). | {category}: {rows} are added up ({total} over {n} months). |
| not remembered | Solo en esta importación | For this import only |
| budgets none | Ningún presupuesto se repite. | No budget is repeated. |
| budgets columns | Mes / Categoría / En Mr Krabs / En la planilla / Usar | Month / Category / In Mr Krabs / In the workbook / Use |
| use | Mr Krabs / Planilla | Mr Krabs / Workbook |
| use for all | Usar en todos: | Use for all: |
| planned savings card | Ahorro planificado | Planned savings |
| planned savings hint | No se importa: en Mr Krabs el ahorro es una cuenta y no lleva presupuesto. | Not imported: in Mr Krabs savings are an account and have no budget. |
| months covered | {n} meses | {n} months |
| commit both | Importar {n} movimientos y {m} presupuestos | Import {n} transactions and {m} budgets |
| commit transactions only | Importar {n} movimientos | Import {n} transactions |
| commit budgets only | Importar {m} presupuestos | Import {m} budgets |
| imported both | Se importaron {n} movimientos y {m} presupuestos | {n} transactions and {m} budgets imported |
| imported budgets only | Se importaron {m} presupuestos | {m} budgets imported |
| setup title | Cuenta y ámbito | Account and scope |
| history budgets | {n} presupuestos | {n} budgets |
| undo balances | A {n} saldos iniciales se les devuelve lo que movió esta importación. | {n} opening balances get back what this import moved. |
| redo title | ¿Cambiar «{nombre}»? | Change “{name}”? |
| redo body | Se pierde lo que elegiste en sus filas en la revisión. | What you chose for its rows in the review is lost. |
| redo confirm | Cambiar | Change |
| archived target | Está archivada; elige otra opción. | It is archived; choose another option. |
| archived default account | La cuenta {cuenta} está archivada. Reactívala o elige otra en «Cambiar cuenta o ámbito…». | The account {account} is archived. Reactivate it or choose another in “Change account or scope…”. |
| undo budgets | {n} presupuestos vuelven a como estaban, salvo los que cambiaste después. | {n} budgets go back to how they were, except those you changed later. |
| year empty | La planilla no tiene datos para {año}. | The workbook has no data for {year}. |
| sheets missing | No encontramos las hojas de los doce meses. Revisa que sea la planilla del hogar. | We couldn't find the twelve monthly sheets. Check that it is the household workbook. |

### Copy: singular forms (n = 1)

| Key | es-CL | en |
|---|---|---|
| month count | {n} movimiento | {n} transaction |
| month in use | Ya tienes {n} movimiento en este mes | You already have {n} transaction this month |
| budgets filled | {n} monto llena un mes vacío. | {n} amount fills an empty month. |
| budgets conflicts | {n} ya tiene un presupuesto: | {n} already has a budget: |
| budgets added up | {categoría}: se suman {filas} ({total} en {n} mes). | {category}: {rows} are added up ({total} over {n} month). |
| months covered | {n} mes | {n} month |
| commit and imported, each part | {n} movimiento / {m} presupuesto | {n} transaction / {m} budget |
| imported budgets only | Se importó {m} presupuesto | {m} budget imported |
| history budgets | {n} presupuesto | {n} budget |
| undo balances | A {n} saldo inicial se le devuelve lo que movió esta importación. | {n} opening balance gets back what this import moved. |
| undo budgets | {n} presupuesto vuelve a como estaba, salvo que lo cambiaras después. | {n} budget goes back to how it was, unless you changed it later. |

## Keyboard

- No grid: Tab goes through the header, then each card in order. In Filas, each row's Tipo, Va a and Cuenta are tab
  stops named with the label ("Tipo de Supermercado"). Months are checkboxes (Space). A conflict's "Usar" is a
  `ToggleGroup`, one tab stop, named "Usar para {categoría}, {mes}".
- From file to Commit: dialog → Enter → the first unmatched row's Va a → Meses → "Revisar movimientos" → the review's
  own path (importar.md).

## Focus (MASTER §7.3)

- The dialog opens with focus on Año when it is empty, else on Cuenta por defecto. Cancelled: "Elegir archivo" (R11 b),
  and nothing is kept.
- The dialog back after a refusal: Año when the message is under it, else "Continuar". While the block shows and when cancelled:
  importar.md's rules.
- "Crear categoría…" cancelled or created: that row's Va a. "¿Cambiar «{nombre}»?" cancelled or confirmed: the control that opened it.
- Arriving from "Ver planilla" with a target archived: the first control that says so.
- Arriving at the page: its title (R13). Arriving at the review from it: the review's title (R13); "Ver planilla" back
  to this page's title (R13).
- Choosing Tipo, Va a or Cuenta keeps focus on that select. A row that is no longer unmatched keeps its place until
  the page is opened again, so it never moves under the user.
- A month's checkbox, a conflict's "Usar" and "Usar en todos" keep focus (R4: they ignore input while saving).
- "Revisar movimientos" is `aria-disabled` while rows are missing; pressing it then moves focus to the Va a
  of the first unmatched row that blocks.
- A card that goes away after a refetch while it had focus: the page title (R11 d).
- "Cambiar cuenta o ámbito…" opens on Cuenta por defecto. It and "Cambiar año…" cancelled: the actions menu button (R11 b);
  saved: the page title.

## Scrolling

- Window scroll (R1); the cards do not scroll inside. Filas and the conflicts virtualize with the window over 50 rows
  and keep the focused row rendered (R3).
- Widths at 1024×700 (704px inside a card): Fila the rest (min 9rem) · Tipo 112 · Va a 208 · Cuenta 176. Saldos: Cuenta
  the rest, the three amounts at least 144 each and growing to their widest. Conflicts: Mes 80 · Categoría the rest ·
  two amounts 120 · Usar 176. Names truncate with their tooltip; amounts never do (DEC-247).
- A saved change scrolls nothing.

## Late results

- **Two quick changes to different rows:** one `import_workbook_update` at a time (R5); the second select is `aria-busy`
  and sent when the first ends, so nothing the user chose is lost *(proposed: queue quick workbook changes)*. This is
  an override of R5, which would ignore the second.
- **Balances and counts** always belong to the latest answer; an older one is dropped (R9).
- **Budgets or transactions changed elsewhere meanwhile:** a refetch updates "Ya tienes…" and the conflicts; a choice
  already made is kept while its conflict exists. If they change after the last read, Commit answers `needs_review`
  (importar.md), and when what changed is a budget the alert links "Ver planilla".
- **Leaving with a save in flight:** it is saved; on failure a `toast.error` says so (R7).
- **Preparing the workbook** uses importar.md's progress block, leaving and coming back included.

## Accessibility (axe)

- U4's Vitest tests include an axe check (M9/DEC-903 Q8) on the dialog; the page with unmatched rows, a month in use, a
  month that doesn't add up, conflicts and planned savings; and the review of a workbook.
- U4 records real-browser numbers at 1024×700 with more than 50 rows (DEC-500).
