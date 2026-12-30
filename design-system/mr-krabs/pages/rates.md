# Page: Tasas de cambio (rates: list, manual entry, CSV import)

> **Status:** approved (M4/DEC-115; DEC-104 Q11). Builder: U3
> `feat/ui-fx-networth` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for exchange rates (FR-CU-02, FR-CU-04; DEC-104
Q10, DEC-100 Q3, ADR-0014). Data (C0 contract; field names are C0's): `fx_rate_list {base?,
quote?, from?, to?}`, `fx_rate_upsert {base, quote, date, rate}` (rate as es-CL text),
`fx_rate_delete`, `fx_rate_import_csv {path, base, quote, overwrite}` → `{added, replaced,
unchanged}`, the shell's file dialog (`dialog_open_file`), `settings_get` (base currency). Kit:
`notAvailableToast`, `usePeriodNames`.

A rate means **1 {moneda} = {valor} {base}** (DEC-104 Q10: "1 base = rate quote", with the
foreign currency as the rate's base and the household's base currency as its quote), so the page
always reads the way a bank or the SII publishes it: "1 USD = 950,12", with no "$" *(approved, Design/DEC-1011)*. Rates are parsed and
shown by Rust (`rust_decimal`, ADR-0003); TS never parses or formats a rate.

## Layout

```
Tasas de cambio            [USD | EUR | UF]      [Importar CSV]  [+ Nueva tasa]
┌───────────────┬─────────────────────────┬────────────┬─────┐
│ Fecha         │                   Valor │ Origen     │     │
├───────────────┼─────────────────────────┼────────────┼─────┤
│ 12 nov 2026   │     1 USD = 950,12      │ Manual     │ ⋯   │
│ 11 nov 2026   │     1 USD = 948,30      │ Importada  │ ⋯   │
└───────────────┴─────────────────────────┴────────────┴─────┘
```

- **Header row** (MASTER §5.4): the currency `ToggleGroup` (the built-in currencies other than
  the household's base, in the order CLP, USD, EUR, CLF, each labelled by its code except CLF,
  labelled "UF"; with the usual CLP base that is USD | EUR | UF; built-ins only, DEC-104 Q10), outline "Importar CSV"
  (`Upload`), and the page's one primary button "Nueva tasa" (`Plus`). The chosen currency is in
  the URL as `?currency=USD` (budget.md's "Agregar tasas" link preselects it); with none, or one
  that is not offered, the first item. Choosing another currency replaces the history entry: it is
  a view setting, not a place. *(approved, M4/DEC-115; MASTER §7.3 R12 covers clearing
  filters, not this)*
- The page needs the base currency (`settings_get`) to build its read and its labels: until it
  answers the page shows "Cargando…"; if it fails, `ErrorAlert` + "Reintentar" (which retries it)
  replaces the table, and "Nueva tasa" and "Importar CSV" are disabled.
- **Table:** `fx_rate_list {base: moneda, quote: base}`, newest first (Rust's order). Columns:
  **Fecha** (`usePeriodNames` day + year, `tabular-nums`), **Valor** ("1 {moneda} = {valor}",
  right-aligned `tabular-nums`, `FxRateDto.rate`: Rust's es-CL text, shown as received), **Origen** (Manual / Importada, from
  `source`; `fetched` does not occur in M4), and a row-actions cell with a ghost icon
  `MoreHorizontal` "Más acciones para la tasa del {fecha}": "Editar…", separator, "Eliminar" in
  `destructive` text (MASTER §5).
- Rows 36px, `text-[13px]`; the table virtualizes with the window above 50 rows (as
  Transacciones, MASTER §7.3 R3): a year of daily USD rates is ~250 rows.
- Only the pair {moneda} → {base} is listed and written here. Rust may also use an inverse pair
  when converting (DEC-100 Q3), but this page never creates one.

## Nueva tasa / Editar

A `Dialog` "Nueva tasa {moneda}" / "Editar tasa del {fecha}" (MASTER §7.1):
- **Fecha** (date, default today; read-only text in edit, since a rate is keyed by its date).
- **Valor** — text, `inputMode="decimal"`, right-aligned `tabular-nums`, with the prefix
  "1 {moneda} =" and the suffix "{base}" in `muted-foreground`; sent as typed (es-CL decimals,
  "950,12"). Hint "Si ya hay una tasa para esa fecha, se reemplaza." (create only). In edit,
  Valor starts with `FxRateDto.rate` (C0: the es-CL text `fx_rate_upsert` takes back), so saving
  unchanged keeps the rate exactly.
- Footer "Cancelar" / "Guardar" → `fx_rate_upsert`. `VALIDATION` (rate ≤ 0 or unparsable,
  unknown currency, bad date) under the field Rust names; others the form-level message.
- Success: the dialog closes, the list refetches; no toast (the row is the feedback).

## Eliminar

"Eliminar" opens a small `Dialog` "¿Eliminar la tasa del {fecha}?", body "Los informes usarán la
tasa anterior más cercana, o ninguna, en las fechas hasta la siguiente tasa." Footer "Cancelar" (outline, default focus) and
"Eliminar" (`destructive`) → `fx_rate_delete`. No undo: C0 has no command that restores a deleted rate
(`tx_restore` exists for entries only, and re-creating it would record it as Manual), so it is
confirmed instead. On success the dialog
closes, the list refetches and a Sonner default toast says "Tasa del {fecha} eliminada".
`NOT_FOUND` (deleted meanwhile on the other device) is treated as success; other errors are the
dialog's form-level message.

## Importar CSV

"Importar CSV" opens a `Dialog` "Importar tasas {moneda} → {base}":

```
Importar tasas USD → CLP
Un archivo de texto con una línea por fecha: fecha;valor
  05-11-2026;950,12      o      2026-11-05;950,12
Hasta 10.000 líneas y 1 MB. Si una línea tiene un error, no se importa nada.
[ ] Reemplazar las tasas que ya existen
                                   [Cancelar] [Elegir archivo…]
```

- Body text as above (`text-sm`; the two examples in `font-mono`, MASTER §3: raw import text).
  The format, caps and all-or-nothing rule are DEC-104 Q10 and the design's security section.
- **Reemplazar las tasas que ya existen** — a checkbox, default off (`overwrite: false`: existing
  rates are kept unless checked).
- **Elegir archivo…** (the dialog's primary) opens the shell's file dialog; the path goes
  straight to `fx_rate_import_csv` (the UI never reads the file). A cancelled file dialog does
  nothing and leaves this dialog open.
- **Running:** the button reads "Importando…", `aria-disabled` + `aria-busy`; the dialog cannot
  close (MASTER §7.3 R4).
- **Success:** the dialog closes, the list refetches, and a Sonner default toast (no undo in M4)
  says "Tasas importadas: {added} nuevas, {replaced} reemplazadas, {unchanged} sin cambios."
  (each count from Rust; a zero part is still shown, so the three always add up to the file).
- **Rejected file** (`VALIDATION`, nothing imported): the dialog stays open with a form-level
  `role="alert"` block (MASTER §7.1): "Línea {n}: {motivo}. No se importó nada." — `{n}` and the
  reason key come from C0's error; reasons: invalid date, invalid value, value ≤ 0, a date
  repeated in the file, wrong number of columns. Whether a header line ("fecha;valor") is skipped
  and whether a repeated date is an error are the `fecha;valor` parser's rules (X0), and whether a
  kept rate that differs from the file counts as `unchanged` is F1's: the copy here assumes
  "header skipped, repeated date rejected, differing kept rate = unchanged". *(approved, M4/DEC-115; cross-slice requirement on X0/F1)* File-level reasons have no line: "El archivo
  supera 1 MB.", "El archivo tiene más de 10.000 líneas.", "El archivo no es texto." *(approved,
  DEC-127)* A fourth, for a file that is missing or cannot be opened (`fields {file:
  "unreadable"}`, F1): "No se pudo leer el archivo. Elige otro." The user can pick another file
  at once.
- `NOT_IMPLEMENTED`: the dialog's not-available message.

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` on the table region; "Nueva tasa" and "Importar CSV" are
  disabled *(approved, Design/DEC-1065)*.
- **Empty** (no rates for the chosen currency): `Inbox` block "Aún no hay tasas de {moneda}.
  Agrega una con «Nueva tasa» o importa un archivo." (points at the primary).
- **Not yet available:** the Hourglass block replaces the table; "Nueva tasa" and "Importar CSV"
  are disabled.
- **Load error:** `ErrorAlert` + outline "Reintentar"; the two buttons are disabled, as while it loads
  *(approved, Design/DEC-1065)*.
- **Base currency unknown:** as above (Layout).

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav | Tasas de cambio | Exchange rates |
| UF label | UF | UF |
| import | Importar CSV | Import CSV |
| new | Nueva tasa | New rate |
| cols | Fecha / Valor / Origen | Date / Rate / Source |
| value | 1 {moneda} = {valor} | 1 {currency} = {rate} |
| source manual / import | Manual / Importada | Manual / Imported |
| more actions | Más acciones para la tasa del {fecha} | More actions for the rate of {date} |
| edit / delete | Editar… / Eliminar | Edit… / Delete |
| new title / edit title | Nueva tasa {moneda} / Editar tasa del {fecha} | New {currency} rate / Edit rate of {date} |
| what Valor compares, read with the field *(approved, Design/DEC-1060)* | {base} por 1 {moneda} | {base} per 1 {currency} |
| replace hint | Si ya hay una tasa para esa fecha, se reemplaza. | A rate for that date is replaced. |
| delete title / body | ¿Eliminar la tasa del {fecha}? / Los informes usarán la tasa anterior más cercana, o ninguna, en las fechas hasta la siguiente tasa. | Delete the rate of {date}? / Reports will use the closest earlier rate, or none, on the dates up to the next rate. |
| deleted | Tasa del {fecha} eliminada | Rate of {date} deleted |
| import title | Importar tasas {moneda} → {base} | Import {currency} → {base} rates |
| import body | Un archivo de texto con una línea por fecha: fecha;valor | A text file with one line per date: date;rate |
| import limits | Hasta 10.000 líneas y 1 MB. Si una línea tiene un error, no se importa nada. | Up to 10,000 lines and 1 MB. If any line has an error, nothing is imported. |
| overwrite | Reemplazar las tasas que ya existen | Replace existing rates |
| choose file | Elegir archivo… | Choose file… |
| importing | Importando… | Importing… |
| imported | Tasas importadas: {added} nuevas, {replaced} reemplazadas, {unchanged} sin cambios. | Rates imported: {added} new, {replaced} replaced, {unchanged} unchanged. |
| line error | Línea {n}: {motivo}. No se importó nada. | Line {n}: {reason}. Nothing was imported. |
| reasons | la fecha no es válida / el valor no es válido / el valor debe ser mayor que 0 / la fecha se repite en el archivo / se esperaban dos columnas separadas por «;» | the date is not valid / the rate is not valid / the rate must be greater than 0 / the date appears twice in the file / two columns separated by “;” were expected |
| file errors | El archivo supera 1 MB. / El archivo tiene más de 10.000 líneas. / El archivo no es texto. | The file is larger than 1 MB. / The file has more than 10,000 lines. / The file is not text. |
| file unreadable *(approved, DEC-127)* | No se pudo leer el archivo. Elige otro. | The file could not be read. Choose another one. |
| empty | Aún no hay tasas de {moneda}. Agrega una con «Nueva tasa» o importa un archivo. | No {currency} rates yet. Add one with “New rate” or import a file. |

## Keyboard

- No page shortcuts; the table is a plain `<table>` whose only controls are the row menus. The
  currency `ToggleGroup` is one tab stop (← → move, MASTER §5.3's group). Esc closes dialogs and
  menus.

## Focus (MASTER §7.3)

Dialog targets (MASTER §7.3 R6, M4/DEC-112: after a success focus moves once the refetched list
shows the result, unless the user moved focus meanwhile, R10; a cancel returns to the opener):
- **Nueva tasa saved:** the saved rate's row menu button, found by its date in the refetched
  list. **Cancelled:** "Nueva tasa" (R11 b).
- **Editar saved:** that row's menu button, found by date. **Cancelled:** the same button (R11 b).
- **Eliminar confirmed:** the next row's menu button, else the previous, else "Nueva tasa" if it
  is enabled, else the page title (R11 c, d). **Cancelled**, or any dialog opened from a row's
  menu closed without a write: that row's menu button (R11 b, plain table).
- **Import success:** the dialog closes and focus returns to "Importar CSV" (R11 b). **Import
  rejected:** focus moves to "Elegir archivo…" (the error block is `role="alert"`, so it is read).
- **Currency switched:** focus stays on the toggle; the table swaps under it.

## Scrolling

- Window scroll (R1: not a grid page); the table virtualizes with the window (R3), and a row whose
  menu has focus stays rendered.
- The column header row is sticky, as in Transacciones *(approved, Design/DEC-1004)*.

## Late results

- **A list answer for a currency no longer chosen** is dropped (R9); while the new one loads the
  table shows "Cargando…" (the toggle is outside the region, R9).
- **Delete or edit of a row that is already gone** (deleted or replaced on the other device): a
  delete's `NOT_FOUND` counts as success; an edit re-creates the rate for that date (upsert). If
  the row is no longer in the refetched list, focus follows Eliminar's targets (R6).
- **Import in flight:** the dialog cannot close (R4); a second "Elegir archivo…" does nothing
  (R5). The import runs in one SQL transaction (all or nothing), so a late answer is always the
  whole truth: the list refetches only on success.
- **Rates change elsewhere** (sync, another window): report pages refetch on their own; this page
  refetches its list without moving focus (R10).
- **The focused row is removed by a refetch the user did not cause** (deleted or replaced on the
  other device, then a sync or another window's write refetches the list) *(approved, DEC-127;
  R7 note, F72)*: R10's "without moving focus" cannot hold, because the focused menu button is
  gone, and R7/R11 forbid leaving focus on the body. Focus follows Eliminar's order (R6): the next
  row's menu button, else the previous, else "Nueva tasa" if it is enabled, else the page title
  (R11 c, d). It moves only when focus was on the removed row; any other refetch moves nothing.

## M3

- **Lens (M3):** lens-independent — rates belong to the household, not to a view.
  *(approved, M3/DEC-219)*
