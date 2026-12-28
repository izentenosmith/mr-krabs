# Page: Conflictos (sync conflicts)

> **Status:** *(approved, M7/DEC-714)*. What each conflict is and what the choices do was ruled before: a page of its own
> (M7/DEC-708 Q13), the money side of an entry (DEC-704 Q5), edit against delete (DEC-706 Q7), duplicates (DEC-707 Q10), equal names
> and category loops (docs/05 rules 8 and 9). A category deleted on one Mac and used on the other is not covered here (M7/X-705).
> Builders: slice 9 `ui-conflicts`; data from slices 7 `conflict-commands`, 8 `row-merge` and 10 `duplicate-merge`.

Overrides and extends [MASTER.md](../MASTER.md). Two Macs changed the same thing before they synced, the app already picked a
result that works, and this page lets the user keep it or choose the other one.

Data: `sync_conflicts` → the open conflicts this Mac lists, already in order, and their count; `sync_conflict_resolve` →
one or several conflicts and the choice. The fields are slice 7's to name. Rust sends every text that depends on the ledger ready
to show: which version is in force, who made each one and when, each field's `display`, **whether it differs**, and which choices this
Mac may make. The page compares, adds and decides nothing (CLAUDE.md rule 5).

## Layout

```
Conflictos
Los dos cambiaron lo mismo antes de sincronizar. Nada se perdió: elige con qué quedarse.

┌ Supermercado Líder · 20 dic ───────────────────────────────────────────────┐
│ Los dos cambiaron el dinero de este movimiento. Vale la última edición.      │
│                 ✓ Vale ahora               La otra versión                   │
│                 ● Ana · 21 dic, 18:40      ● Pedro · 21 dic, 09:15           │
│ ≠ Monto         −$45.000                   −$40.000                          │
│ ≠ Partes        Ana $22.500                Ana $30.000                       │
│                 Pedro $22.500              Pedro $10.000                     │
│   Cuenta        Cuenta común               Cuenta común                      │
│                 [Dejar esta]               [Usar esta]                       │
│                 Nada cambia.               El monto, la cuenta y las partes  │
│                                            pasan a ser estos.                │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Posibles duplicados · Cuenta corriente · 12 ─ [Mantener todos…] [Unir todos…] ┐
│ Mientras no elijas, los dos cuentan. Si los unes, queda uno solo.             │
│ Queda este                 Se elimina este                                    │
│ 8 dic · Farmacia Sur       ≠ 9 dic · ≠ FARMACIA SUR 0123   [Unir]             │
│ Salud          −$8.500     ≠ Sin categoría      −$8.500    [Mantener los dos] │
└───────────────────────────────────────────────────────────────────────────────┘
```

- **Route** `/conflicts`. Not a grid page. The header row has the title and nothing else: no primary, because no choice is
  better than another. Under it, one `text-sm text-muted-foreground` line (copy "intro").
- **Lens (M3):** lens-independent, everything in Todo's order whatever the lens *(approved, M7/DEC-714)*. A conflict hidden by the lens would
  leave the sidebar count without an explanation.
- **Order** *(approved, M7/DEC-714)*: first what changes balances, then the rest: money of an entry, edited and deleted, possible duplicates, equal
  names, category loops; the newest first in each.
- **One card per conflict**, 16px apart; possible duplicates are one card per account. A card (`bg-card`, border) has:
  - its title, an `h3` (`text-base font-semibold`): what it is about, by name;
  - one `text-sm` sentence: what happened and what holds now;
  - the versions and the choices.
- **Two versions side by side** are a table: a `text-xs text-muted-foreground` label column (7rem) and two equal columns.
  - The version in force is always on the left. Its header is `Check` + "Vale ahora"; the other's is "La otra versión". Both `text-xs
    font-medium`; neither is `success`, because in force is not better.
  - Under each header: the member's dot and name, and when, "{día}, {hora}" in this Mac's time.
  - **What differs** comes first and is marked three ways, none of them a colour alone: Lucide `EqualNot` (14px) before the label,
    with a visually hidden "Distinto"; the values in `font-medium text-foreground`; and equal rows in `text-muted-foreground`.
  - Amounts follow MASTER §2, left-aligned under their version, so each is read with its column.
- **The choices** are `outline` small buttons at the foot of their own column. Under each, a `text-xs text-muted-foreground` line says
  what it does (the button's `aria-describedby`), always in view, never in a tooltip. None is `destructive` in colour.
- **A choice takes effect at once**, without a second dialog, except "todos" (below). There is no undo *(approved, M7/DEC-714)*: the line beside the button
  says beforehand what will change, and says "No se puede deshacer." where the result can't be put back by hand.

### The money of one entry (DEC-704 Q5)

- Title: "{descripción} · {fecha}". Rows: Monto (with its currency), Cuenta (or Desde and Hacia), Partes (one line per person). Date,
  description, note and category are not listed: they merged on their own.
- "Dejar esta": nothing changes. "Usar esta": those rows become the other version's; the rest of the entry stays.
- Afterwards the entry can still be edited in Transacciones, so neither says "No se puede deshacer."

### Edited on one Mac, deleted on the other (DEC-706 Q7)

- It stays deleted, whichever came later. The left column says "Eliminado" under its header, with who and when; the right column shows the
  entry as edited: Monto, Cuenta, Categoría, Fecha, Descripción, Nota, only those with a value. No row carries `EqualNot`: there is
  nothing to compare them with.
- "Dejar eliminado": nothing changes. "Recuperar": the entry returns to the list and to the balances with that edit.

### Possible duplicates (DEC-707 Q10)

- **One card per account**, titled "Posibles duplicados · {cuenta}" with the number of pairs. Its line says that both count until the user
  chooses. A transfer goes under the account it leaves.
- **One row per pair**, at least 52px (MASTER §4): two versions, each on two lines, "{fecha} · {descripción}" and "{categoría}" with the
  amount at its right, then the two buttons, stacked. On the right version, each value that differs has `EqualNot` before it and is `font-medium`.
  "Compartido" and "Devolución" show as on the list (`pages/transactions.md`).
- The column headers are "Queda este" and "Se elimina este". Which one stays is Rust's to say, and is always the left one *(approved, M7/DEC-714)*. A user
  who wants the other text edits the one that stays.
- "Unir": the right one is deleted, on both Macs. "Mantener los dos": both stay, and that pair is never asked about again.
  The two lines that say so are the card's, once, not one per row; every button's `aria-describedby` names its line.
- **Many at once** *(approved, M7/DEC-714)*: with two pairs or more, the card's header has "Unir todos…" and "Mantener todos…", both `outline` small. Each opens a
  `Dialog` (`sm:max-w-md`) that says how many pairs and what will happen; its footer has "Cancelar" (`outline`, default focus) and the action
  (primary). It sends the pairs that were listed when it opened, no others.
- **Going through them by keyboard:** see Keyboard. Enter on "Unir" joins a pair and lands on the next pair's "Unir".

### Two with the same name (docs/05 rule 8)

- Title: "Dos categorías se llaman «{nombre}»" (also for import formats, tags and payees; tags and payees have no screen yet, so theirs waits
  for one). The left column is the one that kept its name, the right one the one renamed "{nombre} (2)".
  Rows: Nombre, Dentro de (categories only), En uso ("{n} movimientos").
- Neither is "in force", so the headers are the two names, without `Check`.
- "Unir las dos", at the foot of the left column: everything that uses the right one moves to the left one, and budgets of the same month are added up
  (DEC-707 D7). For a format: the left one stays and the right one is deleted. It says "No se puede deshacer."
- "Mantener las dos", at the foot of the right column: they stay as they are now, "(2)" included; the names can be changed in Categorías or in Importar.

### A category loop (docs/05 rule 9)

- Title: "«{categoría}» volvió al primer nivel". There are no versions to compare: one sentence says that each moved a category inside the
  other, and that this one was taken out so both have a place.
- "Dejarla ahí": nothing changes. "Moverla…": opens Categorías' "Mover…" dialog for it (`pages/categories.md`); saving it closes the conflict,
  cancelling leaves it open.

### What this Mac can't see or can't choose

- **An account the viewer can't see** is never named: it reads as MASTER §5.5's hidden account, in both columns and in every card.
- **A choice only the other Mac can make** (it would change the money of an entry whose account is hidden here, or bring one back: DEC-706
  Q8) has no button. In its place, the line "Solo {nombre} puede elegir esta, en su Mac." The other choice stays. A conflict
  is listed on both Macs even then, so none is left where nobody sees it *(approved, M7/DEC-714)*.

## The sidebar item

In MASTER §5.5: `TriangleAlert`, "Conflictos" and the count, last in the nav, only while something is open.

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy`.
- **Load error:** `ErrorAlert` + "Reintentar". **Not yet available:** the Hourglass block.
- **The last one is resolved while the page is open:** the item leaves the sidebar and the page stays, with an `Inbox` block: "No quedan conflictos."
  and "Lo que elegiste llega al otro Mac la próxima vez que se sincronicen.", and an `outline` small "Ir a Resumen". The page
  never navigates by itself.
- **Opened with none** (Back, or a window left open): the same block with "No hay conflictos." and no second sentence.
- **Choosing:** the pressed button is locked (MASTER §7.3 R4), and so are the other choices of the page (R5): they are one command.
- **A failure:** `toast.error` with the code's text; the card stays as it was and focus stays on the button.

## Resolved on the other Mac meanwhile

- **It arrives while the page is open:** the card or row goes, and a visually hidden polite status says "Se resolvió en el otro Mac: {título}."
  Several at once say "{n} se resolvieron en el otro Mac." There is no toast.
- **It arrived but the page had not refreshed when the user chose:** Rust refuses and writes nothing. A plain toast says "Ya estaba resuelto en
  el otro Mac; no se cambió nada." and the list refetches.
- **What it is about changed since it was shown** (edited in another window): Rust refuses and writes nothing. The card refetches and shows, above its
  versions, "Cambió mientras lo veías; revisa de nuevo." (`role="alert"`, `CircleAlert`, `warning`).
- **In "todos":** the pairs already resolved or changed are left alone, and the toast counts them: "Se unieron 11 pares. 1 había cambiado y quedó igual."
- **Each Mac chose before syncing:** the later choice holds on both, with no new conflict *(approved, M7/DEC-714)*.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav label | Conflictos | Conflicts |
| intro | Los dos cambiaron lo mismo antes de sincronizar. Nada se perdió: elige con qué quedarse. | You both changed the same thing before syncing. Nothing was lost: choose what to keep. |
| in force | Vale ahora | In use now |
| other version | La otra versión | The other version |
| made by | {nombre} · {día}, {hora} | {name} · {day}, {time} |
| differs (hidden) | Distinto | Different |
| rows | Monto / Cuenta / Desde / Hacia / Partes / Categoría / Fecha / Descripción / Nota / Nombre / Dentro de / En uso | Amount / Account / From / To / Shares / Category / Date / Description / Note / Name / Inside / Used by |
| money sentence | Los dos cambiaron el dinero de este movimiento. Vale la última edición. | You both changed the money of this transaction. The latest edit is in use. |
| keep this | Dejar esta | Keep this one |
| keep effect | Nada cambia. | Nothing changes. |
| use this | Usar esta | Use this one |
| use effect | El monto, la cuenta y las partes pasan a ser estos. | The amount, account and shares become these. |
| use effect (transfer) | El monto y las cuentas pasan a ser estos. | The amount and accounts become these. |
| deleted sentence | {nombre} lo eliminó y {otro} lo editó. Sigue eliminado. | {name} deleted it and {other} edited it. It stays deleted. |
| deleted | Eliminado | Deleted |
| keep deleted | Dejar eliminado | Leave it deleted |
| bring back | Recuperar | Bring it back |
| bring back effect | Vuelve a la lista y a los saldos, con esta edición. | It returns to the list and the balances, with this edit. |
| duplicates title | Posibles duplicados · {cuenta} | Possible duplicates · {account} |
| duplicates count (hidden) one / other | {n} par / {n} pares | {n} pair / {n} pairs |
| duplicates sentence | Mientras no elijas, los dos cuentan en los saldos. | Until you choose, both count in the balances. |
| join effect | Unir: queda el de la izquierda y el otro se elimina de los dos Mac. No se puede deshacer. | Merge: the one on the left stays and the other is deleted from both Macs. It can't be undone. |
| keep both effect | Mantener los dos: son movimientos distintos y no se vuelve a preguntar. | Keep both: they are different transactions, and you won't be asked again. |
| stays / goes | Queda este / Se elimina este | This one stays / This one is deleted |
| join / keep both | Unir / Mantener los dos | Merge / Keep both |
| join all / keep all | Unir todos… / Mantener todos… | Merge all… / Keep all… |
| join all title | ¿Unir {n} pares? | Merge {n} pairs? |
| join all body | De cada par queda el de la izquierda; los otros {n} se eliminan de los dos Mac. No se puede deshacer. | The one on the left of each pair stays; the other {n} are deleted from both Macs. It can't be undone. |
| join all action | Unir {n} pares | Merge {n} pairs |
| keep all title | ¿Mantener los {n} pares? | Keep all {n} pairs? |
| keep all body | Todos quedan como movimientos distintos y siguen contando. No se vuelve a preguntar por ellos. | They all stay as different transactions and keep counting. You won't be asked about them again. |
| keep all action | Mantener {n} pares | Keep {n} pairs |
| joined all one / other | Se unió {n} par. / Se unieron {n} pares. | {n} pair merged. / {n} pairs merged. |
| kept all one / other | Se mantuvo {n} par. / Se mantuvieron {n} pares. | {n} pair kept. / {n} pairs kept. |
| some changed one / other | {n} había cambiado y quedó igual. / {n} habían cambiado y quedaron igual. | {n} had changed and was left as it was. / {n} had changed and were left as they were. |
| same name, category | Dos categorías se llaman «{nombre}» | Two categories are called “{name}” |
| same name, format | Dos formatos se llaman «{nombre}» | Two formats are called “{name}” |
| same name, tag | Dos etiquetas se llaman «{nombre}» | Two tags are called “{name}” |
| same name, payee | Dos beneficiarios se llaman «{nombre}» | Two payees are called “{name}” |
| same name sentence | Cada uno creó la suya. Quedaron las dos, y una pasó a llamarse «{nombre} (2)». | You each created one. Both stayed, and one is now called “{name} (2)”. |
| same name sentence (format, payee) | Cada uno creó el suyo. Quedaron los dos, y uno pasó a llamarse «{nombre} (2)». | You each created one. Both stayed, and one is now called “{name} (2)”. |
| used by one / other | {n} movimiento / {n} movimientos | {n} transaction / {n} transactions |
| merge two | Unir las dos | Merge them |
| merge two (format, payee) | Unir los dos | Merge them |
| merge category effect | Todo lo que usa «{nombre} (2)» pasa a «{nombre}», y los presupuestos del mismo mes se suman. No se puede deshacer. | Everything that uses “{name} (2)” moves to “{name}”, and budgets for the same month are added up. It can't be undone. |
| merge format effect | Queda «{nombre}» y se elimina «{nombre} (2)». No se puede deshacer. | “{name}” stays and “{name} (2)” is deleted. It can't be undone. |
| merge tag or payee effect | Todo lo que usa «{nombre} (2)» pasa a «{nombre}». No se puede deshacer. | Everything that uses “{name} (2)” moves to “{name}”. It can't be undone. |
| keep two | Mantener las dos | Keep both |
| keep two (format, payee) | Mantener los dos | Keep both |
| keep two effect | Quedan con estos nombres; puedes cambiarlos en {página}. | They keep these names; you can change them in {page}. |
| loop title | «{categoría}» volvió al primer nivel | “{category}” went back to the top level |
| loop sentence | Cada uno movió una categoría dentro de la otra, y las dos cosas no pueden ser. Sus subcategorías y movimientos siguen con ella. | You each moved one category inside the other, and both can't be true. Its subcategories and transactions stay with it. |
| leave there | Dejarla ahí | Leave it there |
| move | Moverla… | Move it… |
| move effect | Eliges dentro de qué categoría va. | You choose which category it goes inside. |
| only the other | Solo {nombre} puede elegir esta, en su Mac. | Only {name} can choose this one, on their Mac. |
| all done | No quedan conflictos. | No conflicts left. |
| all done next | Lo que elegiste llega al otro Mac la próxima vez que se sincronicen. | What you chose reaches the other Mac the next time they sync. |
| none | No hay conflictos. | There are no conflicts. |
| go home | Ir a Resumen | Go to Dashboard |
| resolved there (hidden) | Se resolvió en el otro Mac: {título}. | Resolved on the other Mac: {title}. |
| resolved there, several (hidden) | {n} se resolvieron en el otro Mac. | {n} were resolved on the other Mac. |
| already resolved | Ya estaba resuelto en el otro Mac; no se cambió nada. | It was already resolved on the other Mac; nothing was changed. |
| changed meanwhile | Cambió mientras lo veías; revisa de nuevo. | It changed while you were looking; check it again. |

**Accessible names.** Every button starts with its visible text and adds what it acts on: "Usar esta: versión de Pedro, Supermercado Líder", "Unir:
Farmacia Sur, 8 dic, −$8.500" (en "Use this one: Pedro's version, …", "Merge: …"). The word for the Resumen link is the nav's own in each language.

## Keyboard

- Tab goes through the cards in order; in a card, the left choice, then the right one. No letter shortcuts.
- **In a duplicates card,** ↑ and ↓ move to the same button of the previous or next pair and stop at the ends; Tab goes from "Unir" to
  "Mantener los dos" and on to the next pair.
- **Enter, Enter, Enter:** after a choice, focus lands on the same button of the next pair, so a list is gone through with one key and Tab only where the
  answer changes. A held key counts once (repeats are ignored), and so does a double click: the row that moves up under the pointer never
  takes the second click.
- Esc closes the "todos" dialogs. ⌘Z does nothing here.

## Focus (MASTER §7.3)

- **After a choice** (R6), once the list shows it. In a duplicates card: the same button of the next pair, else of the previous one. When the card is gone, and in
  every other card: the next card's title (`tabIndex=-1`), else the previous card's, else the page title (R11 d). Landing on a title, not on
  its first button, means a repeated Enter never answers a different question. Unlike a page title, a card title shows the focus ring, so its place is seen.
- **"Todos" dialogs:** cancelled, back to the button that opened them (R11 b). Done: as when the card is gone; if pairs are left, the first one's "Unir".
- **"Moverla…":** cancelled, back to it; saved, as any choice.
- **Resolved elsewhere while it held focus:** the same targets (R11's note on refetches the user did not cause). Focus anywhere else does not move (R10).
- "Ir a Resumen" lands on Resumen's title (R13).

## Scrolling

- Window scroll (R1). Nothing scrolls inside a card. At 1024×700 the two versions stay side by side; they never stack.
- A duplicates card with over 50 pairs virtualizes with the window and keeps the pair holding focus rendered (R3). Its header does not stick.
- After a choice the window scrolls only as far as needed to show the new focus.

## Late results

- One read for the page (R9). A refetch keeps the cards with `aria-busy` (R9 a); it never flashes to "Cargando…".
- A choice in flight when the user leaves the page: R7, only a failure shows (`toast.error`).
- A conflict that arrives while the page is open is added in its place in the order. It moves no focus, and the window keeps the focused card where it was.
- Language or lens switched here: nothing is asked again and nothing moves.

## Accessibility (axe)

- Slice 9's Vitest tests include an axe check (M9/DEC-903 Q8) with one conflict of each kind, with a choice this Mac can't make, with the "todos" dialog open
  and with no conflicts left. Each comparison is a `<table>` with column and row headers. In force, different and deleted are always words or icons with a name.
