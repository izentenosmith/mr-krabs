# Mr Krabs — Design System (MASTER)

Global source of truth for the desktop UI (`apps/desktop`). Tokens live in
[`apps/desktop/src/index.css`](../../apps/desktop/src/index.css); this file explains
what they mean and how to use them.

**What to read:** this file, always. Then the page's file in [`pages/`](pages/), and the files in
[`patterns/`](patterns/) that either one links to. A page overrides a pattern, and a pattern overrides
this file. Section numbers never change: a section that moved keeps its number here, with a link.

Stack: Tauri v2 · React 19 · Tailwind v4 · shadcn/ui (new-york) · Radix · Lucide.

---

## 1. Principles

1. **Numbers first.** The ledger is the product. Amounts are legible, aligned and exact.
2. **Color has meaning, never decoration.** Red means a problem, not "an expense".
3. **Never color alone.** Every semantic color is paired with a sign, icon or label.
4. **Keyboard first, native feel.** It is a Mac app, not a website.
5. **Private by default.** No remote fonts, images or scripts (NFR-02).

Style: *Swiss minimal, data-dense* — clean grid, borders over shadows, no gradients,
no decorative motion.

---

## 2. Color

All components use **semantic tokens** (`bg-primary`, `text-success`, …). Never put raw hex
in a component. Light and dark follow the macOS appearance (`prefers-color-scheme`).

### Palette

Four hues of one tetradic harmony ([source](https://coolors.co/ace1af/harmonies)) on a **white
base**. Each hue has a job, so the palette never decorates:

| Anchor | Hue | Job | Used as is |
|---|---|---|---|
| `#ADDFE1` | aqua | Interaction: main action, focus, selection, hover; tints the neutrals | light `accent`; dark `primary`, `ring` |
| `#ACE1AF` | celadon | Positive | dark `success` |
| `#E1AFAD` | rose | Brand; its stronger red is the negative | dark `brand` |
| `#E1ADDF` | orchid | Personal scope, first member, third chart series | dark `scope-personal` |

On white the anchors reach only 1.5:1 to 1.9:1, so in light mode they are **fills behind dark
text, never text, icons or marks**; those take the deeper shade of the same hue below.
`warning` (amber), `chart-2` (violet) and `member-b` (slate blue) sit outside the four hues on
purpose: a warning must not read as good or bad, and series and members must stay tellable apart.

### Tokens

| Token | Light | Dark | Meaning |
|---|---|---|---|
| `background` | `#FFFFFF` | `#0F1A1C` | App surface: pure white in light |
| `card` / `popover` | `#FFFFFF` | `#172528` | Tables, panels, menus, dialogs (`popover`, §7.4). In light the same white as the surface: the `border` separates them, not a fill |
| `foreground` | `#142326` | `#EEF6F6` | Body text **and ordinary amounts** |
| `muted` / `secondary` | `#F0F8F8` | `#1D2F32` | Sidebar, group rows, tracks, subtle fills |
| `accent` | `#ADDFE1` | `#25464A` | Hover, active nav item, selected item, current period |
| `muted-foreground` | `#475A5D` | `#9DB3B5` | Labels, currency codes, metadata |
| `border` | `#D3E4E5` | `white / 10%` | Hairlines: cards, tables, separators |
| `input` | `#7D9092` | `white / 35%` | The border of fields and outlined toggles, and the track of a switch that is off: 3:1 or more on every surface but `accent`, where a field shows its focus ring instead |
| `focus-ring` | `#045B5F` at 75% | `#ADDFE1` at 75% | Every focus ring and outline (§5). Lowest contrast 3.34:1 in light, 4.71:1 in dark, both on `accent` |
| `primary` | `#045B5F` | `#ADDFE1` | The single main action, the focus ring at 75% (§5), links, switches that are on, meters. Selection is `accent` |
| `brand` (Krab rose) | `#C55054` | `#E1AFAD` | Active-nav marker, onboarding art. **Never text, never amounts** |
| `success` (positive) | `#1B6628` | `#ACE1AF` | Income, under budget, reconciled, synced |
| `destructive` (negative) | `#A50D1C` | `#FC9490` | Over budget, errors, destructive actions |
| `warning` | `#7D4A09` | `#F3BD5C` | Bill outside expected range, card near limit, sync conflict |
| `scope-personal` | `#822782` | `#E1ADDF` | Personal scope badge |
| `scope-household` | `#036958` | `#79D1BE` | Household scope badge |
| `member-a` | `#AC40AB` | `#B94DB8` | First member's mark (dot, bar). **Marks only, never text** — see Member colours |
| `member-b` | `#3A4278` | `#8F9EEF` | Second member's mark. **Marks only, never text** |
| `overlay` *(not built)* | black at 50% | black at 50% | Behind a dialog. Nothing else |

Each fill token has a `-foreground` pair for text placed on it (white in light,
`#0F1A1C` in dark).
Mark-only tokens (the member colours) have no `-foreground` pair: no text is ever placed on them.

**Contrast (WCAG):** every text color above is ≥ 4.5:1 on `background`, `card`, `popover`,
`muted` and `accent` in its mode (lowest: `scope-household` on `accent` in light, 4.56:1), and so is text on each fill. `brand` is
≥ 3:1 on all of them (non-text). `apps/desktop/src/chart-palette.test.ts` ("text contrast")
enforces it.

### Money semantics

| Kind | Rendering |
|---|---|
| Expense | `foreground`, leading `−` |
| Income | `success`, leading `+` |
| Refund (money back on an expense category, M5) | `foreground`, leading `+`, with a visible "Devolución" — not `success`: it lowers an expense, it is not income (`pages/transactions.md`) |
| Money in with no category yet (Importar, Reglas) | `foreground`, leading `+`: until it has a category it may be income or a refund |
| Transfer between own accounts | `muted-foreground`, `⇄` icon, no sign — never styled as spending (FR-TX-02) |
| Over budget | `destructive` + alert icon + "excedido" text |
| Out-of-range bill | `warning` + alert icon + "Fuera de rango" |
| Report grids and tiles (M2) | `foreground` for every plain amount, `display` as received (state cells keep their state color: `VarianceCell`, "déficit"): the row's section or the tile's caption names the kind, so income is not `success` there. A credit (a negative actual in an expense category, or a negative expense total; never a Planificado or Diferencia cell) adds a visible `text-xs text-muted-foreground` "crédito" (`pages/budget.md`). |

**One minus sign** *(not built)*: every negative number on screen, money or percentage, leads with `−` (U+2212), before the currency
symbol: `−$45.990`, `−US$12,50`, `−12,8 %`. Rust writes it; the UI never adds, changes or removes a
sign to fix one. A field that takes an amount accepts both `−` and `-`, so a copied amount can be pasted.

### Status & scope badges (icon + label, always)

| Status | Icon (Lucide) | Color |
|---|---|---|
| Pendiente | `Clock` | `muted-foreground` |
| Liquidado | `Check` | `muted-foreground` |
| Conciliado | `CircleCheck` | `success` |
| Propuesto (AI, ADR-0006; M6, not built) | `Sparkles` | `primary`, row tinted `primary/5` until approved |

| Scope | Icon | Color |
|---|---|---|
| Personal | `User` | `scope-personal` |
| Hogar | `House` | `scope-household` |

Liquidado is shown only where a status is being chosen or compared (rules, import review); a list of movements leaves
it out *(not built)*.

"Hogar" keeps this icon and colour wherever it names a scope, the scope of a rule (Reglas) and of a
saved format (Importar) included. Their other scope, "Solo en este
Mac" (`Laptop`), is `muted-foreground`.

### Member colours (M3)

A household has exactly two members; each holds one of two
colours, `member-a` or `member-b` (on the wire `MemberDto.color` is `member_a` / `member_b`, C0's
field; a household created before M3 may answer `null`, drawn as `member-a`). The colour is a
**mark only**: an 8px dot (`size-2 rounded-full`) before the member's name, or a 3px bar at the
start of a row. It is never text, never a fill behind text, never a chart series in M3. **Member
identity is never colour alone**: the dot always sits next to the member's name, and where there
is no room for the name, its initial plus a visually hidden full name. Choosing the colours is in
Ajustes → Hogar (`pages/settings.md`).

What was measured, and the test that guards it:
[patterns/palette-measurements.md](patterns/palette-measurements.md).

---

## 3. Typography

- **Font:** macOS system stack (`font-sans`): `-apple-system, BlinkMacSystemFont, "SF Pro Text", system-ui, sans-serif`.
  Mono (`font-mono`): `ui-monospace, "SF Mono", Menlo` — IDs and raw import text only.
  **No web fonts** (offline, NFR-02).
- **Amounts:** always `tabular-nums`, right-aligned in tables. The string comes
  pre-formatted from Rust (`MoneyDto.display`); the UI only styles it.

| Role | Size / line-height | Weight | Tailwind |
|---|---|---|---|
| Caption, column headers | 12 / 16 | 500 | `text-xs` |
| Table cell | 13 / 18.57 (`text-sm`'s ratio) | 400 | `text-table` *(not built: `text-[13px]`)* |
| Body (default) | 14 / 20 | 400 | `text-sm` |
| Section title, dialog title (§7.4) | 16 / 24 | 600 | `text-base font-semibold` |
| Page title | 20 / 28 | 600 | `text-xl font-semibold` |
| Hero figure (net worth, cash flow; the pairing code, `pages/vincular.md`) | 28 / 36 | 600 | `text-hero font-semibold tabular-nums` *(not built: `text-[28px]`)* |

A name inside a sentence sits on the sentence's baseline, with or without a member dot.

Minimum 12px anywhere. Body is 14px — between macOS native (13) and the web minimum (16).

---

## 4. Space, shape, elevation

- **Spacing:** 4px grid. Component gaps 8/12/16; section gaps 24/32.
- **Density:** table rows 36px; rows with two lines at least 52px (Importar keeps
  the heights its spec states, and Transacciones its 36px); page header row 44px; sidebar 240px; min window 1024×700.
- **Radius:** `--radius: 0.5rem` (8px) — controls `rounded-md`, cards `rounded-lg`.
- **Elevation:** borders separate in-flow content. Shadows only for floating layers:
  popover/menu `shadow-md`, dialog `shadow-lg`. Max two floating layers at once. In-flow
  controls (buttons, toggles, switches, fields) have no shadow; the lens switcher's pressed item (§5.1) is the one
  exception.
- **Toggle groups:** at least 8px between an item's label and its border. A group as wide as its
  content never squeezes its items.
- **Popovers** never leave the window: the list inside shrinks and scrolls.
- **Z-index:** content 0 · sticky header 10 (grid corners, where a sticky row crosses a
  sticky column, 11) · sidebar 20 · popovers drawn inside a cell, a plot or a form 40 · dialog 50 ·
  menus and `Popover` 50 (they open after the dialog they belong to, so they show above it) ·
  tooltip 60 · toast 100. A tooltip shows above the dialog it sits in.

---

## 5. Layout & navigation

```
┌──────────────────────┬──────────────────────────────────────────┐
│ ● Mr Krabs           │ Transacciones  [controls]        [Nuevo] │  page header row, 44px
│ [Mío | Hogar | Todo] │                                          │  lens switcher
│ ──────────────────── │                                          │  below: scrolls as one block
│ Resumen              │ content (tables, matrices, charts)       │
│ Transacciones        │                                          │
│ Presupuesto          │                                          │
│ Calendario           │                                          │
│                      │                                          │
│ Importar             │                                          │
│ Recurrentes          │                                          │
│ Liquidar cuentas     │                                          │
│ Patrimonio           │                                          │
│                      │                                          │
│ Categorías           │                                          │
│ Tasas de cambio      │                                          │
│ ─ Cuentas ──────  +  │                                          │
│ accounts, balances   │                                          │
│ ──────────────────── │                                          │  above: scrolls as one block
│ ⚙            ES EN   │                                          │  sidebar footer
└──────────────────────┴──────────────────────────────────────────┘
```

- Lens switcher (FR-HH-03) is a `ToggleGroup` at the top of the sidebar; the active lens
  persists per window.
- Active nav item: `accent` fill + 3px `brand` left marker + 500 weight.
- At most one primary button per view, last in its page header row (§5.4). Transacciones' is "Nuevo"; some views have none. Others are
  `outline`/`ghost`.
- Destructive actions live in menus or dialogs, never next to the primary button.
- **Grid pages scroll inside their grid.** On grid pages (Presupuesto, Calendario,
  Categorías; from M5 also Revisar importación, `pages/importar.md`) the content is bounded to the window: the page header row stays put (and any
  notice above the grid, as `pages/budget.md` says), and the grid's region fills the rest of the
  window's height and scrolls inside itself on both axes, so its sticky header row, first column
  and bottom rows hold and long grids virtualize (§7). The window itself does not scroll on these
  pages. Every other page
  keeps window scroll.
- **The sidebar never leaves the window**, on any page: the brand and lens switcher stay at its top
  and the footer (Ajustes, ES/EN) at its bottom. Between them the menu and the accounts scroll
  together, as one block. The sketch's upper rule marks where
  that block starts and is not drawn. The lower one is a 1px `border` line above the footer, drawn while there is more
  to scroll under it, and gone at the end *(not built)*.

### Keyboard (NFR-11)

| Shortcut | Action |
|---|---|
| ⌘N | New transaction. In Transacciones, what "Nuevo" does; from another page it goes to Transacciones, with no filter added, and opens the dialog there |
| ⌘1 / ⌘2 / ⌘3 | Lens: Personal / Household / Combined |
| ↑ ↓ / Enter / Esc | Move in tables / open / close |
| ⌘Z | Undo: runs the `Deshacer` of the most recent undo toast still showing (a delete, import or archive, FR-TX-08, FR-IM-05); with none showing it does nothing. For an import, that action opens its undo preview and undoes nothing by itself (§7.2). Actions that show no undo toast (a category delete) are not undoable and leave an earlier toast's undo in place |

While Mr Krabs is locked, none of these shortcuts acts.

Focus ring always visible on controls: `ring-[3px] ring-focus-ring` (Tailwind `focus-visible:`). `focus-ring` is
`ring` at 75%, 3:1 or more on every surface, and `index.css` is the only place that sets its strength.
A native `<select>` draws the same ring as an outline, by one rule in `index.css`, because WebKit
drops its shadow. So does a date field, while its day, month or year has focus: WebKit
puts the focus on that part, not on the field.
A checkbox and a radio button draw it as an outline too.
**Skip link:** the first stop of the Tab key is "Ir al contenido", an `outline` button at the top left
(8px from each edge, above the sidebar), seen only while it has focus. It moves focus to the page's title. The first screen, loading,
start errors and the lock screen have none.
A page title that takes focus programmatically (`h1 tabIndex=-1`) is not a control and shows
no ring (`focus-visible:outline-hidden`; forced-colors mode still draws its outline).

---

### 5.1 Accounts sidebar, account dialog and lens

- **Accounts** ([patterns/accounts.md](patterns/accounts.md)): under the menu, grouped by kind, each with its balance as
  Rust sends it. The list follows the lens, and each group folds *(not built)*.
- **Lens** ([patterns/lens.md](patterns/lens.md)): Mío, Hogar or Todo, at the top of the sidebar. It is the view every report
  and list reads, it isn't a filter, and switching it moves no focus unless the focused element goes.

#### Text that doesn't fit, hints and disabled controls

These hold on every page.

- **Text that does not fit**: a name (account, description, category,
  member) truncates with "…" and, when truncated, shows its full text in a tooltip (`bg-popover`,
  border, `shadow-md`, `text-xs`) on hover and on focus of its row's controls. The tooltip stays at
  least 8px from the window's edge. An amount
  (`MoneyDto.display`, "mi parte {monto}") never truncates: the amount column of a list grows to
  its widest rendered amount (never below its base width), taking space from the name columns, or
  the share line wraps under the amount. In the sidebar, the edit button takes no width until its
  row is hovered or holds focus (it stays in the tab order), so the name gets that space.
- **Explanatory hints**: a short text that explains a word or an amount
  already shown ("Esperado: {monto}", what "crédito" means) uses the same tooltip, never the native
  `title`, and opens on hover and on keyboard focus. In a row with a focusable control, that
  control's focus opens it; otherwise the text itself is a tab stop.
  On keyboard focus a row still shows one tooltip: its cut names, then its hints, one per line. In the report grids (Calendario, Presupuesto) only the focused cell
  that holds "crédito" opens its explanation, above that word.
- **Several names in one row**: the pointer shows only the
  tooltip of the name under it. Keyboard focus on the row shows one tooltip listing every cut
  name in it, one per line, each labelled by its column ("Categoría: …") where the list has
  column headers, above the first cut name (a rule's two-line sentence in Reglas and every
  cut text of Recurrentes' rules and suggestions' frequency open it below, so the focused name stays visible); a row with a single cut name shows that name alone.
  A row's hints follow its names in the same tooltip (above).
  Escape closes it. Focus in a form field of the row (input, select, textarea, checkbox
  included) opens no tooltip and closes an open one, so typing is never covered; the names
  show on hover.
- **Which column gives way**: in a list with a description, the
  category and account columns truncate first; the description column never goes below 9rem, so
  a few letters and "…" stay visible beside its marks.
- **Disabled with a reason**: an `aria-disabled` control whose reason shows
  as a visible line (budget's Copiar in Todo, settle-up's Saldar and Registrar reembolso) names
  that line with `aria-describedby`, so a screen reader reads the reason with the control.

### 5.2 Onboarding
- Full window on `background`; one centered `card` (max-w-md, border, no shadow, p-6).
- Brand mark (`/favicon.png`, 40px) above the page title "Te damos la bienvenida a Mr Krabs"
  (`text-xl font-semibold`) and a one-line `muted-foreground` description.
- Fields stacked, 16px apart; one primary full-width button "Comenzar".
- **Joining**: under "Comenzar", 24px apart and after a `border` line, "¿Tu hogar ya está en otro Mac?" (`text-sm text-muted-foreground`; en "Is your household already on another Mac?")
  and a full-width `outline` button "Unirme a un hogar" ("Join a household"). It changes the card's content to the steps of `pages/vincular.md`; "Volver" ("Back") returns with what was typed still there, and focus on that button.

### 5.3 Language toggle
- The UI language (es-CL / en) is a per-device preference. It defaults to the household's locale, is kept on this device only, and is never synced. Money keeps the es-CL format, and category names stay as seeded.
- **Sidebar footer:** a small `ToggleGroup` with two items, `ES` and `EN`, in the sidebar's footer, right-aligned (`text-xs`, ghost, no fill on the inactive item). The group's `aria-label` is "Idioma" in es-CL and "Language" in en. Each item's accessible name is the full language name ("Español", "English"), and the item labels are not translated.
- **Onboarding:** the same group, as a top-right ghost control above the card, so the language is chosen before any typing.
- It switches at once (no reload, no confirmation, no toast), and keyboard focus stays on the toggle.
- Not in the page header row.
- **Lock screen:** it uses the language last shown on this Mac and has no toggle. Remembering that language isn't a choice: without one, the household's locale still applies after unlocking.

### 5.4 Pages and period stepper (M2)
- **Sidebar order** (Lucide icon), in three groups, 8px apart, with no captions or lines *(not built: one
  list, with Categorías after Calendario and Patrimonio before Liquidar cuentas)*:
  1. Day to day: Resumen (`LayoutDashboard`) · Transacciones (`ArrowLeftRight`) · Presupuesto (`Table2`) ·
     Calendario (`CalendarDays`)
  2. Routine: Importar (`FileInput`) · Recurrentes (`Repeat`) · Liquidar cuentas (`HandCoins`) · Patrimonio (`Landmark`)
  3. Lists behind them: Categorías (`FolderTree`) · Tasas de cambio (`Coins`), and Conflictos while there is one (§5.5)

  The menu is one list for screen readers. Items use §5's active style. Reglas (`pages/reglas.md`) has no item: it opens
  from Importar and Categorías. There is no Reportes page.
- **Sidebar footer:** Ajustes (`Settings`), a ghost icon button with `aria-label` "Ajustes", then the
  language toggle (§5.3). While its page is shown, Ajustes takes §5's active style as far as an icon
  button can: the `accent` fill and `aria-current="page"` (no brand marker, which belongs to nav
  rows). While a Mac is paired, the sync status is at the left end of this row (§5.6) *(not built)*.
- **Period stepper** (Presupuesto, Calendario, Resumen, Patrimonio): in the page's header row, a
  ghost icon button `ChevronLeft` ("Mes anterior" / "Año anterior"), the period label as a
  ghost button (`text-sm font-medium`, min-width 176px, centered; month name and year in
  the UI language, e.g. "Noviembre 2026"), and `ChevronRight` ("Mes siguiente" / "Año
  siguiente"). The label button's accessible name starts with the period it shows: "{período}, período
  actual" while that is the current one, else "{período}, ir al período actual ({período actual})". It is `aria-disabled` (never the native `disabled`, which would drop focus) while the current
  period is shown, with no hover fill, but its text stays at full strength: it is the page's
  period, not only a control. On another period a `muted-foreground` `Undo2` (16px, decoration only) stands
  8px after the text, which stays centered; the control never changes width. While the page is not
  available it is dimmed to 50%, without the arrow. A visually hidden `aria-live="polite"`
  region announces the new period after every step. Month and weekday names come from the
  i18n catalogue (es-CL and en), never from hand-written formatting.
- **Shared period:** one month, kept per window across Presupuesto, Calendario, Resumen and
  Patrimonio.
  A year view (Presupuesto's "Año") shows that month's year and steps it by a year, keeping
  the month number.
- **Headings:** a page has one `h1`, its title; its sections, and the sidebar's "Cuentas", are `h2`.
- **Window title:** the document's title is "{título de la página} · Mr Krabs", in the words and language on
  screen (a card page gives the card's name). Loading, start errors, the first screen and the lock screen keep "Mr Krabs".
  `PageTitle` sets it.
- **Page header row** (44px): page title (§3) on the left, the page's controls after it,
  the page's single primary button last (if it has one). No page has a second toolbar, stepper or primary above it.
- **Period helper**: one tested module, `apps/desktop/src/lib/period.ts`, holds the
  only calendar arithmetic in TS — previous/next month or year, the 12-month window ending at
  a month, a month's first and last civil day — used **only to build query inputs**; Rust
  still validates every period and date. It never touches money and never formats a
  percentage (those arrive as `PercentDto.display`, §9).
- **Shared page rules** (matrix, calendar and dashboard pages in `pages/`): row semantics,
  sticky rules, section rows, drill-down, credits and the other-currency notes
  (converted / no rate) are specified once in `pages/budget.md` and reused.

### 5.5 Two Macs (M7)

How a conflict, an account the viewer can't see and a balance-only account look, on every page that shows one:
[patterns/two-macs.md](patterns/two-macs.md). An account the viewer can't see is always named "Cuenta de {nombre}", never which one it is.

### 5.6 Sync status (M8, not built)

One state, chosen by Rust, shown in the sidebar footer and in Ajustes → Otro Mac, so they never disagree:
[patterns/sync-status.md](patterns/sync-status.md).

### 5.7 Lock screen

What the window shows while Mr Krabs is locked, in the place of everything else: the first screen's centred card (§5.2)
with the brand mark, the title, one line or the state's message, and "Desbloquear". It uses the language last shown on
this Mac and has no language toggle. States, texts and focus are in `pages/lock.md`.

## 6. Motion

- CSS transitions only (no animation library).
- Durations: micro feedback 120ms · enter 200ms · exit 140ms. Easing `ease-out` on enter,
  `ease-in` on exit.
- Dialogs enter with motion and close at once; menus and lists have both.
- Animate `opacity` and `transform` only. Never block input.
- `prefers-reduced-motion: reduce` → transitions off (global rule in `index.css`).

---

## 7. Components

**shadcn/ui primitives** in `src/components/ui/` (add others with the shadcn CLI when a feature
needs them): Button, Card, Chart, Command, Dialog, DropdownMenu, Popover, Sonner (toast), Switch,
Toggle, ToggleGroup, Tooltip.

An off `Switch` has a `muted-foreground` border, darker than its `input` track, which
is 3:1 or more by itself.

**Shared components** (in `src/components/`, unless the row names a feature). Use these before
writing another:

| Component | Contract |
|---|---|
| `ReportAmount` | A report amount: `MoneyDto.display` as received, `tabular-nums`, "crédito" when it is one (§2). No arithmetic. |
| `VarianceCell` | Signed Δ with ▲/▼ icon; for the plan-vs-real matrix (FR-RP-07). States in `pages/budget.md`. In `features/budget/`. |
| `ReportGrid` | The report table: sticky header, first column and bottom rows, drill-down, roving focus (`pages/budget.md`). |
| `PeriodStepper` | §5.4's period stepper. |
| `StatTile` | One figure with its caption (`pages/dashboard.md`). |
| `DrillDownLink` | An amount that opens the transactions behind it. |
| `ExcludedNotice` | What a total converted, and what it leaves out for lack of a rate, with "Agregar tasas" (`pages/budget.md`). |
| `CutText` | A name that truncates and shows its full text in a tooltip (§5.1). |
| `MemberDot` | A member's mark (§2); the name goes beside it. |
| `ScopeLabel` | "Hogar" or "Solo en este Mac" with its icon (§2). In `features/rules/`. |
| `PageTitle` | The page's `h1`, the last target of R11. It also sets the window title (§5.4). |
| `LoadError` / `ErrorAlert` | A failed load with "Reintentar" / a form-level error (§7.1). |
| `NotAvailable` | §7.2's not-yet-available block. |
| `LockedButton` | A button whose write is in flight (§7.3 R4). It lives in `src/components/`. |
| `SectionCard` *(not built)* | Every titled block of a page: `bg-card`, border, `rounded-lg`, `p-4`, 12px between parts, no shadow. Its title is an `h2` (§3 section title), with an optional muted detail after it ("· 30 días") and an optional control at the right end. It can hold its content's loading, not-available and error states (§7.2), and keeps the data it has through a refetch. |
| `Select` *(not built)* | The native `<select>` with §7.1's look, in two heights: 36px in forms and page headers, 32px in a card's header. |
| `LoadingLine` *(not built)* | §7.2's "Cargando…" line with `aria-busy`. |
| `EmptyState` *(not built)* | §7.2's empty block. Inside a card it has no border. |
| `Field`, `FormError`, `MoneyInput`, `SearchSelect`, `MemberOptions` | Form fields (§7.1). |

A page doesn't draw its own card, select, loading line or empty block. When one of these doesn't fit, the
component gets a variant, written here first. Tables and grids keep their own frame (`ReportGrid`, lists).

Not built: the import row suggested by AI (`Sparkles` + "Propuesto", §2), which comes with M6.

Lists over 50 rows are virtualized (NFR-05).

---

### 7.1 Form fields
- Label above the control (`text-sm font-medium`); control `h-9 rounded-md border
  border-input bg-transparent px-3 text-sm`, focus ring per §5.
- An empty date field shows its text in `muted-foreground` until a date is chosen, because WebKit writes today's
  date there.
- Short fixed lists (currency, account kind) use a native `<select>` with the same styling:
  the macOS popup menu is the native feel (§1.4). Searchable or
  long lists use `SearchSelect` (a `Popover` with a `Command` inside). Its popover is named by the
  field's label, and "Sin resultados" is announced outside the list.
  A category is always chosen with `SearchSelect`, on every page *(not built)*. Accounts, members, currencies and other
  short lists stay native.
- `MoneyInput`: text input, `inputMode="decimal"`, right-aligned `tabular-nums`, the currency
  as text names it ("CLP"; "UF", never "CLF") as a `muted-foreground` suffix. Text goes to Rust as typed.
- Field error: `text-xs text-destructive` line under the control with the `CircleAlert` icon;
  control gets `aria-invalid` and `aria-describedby` to it. Server `ApiError.fields` map to
  the same place.
- Field hint: the control's `aria-describedby` names it, together with the error when there is one. So it does a line under two fields, for both, and what stands beside
  the control: `MoneyInput`'s currency, a count's unit. In this order: what stands beside it, the
  hint, the error.
- Form-level error (no field): `role="alert"` block above the footer, `CircleAlert` +
  `text-destructive` text from the code → copy map (§9, never the raw code).
  It goes away when the field or line it points to is no longer shown.
- **A refused save**: focus goes to the first field with a problem, in the
  form's order, whose message is read with it and is brought into view, whether the form or Rust
  found it. When focus is in that field already (Enter), its message is announced instead; so
  is a message that appears or changes under any field while it has focus. A refusal
  that names no field is announced and focus stays. Focus the user moved while Rust answered stays
  where they put it (§7.3 R6). A page's own target for a refusal wins.

### 7.2 States and feedback
- **Loading:** one `muted-foreground` "Cargando…" line with `aria-busy` on the region; no spinners in rows or tables.
- **In a card's place:** a loading or not-available block that stands where a card will be is drawn as a card (`bg-card`, border).
- **"Reintentar"** is `outline` everywhere, the sidebar included.
- **Empty:** a block with the Lucide `Inbox` icon in `muted-foreground` and inviting text pointing at the view's primary action (§9). No second primary button. Inside a card it has no border of its own.
- **Not yet available** (`NOT_IMPLEMENTED`, design Q12): never styled as an error, because nothing is wrong. `Hourglass` icon + "Aún no disponible" + "Esta función llega en una próxima versión.", all `muted-foreground`.
  - In a region (sidebar, page) it replaces the content, and the view's primary button is disabled.
  - In a dialog it is the form-level message, and the form stays open with its values.
- **Errors from an action outside a form** (delete, restore, loading more rows): Sonner `toast.error` with the same per-code text as §7.1's form-level error, with §7.1's `CircleAlert` in `destructive`.
- **It worked** (a file saved, a rule deleted): the plain Sonner default toast, with no icon.
- **Not yet available from an action outside a form** (an in-cell edit, a copy, a keyboard move answering `NOT_IMPLEMENTED`): Sonner default toast (never `toast.error`) with the `Hourglass` icon and "Aún no disponible" + "Esta función llega en una próxima versión."
- **Cell error popover** (an in-cell edit answering `VALIDATION`): a popover anchored under the cell (`bg-popover`, border, `shadow-md`, `text-xs`) with `CircleAlert` + the field message in `text-destructive`. It never takes focus (the input keeps it). The input has `aria-invalid` and `aria-describedby` pointing at it (as §7.1), so the message is read whenever focus returns to the input; the popover is `role="alert"` only when focus never left the input (Enter commit), so it is announced once either way. It closes when the edit is committed, cancelled, or its text changes.
- **One notice at a time**: the notices above the page header never stack. The launch banner (`pages/recurring.md`) comes first. The backup notice (`pages/settings.md`) shows once that banner is hidden, visited or empty, and waits while its answer is pending; a failed answer counts as no banner.
- **Hidden announcements** (a live region's text) follow the language: keep what was announced as data and write the words when drawing. Give the region an `aria-live`, not only `role="status"`: an open dialog hides from screen readers every region without one.
- **Undo toast:** Sonner default toast. The text says what happened ("Transacción eliminada"), with one `Deshacer` action and an 8 s duration.
  Undoing a deleted transaction says "Transacción restaurada", as any "It worked" toast.
  After an import (M5) `Deshacer` opens the undo preview (`pages/importar.md`) instead of undoing at once,
  because undoing one can delete transactions edited since. The preview stays reachable from
  Importar once the toast is gone.

### 7.3 Async results and focus (M4)

Every answer from Rust arrives after the user may have typed, moved, closed or navigated. Rules R1 to R13, in
[patterns/async-and-focus.md](patterns/async-and-focus.md), say who scrolls (R1 to R3), what a pending write locks (R4 to R6), which
late answers are dropped (R7 to R9) and where focus goes when its element disappears (R10 to R13). Focus never ends on the page body.
Every page specified from M4 on has the sections **Focus**, **Scrolling** and **Late results**, which apply these rules by number.

### 7.4 Dialogs

One style for every dialog, the backup dialogs included:

- **Title:** 16/24, 600 (`text-base font-semibold`, §3). **Surface:** `bg-popover`, the same as menus,
  with a border and `shadow-lg`.
- **Scrolling:** the dialog is bounded to the window. Its header and footer stay in view and the
  body scrolls between them.
- **"Cancelar"** is `outline`. While a write is in flight, §7.3 R4.

## 8. Charts

- Cash flow → bars above and below zero
  (in/out). Net worth → line.
- Every chart ships with: a table view of the same series, an `aria-label` summary,
  visible legend, tooltips reachable by keyboard. Two exemptions: a single-series chart
  needs no legend (its title names the series), and a chart whose every value is directly
  labelled in text needs no tooltip and, if it is itself a `<table>`, no separate table view.
- Series values arrive pre-computed from Rust; the UI renders only. Every number shown
  (tooltip, label, table) is a `display` string; there are no numeric axis tick labels,
  because they would need number formatting in TS. Plotted values arrive as Rust-computed
  signed `MoneyDto` plot values; the UI passes `Number(minor)` to the chart library as
  an opaque coordinate and does nothing else with it.
- Marks: bars 4px radius on the data end (single-segment bars; stacked segments are square),
  anchored to the baseline; 2px `card` gap between
  stacked segments; lines 2px; markers 8px with a 2px `card` ring; gridlines `border`,
  horizontal only, plus at most one 1px dashed `muted-foreground` vertical guide marking the
  focused point. Legend and labels use text tokens (`foreground`, `muted-foreground`), never
  the series color.
- **Tooltip size and placement**: the tooltip (`bg-popover`, border, `shadow-md`, `text-xs`) keeps its
  natural width, capped at the plot's (`w-max max-w-full`), inside a box that spans the plot area.
  It is anchored at `left: p%` and shifted by `translateX(-p%)`, where p is the focused point's
  place across the plot (a line's point scale: index ÷ (count − 1), 50 for a single point; a bar
  chart's band centre: (index + 0.5) ÷ count). So it always covers its point and never leaves the
  plot: left-aligned on the first point, centred in the middle, right-aligned on the last. Never
  `-translate-x-1/2` centring, which overflows at the edges. p is a layout fraction, not a money
  value (§8's coordinates rule is untouched).
- **No dual axes.** Two measures of different scale are two charts.

### 8.1 Chart palette

Categorical series take `chart-1`, `chart-2`, `chart-3` **in this order**, and a series
keeps its color wherever it appears (color follows the entity, never its rank). These are
**marks only, never text**. A chart needs at most three colored series; a fourth becomes a
different mark (a `foreground` line, as Flujo libre), a facet, or folds into "Otros" drawn
in `muted-foreground` — an "Otros" value Rust computes, never one summed in TS. A single-series chart uses the color of the entity it shows (for
example `chart-2` for spending).

| Token | Light | Dark | Hue |
|---|---|---|---|
| `chart-1` | `#178A98` | `#1BB3BA` | aqua |
| `chart-2` | `#5A3FA0` | `#745FDA` | violet |
| `chart-3` | `#CF6DCD` | `#EB88F4` | orchid |

Chosen to stay clear of the reserved colors: no green (`success`), red (`destructive`),
amber (`warning`) or rose (`brand`). What was measured, and the test that guards it:
[patterns/palette-measurements.md](patterns/palette-measurements.md).

Every mark is ≥ 3:1 against `card`, `background` and `popover` (WCAG 1.4.11). Marks are never
drawn on a `muted` fill (light `chart-3` on `muted` is 2.90:1, dark `chart-2` 2.92:1). The 1↔3 pair is just
above the colorblind floor band (6–8), so **identity is never color alone**: a visible legend on
every multi-series chart, position (in the cash-flow chart income is above zero and saving
below), the table view, and tooltips.

`scope-personal` is near `chart-2` in light (ΔE 9.8) and `chart-3` in dark (ΔE 10.0); that is accepted
because scope colors appear only in badges with an icon and a label, and a chart series never
carries scope meaning.

Use in code: chart configs reference the tokens as `color: "var(--chart-N)"`, never the
`theme: {light, dark}` form of `components/ui/chart.tsx` (its `.dark` selector never matches;
the app's dark mode is `prefers-color-scheme`). Tailwind utilities are `fill-chart-N`,
`bg-chart-N`.

---

## 9. Copy

- Spanish (es-CL) first, sentence case, verb-first buttons ("Nuevo", "Importar cartola").
- Errors say what happened and what to do; no raw error codes (UI maps `ApiError.code`).
- Empty states invite an action ("Importa tu primera cartola").
- Every text a person reads or hears, `aria-label` and the like included, comes from the i18n catalogues, in es-CL and en. Lint rejects hard-coded text.
- Two exceptions: the system message of a second copy of the app (`already_open_message`) and the reason in macOS's dialog when unlocking. macOS shows them, not the page, so their texts are in Rust, in the Mac's language: English if it is English, Spanish otherwise.
- Counts are grouped for the active language (1.234 in es-CL, 1,234 in en): write `{{count, number}}`, never a bare `{{count}}`. Money arrives formatted from Rust.
- Calculated percentages always show one decimal, written for the active language: 12,5 % in es-CL (no-break space before the sign), 12.5% in en (no space). Rust sends both texts and the UI picks one.
- **Dates** *(not built)* are written in words, in the active language, from the i18n catalogue. An ISO date
  (`2026-12-28`) is never shown.

  | Where | es-CL | en |
  |---|---|---|
  | Lists, tables, cards, menus and labels, in the current year | 28 dic | Dec 28 |
  | The same, in any other year | 28 dic 2025 | Dec 28, 2025 |
  | Inside a sentence, in the current year | 28 de diciembre | December 28 |
  | Inside a sentence, in any other year | 28 de diciembre de 2025 | December 28, 2025 |

  The current year is today's, not the shown period's. When the day changes, dates follow it (§7.3 R9).
  Three cases always write the year: Tasas de cambio, Importar, and a filter or caption that names a period.
  A date field shows what macOS shows, and files the app writes keep ISO dates.
- A column of dates is left-aligned with `tabular-nums`, and as wide as a date with its year.

---

## 10. Anti-patterns

- Red for ordinary expenses; rose for anything that isn't the brand mark.
- Color-only status; emoji as icons; icon-only buttons without `aria-label`.
- Remote fonts/CDNs; raw hex in components; money math in React.
- Pastel anchors as text, icons or marks on white; gradients; decorative shadows on in-flow cards.
- More than one primary button per view.
- A Tailwind palette colour (`bg-black/50`, `text-gray-500`) or a text size in brackets in a component. Lint rejects both *(not built)*.

## Pre-delivery checklist

- [ ] Only semantic tokens used; both appearances checked.
- [ ] Amounts `tabular-nums`, right-aligned, sign rules from §2.
- [ ] Every status/scope/variance has icon or text besides color.
- [ ] Full keyboard path; visible focus; Esc closes overlays.
- [ ] Reduced motion respected.
- [ ] Works at 1024×700.

## Decisions

The decision behind each rule above, by section. Rules with no row came with M1.

| Section | Rule | Decision |
|---|---|---|
| Palette | The whole section, unless a row below says otherwise | Design/DEC-1001 |
| Tokens | `input` | Design/DEC-1057 |
| Tokens | `focus-ring` | Design/DEC-1056 |
| Tokens | `member-a` | M3/DEC-219, Design/DEC-1001 |
| Tokens | `member-b` | M3/DEC-219, Design/DEC-1001 |
| Tokens | Each fill token has a `-foreground` pair for… | M3/DEC-219 |
| Money semantics | Refund (money back on an expense category, M5) | DEC-501 |
| Money semantics | Money in with no category yet (Importar, Reglas) | Design/DEC-1002 |
| Status & scope badges (icon + label, always) | "Hogar" keeps this icon and colour wherever it… | Design/DEC-1002, M5/DEC-513 |
| Member colours (M3) | The whole section, unless a row below says otherwise | M3/DEC-219, Design/DEC-1001, DEC-200 Q1 |
| 3. Typography | Hero figure | M8/DEC-822 |
| 3. Typography | A name inside a sentence sits on the… | Design/DEC-1016 |
| 4. Space, shape, elevation | Density | Design/DEC-1010, Design/DEC-1017 |
| 4. Space, shape, elevation | Elevation | Design/DEC-1016 |
| 4. Space, shape, elevation | Toggle groups | Design/DEC-1016 |
| 4. Space, shape, elevation | Popovers | Design/DEC-1016 |
| 4. Space, shape, elevation | Z-index | DEC-274 |
| 5. Layout & navigation | Grid pages scroll inside their grid | DEC-48, DEC-505 |
| 5. Layout & navigation | The sidebar never leaves the window | Design/DEC-1036 |
| Keyboard (NFR-11) | ⌘N | Design/DEC-1003, Design/DEC-1035 |
| Keyboard (NFR-11) | ⌘Z | Design/DEC-1003, DEC-502 Q4 |
| Keyboard (NFR-11) | Focus ring always visible on controls: `ring-[3px] ring-focus-ring`… | Design/DEC-1056, M9/DEC-967, Design/DEC-1064, Design/DEC-1070, Design/DEC-1055, DEC-66 |
| Keyboard (NFR-11) | No shortcut acts while locked; the lock screen has no skip link | M9/DEC-979 |
| 5.1 Text, hints and disabled controls | Text that does not fit | DEC-247, Design/DEC-1071, DEC-250 |
| 5.1 Text, hints and disabled controls | Explanatory hints | Design/DEC-1010, Design/DEC-1016, Design/DEC-1018, Design/DEC-1052 |
| 5.1 Text, hints and disabled controls | Several names in one row | DEC-256, DEC-259, M5/DEC-545, Design/DEC-1065, Design/DEC-1018, DEC-275 |
| 5.1 Text, hints and disabled controls | Which column gives way | DEC-253, DEC-257 |
| 5.1 Text, hints and disabled controls | Disabled with a reason | DEC-216 |
| 5.2 Onboarding | Joining | M8/DEC-822 |
| 5.3 Language toggle | The UI language (es-CL / en) is a… | DEC-16 |
| 5.3 Language toggle | Lock screen | M9/DEC-979 |
| 5.4 Pages and period stepper (M2) | Sidebar order | M4/DEC-115, M3/DEC-219, M5/DEC-513, DEC-505 Q15 |
| 5.4 Pages and period stepper (M2) | Sidebar footer | M4/DEC-115, M8/DEC-822 |
| 5.4 Pages and period stepper (M2) | Period stepper | Design/DEC-1055, Design/DEC-1016, Design/DEC-1058 |
| 5.4 Pages and period stepper (M2) | Headings | M9/DEC-967 |
| 5.4 Pages and period stepper (M2) | Window title | Design/DEC-1055 |
| 5.4 Pages and period stepper (M2) | Period helper | X-17 |
| 5.4 Pages and period stepper (M2) | Shared page rules | DEC-100 Q3 |
| 5.7 Lock screen | The whole section, and the window title while locked | M9/DEC-979 |
| 6. Motion | Dialogs enter with motion and close at once;… | Design/DEC-1031 |
| 7. Components | An off `Switch` has a `muted-foreground` border, darker… | Design/DEC-1011, Design/DEC-1057 |
| 7.1 Form fields | An empty date field shows its text in… | Design/DEC-1071 |
| 7.1 Form fields | Short fixed lists (currency, account kind) use a… | Design/DEC-1016 |
| 7.1 Form fields | Field hint: the control's `aria-describedby` names it, together… | Design/DEC-1016, M9/DEC-967 |
| 7.1 Form fields | Form-level error (no field): `role="alert"` block above the… | Design/DEC-1016 |
| 7.1 Form fields | A refused save | M9/DEC-967 |
| 7.2 States and feedback | In a card's place | Design/DEC-1016 |
| 7.2 States and feedback | "Reintentar" | Design/DEC-1016 |
| 7.2 States and feedback | Empty | Design/DEC-1016 |
| 7.2 States and feedback | Errors from an action outside a form | Design/DEC-1007, DEC-1016 |
| 7.2 States and feedback | It worked | Design/DEC-1007 |
| 7.2 States and feedback | One notice at a time | M9/DEC-963 |
| 7.2 States and feedback | Hidden announcements | M9/DEC-967 |
| 7.2 States and feedback | Undo toast | Design/DEC-1055, DEC-502 Q4 |
| 7.4 Dialogs | One style for every dialog, the backup dialogs… | Design/DEC-1006 |
| 8. Charts | Series values arrive pre-computed from Rust; the UI… | X-17 |
| 8. Charts | Tooltip size and placement | DEC-127, X-106 |
| 9. Copy | Dates | Owner, 2026-12-31 |
| 9. Copy | Two exceptions: the texts that macOS shows are in Rust | M9/DEC-972, M9/DEC-973, M9/DEC-979 |
| Money semantics | One minus sign | Owner, 2026-12-31 |
| 7.1 Form fields | A category is always chosen with `SearchSelect` (replaces the native list of DEC-55) | Owner, 2026-12-31 |
| 7. Components | `SectionCard`, `Select`, `LoadingLine`, `EmptyState`; a page doesn't draw its own | Owner, 2026-12-31 |
| Tokens | `overlay` | Owner, 2026-12-31 |
| 3. Typography | `text-table`, `text-hero` | Owner, 2026-12-31 |
| 10. Anti-patterns | Palette colours and bracketed text sizes | Owner, 2026-12-31 |
| 5.4 Pages and period stepper (M2) | Sidebar order, in three groups | Owner, 2026-12-31 |
| 5. Layout & navigation | The line above the footer | Owner, 2026-12-31 |
| Status & scope badges (icon + label, always) | Liquidado only where a status is chosen or compared | Owner, 2026-12-31 |
| Keyboard (NFR-11) | Only shortcuts that work are listed (⌘K and ⌘F left the table, replacing Design/DEC-1003 for them) | Owner, 2026-12-31 |
