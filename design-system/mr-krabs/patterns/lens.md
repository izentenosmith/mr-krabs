# Pattern: Lens switcher

Part of [MASTER.md](../MASTER.md), §5.1. "§" numbers are MASTER's, and `pages/` files override this one. Read it to build or change a page that reads the lens.

- **What it is:** the lens is the view every report and list reads: **Mío** = `personal`, **Hogar** = `household`, **Todo** = `combined`
  ("Mío | Hogar | Todo", en "Mine | Household | All"). docs/03 says what each includes.
- **Where:** a `ToggleGroup` (`type="single"`, size sm, full sidebar width; three items, equal in
  Spanish, each as wide as its label needs in English) at
  the top of the sidebar, under the brand mark and above the nav (§5's sketch). The group's
  `aria-label` is "Vista" / "View". It is Radix `ToggleGroup type="single"` as installed: the root
  is `role="radiogroup"` and each item `role="radio"` with `aria-checked` (no `aria-pressed`), plus
  `aria-keyshortcuts` ("Meta+1", "Meta+2", "Meta+3"); its tooltip reads "Mío (⌘1)" etc. One item
  is always pressed: clicking the pressed item does nothing (the group is never empty).
- **Look**: the group sits on the sidebar's `muted` surface. The
  pressed item is `bg-background text-foreground shadow-xs font-medium` with a 2px `foreground`
  bar under its label; the other items are `text-muted-foreground` on the sidebar
  surface, with no fill and no bar. Measured 2026-12-28 (WCAG 2.x):

  | Check | Light | Dark |
  |---|---|---|
  | pressed text (`foreground` on `background`) | 16.18 | 16.16 |
  | other items' text (`muted-foreground` on `muted`) | 6.75 | 6.35 |
  | pressed fill against the sidebar (`background` on `muted`) | 1.08 | 1.27 |
  | pressed text against other items' text (`foreground` / `muted-foreground`) | 2.23 | 2.01 |
  | pressed bar against the sidebar (`foreground` on `muted`) | 15.01 | 12.72 |
  | pressed bar against the pill (`foreground` on `background`) | 16.18 | 16.16 |

  Every label passes 4.5:1. The pressed fill and the text-colour change are each below 3:1
  against what surrounds them; the `foreground` bar is the state cue that passes 3:1 (WCAG
  1.4.11) in both themes, with `font-medium` and the pill as extra cues and `aria-checked` for
  assistive technology.
- **Shortcuts:** ⌘1 / ⌘2 / ⌘3 choose Mío / Hogar / Todo from anywhere in the window (§5
  Keyboard), except while a dialog is open (the lens never changes under a dialog) and while an
  inline edit holds the keys (budget.md: every key goes to the input); there they do nothing and
  are not stopped.
- **Per window, and kept on this Mac:** each window has its own lens (per window); the choice is kept on this Mac. The last lens chosen is kept
  as a device preference (as the language, §5.3: never synced, never sent to Rust); a new window
  or the next launch starts on it, and the very first launch starts on **Todo** — so every screen
  reads as before M3 until the lens is switched (design, Backwards-compatibility).
- **With one member** the switcher is shown too: Mío and Hogar still split personal and
  household accounts.
- **Which pages read it:** Resumen (and its Próximos card), Transacciones, Presupuesto,
  Calendario, Patrimonio and the accounts list above. Categorías, Recurrentes, Tasas de cambio,
  card pages, Liquidar cuentas, Ajustes and, from M5, Importar and Reglas are lens-independent and say so in one line of their
  spec (**Lens (M3):**); the switcher stays usable there and changes what the next lens page shows.
- **Not a filter line:** the lens is not URL state and shows no "Filtrado por" line; the pressed
  item is the only indicator, and a page title never repeats it.

**Focus**

One target per case:

- **From the switcher** (a click, or Space / Enter on the focused item): it switches at once and
  focus **stays on the switcher** (on the item now checked). ← → only move focus between items
  (Radix roving focus); they do not switch.
- **⌘1–3 with focus outside every region that swaps** (the sidebar's other controls, a sidebar
  account row that stays in the new lens, a page or card header control, a lens-independent
  page): focus does not move. The sidebar's account list never swaps to "Cargando…": it keeps
  its rows until the answer and then removes the rows not in the new lens (an R9 exception, so
  surviving rows keep focus by id, R10).
- **⌘1–3 with focus inside a region that swaps to "Cargando…"** (R9 c: every lens region swaps),
  **or on a sidebar row the switch removes** (an account not in the new lens): that element
  unmounts, so focus moves to the page title (R11 d), focused with `preventScroll` so focusing
  itself scrolls nothing (the window's position is then whatever the shorter "Cargando…" content
  allows, Scrolling below). This overrides R11's order for a lens switch: the page's own target
  and the primary (R11 a–c) are skipped, because the content they would anchor is being
  replaced; the old row or cell is not restored when the answer arrives.
- The switch announces nothing: the checked state is the announcement.

**Scrolling**

- The switcher is fixed at the top of the sidebar; the menu and the accounts scroll together
  under it (§5). A switch scrolls nothing itself: window pages and grid regions keep their scroll
  position (R1) unless the swap to "Cargando…" makes the content shorter, which clamps it; the
  position is not restored when the answer arrives.

**Late results**

- A switch changes the inputs of every lens read on the page (R9): an answer for the previous
  lens that arrives after the switch is **dropped — never rendered, never moves focus**, and does
  not clear the new lens's "Cargando…". Regions swap to "Cargando…" (inputs changed from a control
  outside them, R9 c).
- A write already in flight finishes in the lens it was sent from (a blur-committed Planificado
  cell, budget.md); its refetch asks for the current lens, and R7 applies when its origin is no
  longer shown (success: nothing moves; `VALIDATION`: `toast.error`).
- Quick switching (⌘1 ⌘2 ⌘3): only the last lens's answers are shown; nothing in between renders.

**Accessibility (axe):** the sidebar's Vitest tests include an axe check with the switcher
rendered in each lens.

**Copy (es-CL / en)**

| Key | es-CL | en |
|---|---|---|
| group label | Vista | View |
| mine | Mío | Mine |
| household | Hogar | Household |
| all | Todo | All |
| tooltip | {lente} (⌘{n}) | {lens} (⌘{n}) |
| account owner (hidden) | de {nombre} | owned by {name} |

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| All | The whole section, unless a row below says otherwise | M3/DEC-219, DEC-203 Q10, DEC-200 Q2 |
| All | What it is | M2/DEC-30 Q9, DEC-200 Q2 |
| All | Where | Design/DEC-1030 |
| All | Look | DEC-221, DEC-224 |
| All | With one member | M2/DEC-30 Q9 |
| All | One target per case:… | M3/DEC-219 |
| All | The switcher is fixed at the top of… | Design/DEC-1036, M3/DEC-219 |
| All | Accessibility (axe) | M9/DEC-903 Q8 |
