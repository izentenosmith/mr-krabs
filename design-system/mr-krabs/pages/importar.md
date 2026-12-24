# Page: Importar (history, column matching, review, undo)

> **Status:** proposed; needs the owner's approval before any UI work (DEC-500). The behaviour is
> ruled by DEC-501 to DEC-505; what no ruling settles is marked *(proposed)* with a short name. Builders: U1
> (Importar, column matching, undo) and U2 (the review). The workbook's own screen is
> [importar-planilla.md](importar-planilla.md); rules are [reglas.md](reglas.md).

Overrides and extends [MASTER.md](../MASTER.md). FR-IM-01, FR-IM-03, FR-IM-05, FR-IM-07, FR-TX-07.
Data (C0's names): `import_detect`, `import_preview`, `import_profile_list`, `import_profile_save`,
`import_profile_delete`, `import_stage`, `import_list`, `import_get`, `import_account_set`,
`import_rows`, `import_rows_update`, `import_rows_share`, `import_unknown_categories`,
`import_category_resolve`, `import_discard`, `import_commit`, `import_undo_preview`, `import_undo`,
`import_progress`, `import_cancel`, `suggestion_ignore`. Every amount, count, score, balance and
match comes from Rust; the page computes, parses and compares nothing (CLAUDE.md rule 5).

**Lens (M3):** lens-independent. A lens switch changes nothing on these screens
*(proposed: import ignores the lens)*.

| Screen | Route | Scrolls |
|---|---|---|
| Importar | `/import` | window (R1) |
| Asociar columnas | `/import/columns` | window; the file preview scrolls inside itself |
| Revisar importación | `/import/{batchId}` | bounded to the window; the table scrolls inside (DEC-505) |

The nav item "Importar" (MASTER §5.4) is active on all three. The file's path is never in a URL: it is
kept in memory, so reloading Asociar columnas returns to Importar.

---

# Importar

```
Importar                                              [Reglas]  [Elegir archivo]
┌ Sin terminar ────────────────────────────────────────────────────────────────┐
│ cartola-dic.csv        Cuenta corriente    1 – 31 dic 2026                   │
│ 3 por resolver · 42 movimientos                         [Continuar]     ⋯    │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Importaciones ───────────────────────────────────────────────────────────────┐
│ 20 dic 2026   cartola-nov.csv   Cuenta corriente   1 – 30 nov 2026           │
│ 38 nuevos · 4 unidos · 2 omitidos                       [Deshacer…]          │
│ 02 dic 2026   visa-nov.xlsx     Visa               26 oct – 25 nov 2026      │
│ Deshecha el 3 dic 2026                                                       │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Formatos guardados ──────────────────────────────────────────────────────────┐
│ Cartola Banco Uno        [House] Hogar                                  ⋯    │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **Header row** (MASTER §5.4): outline "Reglas" (to `pages/reglas.md`, DEC-505 Q15) and the
  primary "Elegir archivo".
- **Sin terminar** (`Card`; not rendered when empty): one row per unfinished review, newest first.
  File name, account, period; under it, `text-xs text-muted-foreground`, how many rows are unresolved
  and how many there are. "Continuar" (outline, small) opens the review where it was left. The row menu
  has "Descartar…". Several reviews can be open at once.
- **Importaciones** (`Card`): committed and undone imports, newest first (DEC-505 Q14). Date, file name,
  account, period; under it the counts ("38 nuevos · 4 unidos · 2 omitidos") or, once undone,
  "Deshecha el {fecha}". A discarded review leaves no row. The workbook's rows are in
  `importar-planilla.md`.
- **Deshacer…** (outline, small) opens the undo preview (below). An import made on another Mac has it
  `aria-disabled`, described by the visible line "Se hizo en otro Mac; se deshace allí." (DEC-504 Q11,
  MASTER "Disabled with a reason").
- **Formatos guardados** (`Card`; not rendered when empty) *(proposed: saved formats list)*: each saved
  profile with its scope, "Hogar" (`House`) or "Solo en este Mac" (`Laptop`, `muted-foreground`). The
  row menu has "Cambiar nombre o alcance…" (a dialog with the two fields of Asociar columnas' save block)
  and "Eliminar…".
  Deleting asks for confirmation: "Se olvidan sus columnas y sus categorías recordadas. Tus movimientos
  no cambian."

## Choosing a file

- "Elegir archivo" opens the shell's file dialog (`.csv`, `.txt`, `.xlsx`; in the browser, the dev path
  prompt of `pages/settings.md`). Cancelling it does nothing.
- Then `import_detect` runs with the progress block (below), and leads to one of:

| What Rust finds | What happens |
|---|---|
| One saved format matches | Straight to the review (DEC-505 Q14), with the account last used with that format (pending Q-m5-design-system-1) |
| One matches and no live account was used with it before | Asociar columnas, already filled in, with only "Cuenta" to choose |
| Several match | Asociar columnas, with "Formato" listing them and the most recently used one chosen |
| None matches | Asociar columnas with Rust's suggestions |
| The household workbook | `importar-planilla.md` |
| The same file is already under review | That review opens, with the notice "Ya tenías este archivo en revisión." *(proposed: same file reopens its review)* |
| The file is refused | Importar stays, with the refusal (below) |

- A file imported before is not refused: its rows arrive as already imported and set to "Omitir"
  (DEC-501 Q3), and after an undo it imports again (DEC-502 Q4).

## A refused file

A form-level `role="alert"` block (MASTER §7.1) under the header row. It stays until the next attempt.
The text says what is wrong and what to do; it never quotes the file (DEC-504 Q12).

| Reason | es-CL | en |
|---|---|---|
| over 10 MB | El archivo pesa más de 10 MB. Exporta un período más corto. | The file is over 10 MB. Export a shorter period. |
| over 100 MB unpacked | El archivo ocupa más de 100 MB al abrirlo. Exporta un período más corto. | The file takes over 100 MB once opened. Export a shorter period. |
| over 20,000 rows | El archivo tiene más de 20.000 filas. Exporta un período más corto. | The file has over 20,000 rows. Export a shorter period. |
| damaged | El archivo está dañado y no se puede leer. Descárgalo de nuevo. | The file is damaged and can't be read. Download it again. |
| password | El archivo tiene contraseña. Guarda una copia sin contraseña y elígela. | The file has a password. Save a copy without one and choose it. |
| type mismatch | El contenido no corresponde al tipo de archivo. Descárgalo de nuevo como CSV o XLSX. | The content doesn't match the file type. Download it again as CSV or XLSX. |
| old Excel | Los archivos .xls no se pueden leer. Guárdalo como .xlsx. | .xls files can't be read. Save it as .xlsx. |
| no rows | No encontramos movimientos en el archivo. | We found no transactions in the file. |
| can't open | No se pudo abrir el archivo. Elige otro. | The file couldn't be opened. Choose another. |

## Progress and cancelling

*(proposed: progress block)* One `Card` that takes the place of the region that is waiting (Importar's
cards while a file is read; the review's table while it is prepared, saved or undone):

```
Buscando duplicados…
[██████████████░░░░░░░░░░░░░░]
8.200 de 20.000 filas                                        [Cancelar]
```

- The step's name (`text-sm font-medium`), a bar (`role="progressbar"`, 8px, `primary` on `muted`, named by
  the step) and "{hechas} de {total} filas". When Rust gives no total the bar has no value and no count
  shows; it is a still `muted` track with the step's name, never a moving stripe.
- Steps: "Leyendo el archivo…", "Buscando duplicados…", "Preparando la revisión…", "Guardando…",
  "Deshaciendo…". The step's name is announced politely (`role="status"`) when it changes; counts are not.
- The page asks `import_progress`, and the desktop app also gets the `import:progress` event (N-502). It
  shows only after 300 ms, so a small file goes straight through without a flash.
- **Cancelar** (outline) calls `import_cancel`. It works until saving starts (DEC-505 Q13). From "Guardando…"
  on, and during "Deshaciendo…", the button stays in place, `aria-disabled`, with the line "Ya no se puede
  cancelar: se está guardando." or "Deshacer no se puede cancelar."
  - Cancelled while reading or preparing: nothing is kept; Importar shows "Importación cancelada." (toast).
  - Cancelled during a Commit before saving starts: the review comes back with every choice intact.
- **Other pages wait** (DEC-505 Q13): the window answers and the user can go anywhere, but another page's
  data arrives when the import ends; until then it shows its own "Cargando…" or keeps what it had (R9).
- **Leaving and coming back:** leaving never cancels. Coming back to Importar or to that review, the page
  asks `import_progress` first and shows the same block at its current step.
- **It ends while the user is elsewhere:** nothing navigates and focus does not move. A toast says how it
  ended: "Revisión lista: {archivo}" with the action "Abrir", "Se importaron {n} movimientos" with
  "Deshacer", "Importación deshecha", or the error with `toast.error`.
- **The app closes midway:** a Commit or an undo is saved whole or not at all (DEC-505 Q13). On the next
  start a review whose Commit did not finish is in "Sin terminar" with its choices; a file that was still
  being read must be chosen again.
- Only one import runs at a time: meanwhile "Elegir archivo", "Continuar", "Descartar…" and "Deshacer…" are
  `aria-disabled`, described by the step's name.

---

# Asociar columnas

Shown the first time a format is seen (DEC-501 Q2, DEC-505 Q14).

```
Asociar columnas                                    [Cancelar]  [Preparar revisión]
cartola-dic.csv
┌ Cómo leer el archivo ───┐ ┌ Vista previa ──────── [ Archivo | Resultado ] ─────┐
│ Fila de títulos  [ 8]   │ │  7  Movimientos desde 01/12/2026                   │
│ Separador  [Punto y c ▾]│ │  8  Fecha      Detalle          Cargo     Abono    │
│ Texto      [UTF-8     ▾]│ │  9  02/12/2026 SUPERMERCADO UNO 45.990             │
│ Fecha      [Fecha     ▾]│ │ 10  03/12/2026 DEVOLUCION TIENDA           12.000  │
│ Formato    [dd/mm/aaaa▾]│ │ …                                                  │
│ Descripción[Detalle   ▾]│ └────────────────────────────────────────────────────┘
│ Montos (•) Cargo y abono│ ┌ Guardar este formato ──────────────────────────────┐
│        ( ) Una columna  │ │ Nombre [Cartola Banco Uno ]                        │
│ Cargo      [Cargo     ▾]│ │ Alcance (•) Hogar ( ) Solo en este Mac             │
│ Abono      [Abono     ▾]│ └────────────────────────────────────────────────────┘
│ Categoría  [No viene  ▾]│
│ Cuenta     [Elige…    ▾]│
└─────────────────────────┘
```

*(proposed: column matching layout)* Two columns from 1024px: fields 260px, the rest preview. The fields
come first in reading and tab order.

- **Formato** — only when several saved formats match, or when the user came from "Usar otras columnas…":
  native `<select>` of the formats and "Uno nuevo". Choosing one fills every field.
- **Hoja** — XLSX with more than one sheet: native `<select>`, preset to the first sheet where Rust finds a
  table *(proposed: choose one sheet)*. One import reads one sheet.
- **Fila de títulos** — number as text; what is above it is ignored. "0" means the file has no titles, and
  the columns are named "Columna A", "Columna B"….
- **Separador** (Coma, Punto y coma, Tabulación, Barra vertical) and **Texto** (UTF-8, Windows-1252) — CSV
  only. Rust tries UTF-8 first (DEC-504 Q12); the field is there for a file whose accents look wrong.
- **Fecha**, **Formato** of the date (día/mes/año, mes/día/año, año-mes-día), **Descripción** — required.
- **Montos** — radio group: "Cargo y abono" with a column for each, or "Una columna" with its column and
  "Los cargos vienen" (con signo − / sin signo). Card statements usually list purchases without a sign.
- **Decimales** — "Coma" or "Punto", preset by Rust.
- **Categoría**, **Cuota**, **Saldo** — optional, first option "No viene" *(proposed: optional cuota and
  balance columns)*. Cuota reads "3/12"; Saldo is what the closing balance is compared with.
- **Cuenta** — native `<select>` of live accounts, grouped as the sidebar (§5.1), "Por cobrar" excluded;
  empty the first time. A card's USD section is its own account and takes its own file.
- **Guardar este formato** — **Nombre**, required, and **Alcance**: "Hogar" (syncs) or "Solo en este Mac",
  preset to "Solo en este Mac" when Cuenta is personal, else "Hogar" (DEC-504 Q11). The preset follows
  Cuenta until the user touches it. For a saved format whose fields were changed, two radios: "Actualizar
  «{nombre}»" (preset) or "Guardar como otro".
- **Vista previa**: "Archivo" shows the first 20 lines as they come, in `font-mono`, with their line numbers;
  the title row is `font-medium` and a chosen column carries its use under its title ("Fecha", "Cargo").
  "Resultado" shows the same lines as Mr Krabs reads them: date, description, amount (MASTER §2 signs),
  category; a line that fails shows its reason (as Bad rows, below). Cells never wrap; the region scrolls on
  both axes.
- **Preparar revisión** (primary) saves the format and calls `import_stage`. A missing field gets "Elige una
  columna." or "Elige una cuenta."; the same column chosen twice is Rust's `VALIDATION` under the second.

---

# Revisar importación

```
Revisar importación                                        ⋯  [Importar 42 movimientos]
cartola-dic.csv · Cuenta corriente [Cambiar] · 1 – 31 dic 2026      Faltan 3 por resolver.
⚠ El saldo final no coincide: el archivo dice $1.200.000 y en Mr Krabs quedaría $1.187.500.
┌ ▾ Categorías del archivo que no reconocemos (2) ────────────────────────────────────┐
│ «Super»        14 filas   [Elige una categoría ▾]   [Crear categoría…]              │
│ «Varios casa»   3 filas   [Elige una categoría ▾]   [Crear categoría…]              │
└─────────────────────────────────────────────────────────────────────────────────────┘
[ Por resolver 3 | Duplicadas 4 | Transferencias 2 | Con error 1 | Todas 47 ]
┌─┬────────┬───────────────────────┬──────────────────┬────────────────────┬──────────┬─┐
│☐│ Fecha  │ Descripción           │ Categoría        │ Qué se hará        │    Monto │ │
├─┼────────┼───────────────────────┼──────────────────┼────────────────────┼──────────┼─┤
│☐│ 02 dic │ SUPERMERCADO UNO      │ Supermercado     │ Nuevo              │ −$45.990 │⋯│
│ │        │ Compartido            │ Regla            │                    │          │ │
│☐│ 03 dic │ DEVOLUCION TIENDA     │ Ropa             │ Nuevo · Devolución │ +$12.000 │⋯│
│ │        │                       │ Sugerida         │                    │          │ │
│☐│ 05 dic │ TRANSF A AHORRO       │ —                │ Transferencia      │$300.000 ⇄│⋯│
│ │        │                       │                  │ Cuenta de ahorro   │          │ │
│☐│ 08 dic │ FARMACIA SUR          │ Salud            │ ⚠ Elige qué hacer  │  −$8.500 │⋯│
│ │        │                       │                  │ 2 parecidos        │          │ │
└─┴────────┴───────────────────────┴──────────────────┴────────────────────┴──────────┴─┘
```

- **Header row:** the title, an actions menu `MoreHorizontal` ("Más acciones": "Usar otras columnas…",
  "Descartar…"), and the primary "Importar {n} movimientos" with Rust's Commit count (DEC-505 Q14).
- **Commit is always in view** and is `aria-disabled` while any row is unresolved, described by the visible
  line "Faltan {n} por resolver." A press on it then moves nothing and sends nothing. With nothing unresolved
  and nothing to write (every row omitted or already recorded) it reads "Terminar sin movimientos"
  *(proposed: finish with nothing to write)*.
- **Summary line** (`text-sm text-muted-foreground`): file name · account · period. The account line's
  "Cambiar" (ghost, small) opens a dialog with "Cuenta" and the warning "La revisión se prepara de nuevo y se
  pierde lo que elegiste." (pending Q-m5-design-system-1). A file name truncates (DEC-247).
- **Closing balance** (DEC-503 Q7): shown when the file has one, never blocks. Agreeing: "El saldo final
  coincide: {saldo}." (`Check`, `muted-foreground`). Not agreeing: the line above (`TriangleAlert`,
  `warning`). "Quedaría" is the account's balance on the period's last day with this import counted, from
  Rust; it is asked again after each change to a row, keeping the old line `aria-busy` (R9 a).
- **Workbook warning** (DEC-503 Q8): "{mes} ya vino de la planilla. Revisa los duplicados antes de importar."
  (`TriangleAlert`, `warning`; several months are listed). It never blocks.
- At most these two notices show, one line each, wrapping to two when narrow.

## Unknown categories

DEC-505 Q14, FR-IM-07. Rendered only while names are unresolved; `max-h-44`, scrolling inside beyond four.

- A disclosure button heads it ("Categorías del archivo que no reconocemos ({n})", `aria-expanded`, open at
  first). Each row: the name as the file has it, how many rows use it, a searchable category `Select`
  (DEC-55 groups, both kinds under "Gastos" and "Ingresos") and a ghost "Crear categoría…".
- Choosing one calls `import_category_resolve`: every row with that name takes it and the format remembers it.
  Its rows show "Archivo" as their source.
- "Crear categoría…" opens Categorías' "Nueva categoría" dialog with Nombre filled in and "Tipo" as a choice
  (Gasto | Ingreso), preset by Rust from the sign most of its rows have *(proposed: create an unknown category
  from the review)*.
- When the last one is resolved the panel goes and "Todas las categorías están asociadas." is announced.

## Filters and selection

- `ToggleGroup` (single, DEC-505 Q14): "Por resolver", "Duplicadas", "Transferencias", "Con error", "Todas",
  each with Rust's count after it in `muted-foreground`. It opens on "Por resolver" when that has rows, else on
  "Todas". "Con error" rows are also in "Por resolver" until fixed or omitted. The filter is kept in the URL
  (`?filter=`).
- **Order:** the file's own order.
- **Selecting:** the first column's checkboxes; the header's selects every row of the filter, also those not
  loaded. With any selected, this bar takes the filters' place on the same line:
  "{n} seleccionadas  [Poner categoría…] [Compartir…] [Omitir]  [Quitar selección]" *(proposed: selection
  bar)*. "Poner categoría…" is how a file with no categories is resolved quickly.
- Changing the filter clears the selection.

## Rows

*(proposed: two-line rows)* Rows are 52px with two lines, an override of MASTER §4's 36px: the second line
(`text-xs text-muted-foreground`) carries what the first cannot say without color alone. Widths at 1024×700
(736px of content): checkbox 32 · Fecha 64 · Descripción the rest, never under 9rem · Categoría 152 ·
Qué se hará 176 · Monto grows to its widest (min 104) · menu 36. When the amount grows, Qué se hará and then
Categoría give way first, both truncating with the tooltip of DEC-247.

- **Descripción:** the file's text; the second line lists, joined with " · ": "Compartido" (`Users`),
  "Cuota 3 de 12", "Con nota".
- **Categoría:** the name; the second line is its source (DEC-503 Q9): "Archivo", "Regla", "Sugerida" or
  "Elegida por ti". "Regla" is a link to that rule (`/rules?rule={id}`, DEC-505 Q15). A row that needs no
  category (a transfer, one that writes nothing) shows "—". One that needs it and has none shows "Sin
  categoría" with `CircleAlert` in `warning`.
- **Qué se hará:** the choice; the second line says with what.
- **Monto:** MASTER §2, refunds included (DEC-501 Q1).
- **Suggested categories** count as resolved and the summary line adds "{n} categorías sugeridas"
  (pending Q-m5-design-system-3).

| Rust's decision | Qué se hará | Second line |
|---|---|---|
| `create` | Nuevo (or "Nuevo · Devolución") | with a recurring item: "Paga {recurrente}" |
| `merge` | Unir | "{descripción} · {fecha}" of the recorded one |
| `transfer` | Transferencia | the other account |
| `convert` | Convertir en transferencia | the recorded transaction |
| `installment_known` | Ya registrada | "Cuota {n} de {total}" |
| `installment_purchase` | Compra en cuotas | "{total} cuotas" |
| `installment_rest` | Cuotas que faltan | "{n} cuotas" |
| `in_opening_balance` | Ya está en el saldo inicial | — |
| `skip` | Omitir | "Ya importada" when that is why |
| `pending` | Elige qué hacer (`CircleAlert`, `warning`) | "2 parecidos", "Falta la cuenta"… |
| a cell failed | Con error (`CircleAlert`, `destructive`) | the reason (Bad rows) |

Rows to omit or already recorded are `text-muted-foreground`, words included, so they read as "nothing will
happen" without relying on color.

## Reviewing one row

*(proposed: row dialog)* Enter or a click on a row opens a `Dialog` (`sm:max-w-xl`) titled with the row's
description: the one place where everything about a row is decided.

```
FARMACIA SUR
08 dic 2026 · −$8.500 · Cuenta corriente
Qué hacer
 ( ) Crear un movimiento nuevo
 (•) Unir con uno que ya existe
      (•) 08 dic · Farmacia · Salud · −$8.500            100 de 100
      ( ) 07 dic · Remedios · Salud · −$8.500             80 de 100
 ( ) Omitir esta fila
Categoría  [Salud ▾]
Nota       [            ]
Estado     [Liquidado ▾]
              [Cancelar] [Guardar] [Guardar y ver la siguiente]
```

- **Qué hacer** is a radio group; Rust says which options the row has and which one is chosen. Nothing here
  writes to the ledger: that is Commit's job (DEC-501 Q3).
- **Categoría, Nota, Estado** show for a new transaction. Estado is "Liquidado" unless a rule set "Pendiente"
  (DEC-503 Q9). For money coming in, the picker lists income categories and then expense ones under
  "Devolución de un gasto"; choosing one of those makes the row a refund and says so under the field: "Se
  registra como devolución." (DEC-501 Q1). Money going out lists expense categories only.
- **Fecha, Monto and Descripción** are the file's. Descripción can be edited; Fecha and Monto only when that
  cell failed *(proposed: file values stay read-only)*.
- "Guardar y ver la siguiente" (outline) opens the next unresolved row in the same dialog; it is not shown when
  this is the last one. "Guardar" is the dialog's primary.

### Duplicates (DEC-501 Q3)

- Candidates are listed best first with date, description, category, amount and "{puntaje} de 100". One
  candidate at 80 or more arrives chosen; below 80, or with several, nothing is chosen and the row is
  unresolved. A line imported before arrives as "Omitir", "Ya importada".
- Under "Unir": "Se conserva el movimiento que ya tienes; solo pasa a Liquidado." Its category, text, date and
  split stay, so those fields do not show.
- A recorded transaction taken by another row is listed `aria-disabled` with "Ya lo usa la fila del {fecha}."

### Transfers (DEC-504 Q10)

- "Es una transferencia" with "Otra cuenta" (live accounts, same currency). When the other side is known it is
  named: "Con {cuenta}, {fecha}".
- The other side is a row still under review and the only match: chosen on arrival, and that row shows the
  same choice; changing one changes both.
- The other side is already a recorded transfer: that is a duplicate, "Unir".
- The other side was saved as an expense or income: "Convertir en transferencia", never chosen on arrival, with
  "«{descripción}» del {fecha} deja de ser un {gasto|ingreso}. Si deshaces la importación, vuelve a como estaba."
- Several matches: the user chooses. Two currencies are never proposed. A transfer to the partner's account is
  a plain transfer: "No salda cuentas entre ustedes; para eso está Liquidar cuentas." shows when Otra cuenta is
  the other member's.

### Card statement lines (DEC-502 Q6)

| Line | Options, the first one chosen unless said |
|---|---|
| A cuota of a recorded purchase | "Ya registrada: {compra}, cuota {n} de {total}. No se escribe nada." |
| Cuota 1 of an unknown purchase | "Crear la compra en {total} cuotas" |
| A later cuota of an unknown purchase | **none chosen:** "Crear las {n} cuotas que faltan" · "Ya está en el saldo inicial" ("No se escribe nada.") |
| A card payment already recorded | "Unir" with the transfer |
| A card payment not recorded | "Es el pago de la tarjeta", with "Cuenta que pagó" empty: unresolved until chosen |
| Fits an unpaid recurring item | "Registrar y marcar como pagado: {recurrente}, {fecha}" · "Crear un movimiento nuevo" |

- Creating a purchase shows Categoría, "Precio al contado" (optional, preset to cuotas × valor) and, when Rust
  finds interest, "Categoría de intereses", because a purchase in cuotas cannot be edited later (M4/DEC-109).
- "Crear las cuotas que faltan" adds "En Mr Krabs se cuentan desde la 1: «1 de {n}»."

## Sharing (DEC-502 Q5)

- Rows start unshared. "Compartir…" (row menu, selection bar) opens a `Dialog` with M3's split editor
  (`pages/transactions.md`) and "Guardar" / "Cancelar"; a shared row adds "Dejar de compartir".
- **One row:** the editor as specified there, with the row's account and amount.
- **Several rows** *(proposed: sharing several rows)*: "Partes iguales" and "Porcentaje" only; "Montos fijos" is
  `aria-disabled`, described by "Los montos son distintos; usa partes iguales o porcentaje." The amount column
  shows "—" and the total line reads "Cada movimiento se reparte por separado." `split_preview` is not asked.
- Only new expenses paid from a personal account can be shared. In a selection the others are left as they
  were and the toast counts them: "Compartidos {n}. {m} quedaron igual: solo se comparten gastos nuevos."
  For one row that can't be shared the menu item is `aria-disabled` with "Solo se comparten gastos nuevos de una
  cuenta personal."; a merged row keeps the split it has.

## Bad rows (DEC-504 Q12)

- Marked "Con error" until fixed or omitted; Commit waits for them. The row dialog shows, above Qué hacer,
  "Fila {n} del archivo: {motivo}", then the cell as the file has it in `font-mono`, then the field to fix. The
  reason never contains the cell's text.

| Reason | es-CL | en |
|---|---|---|
| date | la fecha no se entiende | the date can't be read |
| no date | falta la fecha | the date is missing |
| amount | el monto no se entiende | the amount can't be read |
| no amount | falta el monto | the amount is missing |
| both columns | tiene cargo y abono a la vez | it has both a charge and a credit |
| formula | la fórmula no trae un resultado guardado | the formula has no saved result |
| cuota | la cuota no se entiende | the installment can't be read |

## The row menu

"Compartir…", "Crear regla…" (`pages/reglas.md`), "No sugerir más esta categoría" (only on "Sugerida";
`suggestion_ignore`; the category is removed from the row), "Omitir" or "No omitir". After the user picks a
category, the source line reads "Elegida por ti" and "Crear regla…" is the way to keep it for next time.

## Commit

- One press, no confirmation: the page is the confirmation and the import can be undone. The progress block
  takes the table's place; the header, summary and count stay, and every control but navigation is
  `aria-disabled` (R4).
- **`committed`:** the app goes to Importar, the new row has focus and a toast says "Se importaron {n}
  movimientos" with "Deshacer", which opens the undo preview (MASTER §7.2).
- **`needs_review`** (recorded data changed since the review was prepared: a candidate edited or deleted, a
  category or account archived, a cuota or recurring item already paid): nothing was written. The table comes
  back on "Por resolver" with a form-level alert: "Tus datos cambiaron mientras revisabas. {n} filas necesitan
  que elijas de nuevo; no se importó nada."
- **Any other error:** nothing was written; the form-level alert says so and every choice is kept.

## Discard

"Descartar…" opens a confirmation: "¿Descartar esta revisión?" / "Se borran las filas y lo que elegiste. Tus
movimientos no cambian. Las categorías, formatos y reglas que creaste se quedan." with "Cancelar" (default focus)
and "Descartar" (`destructive`). It cannot be undone; the file can be chosen again.

---

# Undo preview (DEC-502 Q4)

A `Dialog` (`sm:max-w-lg`) "Deshacer importación", opened from a row, from the toast or with ⌘Z. It shows
`import_undo_preview`'s answer:

```
Deshacer importación
cartola-dic.csv · 20 dic 2026
 • Se eliminan 38 movimientos creados por la importación.
 • 2 de ellos los editaste después; también se eliminan.
 • 4 movimientos que ya tenías se quedan y vuelven a como estaban, salvo lo que cambiaste después.
⚠ Hay un pago entre ustedes posterior: va a cambiar quién le debe a quién.
Las categorías, formatos y reglas creados se quedan.
                                              [Cancelar]  [Deshacer importación]
```

- A line whose count is zero is not shown. The settlement warning uses `TriangleAlert` in `warning`.
- **Blocked:** the title stays, the body says "No se puede deshacer todavía:" and lists each reason with a
  link to its transaction (`/transactions?entryId=`): "{descripción}, {fecha}: está conciliado." or
  "{descripción}, {fecha}: {participante} ya te reembolsó su parte." Below: "Resuélvelos y vuelve a intentarlo;
  se deshace todo o nada." The footer has only "Cerrar".
- **Deshacer importación** (`destructive`) runs with the progress block inside the dialog, which can't be closed
  (R4). Success: the dialog closes, the row reads "Deshecha el {fecha}" and a toast says "Importación
  deshecha", with no undo of its own: the file can be imported again.
- Something changed between the preview and the press: Rust refuses, the preview is asked again and the line
  "Algo cambió; revisa de nuevo." shows above it.

---

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card, and in the review's table; the review's header shows
  at once with the primary `aria-disabled`.
- **Empty, Importar:** the `Inbox` block "Importa tu primera cartola. Elige un archivo CSV o XLSX de tu banco, o
  la planilla del hogar." No cards.
- **Empty, a filter:** "Por resolver": "Todo resuelto. Míralo en «Todas» o importa." (`Check`,
  `muted-foreground`); the others: "No hay filas con este filtro."
- **Not yet available** (`NOT_IMPLEMENTED`): the Hourglass block replaces the region and the primary is
  disabled; from a row or a dialog, MASTER §7.2's toast or form-level message.
- **Load error:** `ErrorAlert` with an outline "Reintentar" in the region. A review that no longer exists
  (discarded in another window) goes to Importar with `toast.error` "Esa revisión ya no existe."
- **No accounts:** Asociar columnas' Cuenta reads "Crea una cuenta para importar." and the primary is
  `aria-disabled`, described by it.
- **Disabled controls** always have their visible reason, as given above.

## Copy (es-CL / en)

Strings already given in both languages above are not repeated.

| Key | es-CL | en |
|---|---|---|
| title / nav label | Importar | Import |
| rules button | Reglas | Rules |
| choose file | Elegir archivo | Choose file |
| unfinished | Sin terminar | Unfinished |
| unfinished counts | {n} por resolver · {total} movimientos | {n} to resolve · {total} transactions |
| continue | Continuar | Continue |
| history | Importaciones | Imports |
| result counts | {nuevos} nuevos · {unidos} unidos · {omitidos} omitidos | {new} new · {merged} merged · {skipped} skipped |
| undone on | Deshecha el {fecha} | Undone on {date} |
| undo button | Deshacer… | Undo… |
| other Mac | Se hizo en otro Mac; se deshace allí. | It was made on another Mac; undo it there. |
| formats | Formatos guardados | Saved formats |
| rename format | Cambiar nombre o alcance… | Change name or scope… |
| delete format | Se olvidan sus columnas y sus categorías recordadas. Tus movimientos no cambian. | Its columns and remembered categories are forgotten. Your transactions don't change. |
| scope household | Hogar | Household |
| scope device | Solo en este Mac | Only on this Mac |
| already in review | Ya tenías este archivo en revisión. | You already had this file under review. |
| step reading | Leyendo el archivo… | Reading the file… |
| step matching | Buscando duplicados… | Looking for duplicates… |
| step preparing | Preparando la revisión… | Preparing the review… |
| step saving | Guardando… | Saving… |
| step undoing | Deshaciendo… | Undoing… |
| progress count | {hechas} de {total} filas | {done} of {total} rows |
| cancel | Cancelar | Cancel |
| can't cancel saving | Ya no se puede cancelar: se está guardando. | It can't be cancelled now: it is being saved. |
| can't cancel undo | Deshacer no se puede cancelar. | Undoing can't be cancelled. |
| cancelled | Importación cancelada. | Import cancelled. |
| review ready | Revisión lista: {archivo} | Review ready: {file} |
| open | Abrir | Open |
| imported toast | Se importaron {n} movimientos | {n} transactions imported |
| undone toast | Importación deshecha | Import undone |
| columns title | Asociar columnas | Match columns |
| prepare | Preparar revisión | Prepare review |
| how to read | Cómo leer el archivo | How to read the file |
| format / new | Formato / Uno nuevo | Format / A new one |
| sheet | Hoja | Sheet |
| title row | Fila de títulos | Title row |
| unnamed column | Columna {letra} | Column {letter} |
| separator | Separador | Separator |
| separators | Coma / Punto y coma / Tabulación / Barra vertical | Comma / Semicolon / Tab / Vertical bar |
| text encoding | Texto | Text |
| date / date format | Fecha / Formato | Date / Format |
| date formats | día/mes/año / mes/día/año / año-mes-día | day/month/year / month/day/year / year-month-day |
| description | Descripción | Description |
| amounts | Montos | Amounts |
| amounts two | Cargo y abono | Charge and credit |
| amounts one | Una columna | One column |
| charges come | Los cargos vienen: con signo − / sin signo | Charges come: with a − sign / without a sign |
| decimals | Decimales: Coma / Punto | Decimals: Comma / Point |
| category / cuota / balance | Categoría / Cuota / Saldo | Category / Installment / Balance |
| not in file | No viene | Not in the file |
| account | Cuenta | Account |
| preview | Vista previa: Archivo / Resultado | Preview: File / Result |
| save format | Guardar este formato | Save this format |
| name / scope | Nombre / Alcance | Name / Scope |
| update format | Actualizar «{nombre}» | Update “{name}” |
| save as other | Guardar como otro | Save as another |
| pick column | Elige una columna. | Choose a column. |
| pick account | Elige una cuenta. | Choose an account. |
| no accounts | Crea una cuenta para importar. | Create an account to import. |
| review title | Revisar importación | Review import |
| commit one | Importar {n} movimiento | Import {n} transaction |
| commit other | Importar {n} movimientos | Import {n} transactions |
| commit nothing | Terminar sin movimientos | Finish with no transactions |
| missing one | Falta {n} por resolver. | {n} left to resolve. |
| missing other | Faltan {n} por resolver. | {n} left to resolve. |
| more actions | Más acciones | More actions |
| other columns | Usar otras columnas… | Use other columns… |
| change account | Cambiar | Change |
| change account warning | La revisión se prepara de nuevo y se pierde lo que elegiste. | The review is prepared again and your choices are lost. |
| balance agrees | El saldo final coincide: {saldo}. | The closing balance matches: {balance}. |
| balance differs | El saldo final no coincide: el archivo dice {archivo} y en Mr Krabs quedaría {app}. | The closing balance doesn't match: the file says {file} and Mr Krabs would have {app}. |
| workbook month | {mes} ya vino de la planilla. Revisa los duplicados antes de importar. | {month} already came from the workbook. Check the duplicates before importing. |
| suggested count | {n} categorías sugeridas | {n} suggested categories |
| unknown title | Categorías del archivo que no reconocemos ({n}) | Categories in the file we don't recognise ({n}) |
| unknown rows | {n} filas | {n} rows |
| choose category | Elige una categoría | Choose a category |
| create category | Crear categoría… | Create category… |
| unknown done | Todas las categorías están asociadas. | Every category is matched. |
| filters | Por resolver / Duplicadas / Transferencias / Con error / Todas | To resolve / Duplicates / Transfers / With errors / All |
| selected | {n} seleccionadas | {n} selected |
| set category | Poner categoría… | Set category… |
| share | Compartir… | Share… |
| skip | Omitir | Skip |
| unskip | No omitir | Don't skip |
| clear selection | Quitar selección | Clear selection |
| columns | Fecha / Descripción / Categoría / Qué se hará / Monto | Date / Description / Category / What will happen / Amount |
| select row | Seleccionar {descripción} | Select {description} |
| select all | Seleccionar todas las del filtro | Select all in this filter |
| sources | Archivo / Regla / Sugerida / Elegida por ti | File / Rule / Suggested / Chosen by you |
| no category | Sin categoría | No category |
| cuota n | Cuota {n} de {total} | Installment {n} of {total} |
| has note | Con nota | Has a note |
| new / refund | Nuevo / Nuevo · Devolución | New / New · Refund |
| pays recurring | Paga {recurrente} | Pays {recurring} |
| merge | Unir | Merge |
| transfer | Transferencia | Transfer |
| convert | Convertir en transferencia | Turn into a transfer |
| known | Ya registrada | Already recorded |
| purchase | Compra en cuotas | Purchase in installments |
| rest | Cuotas que faltan | Remaining installments |
| in opening balance | Ya está en el saldo inicial | Already in the opening balance |
| already imported | Ya importada | Already imported |
| choose | Elige qué hacer | Choose what to do |
| similar | {n} parecidos | {n} similar |
| account missing | Falta la cuenta | Account missing |
| what to do | Qué hacer | What to do |
| do create | Crear un movimiento nuevo | Create a new transaction |
| do merge | Unir con uno que ya existe | Merge with one you already have |
| do skip | Omitir esta fila | Skip this row |
| score | {puntaje} de 100 | {score} out of 100 |
| merge hint | Se conserva el movimiento que ya tienes; solo pasa a Liquidado. | The one you already have is kept; it only becomes Cleared. |
| candidate taken | Ya lo usa la fila del {fecha}. | Already used by the row of {date}. |
| note / status | Nota / Estado | Note / Status |
| refund group | Devolución de un gasto | Refund of an expense |
| refund hint | Se registra como devolución. | It is recorded as a refund. |
| save | Guardar | Save |
| save next | Guardar y ver la siguiente | Save and see the next one |
| do transfer | Es una transferencia | It is a transfer |
| other account | Otra cuenta | Other account |
| other side | Con {cuenta}, {fecha} | With {account}, {date} |
| convert hint expense | «{descripción}» del {fecha} deja de ser un gasto. Si deshaces la importación, vuelve a como estaba. | “{description}” of {date} stops being an expense. If you undo the import, it goes back to how it was. |
| convert hint income | «{descripción}» del {fecha} deja de ser un ingreso. Si deshaces la importación, vuelve a como estaba. | “{description}” of {date} stops being income. If you undo the import, it goes back to how it was. |
| partner transfer | No salda cuentas entre ustedes; para eso está Liquidar cuentas. | It doesn't settle what you owe each other; use Settle up for that. |
| known cuota | Ya registrada: {compra}, cuota {n} de {total}. No se escribe nada. | Already recorded: {purchase}, installment {n} of {total}. Nothing is written. |
| do purchase | Crear la compra en {total} cuotas | Create the purchase in {total} installments |
| do rest | Crear las {n} cuotas que faltan | Create the {n} remaining installments |
| rest hint | En Mr Krabs se cuentan desde la 1: «1 de {n}». | In Mr Krabs they count from 1: “1 of {n}”. |
| writes nothing | No se escribe nada. | Nothing is written. |
| do card payment | Es el pago de la tarjeta | It is the card payment |
| paying account | Cuenta que pagó | Paying account |
| do recurring | Registrar y marcar como pagado: {recurrente}, {fecha} | Record and mark as paid: {recurring}, {date} |
| cash price | Precio al contado | Cash price |
| interest category | Categoría de intereses | Interest category |
| stop sharing | Dejar de compartir | Stop sharing |
| fixed disabled | Los montos son distintos; usa partes iguales o porcentaje. | The amounts differ; use equal parts or a percentage. |
| split each | Cada movimiento se reparte por separado. | Each transaction is split on its own. |
| shared toast | Compartidos {n}. {m} quedaron igual: solo se comparten gastos nuevos. | {n} shared. {m} left as they were: only new expenses can be shared. |
| can't share | Solo se comparten gastos nuevos de una cuenta personal. | Only new expenses from a personal account can be shared. |
| bad row | Fila {n} del archivo: {motivo} | Row {n} of the file: {reason} |
| create rule | Crear regla… | Create rule… |
| ignore suggestion | No sugerir más esta categoría | Don't suggest this category again |
| data changed one | Tus datos cambiaron mientras revisabas. {n} fila necesita que elijas de nuevo; no se importó nada. | Your data changed while you were reviewing. {n} row needs a new choice; nothing was imported. |
| data changed other | Tus datos cambiaron mientras revisabas. {n} filas necesitan que elijas de nuevo; no se importó nada. | Your data changed while you were reviewing. {n} rows need a new choice; nothing was imported. |
| commit failed | No se importó nada. Tus elecciones siguen aquí; inténtalo de nuevo. | Nothing was imported. Your choices are still here; try again. |
| discard | Descartar… | Discard… |
| discard title | ¿Descartar esta revisión? | Discard this review? |
| discard body | Se borran las filas y lo que elegiste. Tus movimientos no cambian. Las categorías, formatos y reglas que creaste se quedan. | The rows and your choices are deleted. Your transactions don't change. Categories, formats and rules you created stay. |
| undo title | Deshacer importación | Undo import |
| undo created | Se eliminan {n} movimientos creados por la importación. | {n} transactions created by the import are deleted. |
| undo edited | {n} de ellos los editaste después; también se eliminan. | You edited {n} of them later; they are deleted too. |
| undo merged | {n} movimientos que ya tenías se quedan y vuelven a como estaban, salvo lo que cambiaste después. | {n} transactions you already had stay and go back to how they were, except what you changed later. |
| undo settlement | Hay un pago entre ustedes posterior: va a cambiar quién le debe a quién. | There is a later payment between you: who owes whom will change. |
| undo keeps | Las categorías, formatos y reglas creados se quedan. | Categories, formats and rules created stay. |
| undo blocked | No se puede deshacer todavía: | It can't be undone yet: |
| blocked reconciled | {descripción}, {fecha}: está conciliado. | {description}, {date}: it is reconciled. |
| blocked reimbursed | {descripción}, {fecha}: {participante} ya te reembolsó su parte. | {description}, {date}: {participant} already paid back their share. |
| blocked help | Resuélvelos y vuelve a intentarlo; se deshace todo o nada. | Sort them out and try again; it is undone whole or not at all. |
| undo changed | Algo cambió; revisa de nuevo. | Something changed; check again. |
| close | Cerrar | Close |
| empty | Importa tu primera cartola. Elige un archivo CSV o XLSX de tu banco, o la planilla del hogar. | Import your first statement. Choose a CSV or XLSX file from your bank, or the household workbook. |
| all resolved | Todo resuelto. Míralo en «Todas» o importa. | All resolved. See it in “All”, or import. |
| filter empty | No hay filas con este filtro. | No rows match this filter. |
| review gone | Esa revisión ya no existe. | That review no longer exists. |

## Keyboard

From the file to Commit without a mouse: "Elegir archivo" (Enter) → the system's file dialog → the review with
focus on its title → Tab to the unknown categories, the filters, the table → Enter on a row, choose with the
arrows, "Guardar y ver la siguiente" until none is left → focus is on the primary → Enter.

- The table is one tab stop and uses budget.md's shared treegrid keys with every row at `aria-level="1"` and
  nothing to expand. Cells that take focus: the checkbox, "Regla" when it is a link, and the row menu.
- Departures: **Enter on a row opens its dialog**; **Space on a row toggles its checkbox**; ⌘A inside the table
  selects every row of the filter. There is no delete key: "Omitir" is in the menu and the dialog.
- ⌘Enter does nothing (R10), so Commit is only ever its own button. Esc on the review does nothing.
- ⌘F does nothing: there is no search on this screen.

## Focus (MASTER §7.3)

**Importar and Asociar columnas**
- Cancelling the file dialog: focus stays on "Elegir archivo" (R11 b).
- While the progress block shows, focus goes to its "Cancelar" only if the control that started it is gone;
  otherwise it stays (R4). When the block ends and "Cancelar" had focus: the page title (R11 d).
- A refused file: focus goes back to "Elegir archivo"; the message is announced (`role="alert"`).
- Arriving at Asociar columnas or the review: their title (R13). "Preparar revisión" with something missing: the
  first such field. Rust's `VALIDATION`: the first field it names.
- "Cancelar" on Asociar columnas: Importar's title (R13).
- Descartar, Eliminar formato: cancelled, the row's menu button (R11 b); done, the next row's first control, else
  the previous, else "Elegir archivo" (R6, R11 a, c). Discarded from the review: Importar's title (R13).

**The review**
- **Row dialog:** opens with focus on the chosen option of Qué hacer, or the first when none is; on a bad row, on
  the field to fix. Cancelled: the row (R11 b).
- **Guardar:** focus rests on the row until the table shows the result, then stays on it by id. If the filter no
  longer holds it ("Por resolver"), the next row, else the previous (R6). When it was the last one, the primary
  "Importar…" (R11 c), now enabled.
- **Guardar y ver la siguiente:** the dialog stays open, its title takes focus with the next row's name; when none
  is left it closes as Guardar does.
- **Unknown categories:** choosing one removes its row; focus goes to the next name's select, else the previous,
  else the filters' checked item (R11 a). A cancelled "Crear categoría…": its button.
- **Filters:** focus stays on the group (R9 c). The selection bar replacing the filters: focus stays on the
  checkbox. After a bar action: the row that had focus, else the first row of the table, else the primary.
  "Quitar selección": the filters' checked item.
- **Sharing:** cancelled, its opener; if the menu opened it, the row. Saved: the same row (R6).
- **Commit:** the primary keeps focus, `aria-disabled` + `aria-busy` (R4). `committed`: the new row's "Deshacer…"
  in Importar (R6; overrides R13, because the row is the result). `needs_review`: the first row that went back.
  Any other error: the primary.
- "Regla" and the links of a blocked undo navigate: R13, or `transactions.md`'s override for `entryId`.
- "Cambiar" (account): cancelled, its button; done, the review's title.

**Undo preview**
- Opens with focus on the dialog's title, so the counts are read; "Cancelar" is the first tab stop. Cancelled: its
  opener, or from the toast or ⌘Z where focus was (R11 b). Done: the row, which no longer has a button, so the next
  row's "Deshacer…", else the previous, else "Elegir archivo" (R11 a, c).

## Scrolling

- **Importar:** window scroll (R1). Importaciones over 50 rows virtualizes with the window and keeps the focused row
  rendered (R3).
- **Asociar columnas:** window scroll; the preview has `max-h-[calc(100vh-14rem)]`, scrolls on both axes and is a
  tab stop when it overflows. At 1024×700 the fields are taller than the window and scroll with it; the preview is
  `sticky` under the header row.
- **The review:** a bounded page (R1; MASTER §5's list gains it, DEC-505 Q14). Header, summary, notices, unknown
  categories and filters stay; the table takes the rest and virtualizes (R3). It never gets less than five rows
  (260px): when the notices and an open panel would leave less, the panel's own height shrinks to 72px first. At
  1024×700 with one notice and no panel, about nine rows show. No column scrolls sideways at that width.
- A filter change starts at the top. A saved row, a refetch or a resolved category keeps the scroll position; a row
  that takes focus is scrolled into view on the block axis only.
- Dialogs are bounded to the window (`max-h-[calc(100vh-4rem)]`) and scroll between header and footer; more than
  five candidates scroll inside their list.

## Late results

- **File chosen, user left:** the answer never navigates; the toast's "Abrir" does (above). R7.
- **Column fields changed quickly:** `import_preview` is asked 300 ms after the last change; only the answer for the
  current fields shows (R9). The previous preview stays, `aria-busy`, until then, as the installment preview does.
- **Filter changed twice:** only the last filter's rows show (R9); the table swaps to "Cargando…" (R9 c).
- **A page of rows still loading while scrolling:** the rows not yet there keep their height with "Cargando…" in
  Descripción; focus can't land on them.
- **A row saved while another is being saved:** one `import_rows_update` at a time (R5). A row's dialog can open
  meanwhile; its Guardar waits, `aria-disabled`, for the first to end.
- **Saved for a row the filter no longer shows:** nothing reopens (R7). Counts and the Commit count always come from
  the latest answer.
- **Changed in another window** (this review committed or discarded there): the next answer is `NOT_FOUND` or says it
  is no longer under review; the page goes to Importar with "Esa revisión ya no existe." and focus on its title.
- **Recorded data changed since the review was prepared:** nothing changes on screen until Commit, which answers
  `needs_review` (above). A row dialog opened later shows candidates as they are now.
- **Undo preview answered after the dialog closed:** dropped (R9).
- **Cancel pressed just as saving starts:** `import_cancel` answers no; the block stays on "Guardando…" with its
  reason, and the Commit ends as usual.
- **Commit answered after leaving the review:** the toast only (R7).

## Accessibility (axe)

- U1 and U2's Vitest tests include an axe check (M9/DEC-903 Q8) on: Importar empty, with unfinished, committed,
  undone and other-Mac rows, with a refusal and with the progress block; Asociar columnas for CSV and XLSX, with
  errors; the review in each filter, with the unknown panel, both notices, a selection and a bad row; the row dialog
  for each kind of choice; sharing for one and several rows; the undo preview, allowed and blocked.
- Every state has words: the choice, the source and the reason are text, never color or an icon alone (MASTER §1).
- U1 and U2 record real-browser numbers at 1024×700 with more than 50 rows (DEC-500).
