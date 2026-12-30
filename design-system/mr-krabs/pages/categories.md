# Page: Categorías

Overrides and extends [MASTER.md](../MASTER.md) for category management (FR-BU-01, FR-BU-07;
DEC-30 Q10). Data: `category_tree` → `CategoryNodeDto[]`, `category_create`, `category_update`,
`category_move`, `category_archive`, `category_delete` (C0 contract). Grid rules not stated
here are budget.md's **Report grid (shared)**; the departures are listed under Keyboard.

## Layout

```
Categorías                    [Gastos | Ingresos]   [Reglas]   [+ Nueva categoría]
┌──────────────────────────────────────────────────────────────────────────┐
│ ▾ Comida                                              [+] [✎] [⋯]        │
│     Supermercado                                                         │
│     Delivery                                                             │
│ ▸ Transporte                                                             │
│   Ocio  [Archive icon]                                                   │  archived, muted
└──────────────────────────────────────────────────────────────────────────┘
                                                        Mostrar archivadas
```

- **Header row:** MASTER §5.4. Controls: the kind `ToggleGroup` "Gastos | Ingresos" (default
  Gastos); the outline button "Reglas" / "Rules" (M5, DEC-505 Q15), a link to `/rules`
  (`pages/reglas.md`); the page's one primary button "Nueva categoría" (`Plus`).
- One `Card` (border, no shadow) holds the selected kind's tree, max width 720px.
- **Override of MASTER §5 (DEC-54): the card fits its rows.** Categorías is a grid page
  (DEC-48), but its card is `flex min-h-0 flex-col` without `flex-1`: a short list ends where
  its last row does, a long one is bounded by the window and scrolls inside the card's grid
  region, and "Mostrar archivadas" sits right under the card. Other grid pages keep §5.
- Under the card, right-aligned: the ghost small toggle "Mostrar archivadas" / "Ocultar
  archivadas" with `aria-pressed`, as MASTER §5.1.

## The tree

- The page loads `category_tree` without a kind filter and shows the selected kind's roots
  (filtering for display only), so it knows every sibling Rust orders.
- A `role="treegrid"` (rows have actions, so not a `tree`) with four columns: the name
  (`role="rowheader"`) and one gridcell per action. No section rows (one kind per tab).
- **Rows:** 36px, `text-sm`, in `category_tree`'s nesting and order (X-16: orphan and cycle rows
  come back as roots and are shown as roots). `aria-level` is the row's nesting depth + 1 in
  that tree; `aria-setsize`/`aria-posinset` count **visible** siblings (archived rows hidden by
  the toggle don't count). Parents start expanded; `aria-expanded`, the decorative chevron and
  indentation `12px + 16px × (aria-level − 1)` as the shared rule. Clicking the chevron toggles;
  clicking the name focuses the **name cell** (a departure from the shared click-to-toggle), so
  Enter then renames and ⌥↑ / ⌥↓ reorder. No header row.
- **Action cells:** each holds one ghost icon button, visible on row hover or when the row has
  focus: `Plus` "Nueva subcategoría en {name}", `Pencil` "Renombrar {name}", and
  `MoreHorizontal` "Más acciones para {name}", a menu with "Mover…", "Archivar" or
  "Desarchivar", a separator, and "Eliminar…" in `destructive` text (MASTER §5: destructive
  actions live in menus). On hover the icon button's fill is `background`, since the row's own hover is already `accent`;
  the menu's button keeps that fill while its menu is open. *(approved, Design/DEC-1048)* The row keeps its `accent` while its menu is
  open, wherever the pointer is. *(approved, Design/DEC-1049)*
- **Archived** rows (hidden unless "Mostrar archivadas"): name in `muted-foreground` + Lucide
  `Archive` with a visually hidden "Archivada" (MASTER §5.1). A row is shown archived when its
  own `isArchived` is true or an ancestor's is (DEC-30 Q10: archiving cascades for pickers).
  "Desarchivar" sits on a row whose own `isArchived` is true; a row archived only through an
  ancestor offers "Desarchivar «{ancestro}»" instead, which unarchives that ancestor. Archived
  rows offer only that and "Eliminar…": their `Plus` and `Pencil` cells are empty and skipped by
  roving focus, and Enter on their name does nothing. (Cross-slice ask to K1: archive must
  cascade at read time so unarchiving the ancestor restores its subtree.)
- Categories show no icon in M2's UI; `category_update`'s `icon` is not edited here.

## Create

"Nueva categoría" or a row's `Plus` opens a `Dialog` (MASTER §7.1 fields):
- **Nombre** (text, required).
- **Dentro de** — `SearchSelect` (MASTER §7.1): "Nivel superior (grupo)" and the kind's live categories;
  preset to the row when opened from its `Plus`.
- The kind is the selected tab, shown as read-only text "Tipo: Gasto" / "Tipo: Ingreso" (kind
  is immutable, DEC-30 Q10).
- Footer: "Cancelar" (outline) and "Crear" (primary). On success: the dialog closes, the tree
  refetches, and the row with the returned `CategoryDto.id` gets focus and is scrolled into
  view; no toast.
- `VALIDATION` on `name` (empty, over 80 characters, a live sibling with that name) shows under
  Nombre; on `parentId` (an unknown or archived parent, or one of the other kind) under Dentro
  de (MASTER §7.1). Other errors are the form-level message; `NOT_IMPLEMENTED` is MASTER §7.2's
  dialog message.

## Rename

`Pencil`, or Enter on a focused name cell (Finder's convention), turns the name into an inline
input (`h-8`, text selected). Enter or blur saves (`category_update {id, name}`); unchanged
text sends nothing; Esc cancels. Results follow budget.md's Planificado rules: `VALIDATION`
keeps the input open with focus and MASTER §7.2's cell error popover; `NOT_IMPLEMENTED` closes
it with the not-available toast; other errors close it with `toast.error`. A rename shows
everywhere at once, past periods included (FR-BU-07).

Results that arrive after the user moved on (DEC-57):
- **Saving:** from the commit until Rust answers, the input is read-only with `aria-busy`
  (budget.md "Saving"). Esc, Enter and typing do nothing, and no rename can start on any row:
  `Pencil` and Enter on a name cell do nothing. So only one rename is ever in flight.
- **Focus on success:** after Enter, focus is on the row's name cell. After a blur commit,
  saved or unchanged, the input closes and focus is wherever the user put it (budget.md).
- **`VALIDATION` after a blur commit:** the input gets focus back with its error (budget.md).
  Enter with the same text sends nothing and leaves the input, error and popover as they are.
  **Override of budget.md:** leaving it again with the same text sends nothing and closes it as
  Esc does. The name shows its saved value, and the grid's keys work from wherever focus went
  (page-level exception, DEC-57 and DEC-58: an open rename suspends the grid's keys).
  Two more cases of a failed blur rename:
  - **A dialog opened by the committing click** (on "Nueva categoría" or a row's `Plus`) holds
    focus, so the input can't take it back: the rename closes and the `VALIDATION` message
    shows as `toast.error` (DEC-58: leaving a failed rename discards it). Focus stays in the
    dialog; when the dialog is cancelled it goes where "Cancelling a dialog" says.
  - **Switching apps** is not leaving the input (DEC-60, budget.md: a window blur is not
    leaving), so the override above does not apply: the failed rename stays open with its
    error, whichever order the engine reports the window's focus loss and the input's blur. A
    click on the page's blank area leaves it, as above.
- **Row no longer shown** (kind switched, row hidden by a refetch): success changes nothing
  beyond the refetch; `VALIDATION` shows its message as `toast.error`; no input reopens and
  focus does not move.

## Move and reorder

- **Keyboard:** ⌥↑ / ⌥↓ on a focused row or its name cell move the row past the previous/next
  **visible** sibling (`category_move {id, parentId, index}`, `index` = the row's 0-based
  position in the resulting sibling list as `category_tree` returns it unfiltered, archived
  siblings included). With no visible sibling in that direction it does nothing. After Rust
  acknowledges, the tree refetches, focus stays where it was on the row, and a visually hidden
  `aria-live="polite"` region says "{name}: posición {n} de {m}", counted over visible siblings
  (as `aria-posinset` / `aria-setsize`). A failure says nothing there and shows `toast.error`
  (or the not-available toast). No drag and drop in M2.
- **Root siblings:** this page assumes the root sibling list for `index` is every root
  `category_tree` returns, both kinds (cross-slice ask to C0/K1: define `category_move`'s
  sibling set at the root, per kind or all roots; if per kind, `index` counts only this kind's
  roots).
- **"Mover…"** opens a `Dialog`: "Dentro de" ("Nivel superior (grupo)" and the kind's live
  categories; the category itself and its descendants are not offered) and "Posición" (native
  `<select>`: "Al principio", "Después de {hermano}" for each other **visible** sibling under
  the chosen parent, default "Al final"; `index` is then the unfiltered position just after
  that sibling, or 0, or the unfiltered count). "Mover" (primary). A rejected move (`VALIDATION`) is the
  form-level message.

## Cancelling a dialog

"Cancelar", Esc or a click outside closes Nueva categoría, Mover… or Eliminar… without a
command. Focus goes to the row the dialog was opened from (the row itself, whether it was
opened from the row's `Plus` or its actions menu), else to the "Nueva categoría" button; never
the page body. A row no longer shown falls back to "Nueva categoría" as well (F21,
DEC-70).

## Archive and unarchive

"Archivar" calls `category_archive {id, archived: true}` with no confirmation (it is
reversible) and shows MASTER §7.2's undo toast: "Categoría archivada" (or "Categoría y
subcategorías archivadas" for a parent), `Deshacer` = `archived: false` on the same id, 8 s.
If the row disappears (archived rows hidden), focus moves to the next visible row, else the
previous, else the "Nueva categoría" button. Archived categories leave every picker but stay
in history and reports. "Desarchivar" restores without a toast.

## Delete with merge (FR-BU-07)

"Eliminar…" opens a `Dialog`:
- Title "Eliminar «{name}»"; body "Todo lo que usa esta categoría (subcategorías, movimientos,
  también los eliminados que aún se pueden restaurar, presupuestos, reglas, categorías
  recordadas y otras referencias) pasará a la categoría que elijas. No se puede deshacer." Deleted transactions count as uses so they stay
  restorable (X-18).
- **Mover a** — `SearchSelect` of the kind's live categories, excluding the category and
  its descendants (DEC-30 Q10). It may be left empty when the category is unused.
- Footer: "Cancelar" (outline, default focus) and "Eliminar" (`destructive` variant):
  `category_delete {id, mergeIntoId?}`.
- When Rust answers `VALIDATION` because the category is in use — whether `fields` names
  `mergeIntoId` or carries no field — the message shows under Mover a: "Esta categoría está en
  uso (puede ser por movimientos eliminados): elige dónde mover lo que la usa." (cross-slice ask to C0/K1: attach the error to
  `mergeIntoId`).
- When Rust answers `VALIDATION` with `fields.mergeIntoId = "errors.field.archived"` (the
  target was archived meanwhile, X-29), "Está archivada; elige otra opción" shows under Mover a
  and the dialog stays open.
- Deleting an archived category (shown with "Mostrar archivadas") keeps its subcategories
  archived under the category chosen in Mover a (DEC-63).
- A choice that leaves Mover a's list while the dialog is open reads as empty and is not sent
  (the same for Nueva categoría's and Mover…'s "Dentro de").
- On success: the dialog closes, the tree refetches, focus moves to the previous row (else the
  next, else the "Nueva categoría" button), and a Sonner default toast "Categoría eliminada"
  (no undo).

## States (MASTER §7.2)

- **Loading:** "Cargando…" in the card with `aria-busy`.
- **Empty** (no live categories of the kind): `Inbox` block "Aún no hay categorías de
  {gastos|ingresos}. Crea la primera con «Nueva categoría»."
- **Not yet available:** for the read, the Hourglass block in the card and the primary button
  disabled; for a command in a dialog, the dialog's message; for archive, rename or keyboard
  move, the not-available toast.
- **Errors outside a form** (archive, keyboard move): `toast.error` per MASTER §7.2.

## Keyboard

The shared treegrid keys (budget.md), with these page-specific departures, stated as overrides:
- **Enter on a name cell renames** (instead of toggling); toggling is → / ← and the chevron.
- **⌥↑ / ⌥↓** reorder (above).
- **⌘Z** keeps its global meaning (MASTER §5: undo the last delete, or open the last import's undo preview); an archive whose
  toast is still showing counts as that last undoable action. Category deletes cannot be undone.
- Every row shortcut **ignores key events that come from an input** (the inline rename), so
  text editing keeps the macOS keys. There is no delete shortcut.

## M3

- **Lens (M3):** lens-independent — categories are shared by every lens (M2/DEC-30). The tree
  never shows lens-dependent amounts. *(approved, M3/DEC-219)*

## M5: the way into Reglas (DEC-505 Q15)

- **Focus:** "Reglas" is a tab stop between the kind group and "Nueva categoría". It navigates from content, so focus lands
  on Reglas' title (MASTER §7.3 R13); Back returns here, to this page's title.
- **Scrolling:** it is in the header row, which stays put (R1). At 1024×700 the title, the kind group and both buttons fit on
  one line.
- **Late results:** nothing is asked (R9 does not apply). An open rename commits by blur when the link is pressed, and its
  answer follows R7.
- **"Nueva categoría" from an import** (`pages/importar.md`): the same dialog with Nombre filled in and "Tipo" as a radio group
  (Gasto | Ingreso) instead of read-only text, because no tab chose it. Changing Tipo empties "Dentro de" and lists that kind's
  categories. Once created the kind is as fixed as any (DEC-30 Q10).
- **States:** always enabled; Reglas shows its own loading, error and not-available states.
- **Accessibility (axe):** U3 adds the button to this page's axe check (M9/DEC-903 Q8).
