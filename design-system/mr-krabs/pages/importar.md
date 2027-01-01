# Page: Importar (history, column matching, review, undo)

> **Status:** approved by the owner (DEC-513). The behaviour is
> ruled by DEC-501 to DEC-505 and DEC-508 to DEC-514; a detail no earlier ruling settled is marked *(DEC-513)*. Builders: U1
> (Importar, column matching, undo) and U2 (the review). The workbook's own screen is
> [importar-planilla.md](importar-planilla.md); rules are [reglas.md](reglas.md).
> A workbook's budgets and savings transfers are not part of M5 (DEC-559, DEC-565).

Overrides and extends [MASTER.md](../MASTER.md). FR-IM-01, FR-IM-03, FR-IM-05, FR-IM-07, FR-TX-07.
Data (C0's names): `import_detect`, `import_preview`, `import_profile_list`, `import_profile_save`,
`import_profile_delete`, `import_stage`, `import_list`, `import_get`, `import_account_set`,
`import_rows`, `import_rows_update`, `import_rows_share`, `import_unknown_categories`,
`import_category_resolve`, `import_discard`, `import_commit`, `import_undo_preview`, `import_undo`,
`import_progress`, `import_cancel`, `suggestion_ignore`. Every amount, count, score, balance and
match comes from Rust; the page computes, parses and compares nothing (CLAUDE.md rule 5).

**Lens (M3):** lens-independent. A lens switch changes nothing on these screens
*(DEC-513)*.

| Screen | Route | Scrolls |
|---|---|---|
| Importar | `/import` | window (R1) |
| Asociar columnas | `/import/columns` | window; the file preview scrolls inside itself |
| Revisar importación | `/import/{batchId}` | bounded to the window; the table scrolls inside (DEC-505) |
| Importar planilla | `/import/{batchId}/workbook` | window (`importar-planilla.md`) |

The nav item "Importar" (MASTER §5.4) is active on all four. The file's path is never in a URL: it is
kept in memory, so reloading Asociar columnas returns to Importar.

---

# Importar

```
Importar                                              [Reglas]  [Elegir archivo]
┌ Sin terminar ────────────────────────────────────────────────────────────────┐
│ cartola-dic.csv        Cuenta corriente    1 – 31 dic 2026                   │
│ 3 por resolver · 47 filas                               [Continuar]     ⋯    │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Importaciones ───────────────────────────────────────────────────────────────┐
│ 20 dic 2026   cartola-nov.csv   Cuenta corriente   1 – 30 nov 2026           │
│ 38 nuevos · 4 unidos · 2 omitidos                       [Deshacer…]          │
│ 2 dic 2026    visa-nov.xlsx     Visa               26 oct – 25 nov 2026      │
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
  and how many the file has, the same number as "Todas". "Continuar" (outline, small) opens the review where it was left. The row menu
  has "Descartar…". Several reviews can be open at once.
- **Importaciones** (`Card`): committed and undone imports, newest first (DEC-505 Q14). Date, file name,
  account, period; under it the counts ("38 nuevos · 4 unidos · 2 omitidos"; lines that wrote nothing for
  any other reason count as omitted, and a converted one as "unido") or, once undone,
  "Deshecha el {fecha}". A discarded review leaves no row. The workbook's rows are in
  `importar-planilla.md`.
- **Deshacer…** (outline, small) opens the undo preview (below). An import made on another Mac has it
  `aria-disabled`, described by the visible line "Se hizo en otro Mac; se deshace allí." (DEC-504 Q11,
  MASTER "Disabled with a reason").
- **Formatos guardados** (`Card`; not rendered when empty) *(DEC-513)*: each saved
  profile with its scope, "Hogar" (`House`) or "Solo en este Mac" (`Laptop`, `muted-foreground`). The
  row menu has "Cambiar nombre o alcance…" (a dialog with the two fields of Asociar columnas' save block, "Guardar" and "Cancelar"; when a "Solo en este Mac" format is changed to
  "Hogar", a warning shows under Alcance whenever it remembers any name (`import_mapping_list`), whatever account it came from: "Este
  formato recuerda {n} nombres de tus archivos. Con «Hogar», tu pareja podrá verlos, junto con su nombre y sus columnas."; with none,
  Asociar columnas' warning if the last account used with it is `private`. Neither blocks, DEC-509)
  and "Eliminar…".
  Deleting asks for confirmation: "Se olvidan sus columnas y sus categorías recordadas. Tus movimientos
  no cambian."

## Choosing a file

- "Elegir archivo" opens the shell's file dialog (`.csv`, `.txt`, `.xlsx`, `.xls`, `.pdf`; in the browser, the dev path
  prompt of `pages/settings.md`). Cancelling it does nothing.
- Then `import_detect` runs with the progress block (below), and leads to one of:

| What Rust finds | What happens |
|---|---|
| One saved format matches | Straight to the review (DEC-505 Q14), with the account last used with that format (DEC-508) |
| One matches and no live account was used with it before | Asociar columnas, already filled in, with only "Cuenta" to choose |
| Several match | Asociar columnas, with "Formato" listing them and the most recently used one chosen |
| None matches | Asociar columnas with Rust's suggestions |
| A PDF (REQ-521) | Never Asociar columnas: it has no columns to choose. Its layout's format and account are kept by the app after the first import (DEC-550), so it goes straight to the review; the first time, only "Cuenta" is chosen |
| A PDF with a password | The password is asked for (below) |
| The household workbook | `importar-planilla.md` |
| The same file is already under review | That review opens, with a notice above the others: "Ya tenías este archivo en revisión." (`Info`, `muted-foreground`, `role="status"`; gone when the user leaves). A file with several sheets adds "Para leer otra hoja, termina o descarta esta revisión." *(DEC-513)* |
| The file is refused | Importar stays, with the refusal (below) |

- A file imported before is not refused: its rows arrive as already imported and set to "Omitir"
  (DEC-501 Q3), and after an undo it imports again (DEC-502 Q4). "Ya importada" is only for a line that was
  recorded, merged or recognised, and only while its transaction exists and its import was not undone; otherwise it arrives
  as the first time. A line the user omitted that time arrives as the first time, with "Omitida antes"
  on its second line *(DEC-513)*.

## Reading an open review again

"Usar otras columnas…" (the review's actions menu) and the workbook's year need the file again, because no copy
of it or its path is kept (DEC-504 Q12) *(DEC-513)*.

- A `Dialog` (`sm:max-w-md`) "Volver a leer el archivo" says "Elige el archivo de nuevo. La revisión se prepara otra vez y se pierde lo que elegiste." with "Cancelar"
  and the primary "Elegir archivo". For a year it also has "Año" with the present one; empty, "Escribe un año." A different file is
  refused there, "No es el mismo archivo.", and so is a damaged one with its own text (below): a `role="alert"` in the dialog,
  which stays open.
- For columns, Asociar columnas opens with the format's fields filled in; its "Cancelar" returns to the review.
- The old review is replaced only when the new one is ready, in one step (the stage command takes the review it replaces); its
  paired rows in other reviews behave as if it was discarded. Cancelled or failed before that, it stays as it was.

## A refused file

A form-level `role="alert"` block (MASTER §7.1) under the header row of Importar, or of Asociar columnas when the
file stops being readable there (moved, changed); its fields stay. It stays until the next attempt.
The text says what is wrong and what to do; it never quotes the file (DEC-504 Q12).

| Reason | es-CL | en |
|---|---|---|
| over 10 MB | El archivo pesa más de 10 MB. Exporta un período más corto. | The file is over 10 MB. Export a shorter period. |
| over 100 MB unpacked | El archivo ocupa más de 100 MB al abrirlo. Exporta un período más corto. | The file takes over 100 MB once opened. Export a shorter period. |
| over 20,000 rows | El archivo tiene más de 20.000 filas. Exporta un período más corto. | The file has over 20,000 rows. Export a shorter period. |
| damaged | El archivo está dañado y no se puede leer. Descárgalo de nuevo. | The file is damaged and can't be read. Download it again. |
| password, Excel | El archivo tiene contraseña. Guarda una copia sin contraseña y elígela. | The file has a password. Save a copy without one and choose it. |
| type mismatch | El contenido no corresponde al tipo de archivo. Descárgalo de nuevo como CSV, XLSX, XLS o PDF. | The content doesn't match the file type. Download it again as CSV, XLSX, XLS or PDF. |
| old Excel | El archivo es de una versión muy antigua de Excel. Ábrelo y guárdalo como .xlsx. | The file is from a very old version of Excel. Open it and save it as .xlsx. |
| not a list | El archivo no parece una lista de movimientos. Revisa que sea el correcto. | The file doesn't look like a list of transactions. Check that it's the right one. |
| no dates | No pudimos leer ninguna fecha. Revisa la columna y el formato de la fecha. | We couldn't read any date. Check the date column and its format. |
| no rows | No encontramos movimientos en el archivo. | We found no transactions in the file. |
| PDF, password needed | El archivo tiene contraseña. Escríbela para abrirlo. | The file has a password. Enter it to open the file. |
| PDF, wrong password | La contraseña no es correcta. Escríbela de nuevo. | The password isn't correct. Enter it again. |
| PDF, another lock | No podemos abrir este tipo de contraseña. Guarda una copia sin contraseña y elígela. | We can't open this type of password. Save a copy without one and choose it. |
| PDF, no text | El PDF no tiene texto que podamos leer. Descarga los movimientos como Excel o CSV. | The PDF has no text we can read. Download the transactions as Excel or CSV. |
| PDF, unknown layout | Todavía no leemos este tipo de PDF. Descarga los movimientos como Excel o CSV. | We don't read this type of PDF yet. Download the transactions as Excel or CSV. |
| can't open | No se pudo abrir el archivo. Elige otro. | The file couldn't be opened. Choose another. |

A PDF over one of its own limits (docs/06) gives "not a list".

### The password of a PDF

*(DEC-551.)* With the first two reasons, the user can enter it:

| Where | es-CL | en |
|---|---|---|
| Field | Contraseña del archivo | File password |
| Under it | La usamos solo para abrir el archivo. No la guardamos. | We only use it to open the file. We don't keep it. |
| Button | Abrir archivo | Open file |

- The page keeps it in memory until the review is ready, so it is asked once per file. It is never in a URL, in storage or in
  a log, and it is forgotten when the review is ready or the user leaves.
- It is asked in a dialog ("The two dialogs of a PDF").

## Progress and cancelling

*(DEC-513)* One `Card` that takes the place of the region that is waiting: Importar's
cards while a file is read or an import is undone; Asociar columnas' two columns while the review is prepared; the
review's table while it is prepared again or saved.

While a review is prepared again or saved, or another import runs, everything in it but navigation and the block's "Cancelar" is
`aria-disabled`: the primary, "Cambiar", the actions menu, the unknown categories, the filters, the selection bar and the notices'
buttons. The primary keeps its last text and is described by the step's name, or by "Hay otra importación en curso…" (below).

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
  shows only after 300 ms, so a small file goes straight through without a flash. Whether it can still be cancelled
  is Rust's `cancellable` (N-506), never worked out from the step.
- **Cancelar** (outline) calls `import_cancel`. It works until saving starts (DEC-505 Q13). From "Guardando…"
  on, and during "Deshaciendo…", the button stays in place, `aria-disabled`, with the line "Ya no se puede
  cancelar: se está guardando." or "Deshacer no se puede cancelar."
  - It is the only one on the page: while the block shows on Asociar columnas, the header's "Cancelar" isn't there, because it
    leaves the page and lets the import go on. It comes back when the block goes *(DEC-553)*.
  - Cancelled while a new file is read: nothing is kept, the format included; the user stays where the reading started
    (Importar, or Asociar columnas with its fields) with "Importación cancelada." (toast). If they had left Asociar columnas,
    they stay where they are and its fields are not kept.
  - Cancelled while an open review is prepared again (account, columns, year): the review stays as it was.
  - Cancelled during a Commit before saving starts: the review comes back with every choice intact.
- **Other pages wait** (DEC-505 Q13): the window answers and the user can go anywhere, but another page's
  data arrives when the import ends; until then it shows its own "Cargando…" or keeps what it had (R9).
- **Leaving and coming back:** leaving never cancels. Coming back to Importar or to that review, the page
  asks `import_progress` first and shows the same block at its current step.
- **Whose progress it is:** the answer names no import, so the app remembers in memory which one it started. Another
  review shows, in place of its table, "Hay otra importación en curso. Esta revisión sigue cuando termine." and never the
  bar. After a reload nothing is remembered: Importar shows the block with no file name and every review shows that line.
- **It ends while the user is elsewhere:** nothing navigates and focus does not move. A toast says how it
  ended: "Revisión lista: {archivo}" with the action "Abrir", "Se importaron {n} movimientos" with
  "Deshacer", "Importación deshecha", or the error with `toast.error`. A file that turns out to need something first (its columns, a
  format, the workbook's dialog) says "Falta un paso para importar {archivo}." with "Abrir". That step is kept in memory: Importar
  opens it whenever the user goes back there, by the toast or not. "Abrir" is only a shortcut: the review is in
  "Sin terminar".
- **The app closes midway:** a Commit or an undo is saved whole or not at all (DEC-505 Q13). On the next
  start a review whose Commit did not finish is in "Sin terminar" with its choices; a file that was still
  being read must be chosen again.
- Only one import runs at a time: meanwhile "Elegir archivo", "Continuar", "Descartar…" and "Deshacer…" are
  `aria-disabled`, described by the step's name.

---

# The two dialogs of a PDF

*(DEC-553.)* A PDF never opens Asociar columnas. What it lacks is asked in a `Dialog` (`sm:max-w-md`) over Importar, one at a time and only
when needed: first its password, then its account.

- **"Abrir archivo con contraseña"** — when the file needs one, or the one given is wrong. The body is the reason for needing it; then
  the field, a password input with its hint under it, "Cancelar" and the primary "Abrir archivo". The field has the focus. A wrong password comes
  back with its text under the field, which is empty again. Empty, the field says it is required and nothing is sent.
- **"Elegir cuenta"** — the first time a layout is seen, or when the account it was last used with is no longer live. "Cuenta", with the same
  list as Asociar columnas, "Cancelar" and the primary "Preparar revisión". None chosen: "Elige una cuenta." An account that isn't in
  pesos: "Este PDF está en pesos. Elige una cuenta en pesos." under the field, which keeps the choice. A known account that is
  refused opens this dialog too, with the reason under the field.
- **While Rust answers,** the dialog is locked (R4). If the progress block shows, the dialog gives it its place, so the import can be cancelled there; it
  comes back only if Rust asks for something again. *(DEC-554.)*
- **"Cancelar" or Esc** leaves Importar as it was, with focus on "Elegir archivo", and forgets the file and its password.
- **If the user leaves while the file is being read,** the import goes on with its password and nothing else keeps it. If it still needs something, that is the
  step Importar opens when they go back ("It ends while the user is elsewhere"), and a locked file asks for its password again. *(DEC-554.)*

| Where | es-CL | en |
|---|---|---|
| Password dialog title | Abrir archivo con contraseña | Open a file with a password |
| Account dialog title | Elegir cuenta | Choose account |
| Account not in pesos | Este PDF está en pesos. Elige una cuenta en pesos. | This PDF is in pesos. Choose an account in pesos. |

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
│ Formato    [día/mes/a…▾]│ │ …                                                  │
│ Descripción[Detalle   ▾]│ └────────────────────────────────────────────────────┘
│ Montos (•) Cargo y abono│
│        ( ) Una columna  │
│ Cargo      [Cargo     ▾]│
│ Abono      [Abono     ▾]│
│ Categoría  [No viene  ▾]│
│ Cuenta     [Elige…    ▾]│
└─────────────────────────┘
┌ Guardar este formato ────────────────────────────────────────────────────────┐
│ Nombre [Cartola Banco Uno ]      Alcance (•) Hogar ( ) Solo en este Mac      │
└──────────────────────────────────────────────────────────────────────────────┘
```

*(DEC-513)* Two columns from 1024px: fields 260px, the rest preview. The fields
come first in reading and tab order.

- **Formato** — only when several saved formats match, or when the user came from "Usar otras columnas…":
  native `<select>` of the formats and "Uno nuevo". Choosing one fills every field.
- **Hoja** — XLSX with more than one sheet: native `<select>`, preset to the first sheet where Rust finds a
  table *(DEC-513)*. One import reads one sheet.
- **Fila de títulos** — number as text; what is above it is ignored. "0" means the file has no titles, and
  the columns are named "Columna A", "Columna B"….
- **Separador** (Coma, Punto y coma, Tabulación, Barra vertical) and **Texto** (UTF-8, Windows-1252) — CSV
  only. Rust tries UTF-8 first (DEC-504 Q12); the field is there for a file whose accents look wrong.
- **Fecha**, **Formato** of the date (día/mes/año, mes/día/año, año-mes-día), **Descripción** — required.
- **Montos** — radio group: "Cargo y abono" with a column for each, or "Una columna" with its column and
  "Los cargos vienen" (con signo − / sin signo). Card statements usually list purchases without a sign.
- **Decimales** — "Coma" or "Punto", preset by Rust.
- **Categoría**, **Cuota**, **Saldo** — optional, first option "No viene" *(DEC-513)*. Cuota reads "3/12"; Saldo is what the closing balance is compared with.
- **Cuenta** — native `<select>` of live accounts, grouped as the sidebar (§5.1), "Por cobrar" excluded;
  empty the first time. A card's USD section is its own account and takes its own file.
- **Guardar este formato** — **Nombre**, required, and **Alcance**: "Hogar" (syncs) or "Solo en este Mac",
  preset to "Solo en este Mac" when Cuenta is personal, else "Hogar" (DEC-504 Q11). The preset follows
  Cuenta until the user touches it. While "Hogar" is chosen and Cuenta is `private`, a line under it warns: "Este formato se usa con
  una cuenta privada ({cuenta}). Con «Hogar», tu pareja podrá ver su nombre y sus columnas." (`TriangleAlert`, `warning`,
  `role="status"`). It does not block (DEC-509). For a saved format whose fields were changed, two radios: "Actualizar
  «{nombre}»" (preset) or "Guardar como otro".
- **Vista previa**: "Archivo" shows the lines as they come, from the first to 20 after the titles *(DEC-534)*, in `font-mono`, with their line numbers;
  the title row is `font-medium`, with "Títulos" under its number, and a chosen column carries its use under its title ("Fecha", "Cargo").
  "Resultado" shows the same lines as Mr Krabs reads them: date, description, amount (MASTER §2 signs;
  always `foreground`, because nothing says yet that money in is income *(design/DEC-1002)*),
  category; a line that fails shows its reason (as Bad rows, below), and one that will arrive omitted says "Se omitirá" *(DEC-553)*. While Fecha, its Formato, Descripción or Montos is not chosen, "Archivo" still
  follows Hoja, Fila de títulos, Separador and Texto, the column lists come from it, and "Resultado" reads "Elige las columnas de fecha,
  descripción y monto, y el formato de la fecha." *(DEC-541)*; a column that no longer exists goes back to not chosen. Cells never wrap; the region scrolls on
  both axes. A long cell is cut at 320px, with its full text in the usual tooltip *(DEC-553)*.
- **Preparar revisión** (primary) calls `import_stage`; the format is saved only once the review is ready, so a cancelled
  or refused reading leaves no format behind. "Actualizar «{nombre}»" sends the saved format's id with the changed columns, and a refused
  reading leaves that format as it was. Enter in a field presses it. A missing field gets "Elige una
  columna.", "Elige un formato." or "Elige una cuenta."; the same column chosen twice is Rust's `VALIDATION` under the second,
  "Ya usaste esta columna en otro campo." Rust also refuses, each under its field, a title row without titles, a column of dates or of amounts where
  nothing can be read, and a name that is taken; a format deleted meanwhile is said above the fields (texts in Copy) *(DEC-553)*.

---

# Revisar importación

```
Revisar importación                                        ⋯  [Importar 42 en Cuenta corriente]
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
│☐│ 2 dic  │ SUPERMERCADO UNO      │ Supermercado     │ Nuevo              │ −$45.990 │⋯│
│ │        │ Compartido            │ Regla            │                    │          │ │
│☐│ 3 dic  │ DEVOLUCION TIENDA     │ Ropa             │ Nuevo · Devolución │ +$12.000 │⋯│
│ │        │                       │ Sugerida         │                    │          │ │
│☐│ 5 dic  │ TRANSF A AHORRO       │ —                │ Transferencia      │$300.000 ⇄│⋯│
│ │        │                       │                  │ Cuenta de ahorro   │          │ │
│☐│ 8 dic  │ FARMACIA SUR          │ Salud            │ ⚠ Elige qué hacer  │  −$8.500 │⋯│
│ │        │                       │                  │ 2 parecidos        │          │ │
└─┴────────┴───────────────────────┴──────────────────┴────────────────────┴──────────┴─┘
```

- **Header row:** the title, an actions menu `MoreHorizontal` ("Más acciones": "Usar otras columnas…",
  which a PDF's review doesn't have (DEC-559), and "Descartar…"), and the primary "Importar {n} en {cuenta}" with Rust's Commit count (DEC-505 Q14): the rows that
  create or change a transaction, merges and conversions included. The toast after Commit says the same number. It names the
  account because the app may have picked it (DEC-508). The button is at most 20rem wide: a longer account name truncates with
  DEC-247's tooltip, never the count, and the button's accessible name is always the whole text. Before the review has loaded it reads "Importar",
  described by "Cargando…"; with rows unresolved and none to write yet, "Importar en {cuenta}".
- **Commit is always in view** and is `aria-disabled` while any row is unresolved, described by the visible
  line "Faltan {n} por resolver." A press on it then sends nothing and moves focus to the first
  unresolved row (under "Todas" if the filter hides it). When only an archived account stops it, the press focuses that notice's
  way out: "Cambiar", "Ver" when it is a transfer's (DEC-571), or "Ver planilla" in a workbook's review, and "Por resolver" reads "Todo resuelto." alone. With nothing unresolved
  and nothing to write (every row omitted or already recorded) it reads "Terminar sin movimientos"
  *(DEC-513)*; the toast is then "Importación terminada sin movimientos." and its undo preview
  says "No creó ni cambió movimientos."
- **Summary line** (`text-sm text-muted-foreground`): file name · account · period. The account line's
  "Cambiar" (ghost, small) opens a dialog with "Cuenta" and the warning "La revisión se prepara de nuevo y se
  pierde lo que elegiste." (DEC-508), with "Cancelar" and the primary "Preparar revisión". With the same account chosen it closes
  and sends nothing. A file name truncates (DEC-247). An account in another currency is refused under "Cuenta": "Elige una cuenta en
  {moneda}: los montos de esta revisión están en esa moneda." *(DEC-551)*
- **While a review is open,** its account can't change its currency or its kind; Cuentas says so under the field: "No se puede
  cambiar: la cuenta tiene una importación en revisión." *(DEC-551)*
- **Closing balance** (DEC-503 Q7): shown when the file has one, never blocks. Agreeing: "El saldo final
  coincide: {saldo}." (`Check`, `muted-foreground`). Not agreeing: the line above (`TriangleAlert`,
  `warning`). "Quedaría" is the account's balance on the period's last day with this import counted, from
  Rust; it is asked again after each change to a row, keeping the old line `aria-busy` (R9 a).
- **A PDF's own sums** (DEC-548, DEC-551): Rust's `checks`. Each kind that doesn't match has its line, "El archivo no cuadra en
  {qué}: dice {archivo} y leímos {leído}. Revisa si falta o sobra algún movimiento." (`TriangleAlert`, `warning`), and of the days'
  balances only the first. `null` reads "No encontramos los totales del archivo, así que no pudimos comprobar los movimientos."
  (`TriangleAlert`, `warning`, DEC-559).
  When every one matches, and for a file that isn't a PDF (an empty list), none of these lines shows. It never blocks. They compare the file with what was read
  from it, so they don't change when the user changes a row.
- **A card's PDF** (DEC-553): always, whatever `checks` says, "Los totales del archivo no incluyen los pagos. Revisa que estén todos." /
  "The file's totals don't include payments. Check that they're all here." (`Info`,
  `muted-foreground`). It never blocks. Rust says which review it is with `totalsExcludePayments`: its sums have the kind `billed`,
  its format is a card's, or no sums were found and the account is a credit card *(DEC-559)*.
- **Workbook warning** (DEC-503 Q8, DEC-565): "{mes} ya vino de la planilla. Si la importas en otra cuenta, sus movimientos
  se contarán dos veces." (`TriangleAlert`, `warning`); with several, "{meses} ya vinieron de la planilla. Si los importas …".
  It never blocks.
- **Rows before the opening balance:** "{n} movimientos son anteriores al saldo inicial de {cuenta} ({fecha}). Si ese saldo ya
  los incluía, omítelos." (`TriangleAlert`, `warning`), with the button "Ver", which shows "Todas"
  with those rows selected and focus on the first. "Omitir" in the selection bar then skips them together. It never
  blocks and changes no balance (DEC-508). {n} counts, in Rust, only the rows that would create a transaction, so omitting or
  merging them lowers it and at zero the notice goes. A
  workbook never shows it: its opening balances move to before its first movement.
- **Account archived meanwhile:** "La cuenta {cuenta} está archivada. Reactívala o elige otra con «Cambiar»." (`role="alert"`);
  the primary is `aria-disabled`, described by it. In a workbook's review it ends "Reactívala o elige otra en «Ver planilla».",
  one per account. A reactivated account clears it on the next read, every choice intact.
- **Transfers to an archived account** (DEC-571): "Hay transferencias a {cuenta}, que está archivada. Reactívala o elige otra cuenta
  en esas filas." (`TriangleAlert`, `warning`, `role="alert"`), with "Ver", which selects those rows as above. One per account; it
  blocks Commit like the review's own, and both show when both apply.
- The last three and the workbook's opening balances are Rust's `warnings`, with the rows, accounts, months or date each is about;
  the closing balance is its own field.
- Each notice is one line, wrapping to two when narrow. All that apply always show; none is folded.

## Unknown categories

DEC-505 Q14, FR-IM-07. Rendered only while names are unresolved; `max-h-44`, scrolling inside beyond four. Over 50 names it is virtualized
(MASTER §7); each says its place in the list (`aria-setsize`, `aria-posinset`).

- A disclosure button heads it ("Categorías del archivo que no reconocemos ({n})", `aria-expanded`, open at
  first). Each row: the name as the file has it, how many rows use it, a category `SearchSelect`
  (DEC-55 groups, both kinds under "Gastos" and "Ingresos") and a ghost "Crear categoría…". A name with charges only offers
  expense categories alone, and its "Nueva categoría" says "Gasto" with no "Ingreso" to choose (DEC-571).
- Choosing one calls `import_category_resolve`: every row with that name takes it, for the
  sides (charges, credits or both) the name still has in the panel, except those whose category the user chose ("Elegida por ti").
- **The format remembers the names at Commit**, not before, judged by the account the import has then. A review that is discarded, or
  prepared again with another account, leaves none.
- **Not remembered** when the format is "Hogar" and the account is not fully shared (`shared_full`): the names serve this import only,
  because a "Hogar" format takes its names to the other Mac (DEC-509). The panel then says, under its heading, "Sirven solo para
  esta importación: el formato es del hogar y la cuenta no se comparte completa."
- The rows that take a choice show "Archivo" as their source.
- A name used by rows of both signs says so ("14 cargos y 2 abonos"). An expense category fits all of them: the credits become
  refunds. An income category is set on the credits only; the name stays in the panel with the charges that are left
  *(DEC-513)*. The format remembers one
  category per side, so the next file asks only about a side it has not seen.
- "Crear categoría…" opens Categorías' "Nueva categoría" dialog with Nombre filled in and "Tipo" as a choice
  (Gasto | Ingreso), preset by Rust from the sign most of its rows have *(DEC-513)*.
- When the last one is resolved the panel goes and "Todas las categorías están asociadas." is announced.

## Filters and selection

- `ToggleGroup` (single, DEC-505 Q14): "Por resolver", "Duplicadas", "Transferencias", "Con error", "Todas",
  each with Rust's count after it in `muted-foreground`. It opens on "Por resolver" when that has rows, else on
  "Todas". "Con error" rows are also in "Por resolver" until fixed or omitted. The filter is kept in the URL
  (`?filter=`).
- **Order:** the file's own order.
- **Selecting:** the first column's checkboxes; the header's selects every row of the filter, also those not
  loaded. With any selected, this bar takes the filters' place on the same line:
  "{n} seleccionadas  [Poner categoría…] [Compartir…] [Omitir]  [Quitar selección]" *(DEC-513)*. "Poner categoría…" is how a file with no categories is resolved quickly.
- **Poner categoría…** opens a `Dialog` (`sm:max-w-md`) "Poner categoría a {n} filas" with one `SearchSelect`, both kinds
  under "Gastos" and "Ingresos", and "Guardar" / "Cancelar". An expense category makes money coming in a refund. Rows that
  can't take the category (an income one on money going out, transfers, merged, omitted) are left as they were, and the toast
  counts them: "Categoría puesta en {n} filas. {m} quedaron igual." None changed: "Ninguna fila puede llevar esa categoría."
  *(DEC-513)*
- **Omitir** in the bar says how many rows it omitted and, when some couldn't be, how many: "Omitidas {n} filas. {m} quedaron igual."
  *(DEC-569)*
- After any bar action, and with "Quitar selección", the selection clears and the filters come back. A selection is always
  within one filter, because the filters are not there while it lasts.

## Rows

*(DEC-513)* Rows are 52px with two lines, an override of MASTER §4's 36px: the second line
(`text-xs text-muted-foreground`) carries what the first cannot say without color alone. Widths at 1024×700
(736px of content): checkbox 32 · Fecha 64 · Descripción the rest, never under 9rem · Categoría 152 ·
Qué se hará 176 · Monto grows to its widest (min 104) · menu 36. When the amount grows, Qué se hará and then
Categoría give way first (override of MASTER's DEC-253 order: here Qué se hará is the longest and repeats in the dialog), both
truncating with the tooltip of DEC-247.

- **Descripción:** the file's text; the second line lists, joined with " · ": "Compartido" (`Users`),
  "Cuota 3 de 12", "Con nota", "Omitida antes".
- **Categoría:** the name; the second line is its source (DEC-503 Q9): "Archivo", "Regla", "Sugerida" or
  "Elegida por ti". "Regla" is a link to that rule (`/rules?rule={id}`, DEC-505 Q15). A row that needs no
  category (a transfer, one that writes nothing) shows "—". One that needs it and has none shows "Sin
  categoría" with `CircleAlert` in `warning`, is unresolved ("Elige qué hacer", "Falta la categoría") and blocks Commit
  (FR-IM-07), also after "No sugerir más esta categoría".
- **Qué se hará:** the choice; the second line says with what.
- **Monto:** MASTER §2, refunds included (DEC-501 Q1). Money in always has its leading "+": `success` with an income category,
  `foreground` as a refund or while it has no category *(design/DEC-1002)*.
- **Suggested categories** count as resolved and the summary line adds "{n} categorías sugeridas"
  (DEC-508).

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
| `skip` | Omitir | "Ya importada" when that is why; "No parece un movimiento." on a closing line (DEC-519) or one of $0, which has no "No omitir" (DEC-553) |
| `pending` | Elige qué hacer (`CircleAlert`, `warning`) | "Falta la categoría", "{n} parecidos", "Falta la cuenta", "Falta la primera cuota" ("Falta el mes de la cuota {n}" from cuota 2 on, DEC-575), "¿Compra o pago?", or "Cuota {n} de {total}" when the user must say what to do with a cuota. Which one is Rust's `pendingReason`, never worked out on the page. With no candidate left ("No omitir" on an "Ya importada" line) there is no second line |
| a cell failed | Con error (`CircleAlert`, `destructive`) | the reason (Bad rows) |

Rows to omit or already recorded are `text-muted-foreground`, words included, so they read as "nothing will
happen" without relying on color.

## Reviewing one row

*(DEC-513)* Enter or a click on a row opens a `Dialog` (`sm:max-w-xl`) titled with the row's
description: the one place where everything about a row is decided.

```
FARMACIA SUR
8 dic 2026 · −$8.500 · Cuenta corriente
Qué hacer
 ( ) Crear un movimiento nuevo
 (•) Unir con uno que ya existe
      (•) 8 dic · Farmacia · Salud · −$8.500            100 de 100
      ( ) 7 dic · Remedios · Salud · −$8.500             70 de 100
 ( ) Omitir esta fila
Descripción [FARMACIA SUR ]
Categoría  [Salud ▾]
Nota       [            ]
Estado     [Liquidado ▾]
              [Cancelar] [Guardar y ver la siguiente] [Guardar]
```

The sketch is after choosing: with two candidates the dialog opens with nothing marked. The four fields show only for "Crear un
movimiento nuevo"; they are drawn here to place them.

- **Qué hacer** is a radio group; Rust says which options the row has and which one is chosen. Nothing here
  writes to the ledger: that is Commit's job (DEC-501 Q3).
- **Descripción, Categoría, Nota, Estado** show for a new transaction. Estado is "Liquidado", as every
  new transaction today *(DEC-513)*, unless a rule set "Pendiente" (DEC-503 Q9). For money coming in, the picker lists income categories and then expense ones under
  "Devolución de un gasto"; choosing one of those makes the row a refund and says so under the field: "Se
  registra como devolución." (DEC-501 Q1). Money going out lists expense categories only.
- **Fecha, Monto and Descripción** are the file's. Descripción can be edited in its field, and the title keeps the file's; Fecha, Monto and Cuota only when that
  cell failed *(DEC-513)*.
- "Guardar y ver la siguiente" (outline) opens the next unresolved row after this one, going back to the start at the end;
  it is not shown when no other row is unresolved. "Guardar" is the dialog's primary.
- **Guardar with something missing** sends nothing, shows the text under the control and focuses it: no option, "Elige qué
  hacer."; "Unir" with no candidate, "Elige con cuál unir."; an empty account, "Elige una cuenta."; no category, "Elige una
  categoría."; no first month, "Elige el mes de la primera cuota." ("Elige el mes de la cuota {n}." from cuota 2 on); no date, "Escribe una fecha."; no amount, "Escribe un monto."; no
  direction, "Elige si es cargo o abono."

### Duplicates (DEC-501 Q3)

- Candidates are listed best first with date, description, category, amount and "{puntaje} de 100". A
  candidate at 80 or more arrives chosen when it and the row are clearly each other's best match, also when
  either has others; below 80, or on a tie, nothing is chosen and the row is unresolved *(DEC-524)*. A recorded
  transfer between two of your accounts has one more condition, under Transfers. A line imported before arrives as
  "Omitir", "Ya importada".
- Under "Unir": "Se conserva el movimiento que ya tienes; solo pasa a Liquidado." Its category, text, date and
  split stay, so those fields do not show.
- Two rows can match one recorded transaction. When only one of them scores best, it takes it; when they tie, neither
  is chosen on arrival and both are unresolved. A row whose only candidate was taken is unresolved too, never "Nuevo" on its
  own: it may be a second purchase *(DEC-513)*. Two rows of
  the same kind of file (bank or workbook) that could be the same side of a recorded transfer both stay unresolved,
  whatever they score, unless one of them joins a purchase *(DEC-530)*.
- A merge never marks a recurring item as paid (DEC-501 Q3: it only marks the transaction "Liquidado"); that is done from
  Recurrentes.
- A recorded transaction taken by another row is listed `aria-disabled` with "Ya lo usa la fila del {fecha}."; one taken by a row of
  another open review, with "Ya lo usa otra revisión abierta."; one an earlier import used, with "Ya lo usa una importación
  anterior." *(DEC-551)*

### Transfers (DEC-504 Q10)

- "Es una transferencia" with "Otra cuenta" (live accounts, same currency). When the other side is known it is
  named: "Con {cuenta}, {fecha}".
- The other side is a row still under review and the only match: chosen on arrival, and that row shows the
  same choice; changing one changes both.
- **The other row is usually in another review,** one per file. Its second line then adds the file: "{cuenta} · {archivo}".
  When one side is committed, the transfer is recorded once and the other row becomes "Unir" with it. When one side's review is
  discarded or its row is omitted, the other row goes back to "Por resolver". Both reviews' counts follow
  *(DEC-513)*.
- The other side is already a recorded transfer: that is a duplicate, "Unir". It arrives chosen only when no other
  transfer of that amount could be involved. Otherwise the rows in question are unresolved, with their
  candidates listed, none chosen and none shown as taken; a row on the other side that fits only this transfer can
  still arrive chosen *(DEC-530)*. Omitting one of those rows, or marking it "Nuevo", doesn't
  choose for the others; joining it or pairing it does *(DEC-532)*.
- The other side was saved as an expense or income: "Convertir en transferencia", never chosen on arrival, with
  "«{descripción}» del {fecha} deja de ser un {gasto|ingreso}. Si deshaces la importación, vuelve a como estaba."
- One that can't be converted is listed `aria-disabled` with the reason, "No se puede convertir en transferencia: es un gasto
  compartido.", and the row waits for the user *(DEC-524, DEC-551)*. In a workbook, so is one in an account that isn't
  fully shared with the user, which the reason doesn't name *(DEC-593, proposed)*.
- Several matches: the user chooses. Two currencies are never proposed. A transfer to the partner's account is
  a plain transfer: "No salda cuentas entre ustedes; para eso está Liquidar cuentas." shows when Otra cuenta is
  the other member's.

### Card statement lines (DEC-502 Q6)

| Line | Options, the first one chosen unless said |
|---|---|
| A cuota of a recorded purchase | "Ya registrada: {compra}, cuota {n} de {total}. No se escribe nada." |
| Cuota 1 of an unknown purchase | "Crear la compra en {total} cuotas" |
| Cuota 1 of a purchase recorded by hand as one expense | **none chosen**, and any other match stays listed: "Parece la primera cuota de «{descripción}» ({monto}, {fecha}), que ya registraste como un solo gasto. Si creas la compra, se contará dos veces." *(DEC-529, DEC-544)* |
| A later cuota of a purchase recorded as one expense, by hand or by an earlier import | **none chosen**, with the options of the line below, and any other match stays listed: "Parece la cuota {n} de «{descripción}» ({monto}, {fecha}), que ya registraste como un solo gasto. Si creas las cuotas que faltan, se contarán dos veces." It asks again each month. *(DEC-550)* |
| A later cuota of an unknown purchase | **none chosen:** "Crear las {n} cuotas que faltan" · "Ya está en el saldo inicial" ("No se escribe nada.") |
| A card payment already recorded | "Unir" with the transfer |
| A card payment not recorded | "Es el pago de la tarjeta", with "Cuenta que pagó" empty: unresolved until chosen |
| A charge that reads like the card's payment | **none chosen:** "Es una compra" · "Es el pago de la tarjeta", under "Puede ser el pago de la tarjeta: el archivo lo trae como un cargo." The table says "¿Compra o pago?" Once saved it keeps these two names, without the line above them. *(DEC-548, DEC-549, DEC-551)* |
| Fits an unpaid recurring item | "Registrar y marcar como pagado: {recurrente}, {fecha}" · "Crear un movimiento nuevo" |

- Creating a purchase shows Categoría, "Precio al contado" (optional, preset to cuotas × valor) and, when Rust
  finds interest, "Categoría de intereses", because a purchase in cuotas cannot be edited later (M4/DEC-109).
- On a card with no statement or due day, both add "Primera cuota" (required), called "Mes de la cuota {n}" from cuota 2 on, since the month is that cuota's (DEC-575): Rust can't work it out (M4/DEC-102 Q4). It is a native select (DEC-573) with
  "Elige…" and, by name ("Enero 2027"), twelve months plus the cuota's number, from the purchase's on: 13 for cuota 1,
  32 for cuota 20, which the bank also dates on the day of the purchase (DEC-574). The one already chosen is there too; never
  `<input type="month">`, which the Mac's web view draws as plain text.
- "Crear las cuotas que faltan" adds "En Mr Krabs se cuentan desde la 1: «1 de {n}»."

## Sharing (DEC-502 Q5)

- Rows start unshared, except one that records and pays a shared recurring item: it takes that item's split, shown in the review and changeable (DEC-513).
  - The row takes it when "Registrar y marcar como pagado" becomes its choice, on arrival included, if it is an expense from a personal
    account and the user has not set or removed its split: what the user did is never replaced by changing the option. The item's weights apply to the row's amount. Its second line says "Compartido", like any shared row.
  - "Compartir…" and "Dejar de compartir" change it. A split is the user's once they saved or removed it in this review, whatever the item's is (N-516). When the row leaves that choice, or
    pays another item, the item's split goes if the user did not touch it, and "Compartido" with it; the user's stays, under the rules below.
    After "Dejar de compartir" the row stays unshared, also when that choice comes back.
  - Commit records the split the review has, also when the item's own changed in Recurrentes meanwhile.
  - After a correction the item's split is taken again. It counts as lost only when the user had set another and the row ends otherwise. From then on it is the item's again. One the user removed stays removed *(DEC-551)*.
- "Compartir…" (row menu, selection bar) opens a `Dialog` with M3's split editor
  (`pages/transactions.md`) and "Guardar" / "Cancelar"; a shared row adds "Dejar de compartir".
- **One row** (also a selection of one), titled "Compartir fila": the editor as specified there, with the row's account and amount.
- **Several rows** *(DEC-513)*: "Partes iguales" and "Porcentaje" only; "Montos fijos" is
  `aria-disabled`, described by "Para varias filas usa partes iguales o porcentaje." The amount column
  shows "—" and the total line reads "Cada movimiento se reparte por separado." `split_preview` is not asked.
- Only new expenses paid from a personal account can be shared, purchases in cuotas ("Crear la compra", "Crear las cuotas que faltan")
  included. Those can be shared between the two members only (docs/04): their editor does not show "Agregar a alguien", nor does the
  one for several rows when any is a purchase in cuotas. A row shared with someone else that becomes one can't use its split (below). In a selection the others are left as they
  were and the toast counts them: "Compartidos {n}. {m} quedaron igual: solo se comparten gastos nuevos de una cuenta
  personal."
  None shared: "No se compartió ninguna: solo se comparten gastos nuevos de una cuenta personal."
- **Who paid** each one is its account's owner. With rows of both members' accounts the editor shows "Pagó" as "Según la cuenta de
  cada fila" and lists the members in the household's order. It opens on "Partes iguales" with both members, whatever the rows had.
  "Dejar de compartir" shows when any selected row is shared.
- **Usual split** *(DEC-550)*: the dialog has the tick "Usar siempre para {cuenta}", on when the batch's `hasUsualSplit` is true.
  Saved with it on (`isUsual: true`), the account's next imports arrive shared like this; turned off (`false`), they arrive as
  before. It is sent only when the user changed the tick, or changed the split with it on. It can't be on with "Montos fijos",
  with somebody typed by name, or for "Dejar de compartir": Rust refuses it on `isUsual`. No other open review changes.
- When the batch has an `arrivedSplit`, the review says "Las compras de {cuenta} llegan compartidas. Revisa las que no lo son."
  (`Info`, `muted-foreground`, DEC-559)
  Each row is changed like any other.
- **Changing what to do with a row never loses a split the user set, nor brings back one they removed.** A correction drops one the user set, and says so *(DEC-551)*. While the row can't use it (for example omitted, merged, a transfer, or a purchase in
  cuotas shared with someone else), Rust keeps it aside: `split` is null, "Compartido" doesn't show and Commit doesn't write it. It
  comes back, before any split of a recurring item, with a choice that can use it, "No omitir" included.
- Shared with nobody else: "Agrega a alguien para compartir o cancela." *(DEC-580)*. The transaction form keeps its own text,
  which names the "Compartir" switch that this dialog doesn't have. With somebody but no member: "Agrega a alguien del hogar."
- For one row that can't be shared the menu item is `aria-disabled` with "Solo se comparten gastos nuevos de una
  cuenta personal."; a merged row keeps the split it has.

## Bad rows (DEC-504 Q12)

- Marked "Con error" until fixed or omitted; Commit waits for them. The row dialog shows, above Qué hacer,
  "Fila {n} del archivo: {motivo}", then the cell as the file has it in `font-mono`, then the field to fix. The
  reason never contains the cell's text.
- **Monto** takes the amount without a sign ("Escribe el monto sin signo." when it has one; the page sends a Cargo with the minus sign
  Rust expects), and beside it a radio group "Cargo" | "Abono" (required). It arrives chosen only when
  the file's column says which it is; with both columns filled, neither is. Categoría's list follows it, and shows once it is chosen
  *(DEC-513)*.
- **After a correction:** When a save changes the date, amount or cuota of a row, the row starts again as if the file had said that all along: it is prepared again, and any earlier choice of what to do with it is dropped, one sent in the same save included (DEC-511). How the row was shared is dropped too; everything else the user entered stays while it still fits, and the user is told what was lost (DEC-512).
  - The first value saved for a cell that failed is always a change, an empty Cuota included. A save that leaves the three as they were
    is not a correction: the user's choice stands, "Crear un movimiento nuevo" included.
  - **What stays:** Descripción, Nota and Estado always stay with the row, also while the chosen option doesn't use them. Categoría, Precio al
    contado, Categoría de intereses, Primera cuota and a workbook row's own Cuenta stay while they fit. A value the page filled in and the
    user didn't change is not the user's: it is filled in again from the corrected row.
    A value fits while one of the row's new options uses it and Rust accepts it; one the chosen option doesn't show comes back with an
    option that does. The other row of a transfer is released as if this one were omitted.
  - **The user sees any difference.** The answer lists the row in `askedAgain`, and the dialog stays open on it, also after "Guardar y ver la
    siguiente", when the row still lacks something, when it does not end as marked in that save (the option or what it points to:
    another transaction to join, another recurring item, another number of cuotas), or when something was lost. Above Qué hacer (`role="status"`) it says:
    - "Con este cambio hay que decidir de nuevo. Revisa qué hacer." for the first two;
    - "Con este cambio se perdió: {lista}." when something was lost, after the other text if both apply. {lista} is Rust's `dropped`, in its
      order and without `choice`, which the first text covers, joined by commas and a last "y": "cómo se compartía", "la categoría", "el precio al contado", "la categoría de intereses",
      "la primera cuota" ("el mes de la cuota" from cuota 2 on, DEC-575), "la cuenta".

    - **Check the cash price:** When a correction changes the amount or the number of cuotas, the user is asked to check a cash price they had typed (DEC-513). It stays if it still fits, `checkCashPrice` is true
      and the dialog stays open even with nothing lost. A price typed in that same save is not asked about. The text "Cambió el monto o
      el número de cuotas. Revisa el precio al contado." goes under "Precio al contado" (`text-sm`, `role="status"`, its `aria-describedby`), while
      an option with that field is chosen; until then it goes above Qué hacer, with the other texts. It is one reminder: the row can be
      imported without checking the price (DEC-514). The next save, with the price changed or not, closes as usual, unless it corrects the
      amount or the cuota again. The page sends the price only when the user edited it
      since the last save, so an old one is never taken as just typed.

    Focus goes to "Precio al contado" when that is all there is to check; otherwise to the option chosen, else the first. "Cancelar" then leaves the row as the dialog shows it, because the correction is
    already saved. So "Crear un movimiento nuevo" on a row that is simply new, with nothing lost or to check, just closes
    *(DEC-513)*.
- **Cuota** reads "3/12"; left empty, the line is a purchase like any other. A formula with no result opens the field of its column.

| Reason | es-CL | en |
|---|---|---|
| date | la fecha no se entiende | the date can't be read |
| no date | falta la fecha | the date is missing |
| amount | el monto no se entiende | the amount can't be read |
| no amount | falta el monto | the amount is missing |
| both columns | tiene cargo y abono a la vez | it has both a charge and a credit |
| formula | la fórmula no trae un resultado guardado | the formula has no saved result |
| cuota | la cuota no se entiende | the installment can't be read |
| other table | Esta fila parece ser de otra tabla. | This row seems to belong to another table. |

## The row menu

"Compartir…", "Cambiar a abono" or "Cambiar a cargo" (turns the row's sign, DEC-548), "Crear regla…" (`pages/reglas.md`), "No sugerir más esta categoría" (only on "Sugerida";
`suggestion_ignore`; the category is removed from the row), "Omitir" or "No omitir". "No omitir" goes back to what Rust first
proposed; when that was to omit (an "Ya importada" line), the row is left unresolved, "Elige qué hacer". A line of $0 has no "No omitir" (DEC-553). After the user picks a
category, the source line reads "Elegida por ti" and "Crear regla…" is the way to keep it for next time.

## Commit

- One press, no confirmation: the page is the confirmation and the import can be undone. The progress block
  takes the table's place; the header, summary and count stay, and every control but navigation is
  `aria-disabled` (R4).
- **`committed`:** the app goes to Importar, the new row's "Deshacer…" has focus and a toast says "Se importaron {n}
  movimientos" with "Deshacer", which opens the undo preview (MASTER §7.2).
- **`needs_review`** (recorded data changed since the review was prepared: a candidate edited or deleted, a transaction recorded
  since that matches a row about to be created, by hand or by another import, unless the user was already shown that match for that row, a
  category or account archived, a cuota or recurring item already paid): nothing was written. The table comes
  back on "Por resolver" with a form-level alert: "Tus datos cambiaron mientras revisabas. {n} filas necesitan
  que elijas de nuevo; no se importó nada."
- **A workbook's label lost its category or its account**, archived since: the review closes and the workbook's page shows which
  one (importar-planilla.md).
- **What changed was only the account, archived:** the alert reads "No se importó nada.", the archived-account notice shows with it
  and no row count, and the filter stays as it was.
- Commit writes the review as last saved, whichever window saved it; every window shows that state after its next read.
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

- More lines, each only when it applies: "{n} recurrentes vuelven a quedar pendientes: {nombres}." · "{n} movimientos también están
  unidos a otra importación ({archivo}); se eliminan igual." (`TriangleAlert`, `warning`; one line per later import) · the workbook's.
- A line whose count is zero is not shown. The settlement warning uses `TriangleAlert` in `warning`.
- **Blocked:** the title stays, the body says "No se puede deshacer todavía:" and lists each reason with a
  link to its transaction (`/transactions?entryId=`): "{descripción}, {fecha}: está conciliado." or
  "{descripción}, {fecha}: {participante} ya te reembolsó su parte." An account that isn't fully shared with the user is one line,
  whatever the number of its transactions: "{cuenta}: no se comparte completa contigo." *(DEC-593)*, linked to the first when the account is
  named; without a name it has no link *(proposed)*. When only its opening balance is left, "Deshacer importación" is refused with the
  dialog's form-level message, "No se puede deshacer todavía: {cuenta} no se comparte completa contigo.", and keeps focus *(proposed)*. Below: "Se deshace todo o nada."
  No screen sets or clears a reconciliation yet (DEC-503 Q7), so the text promises no way out. The footer has only "Cerrar".
- **Deshacer importación** (`destructive`) sends the preview's token. The dialog is locked (R4) until Rust refuses
  or `import_progress` reports "Deshaciendo…", which starts only after the token was accepted, or `import_undo` itself answers first; then it closes and the progress block takes the place of Importar's cards, and from any other page the user
  carries on. Success: the row reads "Deshecha el {fecha}" and a toast says "Importación
  deshecha", with no undo of its own: the file can be imported again.
- Something changed between the preview and the press: Rust refuses, the preview is asked again and the line
  "Algo cambió; revisa de nuevo." shows above it.
- **Loading:** "Cargando…" (`aria-busy`) in the body, with only "Cancelar". While an import runs, the toast and ⌘Z open it the same way
  and the answer arrives when that import ends. **Load error:** `ErrorAlert` with "Reintentar" in the body.

---

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card, and in the review's table; the review's header shows
  at once with the primary `aria-disabled`.
- **Empty, Importar** (nothing unfinished and no imports): in place of those two cards, the `Inbox` block "Importa tu primera cartola. Elige un archivo CSV, Excel o PDF de tu banco, o
  la planilla del hogar." *(DEC-553)* Formatos guardados still shows when there are any. With something unfinished and no imports yet,
  Importaciones is not rendered.
- **Empty, a filter:** "Por resolver": "Todo resuelto. Míralo en «Todas» o importa." (`Check`,
  `muted-foreground`; an override of §7.2's `Inbox`, because nothing is missing); the others: "No hay filas con este filtro."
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
| unfinished counts | {n} por resolver · {total} filas | {n} to resolve · {total} rows |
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
| already in review, sheets | Para leer otra hoja, termina o descarta esta revisión. | To read another sheet, finish or discard this review. |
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
| no result yet | Elige las columnas de fecha, descripción y monto, y el formato de la fecha. | Choose the date, description and amount columns, and the date format. |
| save format | Guardar este formato | Save this format |
| name / scope | Nombre / Alcance | Name / Scope |
| update format | Actualizar «{nombre}» | Update “{name}” |
| save as other | Guardar como otro | Save as another |
| pick column | Elige una columna. | Choose a column. |
| pick date format | Elige un formato. | Choose a format. |
| pick account | Elige una cuenta. | Choose an account. |
| one column's amount | Monto | Amount |
| no titles there | En esa fila no están los títulos. Revisa el número; usa 0 si el archivo no trae títulos. | The titles aren't in that row. Check the number; use 0 if the file has no titles. |
| no dates in the column | No pudimos leer fechas en esta columna. Revisa la columna y el formato. | We couldn't read any dates in this column. Check the column and its format. |
| no amounts in the column | No pudimos leer montos en esta columna. Elige otra o revisa los decimales. | We couldn't read any amounts in this column. Choose another or check the decimals. |
| column used twice | Ya usaste esta columna en otro campo. | You already used this column in another field. |
| format name taken | Ya hay un formato con ese nombre. Si no aparece en la lista, usa otro nombre. | There is already a format with that name. If it isn't in the list, use another name. |
| format gone | Ese formato ya no existe. | That format no longer exists. |
| preview, title line | Títulos | Titles |
| preview, omitted line | Se omitirá | Will be skipped |
| no accounts | Crea una cuenta para importar. | Create an account to import. |
| review title | Revisar importación | Review import |
| commit | Importar {n} en {cuenta} | Import {n} into {account} |
| commit loading / none yet | Importar / Importar en {cuenta} | Import / Import into {account} |
| direction | Cargo / Abono | Charge / Credit |
| cuota field | Cuota | Installment |
| no date | Escribe una fecha. | Enter a date. |
| no amount | Escribe un monto. | Enter an amount. |
| asked again after a correction | Con este cambio hay que decidir de nuevo. Revisa qué hacer. | With this change you need to decide again. Check what to do. |
| check cash price | Cambió el monto o el número de cuotas. Revisa el precio al contado. | The amount or number of installments changed. Check the cash price. |
| lost in a correction | Con este cambio se perdió: {lista}. | With this change you lost: {list}. |
| what was lost | cómo se compartía / la categoría / el precio al contado / la categoría de intereses / la primera cuota, o el mes de la cuota desde la 2 / la cuenta | how it was shared / the category / the cash price / the interest category / the first installment, or the installment's month from the 2nd on / the account |
| signed amount | Escribe el monto sin signo. | Enter the amount without a sign. |
| private account, format | Este formato se usa con una cuenta privada ({cuenta}). Con «Hogar», tu pareja podrá ver su nombre y sus columnas. | This format is used with a private account ({account}). With “Household”, your partner will be able to see its name and columns. |
| format remembers names | Este formato recuerda {n} nombres de tus archivos. Con «Hogar», tu pareja podrá verlos, junto con su nombre y sus columnas. | This format remembers {n} names from your files. With “Household”, your partner will be able to see them, along with its name and columns. |
| names not remembered | Sirven solo para esta importación: el formato es del hogar y la cuenta no se comparte completa. | They are used for this import only: the format is the household's and the account isn't fully shared. |
| no direction | Elige si es cargo o abono. | Choose whether it is a charge or a credit. |
| account placeholder | Elige… | Choose… |
| commit nothing | Terminar sin movimientos | Finish with no transactions |
| missing one | Falta {n} por resolver. | {n} left to resolve. |
| missing other | Faltan {n} por resolver. | {n} left to resolve. |
| more actions | Más acciones | More actions |
| other columns | Usar otras columnas… | Use other columns… |
| change account | Cambiar | Change |
| account in another currency | Elige una cuenta en {moneda}: los montos de esta revisión están en esa moneda. | Choose an account in {currency}: this review's amounts are in that currency. |
| account under review | No se puede cambiar: la cuenta tiene una importación en revisión. | Can't change: the account has an import under review. *(DEC-553)* |
| change account warning | La revisión se prepara de nuevo y se pierde lo que elegiste. | The review is prepared again and your choices are lost. |
| balance agrees | El saldo final coincide: {saldo}. | The closing balance matches: {balance}. |
| balance differs | El saldo final no coincide: el archivo dice {archivo} y en Mr Krabs quedaría {app}. | The closing balance doesn't match: the file says {file} and Mr Krabs would have {app}. |
| sum differs | El archivo no cuadra en {qué}: dice {archivo} y leímos {leído}. Revisa si falta o sobra algún movimiento. | The file doesn't add up in {what}: it says {file} and we read {read}. Check for a missing or extra transaction. |
| {qué}, `billed` | el total facturado | the total billed |
| {qué}, `charges` | los cargos | the charges |
| {qué}, `credits` | los abonos | the credits |
| {qué}, `closing` | el saldo final | the closing balance |
| {qué}, `day_balance` | el saldo del {fecha} | the balance on {date} |
| no sums | No encontramos los totales del archivo, así que no pudimos comprobar los movimientos. | We couldn't find the file's totals, so we couldn't check the transactions. |
| workbook months | {meses} ya vinieron de la planilla. Si los importas en otra cuenta, sus movimientos se contarán dos veces. | {months} already came from the workbook. If you import them into another account, their transactions will be counted twice. |
| workbook month | {mes} ya vino de la planilla. Si la importas en otra cuenta, sus movimientos se contarán dos veces. | {month} already came from the workbook. If you import it into another account, its transactions will be counted twice. |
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
| taken by another review | Ya lo usa otra revisión abierta. | Already used by another open review. |
| taken by an earlier import | Ya lo usa una importación anterior. | Already used by an earlier import. |
| can't convert | No se puede convertir en transferencia: {motivo} | It can't be turned into a transfer: {reason} |
| can't convert, reasons | es un gasto compartido. / es una devolución. / es una compra en cuotas. / está conciliado. / paga un recurrente. / está en una cuenta que no se comparte completa contigo. *(proposed, a workbook's)* | it is a shared expense. / it is a refund. / it is a purchase in installments. / it is reconciled. / it pays a recurring item. / it is in an account that isn't fully shared with you. |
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
| purchase by hand | Parece la primera cuota de «{descripción}» ({monto}, {fecha}), que ya registraste como un solo gasto. Si creas la compra, se contará dos veces. | This looks like the first installment of "{description}" ({amount}, {date}), which you already recorded as a single expense. If you create the purchase, it will count twice. |
| later cuota by hand | Parece la cuota {n} de «{descripción}» ({monto}, {fecha}), que ya registraste como un solo gasto. Si creas las cuotas que faltan, se contarán dos veces. | This looks like installment {n} of "{description}" ({amount}, {date}), which you already recorded as a single expense. If you create the remaining installments, they will count twice. |
| do rest | Crear las {n} cuotas que faltan | Create the {n} remaining installments |
| rest hint | En Mr Krabs se cuentan desde la 1: «1 de {n}». | In Mr Krabs they count from 1: “1 of {n}”. |
| writes nothing | No se escribe nada. | Nothing is written. |
| do card payment | Es el pago de la tarjeta | It is the card payment |
| purchase or payment | ¿Compra o pago? | Purchase or payment? |
| purchase or payment hint | Puede ser el pago de la tarjeta: el archivo lo trae como un cargo. | This may be the card payment: the file has it as a charge. |
| do card purchase | Es una compra | It is a purchase |
| turn a row | Cambiar a abono / Cambiar a cargo | Change to credit / Change to charge |
| closing line | No parece un movimiento. | It doesn't look like a transaction. |
| paying account | Cuenta que pagó | Paying account |
| do recurring | Registrar y marcar como pagado: {recurrente}, {fecha} | Record and mark as paid: {recurring}, {date} |
| cash price | Precio al contado | Cash price |
| interest category | Categoría de intereses | Interest category |
| stop sharing | Dejar de compartir | Stop sharing |
| usual split | Usar siempre para {cuenta} | Always use for {account} |
| arrived shared | Las compras de {cuenta} llegan compartidas. Revisa las que no lo son. | Purchases on {account} arrive shared. Check the ones that aren't. |
| fixed disabled | Para varias filas usa partes iguales o porcentaje. | For several rows use equal parts or a percentage. |
| split each | Cada movimiento se reparte por separado. | Each transaction is split on its own. |
| shared toast | Compartidos {n}. {m} quedaron igual: solo se comparten gastos nuevos de una cuenta personal. | {n} shared. {m} left as they were: only new expenses from a personal account can be shared. |
| shared with nobody | Agrega a alguien para compartir o cancela. | Add someone to share with, or cancel. |
| can't share | Solo se comparten gastos nuevos de una cuenta personal. | Only new expenses from a personal account can be shared. |
| bad row | Fila {n} del archivo: {motivo} | Row {n} of the file: {reason} |
| create rule | Crear regla… | Create rule… |
| ignore suggestion | No sugerir más esta categoría | Don't suggest this category again |
| data changed one | Tus datos cambiaron mientras revisabas. {n} fila necesita que elijas de nuevo; no se importó nada. | Your data changed while you were reviewing. {n} row needs a new choice; nothing was imported. |
| data changed other | Tus datos cambiaron mientras revisabas. {n} filas necesitan que elijas de nuevo; no se importó nada. | Your data changed while you were reviewing. {n} rows need a new choice; nothing was imported. |
| account changed only | No se importó nada. | Nothing was imported. |
| commit failed | No se importó nada. Tus elecciones siguen aquí; inténtalo de nuevo. | Nothing was imported. Your choices are still here; try again. |
| discard | Descartar… | Discard… |
| discard confirm | Descartar | Discard |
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
| blocked help | Se deshace todo o nada. | It is undone whole or not at all. |
| undo changed | Algo cambió; revisa de nuevo. | Something changed; check again. |
| close | Cerrar | Close |
| empty | Importa tu primera cartola. Elige un archivo CSV, Excel o PDF de tu banco, o la planilla del hogar. | Import your first statement. Choose a CSV, Excel or PDF file from your bank, or the household workbook. |
| all resolved, blocked | Todo resuelto. | All resolved. |
| all resolved | Todo resuelto. Míralo en «Todas» o importa. | All resolved. See it in “All”, or import. |
| filter empty | No hay filas con este filtro. | No rows match this filter. |
| review gone | Esa revisión ya no existe. | That review no longer exists. |
| omitted before | Omitida antes | Skipped before |
| read again title | Volver a leer el archivo | Read the file again |
| step missing | Falta un paso para importar {archivo}. | One step is missing to import {file}. |
| read again | Elige el archivo de nuevo. La revisión se prepara otra vez y se pierde lo que elegiste. | Choose the file again. The review is prepared again and your choices are lost. |
| not same file | No es el mismo archivo. | It isn't the same file. |
| other running | Hay otra importación en curso. Esta revisión sigue cuando termine. | Another import is running. This review continues when it ends. |
| finished empty | Importación terminada sin movimientos. | Import finished with no transactions. |
| undo nothing | No creó ni cambió movimientos. | It created and changed no transactions. |
| before opening | {n} movimientos son anteriores al saldo inicial de {cuenta} ({fecha}). Si ese saldo ya los incluía, omítelos. | {n} transactions are from before the opening balance of {account} ({date}). If that balance already included them, skip them. |
| see | Ver | See |
| account archived | La cuenta {cuenta} está archivada. Reactívala o elige otra con «Cambiar». | The account {account} is archived. Reactivate it or choose another with “Change”. |
| archived, transfers | Hay transferencias a {cuenta}, que está archivada. Reactívala o elige otra cuenta en esas filas. | There are transfers to {account}, which is archived. Reactivate it or choose another account on those rows. |
| archived, workbook | La cuenta {cuenta} está archivada. Reactívala o elige otra en «Ver planilla». | The account {account} is archived. Reactivate it or choose another in “See workbook”. |
| both signs | {n} cargos y {m} abonos | {n} charges and {m} credits |
| set category title | Poner categoría a {n} filas | Set the category of {n} rows |
| rows omitted | Omitidas {n} filas. | {n} rows skipped. |
| rows omitted partly | Omitidas {n} filas. {m} quedaron igual. | {n} rows skipped. {m} left as they were. |
| category set | Categoría puesta en {n} filas. | Category set on {n} rows. |
| category set partly | Categoría puesta en {n} filas. {m} quedaron igual. | Category set on {n} rows. {m} left as they were. |
| category set none | Ninguna fila puede llevar esa categoría. | No row can take that category. |
| category missing | Falta la categoría | Category missing |
| first cuota missing | Falta la primera cuota | First installment missing |
| later cuota's month missing | Falta el mes de la cuota {n} | Month of installment {n} missing |
| first cuota | Primera cuota | First installment |
| later cuota's month | Mes de la cuota {n} | Month of installment {n} |
| pick option | Elige qué hacer. | Choose what to do. |
| pick candidate | Elige con cuál unir. | Choose which one to merge with. |
| pick category | Elige una categoría. | Choose a category. |
| pick first month | Elige el mes de la primera cuota. | Choose the month of the first installment. |
| pick a later cuota's month | Elige el mes de la cuota {n}. | Choose the month of installment {n}. |
| payer by row | Según la cuenta de cada fila | By each row's account |
| shared all | Compartidos {n}. | {n} shared. |
| shared none | No se compartió ninguna: solo se comparten gastos nuevos de una cuenta personal. | None was shared: only new expenses from a personal account can be. |
| undo, not fully shared | {cuenta}: no se comparte completa contigo. | {account}: it isn't fully shared with you. |
| undo, not fully shared, no name *(proposed)* | Una cuenta no se comparte completa contigo. | An account isn't fully shared with you. |
| undo refused, not fully shared *(proposed)* | No se puede deshacer todavía: {cuenta} no se comparte completa contigo. | It can't be undone yet: {account} isn't fully shared with you. |
| the same, no name *(proposed)* | No se puede deshacer todavía: una cuenta no se comparte completa contigo. | It can't be undone yet: an account isn't fully shared with you. |
| undo recurring | {n} recurrentes vuelven a quedar pendientes: {nombres}. | {n} recurring items go back to unpaid: {names}. |
| undo other import | {n} movimientos también están unidos a otra importación ({archivo}); se eliminan igual. | {n} transactions are also merged into another import ({file}); they are deleted anyway. |
| change account title | Cambiar cuenta | Change account |
| rename title | Cambiar formato | Change format |
| delete format action / title | Eliminar… / ¿Eliminar «{nombre}»? | Delete… / Delete “{name}”? |
| delete / undo action | Eliminar / Deshacer | Delete / Undo |
| share title | Compartir {n} filas | Share {n} rows |
| share one title | Compartir fila | Share row |
| description | Descripción | Description |
| purchase total | {n} cuotas | {n} installments |
| names | Más acciones para {nombre} / Deshacer la importación de {archivo} / Continuar con {archivo} | More actions for {name} / Undo the import of {file} / Continue with {file} |
| names, rule link | Regla de {descripción} | Rule of {description} |
| names, categories | Categoría para {nombre} / Crear categoría para {nombre} | Category for {name} / Create category for {name} |
| score name | Coincidencia: {puntaje} de 100 | Match: {score} out of 100 |

### Copy: singular forms (n = 1)

| Key | es-CL | en |
|---|---|---|
| unfinished counts | {n} por resolver · {total} fila | {n} to resolve · {total} row |
| progress count | {hechas} de {total} fila | {done} of {total} row |
| result counts, each part | {n} nuevo / {n} unido / {n} omitido | {n} new / {n} merged / {n} skipped |
| imported toast | Se importó {n} movimiento | {n} transaction imported |
| suggested count | {n} categoría sugerida | {n} suggested category |
| unknown rows | {n} fila | {n} row |
| selected | {n} seleccionada | {n} selected |
| similar | {n} parecido | {n} similar |
| do rest | Crear la cuota que falta | Create the remaining installment |
| purchase total | {n} cuota | {n} installment |
| shared all | Compartido {n}. | {n} shared. |
| second part of a toast | {m} quedó igual | {m} left as it was |
| before opening | {n} movimiento es anterior al saldo inicial de {cuenta} ({fecha}). Si ese saldo ya lo incluía, omítelo. | {n} transaction is from before the opening balance of {account} ({date}). If that balance already included it, skip it. |
| both signs, each part | {n} cargo / {m} abono | {n} charge / {m} credit |
| set category title | Poner categoría a {n} fila | Set the category of {n} row |
| rows omitted | Omitida {n} fila. | {n} row skipped. |
| category set | Categoría puesta en {n} fila. | Category set on {n} row. |
| undo created | Se elimina {n} movimiento creado por la importación. | {n} transaction created by the import is deleted. |
| undo edited | {n} de ellos lo editaste después; también se elimina. | You edited {n} of them later; it is deleted too. |
| format remembers names | Este formato recuerda {n} nombre de tus archivos. Con «Hogar», tu pareja podrá verlo, junto con su nombre y sus columnas. | This format remembers {n} name from your files. With “Household”, your partner will be able to see it, along with its name and columns. |
| undo merged | {n} movimiento que ya tenías se queda y vuelve a como estaba, salvo lo que cambiaste después. | {n} transaction you already had stays and goes back to how it was, except what you changed later. |
| undo recurring | {n} recurrente vuelve a quedar pendiente: {nombres}. | {n} recurring item goes back to unpaid: {names}. |
| undo other import | {n} movimiento también está unido a otra importación ({archivo}); se elimina igual. | {n} transaction is also merged into another import ({file}); it is deleted anyway. |

## Keyboard

The first time with a format: "Elegir archivo" (Enter) → the system's file dialog → Asociar columnas with focus on its title →
Tab through "Cancelar" and "Preparar revisión", the fields, the preview and the save block → Enter in any text field prepares
the review. From then on: "Elegir archivo" → the review with
focus on its title → Tab to the unknown categories, the filters, the table → Enter on a row, choose with the
arrows, "Guardar y ver la siguiente" until none is left → focus is on the primary → Enter.

- The table is one tab stop and uses budget.md's shared treegrid keys with every row at `aria-level="1"` and
  nothing to expand. Cells that take focus: the checkbox, "Regla" when it is a link, and the row menu.
- Departures: **Enter on a row opens its dialog**; **Space on a row toggles its checkbox**; ⌘A inside the table
  selects every row of the filter. A key toward rows not loaded yet (⌘↓,
  Page Down, ↓ at the end of a page) asks for them, keeps focus where it is with `aria-busy`, and moves when they arrive; the last
  key pressed wins. These keys and the 52px row are additions U2 makes to the shared kit. There is no delete key: "Omitir" is in the menu and the dialog.
- ⌘Enter does nothing (R10), so Commit is only ever its own button. Esc on the review does nothing.
- ⌘F does nothing: there is no search on this screen.

## Focus (MASTER §7.3)

**Importar and Asociar columnas**
- Cancelling the file dialog: focus stays on "Elegir archivo" (R11 b).
- While the progress block shows, focus goes to its "Cancelar" only if the control that started it is gone;
  otherwise it stays (R4). When the block ends and "Cancelar" had focus: the page title (R11 d).
- A refused file: focus goes to "Elegir archivo" on Importar and in "Volver a leer el archivo", and to "Preparar revisión" on
  Asociar columnas; the message is announced (`role="alert"`).
- "Volver a leer el archivo" opens on Año, or on "Elegir archivo" for columns. Cancelled: the actions menu button (R11 b).
- "Cambiar nombre o alcance…": cancelled or saved, that format's menu button (R11 b, R6).
- Arriving at Asociar columnas or the review: their title (R13). "Preparar revisión" with something missing: the
  first such field. Rust's `VALIDATION`: the first field it names.
- "Cancelar" on Asociar columnas: Importar's title, or the review's when it was opened from one (R13).
- Descartar, Eliminar formato: cancelled, the row's menu button (R11 b); done, the next row's first control, else
  the previous, else "Elegir archivo" (R6, R11 a, c). Discarded from the review: Importar's title (R13).

**The review**
- **Row dialog:** opens with focus on the chosen option of Qué hacer, or the first when none is; on a bad row, on
  the field to fix. Cancelled: the row (R11 b).
- **Guardar:** focus rests on the row until the table shows the result, then stays on it by id. If the filter no
  longer holds it ("Por resolver"), the next row, else the previous (R6). When the filter is left empty: the primary
  "Importar…" if it is enabled (R11 c), else the filters' checked item.
- **Guardar y ver la siguiente:** the dialog stays open, its title takes focus with the next row's name; when none
  is left it closes as Guardar does.
- **Unknown categories:** choosing one removes its row; focus goes to the next name's select, else the previous,
  else the filters' checked item, or "Quitar selección" while the bar is there (R11 a). A created category is applied to that
  name at once and focus follows the same rule. A cancelled "Crear categoría…": its button.
- **Filters:** focus stays on the group. The selection bar replacing the filters: focus stays on the
  checkbox. After a bar action: the row that had focus, else the first row of the table, else the primary.
  "Quitar selección": the filters' checked item. "Poner categoría…" and "Compartir…" cancelled: the button (R11 b).
- **Row menu, "Omitir", "No omitir", "No sugerir más esta categoría":** as Guardar (above).
- **Sharing:** cancelled, its opener; if the menu opened it, the row. Saved: the same row (R6).
- **Commit:** the primary keeps focus, `aria-disabled` + `aria-busy` (R4). `committed`: the new row's "Deshacer…"
  in Importar, once the list shows it (R6; overrides R13, because the row is the result). `needs_review`: the first row that went back;
  when only an account was archived, that notice's way out.
  Any other error: the primary.
- "Regla" and the links of a blocked undo navigate: R13, or `transactions.md`'s override for `entryId`.
- "Cambiar" (account): cancelled, its button; done, the review's title.

**Undo preview**
- Opens with focus on the dialog's title, so the counts are read; "Cancelar" is the first tab stop. Cancelled: its
  opener, or from the toast or ⌘Z where focus was (R11 b). From another page, done: focus stays where it was, or that
  page's title if it is gone (R11 d). Accepted on Importar: the page title while the block shows (R11 d). Done there: the row, which no longer has a button, so the next
  row's "Deshacer…", else the previous, else "Elegir archivo" (R11 a, c).

## Scrolling

- **Importar:** window scroll (R1). Importaciones over 50 rows virtualizes with the window and keeps the focused row
  rendered (R3).
- **Asociar columnas:** window scroll; the preview has `max-h-[calc(100vh-14rem)]`, scrolls on both axes and is a
  tab stop when it overflows. At 1024×700 the fields are taller than the window and scroll with it; the preview
  sticks to the top of the window in its own row of the grid, and the save block sits under the fields' row across the full width,
  so the preview never covers it.
- **The review:** a bounded page (R1; MASTER §5's list gains it, DEC-505 Q14). Header, summary, notices, unknown
  categories and filters stay; the table takes the rest and virtualizes (R3). It never gets less than five rows
  plus its header (296px): when the notices and an open panel would leave less, the panel's own height shrinks to 72px first, and then `main` scrolls. At
  1024×700 with one notice and no panel, at least seven rows show. No column scrolls sideways at that width.
- A filter change starts at the top. A saved row, a refetch or a resolved category keeps the scroll position; a row
  that takes focus is scrolled into view on the block axis only.
- Dialogs are bounded to the window (`max-h-[calc(100vh-4rem)]`) and scroll between header and footer; more than
  five candidates scroll inside their list.

## Late results

- **File chosen, user left:** the answer never navigates; the toast's "Abrir" does (above). R7.
- **Column fields changed quickly:** `import_preview` is asked 300 ms after the last change, with what is chosen so far; only the answer for the
  current fields shows (R9). The previous preview stays, `aria-busy`, until then, as the installment preview does (override of R9, for the same reason).
- **Filter changed twice:** only the last filter's rows show (R9); the table swaps to "Cargando…" (R9).
- **A page of rows still loading while scrolling:** the rows not yet there keep their height with "Cargando…" in
  Descripción; focus can't land on them. When focus must go to one ("Ver", a press on the disabled primary, `needs_review`), the table asks
  for the pages up to it, `aria-busy`, focus stays where it was, and moves when the row arrives; a key pressed meanwhile cancels the move.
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
  errors; the review in each filter, with the unknown panel, each notice (closing balance, workbook month, rows before the opening
  balance, archived account, data changed), a selection and a bad row; another import running; "Volver a leer el archivo"; "Poner
  categoría a {n} filas"; the row dialog
  for each kind of choice; sharing for one and several rows; the undo preview, allowed and blocked.
- **Names:** repeated controls carry their row: "Más acciones para {nombre}", "Deshacer la importación de {archivo}", "Continuar con
  {archivo}", "Categoría para {nombre}", "Crear categoría para {nombre}", "Regla de {descripción}". A score is read "Coincidencia: {puntaje} de 100".
- Every state has words: the choice, the source and the reason are text, never color or an icon alone (MASTER §1).
- U1 and U2 record real-browser numbers at 1024×700 with more than 50 rows (DEC-500).
