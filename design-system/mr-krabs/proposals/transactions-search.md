# Proposal: search in Transacciones

> **Not in force.** Set aside by the owner on 2026-12-31 until it has a requirement and a milestone
> ([roadmap](../../../docs/07-roadmap.md), "After v1"). No code follows this file.

**Why.** Finding one movement means scrolling. No view has a search, and ⌘F does nothing.
**This is a new feature**, with no requirement or milestone yet.

**New text, `pages/transactions.md`:**

> - **Where:** on the filter line under the page header row, which is then always shown. The search field is first (`Search` icon,
>   240px, 32px high, placeholder and accessible name "Buscar movimientos"), then "Filtrado por…" when there is a filter.
>   The header row has no room for it at 1024×700.
> - **What it finds:** movements whose description, note, category or account contains the text, without regard to case or
>   accents, inside the current lens and filters. Rust searches; the UI never filters the loaded pages by itself.
> - It asks 300ms after the last key. The text is part of the URL, and each search replaces the history entry (§7.3 R12).
> - **Keyboard:** ⌘F focuses the field and selects its text. Esc clears it; with nothing typed, Esc does nothing. ↓ goes to the first row.
> - **Nothing found:** "No hay movimientos con «{texto}»." with an `outline` button "Borrar búsqueda", which returns focus to the field.
> - **Focus:** stays in the field while results change; their number is announced politely. **Scrolling:** a new search goes back
>   to the top. **Late results:** only the last text's answer is shown; the list stays, with `aria-busy`, until it arrives (R9 b).
> - "Exportar CSV…" exports what the search shows, as with any filter.

**New text, MASTER §5, Keyboard:** "⌘F: search, in Transacciones. On other pages it does nothing."

| Key | es-CL | en |
|---|---|---|
| search | Buscar movimientos | Search transactions |
| none | No hay movimientos con «{texto}». | No transactions match “{text}”. |
| clear | Borrar búsqueda | Clear search |
| found one / other | {n} movimiento / {n} movimientos | {n} transaction / {n} transactions |

**Needs, in Rust:** a text filter in `TxQuery`, shared by the CSV export, and the number of matches. Also a new requirement in
`docs/01-requirements.md` and a place in the roadmap.
