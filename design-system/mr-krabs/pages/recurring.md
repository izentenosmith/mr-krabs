# Page: Recurrentes (rules, since last run, detection) and the launch banner

> **Status:** pending the owner's content approval (DEC-104 Q11). Builder: U2
> `feat/ui-recurring` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for recurring bills, subscriptions and income
(FR-BU-06, FR-TX recurring; DEC-102 Q6, DEC-103 Q7–Q8, DEC-100 Q1). Data (C0 contract; field
names are C0's): `recurring_list`, `recurring_upsert`, `recurring_delete`,
`recurring_since_last_run`, `recurring_candidates`, `recurring_post`, `recurring_link`,
`recurring_skip`, `recurring_detect {from?, to?}`, `recurring_dismiss`, `account_list`,
`category_tree`. Kit pieces used: `ReportAmount`, `notAvailableToast`, `usePeriodNames`.

Nothing is ever posted without a person confirming it (DEC-100 Q1: no auto-post), and an
occurrence counts as paid only when an entry carries its rule (DEC-103 Q7).

## Layout

```
Recurrentes                                        [Buscar patrones] [+ Nueva regla]
┌ Desde la última vez ───────────────────────────────────────────────────────────┐
│ ⏱ Atrasado  5 nov   Arriendo      Gasto fijo  $650.000      [Registrar] [Omitir] │
│             10 nov  Netflix       Suscripción $9.990        [Registrar] [Omitir] │
│             10 dic  Netflix       Primero registra u omite el 10 nov.          │
└────────────────────────────────────────────────────────────────────────────────┘
┌ Reglas ─────────────────────────────────────────────────────────────────────────┐
│ Nombre    Tipo         Frecuencia             Próxima  Monto esperado   Último          │
│ Arriendo  Gasto fijo   Mensual, día 5         5 dic    $650.000         $650.000        │
│ Luz       Gasto fijo   Mensual, día 12 (+3)   12 dic   $35.000 – $60.000 ⚠ $72.400 Fuera de rango │
│ Sueldo    Ingreso      Mensual, día 20 (+5)   20 dic   ≈ $3.000.000 ± 5 %  $3.010.000   │
└─────────────────────────────────────────────────────────────────────────────────┘
┌ Sugerencias · últimos 12 meses ─────────────────────────────────────────────────┐   (after "Buscar patrones")
│ SPOTIFY  Cuenta corriente · Suscripciones  Mensual, día 3  $5.990  8 movimientos │
│                                                     [Crear regla] [Descartar]   │
└─────────────────────────────────────────────────────────────────────────────────┘
```

- **Header row** (MASTER §5.4): outline "Buscar patrones" and the page's one primary button
  "Nueva regla" (`Plus`). No period stepper.
- Three `Card`s stacked 24px apart (as Resumen): "Desde la última vez", "Reglas", and
  "Sugerencias" once the user has searched in this visit.
- **Amount text** (everywhere on this page and in Próximos): each amount is a Rust `display`;
  the UI only places them in i18n templates — exact "{monto}", approximate "≈ {monto} ± {tolerancia}"
  (the tolerance as Rust's `PercentDto.display`), range "{mín} – {máx}". Never computed in TS.
- **Frequency text** comes from C0's structured fields of the rule (frequency, interval, day,
  window), never by parsing the `rrule` string in TS: "Semanal" / "Cada {n} semanas",
  "Mensual, día {d}" / "Cada {n} meses, día {d}" / "Mensual, último día", "Anual, {d} de {mes}" /
  "Anual, último día de {mes}"; a window adds " (+{n})" with `title` "Puede llegar hasta {n} días
  después". Month names from the i18n catalogue (MASTER §5.4).
- **Kind** shows as icon + label (`text-sm`): Gasto fijo (`Receipt`), Suscripción (`RefreshCw`),
  Ingreso (`HandCoins`); color `muted-foreground` for the icon, label `foreground`.

## Desde la última vez (since last run)

- Rows from `recurring_since_last_run`: every unpaid occurrence from each rule's next date to
  today (DEC-103 Q7), oldest first. Row (40px): the occurrence date (`usePeriodNames`), the rule
  name, kind, expected amount, `text-xs text-muted-foreground` "{cuenta} · {categoría}", then the
  actions.
- **Overdue** (Rust's state: past the window's last day): before the date, `Clock` (14px) +
  visible "Atrasado" in `warning` (MASTER §2 uses `warning` for a bill outside expectations; it
  is never `destructive`: nothing failed).
- **Actions:** outline small "Registrar" and ghost small "Omitir". **Only each rule's oldest
  pending occurrence has them**; a rule's later rows show `text-xs text-muted-foreground`
  "Primero registra u omite el {fecha}." in the actions cell, because posting or skipping moves
  the rule's next date past that occurrence (DEC-102 Q6). *(proposed, pending owner approval;
  cross-slice ask to R1: confirm that acting on a later occurrence is rejected.)*
- **Empty:** the card shows one `text-sm text-muted-foreground` line "Todo al día: no hay pagos
  ni ingresos pendientes." (not the Inbox block: the page's content is the rules list).

### Registrar (post or link)

"Registrar" opens a `Dialog` "Registrar {nombre}" (MASTER §7.1):

```
Registrar Luz · 12 nov
¿Ya está registrado?
(•) Registrar un movimiento nuevo
( ) 13 nov · ENEL PAGO EN LINEA · $58.200
Monto   [   58.200] CLP        Fecha [2026-11-12]
Cuenta corriente · Servicios básicos — de la regla
                                          [Cancelar] [Registrar]
```

- **Candidates** (`recurring_candidates` for this occurrence: unlinked entries in its window with
  the template's account and category, DEC-103 Q7): a radio group "¿Ya está registrado?" with
  "Registrar un movimiento nuevo" (default) and one item per candidate, "{fecha} · {descripción}
  · {monto}". With no candidates the group is not shown. While candidates load, the group shows
  "Buscando movimientos…" (`aria-busy`) and the form below already works.
- **New entry:** **Monto** (`MoneyInput`, the template's currency) preset to the expected amount
  for exact and approximate rules (Rust's text of `expected`), empty for a range; **Fecha** preset
  to the occurrence date. Account and category are the template's, shown as text with "— de la
  regla" (change them by editing the rule). Submit "Registrar" → `recurring_post` with the
  confirmed amount and date.
- **A candidate chosen:** Monto and Fecha are hidden, and the submit button reads "Vincular" →
  `recurring_link` (the entry gains the rule; its amount is not changed).
- On success the dialog closes, the occurrence leaves the list, the rules list refetches (Próxima
  and Último change). No toast: the row leaving and the rule's "Último" are the feedback.
- `VALIDATION` on Monto/Fecha shows under them; a candidate linked meanwhile on the other device
  answers `VALIDATION` as the form-level message "Ese movimiento ya está vinculado. Elige otro."
  (C0's code; the candidates refetch).

### Omitir

"Omitir" opens a small `Dialog`: title "¿Omitir {nombre} del {fecha}?", body "No se registrará
nada para esta fecha; la regla sigue con la próxima." Footer "Cancelar" (outline, default focus)
and "Omitir" (primary) → `recurring_skip`. No undo (there is no un-skip command in M4). On
success the dialog closes and the row leaves the list.

## Reglas

- Rows from `recurring_list`, in Rust's order (next date first). A `<table>`, `text-[13px]`,
  rows 36px, amounts right-aligned `tabular-nums`. Columns: **Nombre** (a button "Editar
  {nombre}" whose text is the name, opening the editor), **Tipo**, **Frecuencia**, **Próxima**
  (next date), **Monto esperado**, **Cuenta · Categoría** (`text-xs`, truncate with `title`),
  **Último** (the last paid occurrence's amount `display`, or "—").
- **FR-BU-06 flag** (computed on read in Rust, DEC-103 Q7: exact = equal; approximate = expected
  ± tolerance; range = min ≤ x ≤ max, all inclusive): when the last paid amount is outside,
  the Último cell shows `TriangleAlert` (12px) + the amount + visible `text-xs` "Fuera de rango",
  all `warning` (MASTER §2 "Out-of-range bill"); its `title` reads "Esperado: {monto esperado}".
  Inside or no flag: the amount in `foreground`, no icon.
- A last row-action cell holds a ghost icon `MoreHorizontal` "Más acciones para {nombre}" menu:
  "Editar…", separator, "Eliminar…" in `destructive` text (MASTER §5).
- **Empty:** the `Inbox` block "Aún no hay reglas. Crea una con «Nueva regla» o busca patrones en
  tus movimientos." (it points at the primary; "Buscar patrones" is the outline beside it).

### Editor (Nueva regla / Editar regla)

A `Dialog` (MASTER §7.1 fields), bounded to the window and scrolling between header and footer:

```
Nueva regla
Nombre       [Luz                    ]
Tipo         [Gasto fijo ▾]
Cuenta       [Cuenta corriente ▾]   Categoría [Servicios básicos ▾]
Descripción  [ENEL                   ]  Se usa al registrar.
Frecuencia   [Mensual ▾]  Cada [1] meses   Día [12 ▾]
Próxima fecha [2026-12-12]
Ventana      [3] días  Puede llegar hasta 3 días después.
Monto        ( ) Exacto  ( ) Aproximado  (•) Rango
             Mínimo [ 35.000] CLP   Máximo [ 60.000] CLP
                                   [Eliminar]      [Cancelar] [Guardar]
```

- **Nombre** (required). **Tipo**: native `<select>` Gasto fijo (`bill`), Suscripción
  (`subscription`), Ingreso (`income`). The schema's `transfer` kind is not offered in M4 (a
  template is an account + a category, DEC-102 Q6). *(proposed, pending owner approval)*
- **Cuenta** (live accounts) and **Categoría** (the expense picker for Gasto fijo and
  Suscripción, the income picker for Ingreso; switching Tipo between them clears Categoría).
- **Descripción** (optional, the posted entry's description), hint "Se usa al registrar."
- **Frecuencia**: native `<select>` Semanal / Mensual / Anual (`WEEKLY|MONTHLY|YEARLY`, the
  DEC-102 Q6 subset); **Cada** (text, `inputMode="numeric"`, width 4rem; INTERVAL ≥ 1 is Rust's
  check) followed by the unit "semanas" / "meses" / "años". **Día** (Mensual and Anual only):
  native `<select>` 1–31 and "Último día" (BYMONTHDAY −1); hint "Si el mes es más corto, se usa su
  último día." Weekly has no Día: it repeats on Próxima fecha's weekday (hint "Se repite el mismo
  día de la semana que la próxima fecha."); Anual repeats in Próxima fecha's month.
- **Próxima fecha** (date, required): the first occurrence to expect (`next_date`).
- **Ventana** (text, `inputMode="numeric"`, default 0): "Puede llegar hasta {n} días después."
  with the example hint "Para un sueldo que llega entre el 20 y el 25: día 20 y 5 días."
  (window = date … date + n, DEC-102 Q6; n ≥ the period is Rust's `VALIDATION`).
- **Monto**: a radio group Exacto / Aproximado / Rango (default Exacto). Exacto: **Monto**.
  Aproximado: **Monto** + **Tolerancia** (text, `inputMode="decimal"`, suffix "%"; 0–100 is
  Rust's). Rango: **Mínimo** + **Máximo** (min > max is Rust's `VALIDATION`). Amounts are
  `MoneyInput` in the account's currency, sent as text.
- Footer: (edit only) ghost destructive "Eliminar" on the left; "Cancelar" (outline) and
  "Guardar" (primary) → `recurring_upsert`. Errors under the fields Rust names; others are the
  form-level message.
- **Eliminar** (from the editor or the menu) opens a confirmation `Dialog` "Eliminar «{nombre}»",
  body "Los movimientos ya registrados se mantienen; dejarán de contar como pagos de esta regla."
  *(proposed text, pending owner approval; cross-slice ask to R1: what `recurring_delete` does
  to `recurring_rule_id` on posted entries — the body follows R1's answer)*. Footer "Cancelar"
  (default focus) and "Eliminar" (`destructive`) → `recurring_delete`. Toast "Regla eliminada",
  no undo.

## Sugerencias (detection)

- "Buscar patrones" calls `recurring_detect {}` (default: the last 12 months, DEC-103 Q8). While
  it runs the button is `aria-disabled` + `aria-busy` (R4). Its answer opens (or replaces) the
  "Sugerencias" card after "Reglas"; the card lives until the user leaves the page.
- Each suggestion (a list, rows 56px): the normalized description (`text-sm font-medium`),
  "{cuenta} · {categoría}" (`text-xs text-muted-foreground`), the suggested frequency text (as
  Reglas, day "−1" = "último día"), the amount text (exact or range), "{n} movimientos"; then
  outline small "Crear regla" and ghost small "Descartar".
- **Crear regla** opens the editor in create mode prefilled from the suggestion (name =
  description, kind Gasto fijo for an expense category or Ingreso for income, account, category,
  frequency, day, window, amount mode and amounts, Próxima fecha = Rust's next expected date).
  Saving creates the rule and removes the suggestion from the card.
- **Descartar** calls `recurring_dismiss` (kept on this device only, DEC-103 Q8) and removes the
  row. No toast, no undo.
- **Empty answer:** the card shows "No encontramos patrones nuevos en los últimos 12 meses."

## Launch banner (since last run)

- Once per app launch, after `recurring_since_last_run` answers with at least one occurrence, a
  banner sits at the top of the content column, above the page header row, on every page except
  Recurrentes: a bordered `Card` row (`bg-card`, `p-3`, `text-sm`), Lucide `Repeat` (16px,
  `muted-foreground`), "Tienes {n} pagos o ingresos recurrentes pendientes desde la última vez."
  (singular "1 pago o ingreso recurrente pendiente"), a link-styled ghost small "Revisar" (a
  TanStack `Link` to Recurrentes), and a ghost icon `X` "Ocultar aviso".
- It is `role="status"` (announced once, politely, when it appears). Information, never
  `warning`.
- "Ocultar aviso" hides it for the rest of this launch (kept in memory, never stored or synced).
  Visiting Recurrentes also hides it for the launch. It reappears on the next launch if
  occurrences are still pending.
- The count follows the since-last-run data: posting or skipping on another page (or the other
  device, via sync) updates it; at 0 the banner disappears.
- On a grid page the banner is outside the grid region, above the header row (the region still
  fills the rest, R1).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card while its read is pending.
- **Not yet available:** per card, the Hourglass block (`recurring_list` → Reglas and the primary
  disabled; `recurring_since_last_run` → Desde la última vez; `recurring_detect` → the
  not-available toast and no Sugerencias card). In a dialog, the dialog's message. The banner
  never shows for `NOT_IMPLEMENTED`.
- **Load error:** per card, `ErrorAlert` + outline "Reintentar". The banner never shows an error;
  it just doesn't appear.
- **Errors outside a form** (Descartar): `toast.error` per MASTER §7.2.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav | Recurrentes | Recurring |
| detect | Buscar patrones | Find patterns |
| new rule | Nueva regla | New rule |
| since last run | Desde la última vez | Since last time |
| overdue | Atrasado | Overdue |
| post | Registrar | Record |
| skip | Omitir | Skip |
| act on oldest first | Primero registra u omite el {fecha}. | First record or skip {date}. |
| all clear | Todo al día: no hay pagos ni ingresos pendientes. | All caught up: nothing pending. |
| post title | Registrar {nombre} | Record {name} |
| already recorded | ¿Ya está registrado? | Already recorded? |
| post new | Registrar un movimiento nuevo | Record a new transaction |
| searching | Buscando movimientos… | Looking for transactions… |
| from the rule | — de la regla | — from the rule |
| link | Vincular | Link |
| already linked | Ese movimiento ya está vinculado. Elige otro. | That transaction is already linked. Choose another. |
| skip title | ¿Omitir {nombre} del {fecha}? | Skip {name} on {date}? |
| skip body | No se registrará nada para esta fecha; la regla sigue con la próxima. | Nothing will be recorded for this date; the rule continues with the next one. |
| rules | Reglas | Rules |
| col name / kind / freq / next / expected / account / last | Nombre / Tipo / Frecuencia / Próxima / Monto esperado / Cuenta · Categoría / Último | Name / Type / Frequency / Next / Expected amount / Account · Category / Last |
| kind bill / subscription / income | Gasto fijo / Suscripción / Ingreso | Bill / Subscription / Income |
| out of range | Fuera de rango | Out of range |
| expected | Esperado: {monto} | Expected: {amount} |
| approx | ≈ {monto} ± {tolerancia} | ≈ {amount} ± {tolerance} |
| range | {mín} – {máx} | {min} – {max} |
| weekly / every n weeks | Semanal / Cada {n} semanas | Weekly / Every {n} weeks |
| monthly day / every n months | Mensual, día {d} / Cada {n} meses, día {d} | Monthly, day {d} / Every {n} months, day {d} |
| monthly last | Mensual, último día | Monthly, last day |
| yearly | Anual, {d} de {mes} / Anual, último día de {mes} | Yearly, {month} {d} / Yearly, last day of {month} |
| window title | Puede llegar hasta {n} días después | May arrive up to {n} days later |
| more actions | Más acciones para {nombre} | More actions for {name} |
| edit / delete | Editar… / Eliminar… | Edit… / Delete… |
| empty rules | Aún no hay reglas. Crea una con «Nueva regla» o busca patrones en tus movimientos. | No rules yet. Create one with “New rule” or find patterns in your transactions. |
| editor titles | Nueva regla / Editar regla | New rule / Edit rule |
| fields | Nombre / Tipo / Cuenta / Categoría / Descripción / Frecuencia / Cada / Día / Próxima fecha / Ventana / Monto / Tolerancia / Mínimo / Máximo | Name / Type / Account / Category / Description / Frequency / Every / Day / Next date / Window / Amount / Tolerance / Minimum / Maximum |
| description hint | Se usa al registrar. | Used when recording. |
| units | semanas / meses / años / días | weeks / months / years / days |
| last day | Último día | Last day |
| day hint | Si el mes es más corto, se usa su último día. | In shorter months, the last day is used. |
| weekly hint | Se repite el mismo día de la semana que la próxima fecha. | Repeats on the next date's weekday. |
| window hint | Puede llegar hasta {n} días después. Para un sueldo que llega entre el 20 y el 25: día 20 y 5 días. | May arrive up to {n} days later. For pay that arrives between the 20th and 25th: day 20 and 5 days. |
| amount modes | Exacto / Aproximado / Rango | Exact / Approximate / Range |
| delete title / body | Eliminar «{nombre}» / Los movimientos ya registrados se mantienen; dejarán de contar como pagos de esta regla. | Delete “{name}” / Recorded transactions stay; they no longer count as payments of this rule. |
| deleted | Regla eliminada | Rule deleted |
| suggestions | Sugerencias · últimos 12 meses | Suggestions · last 12 months |
| n entries | {n} movimientos | {n} transactions |
| create rule / dismiss | Crear regla / Descartar | Create rule / Dismiss |
| no suggestions | No encontramos patrones nuevos en los últimos 12 meses. | No new patterns in the last 12 months. |
| banner | Tienes {n} pagos o ingresos recurrentes pendientes desde la última vez. | You have {n} recurring payments or income pending since last time. |
| banner one | Tienes 1 pago o ingreso recurrente pendiente desde la última vez. | You have 1 recurring payment or income pending since last time. |
| review / hide | Revisar / Ocultar aviso | Review / Hide notice |

## Keyboard

- No page shortcuts and no roving focus: the lists are plain tables and lists whose controls are
  ordinary tab stops (each row: its actions in order). Esc closes a dialog or menu (MASTER §5).
- In the Registrar dialog the candidate radio group is one tab stop (← → / ↑ ↓ choose).
- The menu trigger opens with Enter, Space or ↓ (Radix).

## Focus (MASTER §7.3)

- **Registrar / Omitir done:** the row leaves the list; focus goes to the next row's first
  action ("Registrar" of the next actionable row), else the previous row's, else "Nueva regla"
  (R11 a, c) — only once the refetched list shows the change (R6). When the next row of the same
  rule becomes actionable (its predecessor was done), it is that row.
- **Registrar / Omitir cancelled:** focus returns to the button that opened it (R11 b).
- **Editor saved or cancelled:** focus returns to its opener ("Nueva regla", the rule's name
  button, the menu's row → its name button, or "Crear regla" — when "Crear regla"'s suggestion
  left the card on save, to the next suggestion's "Crear regla", else "Buscar patrones").
- **Rule deleted:** focus goes to the next rule's name button, else the previous, else "Nueva
  regla" (R11 a, c).
- **Descartar:** the next suggestion's "Crear regla", else the previous, else "Buscar patrones".
- **Buscar patrones answered:** focus stays on the button; the new card is announced by its
  heading when reached (no live region; R10: an answer never pulls focus).
- **Banner:** never takes focus. "Revisar" navigates (focus follows the router's default).
  "Ocultar aviso" or the count reaching 0 while focus is in the banner: focus goes to the page
  title without a ring (R11 d).

## Scrolling

- Window scroll (R1: not a grid page). Rules and since-last-run lists over 50 rows virtualize
  with the window (R3); a household rarely has 50, but the rule holds.
- Dialogs are bounded to the window and scroll between header and footer; at 1024×700 the editor
  scrolls with "Guardar" visible.
- The banner is in flow above the header row and scrolls away with the page; on grid pages it
  stays put above the header row and the grid region shrinks to fit (R1).

## Late results

- **One write per kind (R5):** while a Registrar, Vincular or Omitir is in flight, the other rows'
  "Registrar"/"Omitir" do nothing; the dialog in flight cannot close (R4).
- **The occurrence is gone when the answer arrives** (posted or skipped on the other device and
  synced, or the list refetched without it): success → only the refetch; `VALIDATION` → its
  message as `toast.error` and the dialog closes, focus as "done" above (R7).
- **Candidates answer after the user chose "Registrar un movimiento nuevo" and typed:** the
  group appears without changing the choice or the typed values (R9: a late answer never
  overwrites input).
- **Candidates for an occurrence no longer open:** dropped (R9).
- **Detection answers after the user left the page:** dropped; nothing is shown on return (the
  card lives only for the visit).
- **A second "Buscar patrones"** while one runs does nothing (R4); the card shows only the latest
  answer.
- **Banner count:** follows the latest since-last-run answer only; an answer that arrives after
  the user hid the banner changes nothing visible.
