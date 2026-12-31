# Mr Krabs — Design System (MASTER)

Global source of truth for the desktop UI (`apps/desktop`). Tokens live in
[`apps/desktop/src/index.css`](../../apps/desktop/src/index.css); this file explains
what they mean and how to use them.

**Page overrides:** when building a page, also check `design-system/mr-krabs/pages/<page>.md`.
If it exists, its rules override this file for that page; otherwise this file applies.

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

*(approved, Design/DEC-1001: every value in this section and in §8.1; no ADR, this file is the source)*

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
| `input` | `#7D9092` | `white / 35%` | The border of fields and outlined toggles, and the track of a switch that is off: 3:1 or more on every surface but `accent`, where a field shows its focus ring instead *(approved, Design/DEC-1057)* |
| `focus-ring` | `#045B5F` at 75% | `#ADDFE1` at 75% | Every focus ring and outline (§5). Lowest contrast 3.34:1 in light, 4.71:1 in dark, both on `accent` *(approved, Design/DEC-1056)* |
| `primary` | `#045B5F` | `#ADDFE1` | The single main action, the focus ring at 75% (§5), links, switches that are on, meters. Selection is `accent` |
| `brand` (Krab rose) | `#C55054` | `#E1AFAD` | Active-nav marker, onboarding art. **Never text, never amounts** |
| `success` (positive) | `#1B6628` | `#ACE1AF` | Income, under budget, reconciled, synced |
| `destructive` (negative) | `#A50D1C` | `#FC9490` | Over budget, errors, destructive actions |
| `warning` | `#7D4A09` | `#F3BD5C` | Bill outside expected range, card near limit, sync conflict |
| `scope-personal` | `#822782` | `#E1ADDF` | Personal scope badge |
| `scope-household` | `#036958` | `#79D1BE` | Household scope badge |
| `member-a` | `#AC40AB` | `#B94DB8` | First member's mark (dot, bar). **Marks only, never text** — see Member colours *(rule: M3/DEC-219; value: Design/DEC-1001)* |
| `member-b` | `#3A4278` | `#8F9EEF` | Second member's mark. **Marks only, never text** *(rule: M3/DEC-219; value: Design/DEC-1001)* |

Each fill token has a `-foreground` pair for text placed on it (white in light,
`#0F1A1C` in dark).
Mark-only tokens (the member colours) have no `-foreground` pair: no text is ever placed on them
*(approved, M3/DEC-219)*.

**Contrast (WCAG):** every text color above is ≥ 4.5:1 on `background`, `card`, `popover`,
`muted` and `accent` in its mode (lowest: `scope-household` on `accent` in light, 4.56:1), and so is text on each fill. `brand` is
≥ 3:1 on all of them (non-text). `apps/desktop/src/chart-palette.test.ts` ("text contrast")
enforces it.

### Money semantics

| Kind | Rendering |
|---|---|
| Expense | `foreground`, leading `−` |
| Income | `success`, leading `+` |
| Refund (money back on an expense category, M5) | `foreground`, leading `+`, with a visible "Devolución" — not `success`: it lowers an expense, it is not income (DEC-501; `pages/transactions.md`) |
| Money in with no category yet (Importar, Reglas) | `foreground`, leading `+`: until it has a category it may be income or a refund (Design/DEC-1002) |
| Transfer between own accounts | `muted-foreground`, `⇄` icon, no sign — never styled as spending (FR-TX-02) |
| Over budget | `destructive` + alert icon + "excedido" text |
| Out-of-range bill | `warning` + alert icon + "Fuera de rango" |
| Report grids and tiles (M2) | `foreground` for every plain amount, `display` as received (state cells keep their state color: `VarianceCell`, "déficit"): the row's section or the tile's caption names the kind, so income is not `success` there. A credit (a negative actual in an expense category, or a negative expense total; never a Planificado or Diferencia cell) adds a visible `text-xs text-muted-foreground` "crédito" (`pages/budget.md`). |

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

"Hogar" keeps this icon and colour wherever it names a scope, the scope of a rule (Reglas) and of a
saved format (Importar) included *(approved, Design/DEC-1002)*. Their other scope, "Solo en este
Mac" (`Laptop`), is `muted-foreground` *(M5/DEC-513)*.

### Member colours (M3)

*(approved, M3/DEC-219; the values and the figures below, Design/DEC-1001)* A household has exactly two members (DEC-200 Q1); each holds one of two
colours, `member-a` or `member-b` (on the wire `MemberDto.color` is `member_a` / `member_b`, C0's
field; a household created before M3 may answer `null`, drawn as `member-a`). The colour is a
**mark only**: an 8px dot (`size-2 rounded-full`) before the member's name, or a 3px bar at the
start of a row. It is never text, never a fill behind text, never a chart series in M3. **Member
identity is never colour alone**: the dot always sits next to the member's name, and where there
is no room for the name, its initial plus a visually hidden full name. Choosing the colours is in
Ajustes → Hogar (`pages/settings.md`).

Measured 2026-12-24 (WCAG 2.x contrast; OKLab ΔE ×100, as §8.1):

| Check | Light (`card` / `background`) | Dark (`card` / `background`) |
|---|---|---|
| `member-a` contrast | 5.15 / 5.15 | 3.62 / 4.07 |
| `member-b` contrast | 9.42 / 9.42 | 6.24 / 7.01 |
| ΔE `member-a` ↔ `member-b` | 22.2 | 19.3 |
| ΔE to nearest status or brand colour | 15.7 (`member-a`↔`brand`) | 16.7 (`member-b`↔`brand`) |
| ΔE to nearest scope, primary or chart colour | 8.5 (`member-b`↔`chart-2`) | 13.2 (`member-b`↔`scope-personal`) |

Every mark is ≥ 3:1 on `card`, `background` and `popover` (WCAG 1.4.11), also on `muted`
(lowest 3.20:1). On a hovered row (`accent`) dark `member-a` drops to 2.35:1, which is accepted
because its name is always beside it *(approved, Design/DEC-1001)*. Two-member colours are hard to keep clear of the twelve colours already taken;
the closeness to `chart-1`/`chart-2`, the scope colours and `primary` — kept at ΔE ≥ 8, a floor
the test enforces *(approved, M3/DEC-219)* — is accepted because a
member dot always carries the name, a scope badge always carries its icon and label (§2), and no
M3 chart has a series per member. Colour-blind separation of `member-a` from `member-b` is not
relied on for the same reason.

**What guards it.** `apps/desktop/src/chart-palette.test.ts` ("member tokens", "member colours")
fails when either token is missing in a mode, is not `#rrggbb`, is below 3:1 on
`card`/`background`/`popover`, equals any status, brand, primary, scope or chart colour, is within
ΔE 15 of a status or brand colour or of the other member, within ΔE 8 of a scope, primary or
chart colour, below 3:1 on `muted`, is declared anywhere but the two `:root` rules, or is not mapped in `@theme`
(`bg-member-a`, `bg-member-b`). Re-measure this table when a value changes.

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
| Table cell | 13 / 18.57 (`text-sm`'s ratio) | 400 | `text-[13px]` |
| Body (default) | 14 / 20 | 400 | `text-sm` |
| Section title, dialog title (§7.4) | 16 / 24 | 600 | `text-base font-semibold` |
| Page title | 20 / 28 | 600 | `text-xl font-semibold` |
| Hero figure (net worth, cash flow; the pairing code, `pages/vincular.md`, *approved, M8/DEC-822*) | 28 / 36 | 600 | `text-[28px] font-semibold tabular-nums` |

A name inside a sentence sits on the sentence's baseline, with or without a member dot *(approved, Design/DEC-1016)*.

Minimum 12px anywhere. Body is 14px — between macOS native (13) and the web minimum (16).

---

## 4. Space, shape, elevation

- **Spacing:** 4px grid. Component gaps 8/12/16; section gaps 24/32.
- **Density:** table rows 36px; rows with two lines at least 52px *(approved, Design/DEC-1010;
  Importar keeps the heights its spec states, and Transacciones its 36px, Design/DEC-1017)*; page header row 44px; sidebar 240px; min window 1024×700.
- **Radius:** `--radius: 0.5rem` (8px) — controls `rounded-md`, cards `rounded-lg`.
- **Elevation:** borders separate in-flow content. Shadows only for floating layers:
  popover/menu `shadow-md`, dialog `shadow-lg`. Max two floating layers at once. In-flow
  controls (buttons, toggles, switches, fields) have no shadow; the lens switcher's pressed item (§5.1) is the one
  exception *(approved, Design/DEC-1016)*.
- **Toggle groups:** at least 8px between an item's label and its border. A group as wide as its
  content never squeezes its items *(approved, Design/DEC-1016)*.
- **Popovers** never leave the window: the list inside shrinks and scrolls *(approved, Design/DEC-1016)*.
- **Z-index:** content 0 · sticky header 10 (grid corners, where a sticky row crosses a
  sticky column, 11) · sidebar 20 · popovers drawn inside a cell, a plot or a form 40 · dialog 50 ·
  menus and `Popover` 50 (they open after the dialog they belong to, so they show above it) ·
  tooltip 60 · toast 100. A tooltip shows above the dialog it sits in *(approved, DEC-274)*.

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
│ Categorías           │                                          │
│ Importar             │                                          │
│ Recurrentes          │                                          │
│ Patrimonio           │                                          │
│ Liquidar cuentas     │                                          │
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
- **Grid pages scroll inside their grid (DEC-48).** On grid pages (Presupuesto, Calendario,
  Categorías; from M5 also Revisar importación, `pages/importar.md`, DEC-505) the content is bounded to the window: the page header row stays put (and any
  notice above the grid, as `pages/budget.md` says), and the grid's region fills the rest of the
  window's height and scrolls inside itself on both axes, so its sticky header row, first column
  and bottom rows hold and long grids virtualize (§7). The window itself does not scroll on these
  pages. Every other page
  keeps window scroll.
- **The sidebar never leaves the window**, on any page: the brand and lens switcher stay at its top
  and the footer (Ajustes, ES/EN) at its bottom. Between them the menu and the accounts scroll
  together, as one block *(approved, Design/DEC-1036)*. The sketch's two rules mark where that
  block starts and ends; they are not drawn.

### Keyboard (NFR-11)

| Shortcut | Action |
|---|---|
| ⌘K | Command palette. **Not built**, no milestone (Design/DEC-1003) |
| ⌘N | New transaction (Design/DEC-1003). In Transacciones, what "Nuevo" does; from another page it goes to Transacciones, with no filter added, and opens the dialog there *(approved, Design/DEC-1035)* |
| ⌘1 / ⌘2 / ⌘3 | Lens: Personal / Household / Combined |
| ⌘F | Focus search. **Not built**, no milestone: no view has a search yet (Design/DEC-1003) |
| ↑ ↓ / Enter / Esc | Move in tables / open / close |
| ⌘Z | Undo (Design/DEC-1003): runs the `Deshacer` of the most recent undo toast still showing (a delete, import or archive, FR-TX-08, FR-IM-05); with none showing it does nothing. For an import, that action opens its undo preview and undoes nothing by itself (DEC-502 Q4, §7.2). Actions that show no undo toast (a category delete) are not undoable and leave an earlier toast's undo in place |

Focus ring always visible on controls: `ring-[3px] ring-focus-ring` (Tailwind `focus-visible:`). `focus-ring` is
`ring` at 75%, 3:1 or more on every surface, and `index.css` is the only place that sets its strength
*(approved, Design/DEC-1056)*.
A native `<select>` draws the same ring as an outline, by one rule in `index.css`, because WebKit
drops its shadow *(approved, M9/DEC-967)*. So does a date field, while its day, month or year has focus: WebKit
puts the focus on that part, not on the field *(approved, Design/DEC-1064)*.
A checkbox and a radio button draw it as an outline too *(approved, Design/DEC-1070)*.
**Skip link:** the first stop of the Tab key is "Ir al contenido", an `outline` button at the top left
(8px from each edge, above the sidebar), seen only while it has focus. It moves focus to the page's title. The first screen, loading and
start errors have none *(approved, Design/DEC-1055)*.
A page title that takes focus programmatically (`h1 tabIndex=-1`) is not a control and shows
no ring (`focus-visible:outline-hidden`; forced-colors mode still draws its outline) (DEC-66).

---

### 5.1 Accounts sidebar
- Section header "Cuentas" (`text-xs font-medium text-muted-foreground`) with a ghost icon
  button `Plus` (`aria-label` "Nueva cuenta"). Not a primary button (the view's primary is
  the view's own, §5).
- Accounts are grouped by kind, in this order, empty groups hidden; group caption `text-xs
  text-muted-foreground`:
  1. Bancos y efectivo — checking, cuenta_vista, savings, cash
  2. Tarjetas de crédito — credit_card
  3. Créditos — loan, mortgage
  4. Inversiones — investment
  5. Otros — other_asset, other_liability
  Within a group, rows keep the order `account_list` returns.
- Row (32px): name left (`text-sm`, truncate), balance right (`MoneyDto.display`
  as received, `tabular-nums`, `foreground`; no sign styling — a balance is not an expense).
  A personal account shows the `User` icon in `scope-personal` with a visually hidden
  "Personal" label. An edit button (ghost icon `Pencil`, `aria-label` "Editar {name}") is
  in the tab order and visible on row hover or focus.
- **Card rows (M4, `pages/cards.md`):** a `credit_card` row's name is a link to its card page
  (`/cards/{accountId}`), `text-foreground`, underline on hover and focus, with §5's active style
  on the row while that page is shown. A card's USD section (its own USD `credit_card` account,
  the two linked by `linkedAccountId`, DEC-102 Q4) keeps its own row, right under its card; its
  link opens **the CLP card's page** (`/cards/{clpAccountId}`), where the section is shown.
  While that card is archived it has no page, so the row opens the section's own *(X-119; approved,
  Design/DEC-1004)*. A
  USD card linked to no CLP card is a card of its own and opens its own page. Other account rows
  are unchanged (they have no page in M4). While the CLP card's page is shown only the CLP row
  takes the active style and `aria-current="page"`; the USD row stays plain. *(approved, M4/DEC-115)*
- Archived toggle: ghost small button at the end of the section, "Mostrar archivadas" /
  "Ocultar archivadas"; its text is its state, so it has no `aria-pressed` *(approved, M9/DEC-967)*. Archived rows: name in `muted-foreground` plus the
  `Archive` icon with a visually hidden "Archivada" label.
- **Desarchivar** *(X-118; approved, Design/DEC-1004)*: the
  account dialog of an archived account shows "Desarchivar" ("Unarchive") in Archivar's place, a
  ghost button in the default text colour (it is not destructive). It brings back that account
  only, without confirmation. An archived card takes no payment until then.
- Empty: "Crea tu primera cuenta" text and an outline small button "Nueva cuenta".
- Editar cuenta opens on Nombre, once the account arrives, unless the user moved focus meanwhile
  *(approved, Design/DEC-1071)*.
- **Focus after the account dialog** *(X-109; approved, Design/DEC-1004)*: a cancel returns to the button that
  opened it (§7.3 R11 b). After a save, once the list shows the result, focus goes to that
  account's edit button (R6); after an archive that hides the row, to the next row's, else the
  previous row's, else the header's "Nueva cuenta" (R11 a). While a save or an archive is in
  flight, all the dialog's buttons are locked and it cannot close (R4).
- **Accounts follow the lens** *(approved, M3/DEC-219)*: the list asks `account_list` for the
  active lens's `view` (Mío: my personal accounts and my "Por cobrar"; Hogar: household accounts;
  Todo: every account on this Mac). With two members, a personal row shows the owner's mark
  before the `User` icon: the member dot (Member colours, §2), then the owner's initial as text
  (`text-xs font-medium text-muted-foreground`, never in the member colour; `aria-hidden`), then
  a visually hidden (`sr-only`) "de {nombre}", so identity is never colour alone (§2). The
  initial is the first letter of `displayName` as typed, upper-cased; when both members' initials
  are the same, both rows show the first two letters. With one member there is no mark (DEC-214) *(approved, M3/DEC-219)*. Receivable
  accounts ("Por cobrar", `AccountDto.systemRole = receivable`) are listed under Otros like any
  `other_asset` and have no edit button (core creates and names them, DEC-201 Q5).
- **Text that does not fit** *(approved, DEC-247)*: a name (account, description, category,
  member) truncates with "…" and, when truncated, shows its full text in a tooltip (`bg-popover`,
  border, `shadow-md`, `text-xs`) on hover and on focus of its row's controls. The tooltip stays at
  least 8px from the window's edge *(approved, Design/DEC-1071)*. An amount
  (`MoneyDto.display`, "mi parte {monto}") never truncates: the amount column of a list grows to
  its widest rendered amount (never below its base width), taking space from the name columns, or
  the share line wraps under the amount. In the sidebar, the edit button takes no width until its
  row is hovered or holds focus (it stays in the tab order), so the name gets that space
  *(approved, DEC-250)*.
- **Explanatory hints** *(approved, Design/DEC-1010)*: a short text that explains a word or an amount
  already shown ("Esperado: {monto}", what "crédito" means) uses the same tooltip, never the native
  `title`, and opens on hover and on keyboard focus. In a row with a focusable control, that
  control's focus opens it; otherwise the text itself is a tab stop *(approved, Design/DEC-1016)*.
  On keyboard focus a row still shows one tooltip: its cut names, then its hints, one per line
  *(approved, Design/DEC-1018)*. In the report grids (Calendario, Presupuesto) only the focused cell
  that holds "crédito" opens its explanation, above that word *(approved, Design/DEC-1052)*.
- **Several names in one row** *(approved, DEC-256, DEC-259)*: the pointer shows only the
  tooltip of the name under it. Keyboard focus on the row shows one tooltip listing every cut
  name in it, one per line, each labelled by its column ("Categoría: …") where the list has
  column headers, above the first cut name (a rule's two-line sentence in Reglas and every
  cut text of Recurrentes' rules and suggestions' frequency open it below, so the focused name stays visible: M5/DEC-545, Design/DEC-1065); a row with a single cut name shows that name alone.
  A row's hints follow its names in the same tooltip (above, Design/DEC-1018).
  Escape closes it. Focus in a form field of the row (input, select, textarea, checkbox
  included) opens no tooltip and closes an open one, so typing is never covered; the names
  show on hover *(approved, DEC-275)*.
- **Which column gives way** *(approved, DEC-253, DEC-257)*: in a list with a description, the
  category and account columns truncate first; the description column never goes below 9rem, so
  a few letters and "…" stay visible beside its marks.

#### Lens switcher (M3)

*(approved, M3/DEC-219)* — ruled by DEC-203 Q10; the views by DEC-200 Q2.

- **What it is:** the lens is the view every report and list reads (M2/DEC-30 Q9, extended by
  DEC-200 Q2): **Mío** = `personal`, **Hogar** = `household`, **Todo** = `combined`
  ("Mío | Hogar | Todo", en "Mine | Household | All"). docs/03 says what each includes.
- **Where:** a `ToggleGroup` (`type="single"`, size sm, full sidebar width; three items, equal in
  Spanish, each as wide as its label needs in English *(approved, Design/DEC-1030)*) at
  the top of the sidebar, under the brand mark and above the nav (§5's sketch). The group's
  `aria-label` is "Vista" / "View". It is Radix `ToggleGroup type="single"` as installed: the root
  is `role="radiogroup"` and each item `role="radio"` with `aria-checked` (no `aria-pressed`), plus
  `aria-keyshortcuts` ("Meta+1", "Meta+2", "Meta+3"); its tooltip reads "Mío (⌘1)" etc. One item
  is always pressed: clicking the pressed item does nothing (the group is never empty).
- **Look** *(approved, DEC-221; DEC-224)*: the group sits on the sidebar's `muted` surface. The
  pressed item is `bg-background text-foreground shadow-xs font-medium` with a 2px `foreground`
  bar under its label (DEC-224); the other items are `text-muted-foreground` on the sidebar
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
  household accounts (M2/DEC-30 Q9).
- **Which pages read it:** Resumen (and its Próximos card), Transacciones, Presupuesto,
  Calendario, Patrimonio and the accounts list above. Categorías, Recurrentes, Tasas de cambio,
  card pages, Liquidar cuentas, Ajustes and, from M5, Importar and Reglas are lens-independent and say so in one line of their
  spec (**Lens (M3):**); the switcher stays usable there and changes what the next lens page shows.
- **Not a filter line:** the lens is not URL state and shows no "Filtrado por" line; the pressed
  item is the only indicator, and a page title never repeats it.

**Focus**

One target per case *(approved, M3/DEC-219)*:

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

**Disabled with a reason** *(approved, DEC-216)*: an `aria-disabled` control whose reason shows
as a visible line (budget's Copiar in Todo, settle-up's Saldar and Registrar reembolso) names
that line with `aria-describedby`, so a screen reader reads the reason with the control.

**Scrolling**

- The switcher is fixed at the top of the sidebar; the menu and the accounts scroll together
  under it (§5) *(approved, Design/DEC-1036)*. A switch scrolls nothing itself: window pages and grid regions keep their scroll
  position (R1) unless the swap to "Cargando…" makes the content shorter, which clamps it; the
  position is not restored when the answer arrives *(approved, M3/DEC-219)*.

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
rendered in each lens (M9/DEC-903 Q8).

**Copy (es-CL / en)**

| Key | es-CL | en |
|---|---|---|
| group label | Vista | View |
| mine | Mío | Mine |
| household | Hogar | Household |
| all | Todo | All |
| tooltip | {lente} (⌘{n}) | {lens} (⌘{n}) |
| account owner (hidden) | de {nombre} | owned by {name} |

#### Account dialog: Ámbito and Visibilidad (M3)

*(approved, M3/DEC-219)* — X-205 (builder U1 `feat/ui-lens-members`, DEC-204); FR-PV-01, DEC-203
Q11.4. Data: `account_create` / `account_update` with `AccountInput.scope?` and
`AccountInput.visibility?` (omitted: Rust's defaults, household `shared_full`, personal
`shared_summary`); `AccountDto.scope` / `AccountDto.visibility`.

- **Order:** in the M1 account dialog, after Moneda: Ámbito → Dueño (below) → Visibilidad. Each is
  a native `<select>` (§7.1: short fixed list), label above.
- **Ámbito:** "Hogar" (`household`) | "Personal" (`personal`), preset "Hogar" on a new account.
  Edit shows the stored scope. Changing it on an account with shared entries is Rust's
  `CONFLICT` (DEC-203 Q11.4), shown as the form-level message with the copy of
  `pages/transactions.md` ("account scope conflict"); archiving stays possible.
- **Visibilidad:** shown only while Ámbito is "Personal": "Privada" (`private`) | "Resumen
  compartido" (`shared_summary`) | "Completa" (`shared_full`), preset "Resumen compartido" on a new
  account (FR-PV-01's default, Rust's). Edit shows the stored visibility; changing it is allowed
  (what leaves the device is decided at send time, ADR-0012). Under it, a `text-xs
  text-muted-foreground` line (the select's `aria-describedby`) explains the chosen option. With
  Ámbito "Hogar" the field is not rendered and `visibility` is omitted (a household account is
  `shared_full`).
- Shown with one member or two (the setting matters once a second Mac joins, M7/M8).
- Receivable ("Por cobrar") accounts never open this dialog.

**Focus**

- Changing Ámbito to "Hogar" removes Dueño and Visibilidad while focus stays on Ámbito; to
  "Personal" adds them after it, focus staying on Ámbito. `CONFLICT`: as Dueño below (focus stays
  on Guardar, message announced).

**Scrolling**

- §7.4's rule, so "Guardar" is visible at 1024×700 *(approved, DEC-222)*.

**Late results**

- Nothing is asked while the fields change; save in flight: R4, R5.

**Accessibility (axe):** the account dialog's Vitest tests include an axe check with Ámbito
"Personal" and Visibilidad shown (M9/DEC-903 Q8).

| Key | es-CL | en |
|---|---|---|
| scope | Ámbito | Scope |
| scope household / personal | Hogar / Personal | Household / Personal |
| visibility | Visibilidad | Visibility |
| visibility options | Privada / Resumen compartido / Completa | Private / Shared summary / Full |
| private hint | Tu pareja no ve esta cuenta. | Your partner doesn't see this account. |
| summary hint | Tu pareja ve solo el saldo. | Your partner sees the balance only. |
| full hint | Tu pareja ve el saldo y los movimientos. | Your partner sees the balance and the transactions. |

#### Account dialog: Dueño (M3)

*(approved, M3/DEC-219)* — ruled by DEC-201 Q4 (with two members the account form has an owner; I
enter my partner's accounts) and DEC-203 Q11.4. Data: `account_create` / `account_update` with
C0's `AccountInput.ownerMemberId?` (personal accounts; omitted means me); `AccountDto.ownerMemberId`.
Builder: U1 `feat/ui-lens-members` (DEC-204).

- **Dueño:** in the M1 account dialog, after Ámbito, a native `<select>` "Dueño" listing both
  members (me first, "(tú)" after my name), preset to me on a new account. Shown only with two
  members and only while Ámbito is personal; a household account has no owner field.
- **Edit:** shows the stored owner. Changing the owner or the scope of an account with shared
  entries is Rust's `CONFLICT` (DEC-203 Q11.4), shown as the form-level message with the copy of
  `pages/transactions.md` ("account scope conflict"); archiving stays possible.
- Receivable ("Por cobrar") accounts never open this dialog (they cannot be edited by hand).

**Focus**

- Dueño is one tab stop after Ámbito; changing Ámbito to household removes it while focus stays
  on Ámbito. `CONFLICT`: focus stays on Guardar and the message is announced (`role="alert"`).
  Save and cancel follow the M1 dialog (R6, R11 b).

**Scrolling**

- As Ámbito and Visibilidad above *(approved, DEC-222)*.

**Late results**

- Members load with `app_bootstrap`; until it answers the field is not rendered
  and Guardar is `aria-disabled` (as the split editor, `pages/transactions.md`). Save in
  flight: R4, R5.

**Accessibility (axe):** the account dialog's Vitest tests include an axe check with two members
and Dueño shown (M9/DEC-903 Q8).

| Key | es-CL | en |
|---|---|---|
| owner | Dueño | Owner |
| me suffix | (tú) | (you) |

### 5.2 Onboarding
- Full window on `background`; one centered `card` (max-w-md, border, no shadow, p-6).
- Brand mark (`/favicon.png`, 40px) above the page title "Te damos la bienvenida a Mr Krabs"
  (`text-xl font-semibold`) and a one-line `muted-foreground` description.
- Fields stacked, 16px apart; one primary full-width button "Comenzar".
- **Joining** *(approved, M8/DEC-822)*: under "Comenzar", 24px apart and after a `border` line, "¿Tu hogar ya está en otro Mac?" (`text-sm text-muted-foreground`; en "Is your household already on another Mac?")
  and a full-width `outline` button "Unirme a un hogar" ("Join a household"). It changes the card's content to the steps of `pages/vincular.md`; "Volver" ("Back") returns with what was typed still there, and focus on that button.

### 5.3 Language toggle
- The UI language (es-CL / en) is a per-device preference (DEC-16). It defaults to the household's locale, is kept on this device only, and is never synced. Money keeps the es-CL format, and category names stay as seeded.
- **Sidebar footer:** a small `ToggleGroup` with two items, `ES` and `EN`, in the sidebar's footer, right-aligned (`text-xs`, ghost, no fill on the inactive item). The group's `aria-label` is "Idioma" in es-CL and "Language" in en. Each item's accessible name is the full language name ("Español", "English"), and the item labels are not translated.
- **Onboarding:** the same group, as a top-right ghost control above the card, so the language is chosen before any typing.
- It switches at once (no reload, no confirmation, no toast), and keyboard focus stays on the toggle.
- Not in the page header row.

### 5.4 Pages and period stepper (M2)
- **Sidebar order** (Lucide icon): Resumen (`LayoutDashboard`) · Transacciones
  (`ArrowLeftRight`) · Presupuesto (`Table2`) · Calendario (`CalendarDays`) · Categorías
  (`FolderTree`) · Importar (`FileInput`) · Recurrentes (`Repeat`) · Patrimonio (`Landmark`) ·
  Liquidar cuentas (`HandCoins`) · Tasas de cambio (`Coins`). Items use §5's active style
  *(approved, M4/DEC-115, M3/DEC-219, M5/DEC-513)*. Reglas (`pages/reglas.md`) has no item: it opens
  from Importar and Categorías (DEC-505 Q15). There is no Reportes page.
- **Sidebar footer:** Ajustes (`Settings`), a ghost icon button with `aria-label` "Ajustes", then the
  language toggle (§5.3). While its page is shown, Ajustes takes §5's active style as far as an icon
  button can: the `accent` fill and `aria-current="page"` (no brand marker, which belongs to nav
  rows) *(approved, M4/DEC-115)*. While a Mac is paired, the sync status is at the left end of this row (§5.6) *(approved, M8/DEC-822; not built)*.
- **Period stepper** (Presupuesto, Calendario, Resumen, Patrimonio): in the page's header row, a
  ghost icon button `ChevronLeft` ("Mes anterior" / "Año anterior"), the period label as a
  ghost button (`text-sm font-medium`, min-width 176px, centered; month name and year in
  the UI language, e.g. "Noviembre 2026"), and `ChevronRight` ("Mes siguiente" / "Año
  siguiente"). The label button's accessible name starts with the period it shows: "{período}, período
  actual" while that is the current one, else "{período}, ir al período actual ({período actual})"
  *(approved, Design/DEC-1055)*. It is `aria-disabled` (never the native `disabled`, which would drop focus) while the current
  period is shown, with no hover fill *(approved, Design/DEC-1016)*, but its text stays at full strength: it is the page's
  period, not only a control. On another period a `muted-foreground` `Undo2` (16px, decoration only) stands
  8px after the text, which stays centered; the control never changes width *(approved, Design/DEC-1058)*. While the page is not
  available it is dimmed to 50%, without the arrow. A visually hidden `aria-live="polite"`
  region announces the new period after every step. Month and weekday names come from the
  i18n catalogue (es-CL and en), never from hand-written formatting.
- **Shared period:** one month, kept per window across Presupuesto, Calendario, Resumen and
  Patrimonio.
  A year view (Presupuesto's "Año") shows that month's year and steps it by a year, keeping
  the month number.
- **Headings:** a page has one `h1`, its title; its sections, and the sidebar's "Cuentas", are `h2` *(approved, M9/DEC-967)*.
- **Window title:** the document's title is "{título de la página} · Mr Krabs", in the words and language on
  screen (a card page gives the card's name). Loading, start errors and the first screen keep "Mr Krabs".
  `PageTitle` sets it *(approved, Design/DEC-1055)*.
- **Page header row** (44px): page title (§3) on the left, the page's controls after it,
  the page's single primary button last (if it has one). No page has a second toolbar, stepper or primary above it.
- **Period helper** (X-17): one tested module, `apps/desktop/src/lib/period.ts`, holds the
  only calendar arithmetic in TS — previous/next month or year, the 12-month window ending at
  a month, a month's first and last civil day — used **only to build query inputs**; Rust
  still validates every period and date. It never touches money and never formats a
  percentage (those arrive as `PercentDto.display`, §9).
- **Shared page rules** (matrix, calendar and dashboard pages in `pages/`): row semantics,
  sticky rules, section rows, drill-down, credits and the other-currency notes
  (converted / no rate, DEC-100 Q3) are specified once in `pages/budget.md` and reused.

### 5.5 Two Macs (M7)

*(approved, M7/DEC-713 to DEC-715 and DEC-717)*. What the other Mac may see is ruled by M7/DEC-704, DEC-706 to DEC-708 and ADR-0012; this section says how it looks.
{nombre} is always the other member's name.

#### Conflictos in the sidebar

- **Place:** the last nav item, after Tasas de cambio (added to §5.4's order; its page is lens-independent, as those §5.1 lists), so nothing above it moves when it comes or goes. **Icon:** `TriangleAlert` in
  `warning` (§2: "sync conflict"), the only coloured icon in the nav. The label is ordinary text and the active style is §5's.
- **Shown only while a conflict is open** (DEC-708). When the last one is resolved it goes at once, also from its own page, which stays
  (`pages/conflictos.md`). If it held focus, focus moves to the page title (§7.3 R11 d).
- **Count:** at the right end of the row, `text-xs font-medium tabular-nums text-foreground` in a pill with a border (`rounded-full border
  px-1.5`), no fill; over 99 it reads "99+". Each possible duplicate counts as one. The link's accessible name is "Conflictos, {n} sin
  resolver". A change of the count announces nothing.

#### An account the viewer can't see

A shared expense or a payment between members can use an account the other one may not see (DEC-704 Q4). With two members it is always the
other one's, so its label says whose it is: "Cuenta de {nombre}". *(approved, M7/DEC-713 and DEC-715)*

- **Look:** `EyeOff` (14px, `aria-hidden`) and the label, both `muted-foreground`, wherever an account name shows. It truncates as any
  account name. Its hint: "Solo {nombre} ve cuál es." (§5.1 explanatory hints).
- **It never says which account it is,** not even when this Mac shows that account's balance in the sidebar.
- **Transacciones:** in Cuenta, or as the other side of a transfer. The account filter doesn't list it; the entry shows under "Todas las
  cuentas" and the other filters. In the CSV, Rust writes "Cuenta de {nombre}" in Cuenta or Otra cuenta.
- **The dialog of a shared expense:** a `text-sm text-muted-foreground` line at the top says what can be changed here. Fecha, Descripción,
  Nota and Categoría are the usual fields (DEC-706 Q8). Cuenta, Monto and Partes are plain text, not disabled fields. There is no type
  group, Compartir or "Eliminar": none of them could be saved.
- **Only the friends' part hidden** *(approved, M7/DEC-722)*: the partner shared an expense with a friend and paid from an account this Mac
  has, but their "Por cobrar" isn't here. The dialog is the same, with the same four fields; Cuenta shows the account's name, and the line at
  the top is "Lo que deben los amigos de este gasto se lleva en el Mac de {nombre}. Aquí puedes cambiar la fecha, la descripción, la nota y la
  categoría; lo demás se cambia en el Mac de {nombre}." Its row in Transacciones doesn't change.
- **The read-only summary** (a purchase in cuotas, a reimbursement): no "Eliminar", and a line that says where it can be deleted. **A payment between
  members** can be deleted from any Mac that sees one of its accounts (DEC-712): it keeps "Eliminar" and says it moves both balances.
  A deleted one is recorded again, never restored, so its toast has no "Deshacer".
- **Liquidar cuentas** names people, not accounts, so its cards don't change. A friend's group under the partner has "Registrar reembolso"
  `aria-disabled`, described by a line under it, as that page does, once this Mac no longer has that member's accounts whole; until then it works as before.
- **Próximos** (`pages/dashboard.md`): a cuota on a hidden card isn't listed in any lens. That list is of what is paid from the accounts seen here; the
  purchase itself is in Transacciones.
- **Undoing an import** (`pages/importar.md`): an entry that now uses a hidden account blocks the undo, with its reason among that preview's.

#### The partner's balance-only account

A partner's account of which this Mac has only the name, the balance and that balance's date (DEC-707 Q11). **Rust says which accounts these are; the setting
alone doesn't**. "Resumen compartido" is the default of every personal account, and until the partner's Mac has confirmed it has the whole account (or with no second Mac
at all) this one still has everything (M7/N-703): such an account keeps its row, its edit button, its place in pickers and Patrimonio, as before M7. The partner's
"Por cobrar" is `shared_summary` too (DEC-211) and follows the same rule: as before, both members' count in Patrimonio while this Mac has them whole, and once it has only
the balance it is one of the accounts left out (an override of `pages/net-worth.md`).

- **Row** (§5.1), in its usual group, in the lenses that show the partner's accounts (Todo): two lines, 52px (§4). First line: name, owner's mark, `User` and the balance,
  as any personal row. Second line, `text-xs text-muted-foreground`, right-aligned under the balance: "al {día}", with the year when it isn't this one.
- **Nothing opens:** the name is plain text also for a card, and there is no edit button: its owner edits it on their Mac.
- **Cards**: a balance-only card has no page here. Its address, also when its page was open as it became balance-only, shows "Esta tarjeta ya no está
  disponible." (`pages/cards.md`). A section in dollars follows its own state:
  - with its CLP card balance-only, this Mac doesn't have the link between them, so it is a card of its own: its row opens its own page (§5.1);
  - when only the section is balance-only, the CLP card's page keeps the block "Sección en dólares" with the balance and "al {día}" in the place of Facturado and Ciclo actual, and
    the block's usual note on whether the limit used includes it. Cuotas pendientes lists none of its plans.
- "al {día}" is a tab stop with the hint "{nombre} comparte solo el saldo de esta cuenta." (§5.1 explanatory hints).
- It is in no account picker or filter, because there is no movement of it here to choose or to find. Whether "Registrar pago" may use it is
  not settled here (M7/X-703).
- **Patrimonio** leaves it out and says so, in Todo only: a line with `Info` above the plot, beside the page's other notes and in their style,
  "{n} cuentas de {nombre} no están incluidas: comparte solo el saldo." No button: there is nothing to fix. When those are the only accounts, the line
  shows above the empty block.

#### Making an account less visible

In the account dialog (§5.1 "Ámbito and Visibilidad"), with two members, while editing and only when what is chosen shows less than what is saved
(also Hogar changed to Personal): the line under Visibilidad gives way to a warning (`text-xs text-warning`, `TriangleAlert`, `role="status"`, and the
select's `aria-describedby`). It never blocks Guardar, and it goes when the choice goes back.

- It says what the next sync removes, what stays, and what it can't reach: backups, and what was already seen (DEC-704 Q6).
- **When the owner is the partner,** it is this Mac that loses it: their Mac always has the whole account, and this one removes its copy once theirs has confirmed it
  (DEC-708 Q12). The warning says that instead.
- **A rule or an import format** changed from "Hogar" to "Solo en este Mac" shows the same kind of warning under Alcance (DEC-704 Q6).

**Focus:** choosing keeps focus on the select. **Scrolling:** the warning is taller than the line it replaces; the dialog's body scrolls and
Guardar stays in view (§7.4). **Late results:** nothing is asked. **Accessibility (axe):** the account dialog's axe check adds the warning, and the
sidebar's adds the Conflictos item and a balance-only row.

| Key | es-CL | en |
|---|---|---|
| conflicts nav label | Conflictos | Conflicts |
| conflicts accessible name one / other | Conflictos, {n} sin resolver | Conflicts, {n} unresolved |
| hidden account | Cuenta de {nombre} | {name}'s account |
| hidden account, members not loaded | Cuenta de tu pareja | Your partner's account |
| hidden account hint | Solo {nombre} ve cuál es. | Only {name} sees which one it is. |
| dialog line | {nombre} pagó con una cuenta que no ves. Aquí puedes cambiar la fecha, la descripción, la nota y la categoría; lo demás se cambia en el Mac de {nombre}. | {name} paid from an account you don't see. Here you can change the date, description, note and category; the rest is changed on {name}'s Mac. |
| summary, cuotas or reimbursement | Usa una cuenta de {nombre} que no ves. Solo se puede eliminar en el Mac de {nombre}. | It uses an account of {name}'s that you don't see. It can only be deleted on {name}'s Mac. |
| summary, payment between members | Para cambiar este pago, elimínalo y regístralo de nuevo. Eliminarlo cambia también el saldo de {nombre}. | To change this payment, delete it and record it again. Deleting it changes {name}'s balance too. |
| became hidden while editing | No se guardó: ahora solo {nombre} puede cambiar el monto, la cuenta o el reparto, en su Mac. | Not saved: only {name} can change the amount, account or split now, on their Mac. |
| import that can't be undone, reason | Ahora usa una cuenta de {nombre} que no ves. | It now uses an account of {name}'s that you don't see. |
| reimbursement on the other Mac | Este reembolso se registra en el Mac de {nombre}. | This reimbursement is recorded on {name}'s Mac. |
| balance date | al {día} | as of {day} |
| balance-only hint | {nombre} comparte solo el saldo de esta cuenta. | {name} shares only this account's balance. |
| left out of net worth one | {n} cuenta de {nombre} no está incluida: comparte solo el saldo. | {n} of {name}'s accounts is not included: only its balance is shared. |
| left out of net worth other | {n} cuentas de {nombre} no están incluidas: comparte solo el saldo. | {n} of {name}'s accounts are not included: only their balance is shared. |
| less visible, to "Resumen compartido" | Al sincronizar, sus movimientos se quitan del Mac de {nombre}; seguirá viendo el saldo. Los gastos compartidos se quedan, sin decir la cuenta. No alcanza a sus respaldos ni a lo que ya vio. | On the next sync, its transactions are removed from {name}'s Mac; they will still see the balance. Shared expenses stay, without naming the account. It doesn't reach their backups or what they already saw. |
| less visible, to "Privada" | Al sincronizar, esta cuenta se quita del Mac de {nombre}. Los gastos compartidos se quedan, sin decir la cuenta. No alcanza a sus respaldos ni a lo que ya vio. | On the next sync, this account is removed from {name}'s Mac. Shared expenses stay, without naming the account. It doesn't reach their backups or what they already saw. |
| less visible, partner's, to "Resumen compartido" | La cuenta es de {nombre}. Cuando su Mac la tenga completa, sus movimientos se quitan de este; aquí seguirás viendo el saldo. Los gastos compartidos se quedan, sin decir la cuenta. | The account is {name}'s. Once their Mac has all of it, its transactions are removed from this one; you will still see the balance here. Shared expenses stay, without naming the account. |
| less visible, partner's, to "Privada" | La cuenta es de {nombre}. Cuando su Mac la tenga completa, se quita de este. Los gastos compartidos se quedan, sin decir la cuenta. | The account is {name}'s. Once their Mac has all of it, it is removed from this one. Shared expenses stay, without naming the account. |
| rule or format less visible | Al sincronizar, se quita del Mac de {nombre}. No alcanza a sus respaldos. | On the next sync, it is removed from {name}'s Mac. It doesn't reach their backups. |

### 5.6 Sync status (M8)

*(approved, M8/DEC-822; not built)*. One state, chosen by Rust, shown in the sidebar footer and in Ajustes → Otro Mac (`pages/settings.md`), so they never disagree.
{nombre} is the other member's name. New here: `CircleAlert` in `warning`, for something that waits for a person. It isn't `destructive`, because nothing is wrong with the data, nor `TriangleAlert`, which in the sidebar means conflicts (§5.5).

| State | Icon | Word | When |
|---|---|---|---|
| Up to date | `CircleCheck`, `success` | Al día | connected, and neither Mac has anything left to send |
| Syncing | `RefreshCw`, `muted-foreground`, still | Sincronizando | something is being sent or received |
| Not reachable | `Unplug`, `muted-foreground` | Sin conexión | no connection with the other Mac. It is the usual state with the other one closed, so it is never a warning |
| Needs you | `CircleAlert`, `warning` | Revisar | sync is stopped until a person does something (the problems below) |

**This Mac has no network, or it is blocked** *(M8/DEC-842)*: "Sin conexión", with a sentence of its own, because the other Mac isn't the cause. Blocked isn't "Revisar", though a denied permission waits for a person: a VPN may be on by choice, and the app can't tell them apart (X-803).

**While macOS asks for the key** *(M8/DEC-842)*: "Sin conexión" too, with the sentence that says why it asks. If it isn't given, "Revisar".

"Revisar" holds over the others until its cause is gone. Conflicts are not one of its causes: they have their own item (§5.5).

**In the sidebar footer**

- **Only while a Mac is paired**, or while this one has to be paired again. Otherwise the row is as before: the app doesn't advertise sync there.
- A ghost button at the left end of Ajustes' row, 32px high: the icon (14px) and the word, `text-xs text-foreground`. Its accessible name is "Sincronización: {estado}". It takes the space Ajustes and ES/EN leave, 111px with 4px at each side of its
  content. The word is never cut: the widest, "Sincronizando", measures 107px, and an ellipsis after it wouldn't fit (116px).
- It opens a `Popover` (288px, above the button): "Mac de {nombre}" (`text-sm font-medium`), the state's sentence or the problem's text, the last sync (or that the first one isn't finished, as in Ajustes), "Sincronizar ahora" (`outline`, small; it works as in Ajustes, and it is missing in the same cases) and the
  link "Ver en Ajustes", which goes to the card. When nothing is found it says only "No se encontró el Mac de {nombre}."; the list of what to check is in Ajustes. Problems are solved there: no pairing or unpairing starts from the popover.
- **Pair again, this Mac** *(follows M8/DEC-824)*: the popover's title is "Otro Mac", with no name. The copy may be of {nombre}'s own data (`pages/vincular.md`, 4b), and then the name would be the wrong one.
- **No number in the row:** how much is left shows only in a first sync, on its own screen (`pages/vincular.md`).
- A change of state is announced (`role="status"`) only when it becomes "Revisar", or as the answer to "Sincronizar ahora". Syncing goes on in silence, with no toast.
- A state shorter than a second isn't drawn, so the word doesn't flicker with every change that is sent.

**Problems** (state "Revisar"). Each says what to do and on which Mac. The ledger works as always meanwhile. When there are several, the first of this order shows, with "pair again" first, then "unpaired by the other", before any other. Where each comes from, in `SyncError`'s words:
`UpdateNeeded` (its `this_mac` says which), or the network's own version check · `OtherHousehold` · refused by the other Mac · `IdentityReset`, told to the other Mac by the closing message · `ClockAhead` · `TooLarge` · `Malformed`, or the same answer twice ·
`Storage` · any of them on the other Mac · the Keychain, when it doesn't give this Mac its key, or no longer has it (C1). `UnknownPeer` on this Mac means it was unpaired **here**: that is the state "not paired", not a problem.

| Problem | es-CL | en |
|---|---|---|
| update this Mac | Este Mac tiene una versión anterior de Mr Krabs. Actualízalo aquí y la sincronización sigue sola. | This Mac has an earlier version of Mr Krabs. Update it here and syncing goes on by itself. |
| update the other | El Mac de {nombre} tiene una versión anterior de Mr Krabs. Actualízalo allá; aquí no hay que hacer nada. | {name}'s Mac has an earlier version of Mr Krabs. Update it there; there is nothing to do here. |
| another household | Este Mac y el de {nombre} tienen hogares distintos, y no se mezclan. Desvincúlalo aquí. Si quieres juntarlos, vincúlalos de nuevo: el que escribe el código entra al hogar del otro. | This Mac and {name}'s have different households, and they don't mix. Unpair it here. If you want them together, pair them again: the one that types the code joins the other's household. |
| unpaired by the other | El Mac de {nombre} ya no está vinculado con este: lo desvincularon allá o se restauró un respaldo. Este Mac conserva sus datos. Desvincúlalo aquí también para poder vincularlos de nuevo. | {name}'s Mac is no longer paired with this one: it was unpaired there or a backup was restored. This Mac keeps its data. Unpair it here too, so they can be paired again. |
| pair again, this Mac *(M8/DEC-824)* | Este Mac volvió a una copia anterior de sus datos. Siguen aquí, pero hay que vincularlo de nuevo: en el otro Mac, desvincula este y muestra un código; escríbelo aquí. | This Mac went back to an earlier copy of its data. The data is still here, but it has to be paired again: on the other Mac, unpair this one and show a code; type it here. |
| pair again, the other Mac | El Mac de {nombre} volvió a una copia anterior de sus datos. Desvincúlalo aquí y vincúlalos de nuevo: recibirá lo que le falta. | {name}'s Mac went back to an earlier copy of its data. Unpair it here and pair them again: it will receive what it lacks. |
| clocks apart | El Mac de {nombre} tiene cambios con fecha de más de un día después de la de este. Revisa en los dos Ajustes del Sistema → General → Fecha y hora. Si las dos están bien, la sincronización sigue sola cuando llegue esa fecha. | {name}'s Mac has changes dated more than a day after this one's date. Check System Settings → General → Date & Time on both. If both are right, syncing goes on by itself when that date comes. |
| too large, a transaction | «{descripción}», del {fecha}, tiene demasiados datos para enviarse. Acorta su nota o divídelo en varios movimientos, y sincroniza de nuevo. | “{description}”, from {date}, has too much data to be sent. Shorten its note or split it into several transactions, and sync again. |
| too large, anything else | Hay un dato demasiado grande para enviarse, y la sincronización se detuvo. Actualiza Mr Krabs en los dos Mac y sincroniza de nuevo. | Something is too large to be sent, and syncing stopped. Update Mr Krabs on both Macs and sync again. |
| can't be read, or no progress | Lo que llegó del Mac de {nombre} no se pudo leer. No se cambió nada con eso. Actualiza Mr Krabs en los dos y sincroniza de nuevo; si se repite, desvincúlalos y vincúlalos otra vez. | What came from {name}'s Mac couldn't be read. Nothing was changed with it. Update Mr Krabs on both and sync again; if it happens again, unpair them and pair them once more. |
| this Mac's data | No se pudieron leer o guardar los datos de este Mac. Revisa que quede espacio en el disco, cierra y abre Mr Krabs, y sincroniza de nuevo. | This Mac's data couldn't be read or saved. Check that there is space on the disk, close and open Mr Krabs, and sync again. |
| a problem on the other Mac | La sincronización se detuvo en el Mac de {nombre}. Abre Mr Krabs allá: dice qué hacer. | Syncing stopped on {name}'s Mac. Open Mr Krabs there: it says what to do. |
| the pairing key can't be read *(M8/DEC-842)* | Este Mac no pudo leer la clave con la que se conecta al Mac de {nombre}, y la sincronización está detenida. Cierra y abre Mr Krabs; cuando macOS pida la contraseña de este Mac, escríbela y elige Permitir siempre. Si no resulta, desvincúlalos en los dos Mac y vincúlalos de nuevo. | This Mac couldn't read the key it uses to connect to {name}'s Mac, and syncing is stopped. Close and open Mr Krabs; when macOS asks for this Mac's password, type it and choose Always Allow. If that doesn't work, unpair them on both Macs and pair them again. |
| the pairing key is gone *(M8/DEC-842)* | La clave con la que este Mac se conecta al Mac de {nombre} ya no está, y la sincronización está detenida. Este Mac conserva sus datos. Desvincúlalos en los dos Mac y vincúlalos de nuevo. | The key this Mac uses to connect to {name}'s Mac is gone, and syncing is stopped. This Mac keeps its data. Unpair them on both Macs and pair them again. |

**The other texts.** With no description, "too large" shows what the list shows for that transaction (`pages/transactions.md`), else its category.

| Key | es-CL | en |
|---|---|---|
| words | Al día / Sincronizando / Sin conexión / Revisar | Up to date / Syncing / Unreachable / Needs you |
| accessible name | Sincronización: {estado} | Sync: {state} |
| sentence, up to date | No queda nada por enviar ni por recibir. | There is nothing left to send or receive. |
| sentence, syncing | Pasando cambios con el Mac de {nombre}. | Exchanging changes with {name}'s Mac. |
| sentence, not connected | El Mac de {nombre} no está abierto o no está en esta red. Se sincronizan solos cuando se encuentren. | {name}'s Mac isn't open or isn't on this network. They sync by themselves when they find each other. |
| sentence, no network *(M8/DEC-842)* | Este Mac no está conectado a una red local. Se sincronizan solos cuando los dos estén en la misma. | This Mac isn't connected to a local network. They sync by themselves when both are on the same one. |
| sentence, blocked *(M8/DEC-842)* | Este Mac no puede usar la red. Activa Mr Krabs en Ajustes del Sistema → Privacidad y seguridad → Red local; si usas una VPN, apágala para sincronizar. | This Mac can't use the network. Turn on Mr Krabs in System Settings → Privacy & Security → Local Network; if you use a VPN, turn it off to sync. |
| sentence, waiting for the key *(M8/DEC-842)* | Esperando la clave para conectarse al Mac de {nombre}. Si macOS pide la contraseña de este Mac, es para esto: escríbela y elige Permitir siempre. | Waiting for the key to connect to {name}'s Mac. If macOS asks for this Mac's password, this is why: type it and choose Always Allow. |
| see in settings | Ver en Ajustes | See in Settings |

**Focus:** the popover opens on its first control and Esc returns to the button. If the button goes while it had focus (unpaired from the other Mac), the page title (§7.3 R11 d). **Scrolling:** the footer never scrolls; the popover fits at
1024×700. **Late results:** a state that arrives with the popover open changes it in place and moves no focus. **Accessibility (axe):** the sidebar's axe check adds each state and the popover open.

## 6. Motion

- CSS transitions only (no animation library).
- Durations: micro feedback 120ms · enter 200ms · exit 140ms. Easing `ease-out` on enter,
  `ease-in` on exit.
- Dialogs enter with motion and close at once; menus and lists have both *(approved, Design/DEC-1031)*.
- Animate `opacity` and `transform` only. Never block input.
- `prefers-reduced-motion: reduce` → transitions off (global rule in `index.css`).

---

## 7. Components

**shadcn/ui primitives** in `src/components/ui/` (add others with the shadcn CLI when a feature
needs them): Button, Card, Chart, Command, Dialog, DropdownMenu, Popover, Sonner (toast), Switch,
Toggle, ToggleGroup, Tooltip.

An off `Switch` has a `muted-foreground` border *(approved, Design/DEC-1011)*, darker than its `input` track, which
is 3:1 or more by itself since Design/DEC-1057.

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
| `Field`, `FormError`, `MoneyInput`, `SearchSelect`, `MemberOptions` | Form fields (§7.1). |

Not built: the import row suggested by AI (`Sparkles` + "Propuesto", §2), which comes with M6.

Lists over 50 rows are virtualized (NFR-05).

---

### 7.1 Form fields
- Label above the control (`text-sm font-medium`); control `h-9 rounded-md border
  border-input bg-transparent px-3 text-sm`, focus ring per §5.
- An empty date field shows its text in `muted-foreground` until a date is chosen, because WebKit writes today's
  date there *(approved, Design/DEC-1071)*.
- Short fixed lists (currency, account kind) use a native `<select>` with the same styling:
  the macOS popup menu is the native feel (§1.4). Searchable or
  long lists use `SearchSelect` (a `Popover` with a `Command` inside). Its popover is named by the
  field's label, and "Sin resultados" is announced outside the list *(approved, Design/DEC-1016)*.
- `MoneyInput`: text input, `inputMode="decimal"`, right-aligned `tabular-nums`, the currency
  as text names it ("CLP"; "UF", never "CLF") as a `muted-foreground` suffix. Text goes to Rust as typed.
- Field error: `text-xs text-destructive` line under the control with the `CircleAlert` icon;
  control gets `aria-invalid` and `aria-describedby` to it. Server `ApiError.fields` map to
  the same place.
- Field hint: the control's `aria-describedby` names it, together with the error when there is one
  *(approved, Design/DEC-1016)*. So it does a line under two fields, for both, and what stands beside
  the control: `MoneyInput`'s currency, a count's unit. In this order: what stands beside it, the
  hint, the error *(approved, M9/DEC-967)*.
- Form-level error (no field): `role="alert"` block above the footer, `CircleAlert` +
  `text-destructive` text from the code → copy map (§9, never the raw code).
  It goes away when the field or line it points to is no longer shown *(approved, Design/DEC-1016)*.
- **A refused save** *(approved, M9/DEC-967)*: focus goes to the first field with a problem, in the
  form's order, whose message is read with it and is brought into view, whether the form or Rust
  found it. When focus is in that field already (Enter), its message is announced instead; so
  is a message that appears or changes under any field while it has focus. A refusal
  that names no field is announced and focus stays. Focus the user moved while Rust answered stays
  where they put it (§7.3 R6). A page's own target for a refusal wins.

### 7.2 States and feedback
- **Loading:** one `muted-foreground` "Cargando…" line with `aria-busy` on the region; no spinners in rows or tables.
- **In a card's place:** a loading or not-available block that stands where a card will be is drawn as a card (`bg-card`, border) *(approved, Design/DEC-1016)*.
- **"Reintentar"** is `outline` everywhere, the sidebar included *(approved, Design/DEC-1016)*.
- **Empty:** a block with the Lucide `Inbox` icon in `muted-foreground` and inviting text pointing at the view's primary action (§9). No second primary button. Inside a card it has no border of its own *(approved, Design/DEC-1016)*.
- **Not yet available** (`NOT_IMPLEMENTED`, design Q12): never styled as an error, because nothing is wrong. `Hourglass` icon + "Aún no disponible" + "Esta función llega en una próxima versión.", all `muted-foreground`.
  - In a region (sidebar, page) it replaces the content, and the view's primary button is disabled.
  - In a dialog it is the form-level message, and the form stays open with its values.
- **Errors from an action outside a form** (delete, restore, loading more rows): Sonner `toast.error` with the same per-code text as §7.1's form-level error, with §7.1's `CircleAlert` in `destructive` *(approved, Design/DEC-1007, DEC-1016)*.
- **It worked** (a file saved, a rule deleted): the plain Sonner default toast, with no icon *(approved, Design/DEC-1007)*.
- **Not yet available from an action outside a form** (an in-cell edit, a copy, a keyboard move answering `NOT_IMPLEMENTED`): Sonner default toast (never `toast.error`) with the `Hourglass` icon and "Aún no disponible" + "Esta función llega en una próxima versión."
- **Cell error popover** (an in-cell edit answering `VALIDATION`): a popover anchored under the cell (`bg-popover`, border, `shadow-md`, `text-xs`) with `CircleAlert` + the field message in `text-destructive`. It never takes focus (the input keeps it). The input has `aria-invalid` and `aria-describedby` pointing at it (as §7.1), so the message is read whenever focus returns to the input; the popover is `role="alert"` only when focus never left the input (Enter commit), so it is announced once either way. It closes when the edit is committed, cancelled, or its text changes.
- **One notice at a time** *(approved, M9/DEC-963)*: the notices above the page header never stack. The launch banner (`pages/recurring.md`) comes first. The backup notice (`pages/settings.md`) shows once that banner is hidden, visited or empty, and waits while its answer is pending; a failed answer counts as no banner.
- **Hidden announcements** (a live region's text) follow the language: keep what was announced as data and write the words when drawing. Give the region an `aria-live`, not only `role="status"`: an open dialog hides from screen readers every region without one *(approved, M9/DEC-967)*.
- **Undo toast:** Sonner default toast. The text says what happened ("Transacción eliminada"), with one `Deshacer` action and an 8 s duration.
  Undoing a deleted transaction says "Transacción restaurada", as any "It worked" toast *(approved, Design/DEC-1055)*.
  After an import (M5) `Deshacer` opens the undo preview (`pages/importar.md`) instead of undoing at once,
  because undoing one can delete transactions edited since (DEC-502 Q4). The preview stays reachable from
  Importar once the toast is gone.

### 7.3 Async results and focus (M4)

Every answer from Rust arrives later than the action that asked for it, and by then the user
may have typed, moved, closed or navigated. These rules say where focus goes and what the screen
shows when an answer arrives. They generalise M2's rulings and the M2 specs built on them, each
cited. A rule or part marked *(approved, M4/DEC-115)* is a generalisation no M2 ruling makes,
approved by the owner with this section. **Scope:** pages and page additions specified from M4 on have three mandatory sections —
**Focus**, **Scrolling**, **Late results** — that apply these rules by number (R1…R13) and state
every page-specific case. The M2 pages (Presupuesto, Calendario, Categorías, Resumen's M2 cards,
Transacciones' M1/M2 parts) keep the rules their own specs state; where those specs are silent
these rules apply. R4's rule for a button that started a write holds on every page
*(approved, Design/DEC-1005)*. A page rule that departs from one says "override of MASTER §7.3 Rn" and why.

**Scrolling**

- **R1 — Who scrolls (M2/DEC-48).** The grid pages listed in §5 (Presupuesto, Calendario,
  Categorías, and from M5 Revisar importación, DEC-505) are bounded to the window and their grid scrolls inside its own region on both
  axes (`GridPage` + `GridRegion`). Every other page scrolls with the window. M4 adds no grid
  page. Each page's **Scrolling** section names which it is.
- **R2 — A grid card may fit its rows (M2/DEC-54, Categorías).** DEC-54 made Categorías' card fit
  its rows (`flex min-h-0 flex-col` without `flex-1`). *(approved, M4/DEC-115)*: any
  later grid page whose grid is usually short may do the same, saying so in its spec.
- **R3 — Long lists virtualize in their scroll region (§7, NFR-05).** Over 50 rows: a list in a
  window-scrolled page uses the window as its scroll element (as Transacciones); a list in a
  bounded region uses `useTreegridVirtualRows`, which keeps the roving-stop row rendered at any
  scroll position (kit interface §6a). *(approved, M4/DEC-115)*: a window-scrolled
  list on a page specified from M4 on keeps the row holding focus rendered too, and re-measures
  its offset when content above it changes height (a banner).

**Writes in flight**

- **R4 — A pending write locks what sent it (categories.md "Saving", from M2/DEC-57).** From the
  moment an inline edit is committed until Rust answers, its input is read-only with `aria-busy`,
  and Esc, Enter and typing do nothing to it. **On every page** *(approved,
  Design/DEC-1005; first M4/DEC-115)*: a button that started a write looks dimmed (50% opacity),
  keeps focus, ignores clicks and is `aria-disabled` + `aria-busy` (never native `disabled`, which
  drops focus). *(approved, M4/DEC-115)*: a control that cannot be made
  read-only natively (a radio group) ignores its change and arrow keys instead. *(approved,
  M4/DEC-115, from `TxDialog` #31 F42)*: a dialog whose write is in flight cannot be closed by Esc,
  its overlay or "Cancelar". Its fields can't be changed until the answer arrives *(approved, Design/DEC-1071)*.
  Other parts of the page stay usable.
- **R5 — One write of a kind at a time (categories.md "Saving", from M2/DEC-57).** categories.md
  rules that no rename starts on any row while one is in flight. *(approved, M4/DEC-115)*: on a page specified from M4 on, while one inline edit or row action is in flight,
  no other that sends **the same command** can start on that page (its triggers do nothing,
  without an error); different commands do not block each other unless the page says so. A
  dialog may open while a row action is still in flight; the row action's
  answer then follows R7 for its row and never moves focus out of the dialog.
- **R6 — After an inline edit or row action, focus moves only once the screen shows the result
  (budget.md "Saving").** Focus moves to its next target only once the refetched list shows the
  new state; a row target is found by id in the new list, and when it is gone the page's R11
  target applies. A commit by blur leaves focus wherever the user put it. **Dialogs (M4/DEC-112,
  following categories.md):** a **cancelled** dialog returns focus to its opener (R11 b,
  M2/DEC-70). After a **successful** save or delete the dialog closes and focus rests on the
  opener while the refetch runs — or, if the opener is already gone, on the page title (R11 d) —
  and once the refetched list shows the result focus moves to the target the page spec names:
  the created or saved row (by the id Rust returned); after a delete, the next row, else the
  previous, else R11 c–d. When the saved row is not shown (filtered out, another period), focus
  stays where it rests. If the user has moved focus elsewhere meanwhile, nothing moves (R10).
  Every M4 page names these targets in its **Focus** section.

**Results that arrive after the user moved on**

- **R7 — The origin is gone (categories.md, from M2/DEC-57).** When an answer arrives and the
  row, cell or dialog that sent it is **no longer shown** — no longer in the page's data (filtered
  out, removed by a refetch, the page or tab changed); a row only scrolled out of a virtualized
  list is still shown — success changes nothing but the refetch; a `VALIDATION` shows its field
  message as `toast.error`; no input reopens, no dialog reopens, and focus does not move.
  *(approved, M4/DEC-115)*: when the origin that disappeared held focus, R11 applies
  (never the body). A
  dialog still open when its answer arrives is shown: R7 does not apply to it, and the page
  says how it closes.
- **R8 — Leaving a failed edit (M2/DEC-58).** An inline edit that failed `VALIDATION` and that the
  user leaves again with the text unchanged is discarded as Esc would, when the open edit
  suspends its region's keys (categories.md). budget.md's matrix keeps its own rule (the input
  stays open). *(approved, M4/DEC-115)*: every inline edit added after M2 follows
  DEC-58's behaviour. M4's pages have no inline edits; their writes are dialogs and row actions.
- **R9 — Reads answer only the question still asked; regions don't flash (approved, M4/DEC-115; generalises dashboard.md's plot rule).** A read answer is shown only if its inputs
  (period, filter, currency, form values) are still the current ones; an answer for inputs the
  user has since changed is dropped silently. A region that already shows data **keeps it** with
  `aria-busy` while the next answer loads when (a) the inputs are unchanged (a refetch after a
  write, sync or a retry of the same read) or (b) the inputs were changed from inside the region
  (Enter on a plot). It swaps to "Cargando…" only when the inputs were changed from a control
  outside it (a stepper, a toggle). A page that keeps data in other cases says so. Reads and
  writes never pause offline (M2/DEC-69).
  *(approved, Design/DEC-1047)*: when the local date changes while the app is open, the page's reads
  are asked again once and what is marked as today moves with it. The shown period, open forms,
  focus and a preview the user is about to confirm stay; what the user asked for with a button is
  not asked again.

**Focus that a refetch, a removal or a navigation would lose**

- **R10 — Focus returns only to a region it was in (M2/DEC-60, budget.md).** After a refetch,
  focus returns to the same row/cell (by id), or the nearest remaining one, **only if focus was
  inside that region** and no edit is open. "Inside" is budget.md's definition: the last element
  in the page to take focus was in the region; a click on blank page area leaves it; switching
  apps (window blur) does not. A refetch started elsewhere (another card, sync, a launch banner)
  never pulls focus into a region; a dialog's success target (R6) is not such a refetch: the
  user's own save asked for it. ⌘/Ctrl+Enter inside a grid does nothing and is not stopped.
  DEC-60 ruled this for the report grid; *(approved, M4/DEC-115)*: the same for every
  list and card region on M4 pages.
- **R11 — When the focused element disappears.** In order: (a) the target the page spec names
  for that action (for example the next row's first control; after a dialog's success, R6); (b)
  for a dialog closed without a write (Cancelar, Esc, the overlay, "Cerrar"), the control it was opened from, except that a dialog opened from a treegrid row (its
  `Plus` or its actions menu) returns to the row itself (categories.md, M2/DEC-70); in a plain
  table, a dialog opened from a row's menu returns to the row's first focusable control or the
  one the page names; (c) the page's primary button, when it is shown
  and enabled; (d) the page title, `h1 tabIndex=-1`, which shows no ring (M2/DEC-66, §5). Never
  the page body. (a), (b) for treegrid rows and (d) are M2's; *(approved, M4/DEC-115)*: the order, and (b) for plain tables, on every M4 page.
  *(approved, DEC-127, from rates.md's F72 note)*: when a refetch the user did not cause (sync,
  another window) removes the row that holds focus, R10's "focus returns to the same row … or the
  nearest remaining one" is read as the page's after-delete order (R6: the next row, else the
  previous, else (c), else (d)), on every list and table of a page specified from M4 on. Focus
  moves only when it was on the removed row.
- **R12 — Clearing URL state replaces history (M2/DEC-65).** An action that removes a filter or a
  drill-down the page was opened with ("Quitar filtro") replaces the current history entry, so
  Back goes to where the user came from. *(approved, M4/DEC-115)*: the same for any
  later page that offers a clear-filter action.
- **R13 — Navigation from content lands on the new page's title (approved, M4/DEC-115).** When a link or button inside the content (not the sidebar) navigates to another
  page — and so unmounts the element that had focus — focus moves to the new page's title (`h1
  tabIndex=-1`, no ring, R11 d) once it renders, so it never stays on the body. Sidebar links keep
  focus on the link (the sidebar is not unmounted). Back and Forward follow the same rule.

### 7.4 Dialogs

One style for every dialog, the backup dialogs included *(approved, Design/DEC-1006)*:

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
  signed `MoneyDto` plot values (X-17); the UI passes `Number(minor)` to the chart library as
  an opaque coordinate and does nothing else with it.
- Marks: bars 4px radius on the data end (single-segment bars; stacked segments are square),
  anchored to the baseline; 2px `card` gap between
  stacked segments; lines 2px; markers 8px with a 2px `card` ring; gridlines `border`,
  horizontal only, plus at most one 1px dashed `muted-foreground` vertical guide marking the
  focused point. Legend and labels use text tokens (`foreground`, `muted-foreground`), never
  the series color.
- **Tooltip size and placement** *(approved, DEC-127; from Patrimonio's F74, also Resumen's
  CashFlowChart, X-106)*: the tooltip (`bg-popover`, border, `shadow-md`, `text-xs`) keeps its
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
amber (`warning`) or rose (`brand`). Measured 2026-12-24 (WCAG 2.x contrast; OKLab ΔE ×100,
CVD simulated with Machado 2009):

| Check | Light (`card` / `background`) | Dark (`card` / `background`) |
|---|---|---|
| `chart-1` contrast | 4.10 / 4.10 | 6.16 / 6.92 |
| `chart-2` contrast | 7.91 / 7.91 | 3.30 / 3.71 |
| `chart-3` contrast | 3.12 / 3.12 | 7.03 / 7.90 |
| Flujo libre line (`foreground`) | 16.18 / 16.18 | 14.38 / 16.16 |
| Normal-vision ΔE, worst pair (all pairs) | 21.4 (1↔2) | 23.1 (2↔3) |
| Protan/deutan ΔE, worst pair (all pairs) | 8.4 (1↔3) | 8.7 (1↔3) |
| ΔE to nearest reserved color | 17.3 (`chart-1`↔`success`, `chart-3`↔`brand`) | 15.7 (`chart-3`↔`destructive`) |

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

**What guards it.** `apps/desktop/src/chart-palette.test.ts` fails when a chart token is
missing in either mode, is not `#rrggbb`, is below 3:1 on `card`/`background`/`popover`, equals
any status, brand, primary or scope color, is within OKLab ΔE 15 of a status or brand color or
of another series, or is not mapped in `@theme`. It reads `index.css` with a CSS parser and
also fails when the file's shape lets anything else supply these colors: not exactly one
top-level light `:root`, one unconditional `@media (prefers-color-scheme: dark)` holding only a
`:root` rule, and one top-level `@theme inline`; a chart or surface token (`--chart…`, `--card`,
`--background`, `--popover`, any case) declared anywhere else; a `--color-chart…` or surface
`--color-*` declared outside `@theme` or mapped to anything but its `var(--…)`; an extra chart
token; an escaped custom-property name. It guards the tokens, not which utility a component
paints with: that `body` and `Card` use `bg-background` and `bg-card` is the component's job
(§7). The colorblind (protan/deutan) figures above
were measured once with a script (Machado 2009 matrices, severity 1); re-measure and update this table when a
value changes.

---

## 9. Copy

- Spanish (es-CL) first, sentence case, verb-first buttons ("Nuevo", "Importar cartola").
- Errors say what happened and what to do; no raw error codes (UI maps `ApiError.code`).
- Empty states invite an action ("Importa tu primera cartola").
- Every text a person reads or hears, `aria-label` and the like included, comes from the i18n catalogues, in es-CL and en. Lint rejects hard-coded text.
- One exception *(approved, M9/DEC-972, M9/DEC-973)*: the system message of a second copy of the app is shown before there is a page, so its texts are in Rust (`already_open_message`), in the Mac's language: English if it is English, Spanish otherwise.
- Counts are grouped for the active language (1.234 in es-CL, 1,234 in en): write `{{count, number}}`, never a bare `{{count}}`. Money arrives formatted from Rust.
- Calculated percentages always show one decimal, written for the active language: 12,5 % in es-CL (no-break space before the sign), 12.5% in en (no space). Rust sends both texts and the UI picks one.

---

## 10. Anti-patterns

- Red for ordinary expenses; rose for anything that isn't the brand mark.
- Color-only status; emoji as icons; icon-only buttons without `aria-label`.
- Remote fonts/CDNs; raw hex in components; money math in React.
- Pastel anchors as text, icons or marks on white; gradients; decorative shadows on in-flow cards.
- More than one primary button per view.

## Pre-delivery checklist

- [ ] Only semantic tokens used; both appearances checked.
- [ ] Amounts `tabular-nums`, right-aligned, sign rules from §2.
- [ ] Every status/scope/variance has icon or text besides color.
- [ ] Full keyboard path; visible focus; Esc closes overlays.
- [ ] Reduced motion respected.
- [ ] Works at 1024×700.
