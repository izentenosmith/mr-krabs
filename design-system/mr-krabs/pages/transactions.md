# Page: Transacciones — drill-down filter line (proposed); category picker (DEC-55)

> **Status of the filter line: proposed by U3 (X-22), pending owner approval. Not built.** (The
> category picker section at the end is approved, DEC-55.) Until the filter line is approved,
> a drill-down narrows the list with nothing on screen saying so (budget.md "Drill-down").

Overrides and extends [MASTER.md](../MASTER.md) for the transactions page. Everything not
stated here follows MASTER and the M1 transactions page as built.

## Why

A report cell's drill-down (budget.md "Drill-down", calendar.md, dashboard.md) opens
Transacciones with `categoryId` and one period (`day`, `month` or `year`). Today the list is
silently filtered: a user who arrives from "Comida, noviembre 2026" sees fewer rows and has no
way to tell why, or to widen the list again, except by leaving the page.

## The filter line

- **Where:** directly under the page header row (MASTER §5.4), above the table, only while
  the URL carries `categoryId` or a period. One line, 32px, `text-sm`.
- **Content:** Lucide `Filter` (14px, `muted-foreground`, `aria-hidden`) + text in
  `text-muted-foreground`: "Filtrado por {categoría} · {período}". Either part alone when the
  link carries only one of them: "Filtrado por Comida" or "Filtrado por noviembre 2026".
  - `{categoría}`: the category's name from `category_tree` (with descendants, as `tx_list`
    filters). An unknown id reads "una categoría que ya no existe".
  - `{período}`: a month "noviembre 2026", a day "12 de noviembre de 2026", a year "2026".
    Names come from the i18n catalogue (MASTER §5.4), never hand formatting.
- **Action:** a ghost small button "Quitar filtro" (MASTER §5: ghost for secondary actions;
  not the page primary) right after the text. It removes `categoryId` and the period from the
  URL and keeps `accountId`, so the account filter the user chose survives. Focus moves to the
  page title (`h2`, `tabIndex=-1`) so it isn't lost when the line disappears.
- **Account filter:** the account select keeps working with the line shown; choosing an
  account narrows within the drill-down (the line stays).
- **Not a warning:** information, like budget.md's excluded-currency line: never `warning` or
  `destructive`.
- **Screen readers:** the line is plain text above the table (no live region): it is read in
  order when the page opens. "Quitar filtro" has no extra name.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| filtered by both | Filtrado por {categoría} · {período} | Filtered by {category} · {period} |
| filtered by one | Filtrado por {categoría o período} | Filtered by {category or period} |
| unknown category | una categoría que ya no existe | a category that no longer exists |
| clear | Quitar filtro | Clear filter |

## Category picker (DEC-55, approved)

- In the transaction dialog's "Categoría" select, each live root group with live children is
  an `<optgroup>` whose **first option is the group itself**, named after it, then its
  descendants; any category takes transactions (FR-BU-01), so a group is pickable and a
  transaction stored on one opens with it selected.
