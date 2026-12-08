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
│ ⏱ Atrasado 10 oct Netflix · Suscripción          $9.990  [Registrar] [Omitir] │
│              Tarjeta Visa · Suscripciones                                       │
│ ⏱ Atrasado 5 nov  Arriendo · Gasto fijo         $650.000  [Registrar] [Omitir] │
│              Cuenta corriente · Vivienda                                        │
│ ⏱ Atrasado 10 nov Netflix · Suscripción          $9.990  Primero registra u    │
│                                                           omite el 10 oct.      │
└────────────────────────────────────────────────────────────────────────────────┘
┌ Reglas ─────────────────────────────────────────────────────────────────────────┐
│ Nombre            Frecuencia            Próxima  Monto esperado       Último     ⋯ │
│ Arriendo          Mensual, día 5        5 nov    $650.000             $650.000   ⋯ │
│ Gasto fijo · Cuenta corriente · Vivienda                                        │
│ Luz               Mensual, día 12 (+3)  12 dic   $35.000 – $60.000  ⚠ $72.400  ⋯ │
│ Gasto fijo · Cuenta corriente · Servicios básicos            Fuera de rango     │
│ Sueldo            Mensual, día 20 (+5)  20 dic   ≈ $3.000.000 ± 5 %  $3.010.000 ⋯ │
└─────────────────────────────────────────────────────────────────────────────────┘
┌ Sugerencias · últimos 12 meses ─────────────────────────────────────────────────┐   (after "Buscar patrones")
│ SPOTIFY  Cuenta corriente · Suscripciones  Mensual, día 3  $5.990  8 movimientos │
│                                                     [Crear regla] [Descartar]   │
└─────────────────────────────────────────────────────────────────────────────────┘
```

(The sketch is on 12 nov: Netflix's 10 oct and 10 nov and Arriendo's 5 nov are unpaid, so
Arriendo's Próxima is still 5 nov; posting or skipping moves it, DEC-102 Q6. Rows are oldest
first; each pending row past its window shows its own "Atrasado".)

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
  Ingreso (`HandCoins`), Transferencia (`ArrowLeftRight`, MASTER §2's `⇄`); color
  `muted-foreground` for the icon, label `foreground`.
- **Account text** of a rule or occurrence: "{cuenta} · {categoría}" for Gasto fijo, Suscripción
  and Ingreso; "{desde} → {hacia}" for Transferencia (DEC-108). Wherever this page or Próximos
  writes "{cuenta} · {categoría}" below, a transfer rule shows its "{desde} → {hacia}".

## Desde la última vez (since last run)

- Rows from `recurring_since_last_run`: every unpaid occurrence from each rule's next date to
  today (DEC-103 Q7), oldest first. Two-line row (52px): line 1 — the overdue badge if any, the
  occurrence date (`usePeriodNames`), "{nombre} · {tipo}", the expected amount right-aligned, then
  the actions; line 2 — `text-xs text-muted-foreground` "{cuenta} · {categoría}" (truncate with
  `title`). This fits the ~720px content column at 1024×700.
- **Overdue** (Rust's state per occurrence: past the window's last day), on each such row: before
  the date, `Clock` (14px) + visible "Atrasado" in `warning` (MASTER §2 uses `warning` for a bill outside expectations; it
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
  the template's account and category, DEC-103 Q7; for a transfer rule, unlinked transfers
  between its Desde and Hacia accounts, a requirement on R1's candidate search, DEC-108): a radio group "¿Ya está registrado?" with
  "Registrar un movimiento nuevo" (default) and one item per candidate, "{fecha} · {descripción}
  · {monto}". With no candidates the group is not shown. While candidates load, the group shows
  "Buscando movimientos…" (`aria-busy`) and the form below already works. If candidates fail or
  answer `NOT_IMPLEMENTED`, the group is replaced by one `text-xs text-muted-foreground` line "No
  pudimos buscar movimientos ya registrados." and posting a new one still works.
- **New entry:** **Monto** (`MoneyInput`, the template's currency) preset to the expected amount
  for exact and approximate rules (Rust's text of `expected`), empty for a range; **Fecha** preset
  to the occurrence date. Account and category (Desde → Hacia for a transfer, DEC-108) are the template's, shown as text with "— de la
  regla" (change them by editing the rule). Submit "Registrar" → `recurring_post` with the
  confirmed amount and date.
- **A candidate chosen:** Monto and Fecha are hidden, and the submit button reads "Vincular" →
  `recurring_link` (the entry gains the rule; its amount is not changed).
- **The chosen candidate is no longer offered** (a candidates refetch without it, or a failed
  refetch that replaces the group with the "No pudimos…" line): the choice returns to "Registrar
  un movimiento nuevo", Monto and Fecha show with their presets (or the values typed before), the
  button reads "Registrar", and focus goes to the group (or, with no group, to Monto).
- On success the dialog closes, the occurrence leaves the list, the rules list refetches (Próxima
  and Último change). No toast: the row leaving and the rule's "Último" are the feedback.
- **Answers to Registrar / Vincular**, first match wins:
  1. `VALIDATION` whose `fields` names the amount or the date → under Monto / Fecha; the dialog
     stays open.
  2. Any other `VALIDATION` → the since-last-run list and the candidates refetch. If the
     occurrence is no longer in the list (posted, linked or skipped elsewhere), the dialog closes
     and the message shows as `toast.error` (MASTER §7.3 R7). Otherwise the dialog stays open with
     the form-level message: for a candidate already linked, "Ese movimiento ya está vinculado.
     Elige otro."; for anything else, Rust's message (MASTER §7.1).
  3. `NOT_IMPLEMENTED` → the dialog's not-available message; other errors → the form-level
     message (MASTER §7.1).
  Rust rejects posting or linking an occurrence that is no longer open (a cross-slice requirement
  on R1 and C0's error contract); the UI never relies on its own list to prevent a double post.

### Omitir

"Omitir" opens a small `Dialog`: title "¿Omitir {nombre} del {fecha}?", body "No se registrará
nada para esta fecha; la regla sigue con la próxima." Footer "Cancelar" (outline, default focus)
and "Omitir" (primary) → `recurring_skip`. No undo (there is no un-skip command in M4). On
success the dialog closes and the row leaves the list. While it is in flight the dialog cannot
close (R4). Answers: `VALIDATION` or `NOT_FOUND` (the occurrence was posted, linked or skipped on
the other device) → the list refetches, the dialog closes and the message shows as `toast.error`
(Rust's message; for `NOT_FOUND`, "Esta fecha ya no está pendiente."); `NOT_IMPLEMENTED` → the
dialog's not-available message, the dialog stays; other errors → the form-level message, the
dialog stays (MASTER §7.1). Focus after a close follows "Focus" below.

## Reglas

- Rows from `recurring_list`, in Rust's order (next date first). A `<table>`, `text-[13px]`,
  two-line rows (52px), amounts right-aligned `tabular-nums`. Columns: **Nombre** (line 1: a
  button "Editar {nombre}" whose text is the name, opening the editor; line 2: `text-xs
  text-muted-foreground` "{tipo} · {cuenta} · {categoría}", truncating with `title`, the kind's
  icon before it), **Frecuencia**, **Próxima** (next date), **Monto esperado**, **Último** (the last
  paid occurrence's amount `display`, or "—"; the flag text on line 2), and the menu cell. At
  1024×700 this fits the content column; if a long amount text still overflows, the table scrolls
  horizontally inside its card (`overflow-x-auto` on the card's content), never the window.
- **FR-BU-06 flag** (computed on read in Rust, DEC-103 Q7: exact = equal; approximate = expected
  ± tolerance; range = min ≤ x ≤ max, all inclusive): when the last paid amount is outside,
  the Último cell shows `TriangleAlert` (12px) + the amount on line 1 and visible `text-xs` "Fuera de
  rango" on line 2, all `warning` (MASTER §2 "Out-of-range bill"); its `title` reads "Esperado: {monto esperado}".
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
  (`subscription`), Ingreso (`income`), Transferencia (`transfer`, DEC-108).
- **Transferencia** (DEC-108): **Desde** and **Hacia** (live accounts, as the M1 transfer form)
  take the place of Cuenta and Categoría; a posted occurrence is a transfer like the M1 one (it
  counts as saved when Hacia is a savings or investment account, M2/DEC-29 Q7, computed in Rust).
  Monto is in Desde's currency. Which account pairs are allowed (the same account twice, two
  currencies) is Rust's `VALIDATION`, shown under the field it names. Switching Tipo to or from
  Transferencia keeps the hidden fields' values for switching back; only the shown fields are
  sent.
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
  form-level message. `NOT_FOUND` on an edit (the rule was deleted on the other device): the
  editor closes, the rules list refetches and `toast.error` reads "Esta regla ya no existe."; focus
  follows "Rule deleted" below. `NOT_IMPLEMENTED` → the editor's not-available message.
- **Eliminar** (from the editor or the menu) opens a confirmation `Dialog` "Eliminar «{nombre}»",
  body "Los movimientos ya registrados se mantienen; dejarán de contar como pagos de esta regla."
  *(proposed text, pending owner approval; cross-slice ask to R1: what `recurring_delete` does
  to `recurring_rule_id` on posted entries — the body follows R1's answer)*. Footer "Cancelar"
  (default focus) and "Eliminar" (`destructive`) → `recurring_delete`. Toast "Regla eliminada",
  no undo. While it is in flight the confirmation cannot close (R4). `NOT_FOUND` (deleted on the
  other device) counts as success: both dialogs close, the rules list refetches, and the toast
  reads "Regla eliminada". `NOT_IMPLEMENTED` → the confirmation's not-available message; other
  errors → the confirmation's form-level message (MASTER §7.1); the confirmation stays open, and
  an editor under it stays as it was.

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
- Its text sits in a visually hidden `role="status"` region that is filled once, when the banner
  first appears in a launch, so it is announced once; later count changes update the visible text
  only. Information, never `warning`.
- "Ocultar aviso" hides it for the rest of this launch (kept in memory, never stored or synced).
  Visiting Recurrentes also hides it for the launch. It reappears on the next launch if
  occurrences are still pending.
- The count follows the latest since-last-run answer (a refetch after sync, or after the date
  changes while the app is open): at 0 the banner disappears; going from 0 to more later in the
  launch shows it, unless the user hid it or visited Recurrentes in this launch.
- On a grid page the banner is outside the grid region, above the header row (the region still
  fills the rest, R1). On a window-scrolled page with a virtualized list (Transacciones), the list
  re-measures its offset when the banner appears or disappears (R3).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card while its read is pending.
- **Not yet available:** per card, the Hourglass block (`recurring_list` → Reglas and the primary
  disabled; `recurring_since_last_run` → Desde la última vez; `recurring_detect` → the
  not-available toast and no Sugerencias card). In a dialog, the dialog's message. The banner
  never shows for `NOT_IMPLEMENTED`.
- **Load error:** per card, `ErrorAlert` + outline "Reintentar". The banner never shows an error;
  it just doesn't appear.
- **Errors outside a form:** Descartar → `toast.error`, or for `NOT_IMPLEMENTED` the not-available
  toast, and the suggestion stays. Buscar patrones → `toast.error` (or the not-available toast);
  an existing Sugerencias card stays as it was. (MASTER §7.2.)
- **Candidates** fail or are not available: the Registrar dialog's line above.
- **A refetch fails while a card shows data** (after a write, sync or the date changing): the
  rows stay as they were (R9 a) and the failure shows once as `toast.error`; focus does not move.
  Only a first load that fails shows `ErrorAlert`. (Próximos keeps its own rule: dashboard.md.)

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
| kind bill / subscription / income / transfer | Gasto fijo / Suscripción / Ingreso / Transferencia | Bill / Subscription / Income / Transfer |
| transfer accounts | {desde} → {hacia} | {from} → {to} |
| transfer fields | Desde / Hacia | From / To |
| out of range | Fuera de rango | Out of range |
| expected | Esperado: {monto} | Expected: {amount} |
| approx | ≈ {monto} ± {tolerancia} | ≈ {amount} ± {tolerance} |
| range | {mín} – {máx} | {min} – {max} |
| frequency options | Semanal / Mensual / Anual | Weekly / Monthly / Yearly |
| weekly / every n weeks | Semanal / Cada {n} semanas | Weekly / Every {n} weeks |
| every n months last day | Cada {n} meses, último día | Every {n} months, last day |
| every n years | Cada {n} años, {d} de {mes} / Cada {n} años, último día de {mes} | Every {n} years, {month} {d} / Every {n} years, last day of {month} |
| date field (Registrar) | Fecha | Date |
| candidate | {fecha} · {descripción} · {monto} | {date} · {description} · {amount} |
| name and kind | {nombre} · {tipo} | {name} · {type} |
| no suggestions left | No quedan sugerencias por revisar. | No suggestions left to review. |
| occurrence not pending | Esta fecha ya no está pendiente. | This date is no longer pending. |
| rule gone | Esta regla ya no existe. | This rule no longer exists. |
| candidates failed | No pudimos buscar movimientos ya registrados. | We couldn't look for transactions already recorded. |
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

- **Registrar / Omitir done:** the dialog closes and focus returns to the button that opened it
  at once (R6: dialogs follow R11 b). When the refetch then removes that row and focus is still on
  that button, focus goes to the "Registrar" of the first actionable row at or after the row's
  former position, else the last actionable row before it, else "Nueva regla" if it is enabled,
  else the page title (R11 a, c, d). If the user has moved focus meanwhile, nothing moves (R10).
  (A rule's next row that just became actionable is reached the same way, by position, never by
  jumping to it.)
- **Registrar / Omitir cancelled:** focus returns to the button that opened it (R11 b); if a sync
  refetch removed that row while the dialog was open, focus follows "done".
- **Eliminar… from the row menu, cancelled:** focus goes to that row's menu button (R11 b, plain
  table). **Eliminar from the editor:** the confirmation opens over the editor; cancelling it
  returns focus to the editor's "Eliminar"; confirming closes both and focus follows "Rule
  deleted".
- **Editor saved or cancelled:** focus returns to its opener ("Nueva regla", the rule's name
  button, the row's menu button when opened from "Editar…", or "Crear regla" — when "Crear regla"'s suggestion
  left the card on save, to the next suggestion's "Crear regla", else the previous one's, else
  "Buscar patrones", as Descartar). A Sugerencias card whose last suggestion was used or discarded
  shows one `text-sm text-muted-foreground` line "No quedan sugerencias por revisar." *(proposed,
  pending owner approval)*
- **Rule deleted:** focus goes to the next rule's name button, else the previous, else "Nueva
  regla" if it is enabled, else the page title (R11 a, c, d).
- **Descartar:** the next suggestion's "Crear regla", else the previous, else "Buscar patrones".
- **Buscar patrones answered:** focus stays on the button; the new card is announced by its
  heading when reached (no live region; R10: an answer never pulls focus).
- **Banner:** never takes focus. "Revisar" navigates from content: focus lands on Recurrentes'
  title (MASTER §7.3 R13). "Ocultar aviso", or the count reaching 0 while focus is in the banner:
  focus goes to the current page's title without a ring (R11 d; a banner action is not the page's
  primary).
- **A banner appearing or disappearing** never moves focus; if it pushes the focused element out
  of view (a grid cell near the region's bottom), that element is scrolled back into view on the
  block axis only (budget.md's rule).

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
  synced, or the list refetched without it): the Registrar or Omitir dialog is still shown, so
  R7 does not apply to it. A success closes it as any success; a `VALIDATION` or `NOT_FOUND`
  closes it with its message as `toast.error` (answers above). Focus after the close follows
  "Registrar / Omitir done".
- **Candidates answer after the user chose "Registrar un movimiento nuevo" and typed:** the
  group appears without changing the choice or the typed values (R9: a late answer never
  overwrites input). The one exception is a chosen candidate that the answer no longer offers
  (Registrar above).
- **Candidates for an occurrence no longer open:** dropped (R9).
- **Detection answers after the user left the page:** dropped; nothing is shown on return (the
  card lives only for the visit).
- **A second "Buscar patrones"** while one runs does nothing (R4); the card shows only the latest
  answer. When that answer replaces a card that holds focus, focus goes to "Buscar patrones"
  (R11 a). An editor opened from a replaced card's "Crear regla" stays open; when it closes,
  focus goes to "Buscar patrones" (its opener is gone, R11 a).
- **Banner count:** follows the latest since-last-run answer only; an answer that arrives after
  the user hid the banner changes nothing visible.
