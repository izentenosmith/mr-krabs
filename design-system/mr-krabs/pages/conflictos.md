# Page: Conflictos (sync conflicts)

> **Status:** *(approved, M7/DEC-714 and DEC-717)*. What each conflict is and what the choices do was ruled before: a page of its own
> (M7/DEC-708 Q13), the money side of an entry (DEC-704 Q5), edit against delete (DEC-706 Q7), duplicates (DEC-707 Q10), equal names
> and category loops (docs/05 rules 8 and 9). A category deleted on one Mac and used on the other is not covered here (M7/X-705).
> Builders: slice 9 `ui-conflicts`; data from slices 7 `conflict-commands`, 8 `row-merge` and 10 `duplicate-merge`.

Overrides and extends [MASTER.md](../MASTER.md). Two Macs made changes that don't fit together before they synced, the app already picked a
result that works, and this page lets the user keep it or choose the other one.

Data: `sync_conflicts` → the open conflicts this Mac lists, already in order, and their count; `sync_conflict_resolve` →
one or several conflicts and the choice. The fields are slice 7's to name. Rust sends every text that depends on the ledger ready
to show: which version is in force, who made each one and when, each field's `display`, **whether it differs**, and which choices this
Mac may make. The page compares, adds and decides nothing (CLAUDE.md rule 5).

## Layout

```
Conflictos
Al sincronizar hubo cambios que no calzan. Nada se perdió: elige con qué quedarte.

┌ Supermercado Líder · 20 dic ───────────────────────────────────────────────┐
│ Los dos cambiaron el dinero de este movimiento. Vale la última edición.      │
│                 ✓ Vale ahora               La otra versión                   │
│                 ● Ana · 21 dic, 18:40      ● Pedro · 21 dic, 09:15           │
│ ≠ Monto         −$45.000                   −$40.000                          │
│ ≠ Partes        Ana $22.500                Ana $30.000                       │
│                 Pedro $22.500              Pedro $10.000                     │
│   Cuenta        Cuenta común               Cuenta común                      │
│                 [Dejar esta]               [Usar esta]                       │
│                 Nada cambia.               Estos datos reemplazan a los de   │
│                                            ahora. Lo demás no cambia.        │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Posibles duplicados · Cuenta corriente · 12 ─ [Unir todos…] [Mantener todos…] ┐
│ Mientras no elijas, los dos cuentan en los saldos.                            │
│ Queda este                 Se elimina este                                    │
│ ● A 8 dic · Farmacia Sur   ● P ≠ 9 dic · ≠ FARMACIA SUR 01… [Unir]            │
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
    with a visually hidden "Distinto"; the values in `font-medium`; and their place above the equal ones, whose text is `text-muted-foreground`.
  - An amount keeps MASTER §2's sign and colour whether it differs or not; only its weight changes. It is left-aligned under its version (an
    override of §3's right-aligned amounts), so it is read with its column.
- **The choices** are `outline` small buttons at the foot of their own column. Under each, a `text-xs text-muted-foreground` line says
  what it does (the button's `aria-describedby`), always in view, never in a tooltip. None is `destructive` in colour, and "Unir" and
  "Unir las dos" stand in the page, not in a menu or dialog (an override of MASTER §5's rule on destructive actions): going through many has to be quick.
- **A choice takes effect at once**, without a second dialog, except "todos" (below). There is no undo *(approved, M7/DEC-714)*: the line beside the button
  says beforehand what will change, and says "No se puede deshacer." where the result can't be put back by hand.

### The money of one entry (DEC-704 Q5)

- Title: "{descripción} · {fecha}"; with no description, the text the list shows for it (`pages/transactions.md`), else its category. Rows: Monto (with its currency), Cuenta (or Desde and Hacia), Partes (one line per person). Partes shows
  only when at least one version is shared; the one that isn't reads "Sin compartir". Date, description, note and category are not listed: they merged on their own.
- **The two versions are of different types** (one Mac turned an expense into a transfer): Tipo is the first row. Categoría is listed, and
  changes with the choice, only when the two types don't use the same categories (one is a transfer, or an income against an expense or a refund); between an expense and
  a refund it merged on its own, like the description. The rows are both types' together; one a version doesn't have reads "—".
- "Dejar esta": nothing changes. "Usar esta": every row of the card becomes the other version's; the rest of the entry stays.
- Afterwards the entry can still be edited in Transacciones, so neither says "No se puede deshacer."

### Edited on one Mac, deleted on the other (DEC-706 Q7)

- It stays deleted, whichever came later. The left column says "Eliminado" under its header, with who and when; the right column shows the
  entry as edited: Monto, Cuenta, Categoría, Fecha, Descripción, Nota, only those with a value. No row carries `EqualNot`: there is
  nothing to compare them with.
- **Transactions only**. What a rule, a saved format or a recurring item edited on one Mac and deleted on the other does is not ruled yet (docs/05 rule 2), so
  none is raised as a conflict until it is.
- "Dejar eliminado": nothing changes. "Recuperar": the entry returns to the list and to the balances with that edit.

### Possible duplicates (DEC-707 Q10)

- **One card per account**, titled "Posibles duplicados · {cuenta}" with the number of pairs. Its line says that both count until the user
  chooses. A transfer goes under the account it leaves.
- A pair is listed only on a Mac that may see whole the account its two transactions share. For a payment between members that is the viewer's own side, and the card goes under that account. No card is ever titled with a hidden account.
- **One row per pair**, at least 52px (MASTER §4): two versions, each on two lines. The first is who recorded it (member dot and
  initial, with a visually hidden "de {nombre}", as MASTER §5.1), then "{fecha} · {descripción}". The second is the category, or "Sin categoría", with the
  amount at its right; for a transfer, `ArrowLeftRight` and the account it goes to. Then the two buttons, stacked. On the right version, each value that differs has `EqualNot` before it and is `font-medium`.
  "Compartido" and "Devolución" show as on the list (`pages/transactions.md`); on either side, `EqualNot` before "Compartido" says only that one is shared.
- **A pair that can't be joined** (the one that would go has a part already reimbursed) has the line "No se puede unir: ya hay un reembolso de una de sus partes."
  in the place of "Unir".
- The column headers are "Queda este" and "Se elimina este". Which one stays is Rust's to say, and is always the left one *(approved, M7/DEC-714)*. A user
  who wants the other text edits the one that stays.
- "Unir": the right one is deleted, on both Macs. "Mantener los dos": both stay, and that pair is never asked about again.
  The two lines that say so are the card's, once, not one per row; every button's `aria-describedby` names its line.
- **Many at once** *(approved, M7/DEC-714)*: the card's header has "Unir todos…" and "Mantener todos…", both `outline` small. Each shows only with two or more
  pairs it can act on, and {n} counts only those: for "Unir todos…", the pairs this Mac can join; one that can't be joined, or that only the other Mac can join, is left out. Each opens a
  `Dialog` (`sm:max-w-md`) that says how many pairs and what will happen; its footer has "Cancelar" (`outline`, default focus) and the action
  (primary). It sends the pairs that were listed when it opened, no others. "Unir todos…" goes down the pairs that can be joined and takes each one whose two transactions are in none already taken.
  The others are not sent: they close
  by themselves if their transaction was deleted (below), else they stay to be chosen one by one.
- **Going through them by keyboard:** see Keyboard. Enter on "Unir" joins a pair and lands on the next pair's "Unir".

### Two with the same name (docs/05 rule 8)

- Title: "Dos categorías se llaman «{nombre}»" (also for import formats, tags and payees; tags and payees have no screen yet, so theirs waits
  for one). The left column is the one that kept its name, the right one the one renamed.
  Rows: Dentro de (categories only) and En uso ("{n} movimientos"; not for formats).
- Neither is "in force", so the headers are the two names, without `Check`, each with who created it and when under it, as in "Two versions" above;
  a category that came with the app has "Viene con la app" there, with no dot or date.
- **The new name is Rust's**, `{nuevo nombre}` in the copy: "(2)", or the next free number when "(2)" was already taken. It is never put together on the page.
- "Unir las dos", at the foot of the left column: everything that uses the right one moves to the left one, and budgets of the same month are added up
  (DEC-707 D7). For a format: the left one stays and the right one is deleted. It says "No se puede deshacer."
- "Mantener las dos", at the foot of the right column: they stay as they are now, the new name included; the names can be changed in Categorías or in Importar.
- **Two formats, one "Hogar" and one "Solo en este Mac"**: not listed. Joining them
  would delete a format the other Mac uses, or replace it with one it can't see. The private one is always the one that takes the new name, whatever docs/05 rule 8 says of their ids (a departure
  from it, for slice 8), so nothing changes on the other Mac. Either can be renamed or deleted in Importar.
  A "Hogar" format is numbered by the names of "Hogar" formats only; a private one that is in the way takes the next number, on its own Mac.

### A category loop (docs/05 rule 9)

- Title: "«{categoría}» volvió al primer nivel". There are no versions to compare: one sentence names every category
  of the loop (two or more, as Rust lists them) and says that this one was taken out so all have a place. Under it, one `text-sm` line for each move that met in the
  loop, the newest first: the member's dot, who, when, and what went inside what.
- "Dejarla ahí": nothing changes. "Moverla…": opens Categorías' "Mover…" dialog for it (`pages/categories.md`); saving it closes the conflict,
  cancelling leaves it open.

### What this Mac can't see or can't choose

- **A conflict is listed only on a Mac that may have everything it shows** *(approved, M7/DEC-717; narrows the last point of this section)*: both versions, both transactions of
  a pair, both names. Each is judged by itself, by what the sending rule (ADR-0012, ADR-0016) says of it now: a shared expense and a payment between members may be shown
  on both Macs; anything else only where every account it uses may be seen whole. This page adds no rule of its own to that. If one of them may not be shown, this Mac has no card, no
  count, no text and no amount of the conflict, **whichever version is in force**, and the losing version is never sent to it.
- The conflict then stays on the other Mac, which chooses alone. **Each of its two choices must be possible on some Mac that lists it, except in a pair that can't be joined because of a reimbursement: that one is listed, with "Mantener los dos"**. If not, or if no Mac may
  show all of it, nobody is asked and the version in force stands: for example, each one moved the transaction to a private account of their own. So a card never
  sends the user to a Mac that has no card.
- When an entry one member edited leaves their Mac with no card, they can infer that the other moved it out of their sight. Accepted.
- **An account the viewer can't see**, in an entry they may see (shared, or a payment between members), is never named: it reads as MASTER §5.5's hidden account, in both columns and in every card.
  Two accounts hidden here always read as equal: no `EqualNot`, no "Distinto", and the row in its place among the equal ones. If nothing else differs, this Mac doesn't list the conflict.
- **A choice only the other Mac can make** (it would change the money of an entry whose account, **in either version**, is hidden here, or bring one back: DEC-706
  Q8) has no button. In its place, the line "Solo {nombre} puede elegir esta, en su Mac." The other choice stays. Both Macs list such a
  conflict *(approved, M7/DEC-714)*, as long as both may have everything it shows (above).

## The sidebar item

In MASTER §5.5: `TriangleAlert`, "Conflictos" and the count, last in the nav, only while something is open.

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy`.
- **Load error:** `ErrorAlert` + "Reintentar". **Not yet available:** the Hourglass block.
- **The last one is resolved while the page is open:** the item leaves the sidebar and the page stays, with an `Inbox` block: "No quedan conflictos."
  and "Lo que elegiste llega al otro Mac la próxima vez que se sincronicen." (only when a choice was made here since the page was opened), and an `outline` small "Ir a Resumen". The page
  never navigates by itself.
- **Opened with none** (Back, or a window left open): the same block with "No hay conflictos." and no second sentence.
- **Choosing:** the pressed button is locked (MASTER §7.3 R4), and so are the other choices of the page (R5): they are one command.
- **A failure:** `toast.error` with the code's text; the card stays as it was and focus stays on the button.

## Resolved on the other Mac meanwhile

- **It arrives while the page is open:** the card or row goes, and a visually hidden polite status says "Se resolvió en el otro Mac: {título}."
  Several at once say "{n} se resolvieron en el otro Mac." There is no toast.
- **It was no longer open when the user chose** (resolved on the other Mac, or settled in another window, and the page had not refreshed): Rust refuses and
  writes nothing. A plain toast says "Ya estaba resuelto; no se cambió nada." and the list refetches.
- **What it is about changed since it was shown, and the question still stands** (another description, another category in a pair): Rust refuses and writes nothing. The card refetches and shows, above its
  versions, "Cambió mientras lo veías; revisa de nuevo." (`role="alert"`, `CircleAlert`, `warning`).
- **Settled somewhere else, on either Mac**: a conflict closes by itself, on both Macs, when what it asks no longer holds. On the page it goes as when
  resolved on the other Mac, without the status text. Rust decides; by kind:
  - money of an entry: its money is edited again, or the entry is deleted;
  - edited and deleted: the entry is restored;
  - possible duplicates: one of the two is deleted, or edited so that they no longer match;
  - equal names: one of the two is renamed, joined to another or deleted;
  - category loop: the category is moved, joined to another or deleted.
- When this Mac may no longer have everything a conflict shows, its card goes without the status text and its copy of the losing version is removed; the other Mac keeps its card.
- **In "todos":** the pairs already resolved or changed are left alone, and the toast counts them: "Se unieron 11 pares. 1 había cambiado y quedó igual."
- **Each Mac chose before syncing:** the later choice holds on both, with no new conflict *(approved, M7/DEC-714)*.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav label | Conflictos | Conflicts |
| intro | Al sincronizar hubo cambios que no calzan. Nada se perdió: elige con qué quedarte. | Some changes didn't fit together when syncing. Nothing was lost: choose what to keep. |
| in force | Vale ahora | In use now |
| other version | La otra versión | The other version |
| made by | {nombre} · {día}, {hora} | {name} · {day}, {time} |
| differs (hidden) | Distinto | Different |
| rows | Tipo / Monto / Cuenta / Desde / Hacia / Partes / Categoría / Fecha / Descripción / Nota / Dentro de / En uso | Type / Amount / Account / From / To / Shares / Category / Date / Description / Note / Inside / Used by |
| not shared | Sin compartir | Not shared |
| no category | Sin categoría | No category |
| money sentence | Los dos cambiaron el dinero de este movimiento. Vale la última edición. | You both changed the money of this transaction. The latest edit is in use. |
| keep this | Dejar esta | Keep this one |
| keep effect | Nada cambia. | Nothing changes. |
| use this | Usar esta | Use this one |
| use effect | Estos datos reemplazan a los de ahora. Lo demás no cambia. | These details replace the ones in use. Nothing else changes. |
| deleted sentence | {nombre} lo eliminó y {otro} lo editó. Sigue eliminado. | {name} deleted it and {other} edited it. It stays deleted. |
| deleted | Eliminado | Deleted |
| keep deleted | Dejar eliminado | Leave it deleted |
| bring back | Recuperar | Bring it back |
| bring back effect | Vuelve a la lista y a los saldos, con esta edición. | It returns to the list and the balances, with this edit. |
| duplicates title | Posibles duplicados · {cuenta} | Possible duplicates · {account} |
| duplicates count (hidden) one / other | {n} par / {n} pares | {n} pair / {n} pairs |
| duplicates sentence | Mientras no elijas, los dos cuentan en los saldos. | Until you choose, both count in the balances. |
| join effect | Unir: queda el de la izquierda y el otro se elimina de los dos Mac. No se puede deshacer. | Merge: the one on the left stays and the other is deleted from both Macs. It can't be undone. |
| can't join | No se puede unir: ya hay un reembolso de una de sus partes. | Can't merge: one of its shares has been paid back. |
| keep both effect | Mantener los dos: son movimientos distintos y no se vuelve a preguntar. | Keep both: they are different transactions, and you won't be asked again. |
| stays / goes | Queda este / Se elimina este | This one stays / This one is deleted |
| join / keep both | Unir / Mantener los dos | Merge / Keep both |
| join all / keep all | Unir todos… / Mantener todos… | Merge all… / Keep all… |
| join all title | ¿Unir {n} pares? | Merge {n} pairs? |
| join all body | De cada par queda el de la izquierda y el otro se elimina de los dos Mac. No se puede deshacer. | The one on the left of each pair stays and the other is deleted from both Macs. It can't be undone. |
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
| same name sentence | Al sincronizar quedaron dos con el mismo nombre, y una pasó a llamarse «{nuevo nombre}». | After syncing, two had the same name, and one is now called “{new name}”. |
| same name sentence (format, payee) | Al sincronizar quedaron dos con el mismo nombre, y uno pasó a llamarse «{nuevo nombre}». | After syncing, two had the same name, and one is now called “{new name}”. |
| came with the app | Viene con la app | Comes with the app |
| used by one / other | {n} movimiento / {n} movimientos | {n} transaction / {n} transactions |
| merge two | Unir las dos | Merge them |
| merge two (format, payee) | Unir los dos | Merge them |
| merge category effect | Todo lo que usa «{nuevo nombre}» pasa a «{nombre}», y los presupuestos del mismo mes se suman. No se puede deshacer. | Everything that uses “{new name}” moves to “{name}”, and budgets for the same month are added up. It can't be undone. |
| merge format effect | Queda «{nombre}» y se elimina «{nuevo nombre}». No se puede deshacer. | “{name}” stays and “{new name}” is deleted. It can't be undone. |
| merge tag or payee effect | Todo lo que usa «{nuevo nombre}» pasa a «{nombre}». No se puede deshacer. | Everything that uses “{new name}” moves to “{name}”. It can't be undone. |
| keep two | Mantener las dos | Keep both |
| keep two (format, payee) | Mantener los dos | Keep both |
| keep two effect | Quedan con estos nombres; puedes cambiarlos en {página}. | They keep these names; you can change them in {page}. |
| loop title | «{categoría}» volvió al primer nivel | “{category}” went back to the top level |
| loop sentence | Al juntar lo que movió cada uno, estas categorías quedaban una dentro de otra: {lista}. Por eso «{categoría}» volvió al primer nivel, con sus subcategorías y movimientos. | Put together, your moves left these categories inside one another: {list}. So “{category}” went back to the top level, with its subcategories and transactions. |
| loop move | {nombre} · {día}, {hora}: «{categoría}» dentro de «{madre}» | {name} · {day}, {time}: “{category}” inside “{parent}” |
| leave there | Dejarla ahí | Leave it there |
| move | Moverla… | Move it… |
| move effect | Eliges dentro de qué categoría va. | You choose which category it goes inside. |
| only the other | Solo {nombre} puede elegir esta, en su Mac. | Only {name} can choose this one, on their Mac. |
| all done | No quedan conflictos. | No conflicts left. |
| all done next | Lo que elegiste llega al otro Mac la próxima vez que se sincronicen. | What you chose reaches the other Mac the next time they sync. |
| none | No hay conflictos. | There are no conflicts. |
| go home | Ir a Resumen | Go to Overview |
| resolved there (hidden) | Se resolvió en el otro Mac: {título}. | Resolved on the other Mac: {title}. |
| resolved there, several (hidden) | {n} se resolvieron en el otro Mac. | {n} were resolved on the other Mac. |
| already resolved | Ya estaba resuelto; no se cambió nada. | It was already resolved; nothing was changed. |
| changed meanwhile | Cambió mientras lo veías; revisa de nuevo. | It changed while you were looking; check it again. |

**Accessible names.** Every choice is named "{texto del botón}: {de qué}" ("{button text}: {what about}"), so it starts with what is seen. {de qué} is the card's title; in a pair, the left version's description, date and amount;
for the "todos" buttons, the account. "Usar esta: Supermercado Líder · 20 dic", "Unir: Farmacia Sur, 8 dic, −$8.500", "Unir todos…: Cuenta corriente".

## Keyboard

- Tab goes through the cards in order; in a card, the left choice, then the right one. No letter shortcuts.
- **In a duplicates card,** ↑ and ↓ move to the same button of the previous or next pair and stop at the ends; Tab goes from "Unir" to
  "Mantener los dos" and on to the next pair.
- **Enter, Enter, Enter:** after a choice, focus lands on the same button of the next pair, so a list is gone through with one key and Tab only where the
  answer changes. A held key counts once (repeats are ignored), and so does a double click: the row that moves up under the pointer never
  takes the second click.
- Esc closes the "todos" dialogs. ⌘Z keeps its meaning (MASTER §5): it never undoes a choice made here.

## Focus (MASTER §7.3)

- **After a choice** (R6), once the list shows it. In a duplicates card: the same button of the next pair, else of the previous one; a pair without "Unir" is entered at "Mantener los dos". When the card is gone, and in
  every other card: the next card's title (`tabIndex=-1`), else the previous card's, else the page title (R11 d). Landing on a title, not on
  its first button, means a repeated Enter never answers a different question. Unlike a page title, a card title shows the focus ring, so its place is seen.
- **"Todos" dialogs:** cancelled, back to the button that opened them (R11 b). If the button is gone by then, or once done with pairs left: the first pair's "Unir", or its "Mantener los dos" when it has none. Done with none left: as when the card is gone.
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
