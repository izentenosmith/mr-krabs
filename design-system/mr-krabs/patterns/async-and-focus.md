# Pattern: Async results and focus

Part of [MASTER.md](../MASTER.md), §7.3. "§" numbers are MASTER's, and `pages/` files override this one. Read it for every page that asks Rust for something, which is all of them but the simplest.

Every answer from Rust arrives later than the action that asked for it, and by then the user
may have typed, moved, closed or navigated. These rules say where focus goes and what the screen
shows when an answer arrives. **Scope:** pages and page additions specified from M4 on have three mandatory sections —
**Focus**, **Scrolling**, **Late results** — that apply these rules by number (R1…R13) and state
every page-specific case. The M2 pages (Presupuesto, Calendario, Categorías, Resumen's M2 cards,
Transacciones' M1/M2 parts) keep the rules their own specs state; where those specs are silent
these rules apply. R4's rule for a button that started a write holds on every page. A page rule that departs from one says "override of MASTER §7.3 Rn" and why.

**Scrolling**

- **R1 — Who scrolls.** The grid pages listed in §5 (Presupuesto, Calendario,
  Categorías, and from M5 Revisar importación) are bounded to the window and their grid scrolls inside its own region on both
  axes (`GridPage` + `GridRegion`). Every other page scrolls with the window. M4 adds no grid
  page. Each page's **Scrolling** section names which it is.
- **R2 — A grid card may fit its rows.** Categorías' card fits
  its rows (`flex min-h-0 flex-col` without `flex-1`). Any
  later grid page whose grid is usually short may do the same, saying so in its spec.
- **R3 — Long lists virtualize in their scroll region (§7, NFR-05).** Over 50 rows: a list in a
  window-scrolled page uses the window as its scroll element (as Transacciones); a list in a
  bounded region uses `useTreegridVirtualRows`, which keeps the roving-stop row rendered at any
  scroll position (kit interface §6a). A window-scrolled
  list on a page specified from M4 on keeps the row holding focus rendered too, and re-measures
  its offset when content above it changes height (a banner).

**Writes in flight**

- **R4 — A pending write locks what sent it (categories.md "Saving").** From the
  moment an inline edit is committed until Rust answers, its input is read-only with `aria-busy`,
  and Esc, Enter and typing do nothing to it. **On every page**: a button that started a write looks dimmed (50% opacity),
  keeps focus, ignores clicks and is `aria-disabled` + `aria-busy` (never native `disabled`, which
  drops focus). A control that cannot be made
  read-only natively (a radio group) ignores its change and arrow keys instead. A dialog whose write is in flight cannot be closed by Esc,
  its overlay or "Cancelar". Its fields can't be changed until the answer arrives.
  Other parts of the page stay usable.
- **R5 — One write of a kind at a time (categories.md "Saving").** categories.md
  rules that no rename starts on any row while one is in flight. On a page specified from M4 on, while one inline edit or row action is in flight,
  no other that sends **the same command** can start on that page (its triggers do nothing,
  without an error); different commands do not block each other unless the page says so. A
  dialog may open while a row action is still in flight; the row action's
  answer then follows R7 for its row and never moves focus out of the dialog.
- **R6 — After an inline edit or row action, focus moves only once the screen shows the result
  (budget.md "Saving").** Focus moves to its next target only once the refetched list shows the
  new state; a row target is found by id in the new list, and when it is gone the page's R11
  target applies. A commit by blur leaves focus wherever the user put it. **Dialogs (as
  categories.md):** a **cancelled** dialog returns focus to its opener (R11 b). After a **successful** save or delete the dialog closes and focus rests on the
  opener while the refetch runs — or, if the opener is already gone, on the page title (R11 d) —
  and once the refetched list shows the result focus moves to the target the page spec names:
  the created or saved row (by the id Rust returned); after a delete, the next row, else the
  previous, else R11 c–d. When the saved row is not shown (filtered out, another period), focus
  stays where it rests. If the user has moved focus elsewhere meanwhile, nothing moves (R10).
  Every M4 page names these targets in its **Focus** section.

**Results that arrive after the user moved on**

- **R7 — The origin is gone (categories.md).** When an answer arrives and the
  row, cell or dialog that sent it is **no longer shown** — no longer in the page's data (filtered
  out, removed by a refetch, the page or tab changed); a row only scrolled out of a virtualized
  list is still shown — success changes nothing but the refetch; a `VALIDATION` shows its field
  message as `toast.error`; no input reopens, no dialog reopens, and focus does not move. When the origin that disappeared held focus, R11 applies
  (never the body). A
  dialog still open when its answer arrives is shown: R7 does not apply to it, and the page
  says how it closes.
- **R8 — Leaving a failed edit.** An inline edit that failed `VALIDATION` and that the
  user leaves again with the text unchanged is discarded as Esc would, when the open edit
  suspends its region's keys (categories.md). budget.md's matrix keeps its own rule (the input
  stays open). Every inline edit added after M2 is
  discarded the same way. M4's pages have no inline edits; their writes are dialogs and row actions.
- **R9 — Reads answer only the question still asked; regions don't flash.** A read answer is shown only if its inputs
  (period, filter, currency, form values) are still the current ones; an answer for inputs the
  user has since changed is dropped silently. A region that already shows data **keeps it** with
  `aria-busy` while the next answer loads when (a) the inputs are unchanged (a refetch after a
  write, sync or a retry of the same read) or (b) the inputs were changed from inside the region
  (Enter on a plot). It swaps to "Cargando…" only when the inputs were changed from a control
  outside it (a stepper, a toggle). A page that keeps data in other cases says so. Reads and
  writes never pause offline. When the local date changes while the app is open, the page's reads
  are asked again once and what is marked as today moves with it. The shown period, open forms,
  focus and a preview the user is about to confirm stay; what the user asked for with a button is
  not asked again.

**Focus that a refetch, a removal or a navigation would lose**

- **R10 — Focus returns only to a region it was in (budget.md).** After a refetch,
  focus returns to the same row/cell (by id), or the nearest remaining one, **only if focus was
  inside that region** and no edit is open. "Inside" is budget.md's definition: the last element
  in the page to take focus was in the region; a click on blank page area leaves it; switching
  apps (window blur) does not. A refetch started elsewhere (another card, sync, a launch banner)
  never pulls focus into a region; a dialog's success target (R6) is not such a refetch: the
  user's own save asked for it. ⌘/Ctrl+Enter inside a grid does nothing and is not stopped.
  This holds for the report grid and for every
  list and card region on the pages specified from M4 on.
- **R11 — When the focused element disappears.** In order: (a) the target the page spec names
  for that action (for example the next row's first control; after a dialog's success, R6); (b)
  for a dialog closed without a write (Cancelar, Esc, the overlay, "Cerrar"), the control it was opened from, except that a dialog opened from a treegrid row (its
  `Plus` or its actions menu) returns to the row itself (categories.md); in a plain
  table, a dialog opened from a row's menu returns to the row's first focusable control or the
  one the page names; (c) the page's primary button, when it is shown
  and enabled; (d) the page title, `h1 tabIndex=-1`, which shows no ring (§5). Never
  the page body. This order holds on every page specified from M4 on.
  When a refetch the user did not cause (sync,
  another window) removes the row that holds focus, R10's "focus returns to the same row … or the
  nearest remaining one" is read as the page's after-delete order (R6: the next row, else the
  previous, else (c), else (d)), on every list and table of a page specified from M4 on. Focus
  moves only when it was on the removed row.
- **R12 — Clearing URL state replaces history.** An action that removes a filter or a
  drill-down the page was opened with ("Quitar filtro") replaces the current history entry, so
  Back goes to where the user came from. The same for any
  later page that offers a clear-filter action.
- **R13 — Navigation from content lands on the new page's title.** When a link or button inside the content (not the sidebar) navigates to another
  page — and so unmounts the element that had focus — focus moves to the new page's title (`h1
  tabIndex=-1`, no ring, R11 d) once it renders, so it never stays on the body. Sidebar links keep
  focus on the link (the sidebar is not unmounted). Back and Forward follow the same rule.

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| §7.3 | Every answer from Rust arrives later than the… | M4/DEC-115, Design/DEC-1005 |
| §7.3 | R1 — Who scrolls | M2/DEC-48, DEC-505 |
| §7.3 | R2 — A grid card may fit its rows | M2/DEC-54, DEC-54, M4/DEC-115 |
| §7.3 | R3 — Long lists virtualize in their scroll region (§7, NFR-05) | M4/DEC-115 |
| §7.3 | R4 — A pending write locks what sent it | M2/DEC-57, Design/DEC-1005, M4/DEC-115, Design/DEC-1071 |
| §7.3 | R5 — One write of a kind at a time | M2/DEC-57, M4/DEC-115 |
| §7.3 | R6 — After an inline edit or row action, focus moves only once the screen shows the result (budget.md "Saving") | M4/DEC-112, M2/DEC-70 |
| §7.3 | R7 — The origin is gone | M2/DEC-57, M4/DEC-115 |
| §7.3 | R8 — Leaving a failed edit | M2/DEC-58, M4/DEC-115, DEC-58 |
| §7.3 | R9 — Reads answer only the question still asked; regions don't flash | M4/DEC-115, M2/DEC-69, Design/DEC-1047 |
| §7.3 | R10 — Focus returns only to a region it was in | M2/DEC-60, DEC-60, M4/DEC-115 |
| §7.3 | R11 — When the focused element disappears | M2/DEC-70, M2/DEC-66, M4/DEC-115, DEC-127 |
| §7.3 | R12 — Clearing URL state replaces history | M2/DEC-65, M4/DEC-115 |
| §7.3 | R13 — Navigation from content lands on the new page's title | M4/DEC-115 |
