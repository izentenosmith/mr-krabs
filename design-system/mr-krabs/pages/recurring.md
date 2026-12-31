# Page: Recurrentes (rules, since last run, detection) and the launch banner

> **Status:** approved (M4/DEC-115; DEC-104 Q11). Builder: U2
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
│ Sueldo            Mensual, día 20 (+5)  20 dic ≈ $3.000.000 ± 5,0 %  $3.010.000 ⋯ │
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
  (the tolerance as Rust's `PercentDto.display` in the active language), range "{mín} – {máx}". Never computed in TS.
- **Prefilled inputs** (Registrar, Editar regla, Crear regla): an amount input starts with the
  `MoneyDto.display` Rust sent, which Rust's `parse_es_cl` accepts back (M1 #28; TxDialog's
  edit does the same); Tolerancia starts with the integer `ApproximateAmountDto.tolerancePct`
  (0–100, C0) as text, never with `PercentDto.display`. TS never strips or reformats either.
- **Frequency text** comes from C0's structured fields of the rule (frequency, interval, day,
  window), never by parsing the `rrule` string in TS: "Semanal" / "Cada {n} semanas",
  "Mensual, día {d}" / "Cada {n} meses, día {d}" / "Mensual, último día", "Anual, {d} de {mes}" /
  "Anual, último día de {mes}"; a window adds " (+{n})" with the hint "Puede llegar hasta {n} días
  después" (MASTER §5.1 "Explanatory hints"). Month names from the i18n catalogue (MASTER §5.4).
- **Kind** shows as icon + label (`text-sm`): Gasto fijo (`Receipt`), Suscripción (`RefreshCw`),
  Ingreso (`Banknote`, Design/DEC-1008), Transferencia (`ArrowLeftRight`, MASTER §2's `⇄`); color
  `muted-foreground` for the icon, label `foreground`.
- **Account text** of a rule or occurrence: "{cuenta} · {categoría}" for Gasto fijo, Suscripción
  and Ingreso; "{desde} → {hacia}" for Transferencia (DEC-108). Wherever this page or Próximos
  writes "{cuenta} · {categoría}" below, a transfer rule shows its "{desde} → {hacia}".

## Desde la última vez (since last run)

- Rows from `recurring_since_last_run`: every unpaid occurrence from each rule's next date to
  today (DEC-103 Q7), oldest first. Two-line row (52px, MASTER §4): line 1 — the overdue badge if any, the
  occurrence date (`usePeriodNames`), "{nombre} · {tipo}", the expected amount right-aligned, then
  the actions; line 2 — `text-xs text-muted-foreground` "{cuenta} · {categoría}" (truncate with
  DEC-247's tooltip). This fits the ~720px content column at 1024×700.
- **Overdue** (Rust's state per occurrence: past the window's last day), on each such row: before
  the date, `Clock` (14px) + visible "Atrasado" in `warning` (MASTER §2 uses `warning` for a bill outside expectations; it
  is never `destructive`: nothing failed).
- **Actions:** outline small "Registrar" and ghost small "Omitir". **Only each rule's oldest
  pending occurrence has them** (Rust marks it on each occurrence, a requirement on R1/C0; the UI
  never groups rows by rule or compares dates); a rule's later rows show `text-xs text-muted-foreground`
  "Primero registra u omite el {fecha}." in the actions cell, because posting or skipping moves
  the rule's next date past that occurrence (DEC-102 Q6). *(approved, M4/DEC-115;
  cross-slice ask to R1: confirm that acting on a later occurrence is rejected.)*
- **Empty:** the card shows one `text-sm text-muted-foreground` line "Todo al día: no hay
  movimientos recurrentes pendientes." (not the Inbox block: the page's content is the rules list).

### Registrar (post or link)

"Registrar" opens a `Dialog` "Registrar {nombre} · {fecha}" (the occurrence date, MASTER §7.1):

```
Registrar Luz · 12 nov
¿Ya está registrado?
(•) Registrar un movimiento nuevo
( ) 13 nov · ENEL PAGO EN LINEA · $58.200
Monto   [         ] CLP        Fecha [2026-11-12]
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
  for exact and approximate rules (the expected amount's `display`, "Prefilled inputs" above),
  empty for a range; **Fecha** preset
  to the occurrence date. Account and category (Desde → Hacia for a transfer, DEC-108) are the template's, shown as text with "— de la
  regla" (change them by editing the rule). Submit "Registrar" → `recurring_post` with the
  confirmed amount and date.
- **A candidate chosen:** Monto and Fecha are hidden, and the submit button reads "Vincular" →
  `recurring_link` (the entry gains the rule; its amount is not changed).
- **The chosen candidate is no longer offered** (a candidates refetch without it): the choice
  returns to "Registrar un movimiento nuevo", Monto and Fecha show with their presets (or the
  values typed before), the button reads "Registrar", and a form-level message reads "Ese
  movimiento ya no está disponible." When the refetch follows a Vincular `VALIDATION` (item 3,
  "ya está vinculado"), that answer's message is the one shown, and the candidate-gone message
  is not added. Focus moves to the
  group only if it was inside the group (R10); otherwise it stays where the user put it. A
  candidates **refetch** that fails keeps the group as it was, choice included (R9 a); only a
  first load that fails shows the "No pudimos…" line.
- On success the dialog closes, the occurrence leaves the list, the rules list refetches (Próxima
  and Último change). No toast: the row leaving and the rule's "Último" are the feedback.
- **Answers to Registrar / Vincular** (the same rules as Omitir's), first match wins:
  1. `NOT_FOUND`, or a `VALIDATION` after whose refetch the occurrence is no longer in the
     since-last-run list (posted, linked or skipped elsewhere) → the dialog closes and the message
     shows as `toast.error` ("Esta fecha ya no está pendiente." for `NOT_FOUND`, else Rust's).
     Every `NOT_FOUND` and `VALIDATION` first refetches the list and the candidates; the dialog
     stays locked (R4) until the refetch answers, so the stale row is gone before focus moves
     ("Registrar / Omitir done"). If that refetch fails, the answer is handled with the data
     shown: `NOT_FOUND` still closes with its toast; a `VALIDATION` goes on to items 2–3.
  2. `VALIDATION` whose `fields` names the amount or the date → under Monto / Fecha; the dialog
     stays open.
  3. Any other `VALIDATION` → the dialog stays open with the form-level message: for a candidate
     already linked, "Ese movimiento ya está vinculado. Elige otro."; for anything else, Rust's
     message (MASTER §7.1).
  4. `NOT_IMPLEMENTED` → the dialog's not-available message; other errors → the form-level
     message (MASTER §7.1).
  Rust rejects posting or linking an occurrence that is no longer open (a cross-slice requirement
  on R1 and C0's error contract); the UI never relies on its own list to prevent a double post.

### Omitir

"Omitir" opens a small `Dialog`: title "¿Omitir {nombre} del {fecha}?", body "No se registrará
nada para esta fecha; la regla sigue con la próxima." Footer "Cancelar" (outline, default focus)
and "Omitir" (primary) → `recurring_skip`. No undo (there is no un-skip command in M4). On
success the dialog closes and the row leaves the list. While it is in flight the dialog cannot
close (R4). Answers follow Registrar's list (items 1, 3 and 4): `NOT_FOUND`, or a `VALIDATION`
after whose refetch the occurrence is gone → the dialog closes with `toast.error`; any other
`VALIDATION` (for example a later occurrence that R1 rejects) → the form-level message, the
dialog stays; `NOT_IMPLEMENTED` → the dialog's not-available message; other errors → the
form-level message (MASTER §7.1). Focus after a close follows "Focus" below.

## Reglas

- Rows from `recurring_list`, in Rust's order (next date first). A `<table>`, `text-[13px]`,
  two-line rows (52px), amounts right-aligned `tabular-nums`. Columns: **Nombre** (line 1: a
  button "Editar {nombre}" whose text is the name, opening the editor; line 2: `text-xs
  text-muted-foreground` "{tipo} · {cuenta} · {categoría}", truncating with DEC-247's tooltip, the kind's
  icon before it), **Frecuencia**, **Próxima** (next date), **Monto esperado**, **Último** (the last
  paid occurrence's amount `display`, or "—"; the flag text on line 2), and the menu cell. At
  1024×700 this fits the content column; if a long amount text still overflows, the table scrolls
  horizontally inside its card (`overflow-x-auto` on the card's content), never the window.
- **FR-BU-06 flag** (computed on read in Rust, DEC-103 Q7: exact = equal; approximate = expected
  ± tolerance; range = min ≤ x ≤ max, all inclusive): when the last paid amount is outside,
  the Último cell shows `TriangleAlert` (12px) + the amount on line 1 and visible `text-xs` "Fuera de
  rango" on line 2, all `warning` (MASTER §2 "Out-of-range bill"); its hint (MASTER §5.1) reads "Esperado: {monto esperado}".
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
  currencies) is Rust's `VALIDATION`, shown under the field it names.
- **Switching Tipo**, in this order: (1) hidden fields keep their values for switching back
  (Cuenta and Categoría while Transferencia shows; Desde and Hacia otherwise); (2) Categoría is
  cleared whenever the picker it shows in changes kind — expense (Gasto fijo, Suscripción) ↔
  income (Ingreso) — counted from the last kind that showed it, so Ingreso → Transferencia →
  Gasto fijo clears it and Gasto fijo ↔ Suscripción keeps it; (3) Monto, Mínimo and Máximo are
  cleared when the amount's currency changes (Cuenta's vs Desde's), because a typed amount means
  nothing in another currency. Only the shown fields are sent.
- **Cuenta** (live accounts) and **Categoría** (the expense picker for Gasto fijo and
  Suscripción, the income picker for Ingreso; Switching Tipo above).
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
  *(approved text, M4/DEC-115; M4/DEC-118 option A: `recurring_delete` soft-deletes the rule and
  leaves posted entries untouched, so their link to it reads as no link)*. Footer "Cancelar"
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
  outline small "Crear regla" and ghost small "Descartar". The description keeps MASTER §5.1's 9rem: the
  frequency gives way, on two lines, then cut with its tooltip.
- **Crear regla** opens the editor in create mode prefilled from the suggestion (name =
  description, kind Gasto fijo for an expense category or Ingreso for income, account, category,
  frequency, day, window, amount mode and amounts, Próxima fecha = Rust's next expected date).
  Detection proposes expense and income patterns only (DEC-103 Q8 scans category legs); a
  transfer rule is created from "Nueva regla" (a requirement on R1: `recurring_detect` returns no
  transfer pattern).
  Saving creates the rule and removes the suggestion from the card shown, whether or not it was
  the card the editor came from. A requirement on R1: `recurring_detect` returns no pattern that
  an existing rule already covers, so a later search never offers it again.
- **Descartar** calls `recurring_dismiss` (kept on this device only, DEC-103 Q8) and removes the
  row. No toast, no undo.
- **Empty answer:** the card shows "No encontramos patrones nuevos en los últimos 12 meses."

## Launch banner (since last run)

- Once per app launch, after `recurring_since_last_run` answers with at least one occurrence, a
  banner sits at the top of the content column, above the page header row, on every page except
  Recurrentes: a bordered `Card` row (`bg-card`, `p-3`, `text-sm`), Lucide `Repeat` (16px,
  `muted-foreground`), "Tienes {n} movimientos recurrentes pendientes desde la última vez."
  (singular "Tienes 1 movimiento recurrente pendiente desde la última vez.", DEC-108: transfers
  count too), a link-styled ghost small "Revisar" (a
  TanStack `Link` to Recurrentes), and a ghost icon `X` "Ocultar aviso".
- Its text sits in a visually hidden `role="status"` region (with `aria-live="polite"`, so it is heard under an open dialog too: MASTER §7.2) that is filled once, when the banner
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
- **Load error:** per card, `ErrorAlert` + outline "Reintentar"; when Reglas fails, "Nueva regla" is disabled, as
  while it loads *(approved, Design/DEC-1071)*. The banner never shows an error; it just doesn't appear.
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
| post / skip, accessible name *(approved, Design/DEC-1060)* | Registrar {nombre}, {fecha} / Omitir {nombre}, {fecha} | Record {name}, {date} / Skip {name}, {date} |
| act on oldest first | Primero registra u omite el {fecha}. | First record or skip {date}. |
| all clear | Todo al día: no hay movimientos recurrentes pendientes. | All caught up: no recurring transactions pending. |
| post title | Registrar {nombre} · {fecha} | Record {name} · {date} |
| already recorded | ¿Ya está registrado? | Already recorded? |
| post new | Registrar un movimiento nuevo | Record a new transaction |
| searching | Buscando movimientos… | Looking for transactions… |
| from the rule | — de la regla | — from the rule |
| link | Vincular | Link |
| already linked | Ese movimiento ya está vinculado. Elige otro. | That transaction is already linked. Choose another. |
| skip title | ¿Omitir {nombre} del {fecha}? | Skip {name} on {date}? |
| skip body | No se registrará nada para esta fecha; la regla sigue con la próxima. | Nothing will be recorded for this date; the rule continues with the next one. |
| rules | Reglas | Rules |
| col name / freq / next / expected / last | Nombre / Frecuencia / Próxima / Monto esperado / Último | Name / Frequency / Next / Expected amount / Last |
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
| window title | Puede llegar hasta {n} días después / Puede llegar hasta 1 día después | May arrive up to {n} days later / May arrive up to 1 day later |
| more actions | Más acciones para {nombre} | More actions for {name} |
| edit / delete | Editar… / Eliminar… | Edit… / Delete… |
| empty rules | Aún no hay reglas. Crea una con «Nueva regla» o busca patrones en tus movimientos. | No rules yet. Create one with “New rule” or find patterns in your transactions. |
| editor titles | Nueva regla / Editar regla | New rule / Edit rule |
| fields | Nombre / Tipo / Cuenta / Categoría / Descripción / Frecuencia / Cada / Día / Próxima fecha / Ventana / Monto / Tolerancia / Mínimo / Máximo | Name / Type / Account / Category / Description / Frequency / Every / Day / Next date / Window / Amount / Tolerance / Minimum / Maximum |
| description hint | Se usa al registrar. | Used when recording. |
| units | semanas / meses / años / días | weeks / months / years / days |
| units (1) | semana / mes / año / día | week / month / year / day |
| last day | Último día | Last day |
| day hint | Si el mes es más corto, se usa su último día. | In shorter months, the last day is used. |
| weekly hint | Se repite el mismo día de la semana que la próxima fecha. | Repeats on the next date's weekday. |
| window hint | Puede llegar hasta {n} días después (1: "1 día"). Para un sueldo que llega entre el 20 y el 25: día 20 y 5 días. | May arrive up to {n} days later (1: "1 day"). For pay that arrives between the 20th and 25th: day 20 and 5 days. |
| amount modes | Exacto / Aproximado / Rango | Exact / Approximate / Range |
| delete title / body | Eliminar «{nombre}» / Los movimientos ya registrados se mantienen; dejarán de contar como pagos de esta regla. | Delete “{name}” / Recorded transactions stay; they no longer count as payments of this rule. |
| deleted | Regla eliminada | Rule deleted |
| suggestions | Sugerencias · últimos 12 meses | Suggestions · last 12 months |
| n entries | {n} movimientos / 1 movimiento | {n} transactions / 1 transaction |
| candidate gone | Ese movimiento ya no está disponible. | That transaction is no longer available. |
| edit rule name | Editar {nombre} | Edit {name} |
| create rule / dismiss | Crear regla / Descartar | Create rule / Dismiss |
| create rule / dismiss, accessible name *(approved, Design/DEC-1060)* | Crear regla para {descripción} / Descartar {descripción} | Create rule for {description} / Dismiss {description} |
| no suggestions | No encontramos patrones nuevos en los últimos 12 meses. | No new patterns in the last 12 months. |
| banner | Tienes {n} movimientos recurrentes pendientes desde la última vez. | You have {n} recurring transactions pending since last time. |
| banner (1) | Tienes 1 movimiento recurrente pendiente desde la última vez. | You have 1 recurring transaction pending since last time. |
| review / hide | Revisar / Ocultar aviso | Review / Hide notice |

### Field messages (R1's field codes) *(approved, DEC-127)*

R1 answers `VALIDATION` with these codes in `ApiError.fields` (wire field → `errors.field.<code>`).
Each code has one text, used wherever its field message shows: under the field it names when the
form has that field (MASTER §7.1), otherwise as the dialog's form-level message (Registrar item 3,
Omitir), or as the `toast.error` of Registrar item 1 and of an action outside a form (§7.2). Like
the other `errors.field.*` messages they end without a period. They replaced the generic
"Revisa los datos ingresados." these codes showed until DEC-127 (Q-ui-recurring-5).

| Code | Field · command | Where it shows | es-CL | en |
|---|---|---|---|---|
| `notActionable` | `occurrenceDate` · `recurring_post`, `recurring_link`, `recurring_skip` (a date later than the rule's oldest pending one) | Registrar / Omitir form-level message | Primero registra u omite la fecha pendiente más antigua de esta regla | First record or skip this rule's oldest pending date |
| `notOccurrence` | `occurrenceDate` · `recurring_candidates` (the date is not one of the rule's) | a read: the Registrar dialog keeps its "No pudimos buscar movimientos ya registrados." line; the text is for any place that shows the field message | Esta fecha no es una de las fechas de la regla; elige una pendiente | This date is not one of the rule's dates; choose a pending one |
| `noLaterOccurrence` | `startDate` · `recurring_upsert`; `occurrenceDate` · `recurring_post`, `recurring_link`, `recurring_skip` (the rule has no date after this one) | under Próxima fecha in the editor; Registrar / Omitir form-level message | La regla no tiene más fechas; revisa la próxima fecha y la frecuencia | The rule has no more dates; check the next date and the frequency |
| `notCandidate` | `entryId` · `recurring_link` (the transaction is outside the occurrence's window or uses other accounts) | Registrar (Vincular) form-level message | Ese movimiento no coincide con la cuenta, la categoría o las fechas de la regla; elige otro | That transaction does not match the rule's account, category or dates; choose another |
| `mismatch` | `kind` · `recurring_upsert` (Tipo does not fit the template: Ingreso with an expense, Transferencia without Desde/Hacia) | under Tipo in the editor | No corresponde a los campos elegidos; elige otro tipo | Does not fit the fields chosen; choose another type |
| `rangeOrder` | `amount.min` · `recurring_upsert` (Rango with Mínimo > Máximo) | under Mínimo in the editor | El mínimo es mayor que el máximo; corrige uno de los dos | The minimum is more than the maximum; correct one of them |
| `invalidRange` | `from` · `recurring_detect` (from after to; the UI sends no range today) | Buscar patrones' `toast.error` | La fecha de inicio es posterior a la de término; elige otra | The start date is after the end date; choose another |
| `notTemplate` | `recurringLink` · `tx_create`, `tx_update` (a linked transaction whose accounts or category are not the rule's) | the transaction dialog's form-level message (Transacciones) | El movimiento debe usar la cuenta y la categoría de la regla que paga | The transaction must use the account and category of the rule it pays |

## Keyboard

- No page shortcuts and no roving focus: the lists are plain tables and lists whose controls are
  ordinary tab stops (each row: its actions in order). Esc closes a dialog or menu (MASTER §5).
- In the Registrar dialog the candidate radio group is one tab stop (← → / ↑ ↓ choose).
- The menu trigger opens with Enter, Space or ↓ (Radix).

## Focus (MASTER §7.3)

Dialog targets follow MASTER §7.3 R6 (M4/DEC-112): after a success, focus moves once the
refetched list shows the result, unless the user moved focus meanwhile (R10); a cancel returns to
the opener. "**The since-last-run target**" below means: the "Registrar" of the first actionable
row at or after the done row's former position, else the last actionable row before it, else
"Nueva regla" if it is enabled, else the page title (R11 c, d). (A rule's next row that just
became actionable is reached the same way, by position, never by jumping to it.)
- **Registrar / Omitir done** (success, or a close for an occurrence that is gone): the
  since-last-run target. When the opener row is already gone at close (removed by a sync refetch
  while the dialog was open), focus goes to that target at once, since there is no opener to rest
  on.
- **Registrar / Omitir cancelled:** the button that opened it (R11 b); if that row is gone, the
  since-last-run target.
- **Eliminar… from the row menu, cancelled:** focus goes to that row's menu button (R11 b, plain
  table). **Eliminar from the editor:** the confirmation opens over the editor; cancelling it
  returns focus to the editor's "Eliminar"; confirming closes both and focus follows "Rule
  deleted".
- **Editor saved** (R6, M4/DEC-112: the created or saved row): from "Nueva regla" or "Crear
  regla", the new rule's name button in Reglas (by the id Rust returned); from a rule's name button
  or "Editar…", that rule's name button. The used suggestion leaves the Sugerencias card. **Cancelled:** its opener ("Nueva
  regla", the name button, the row's menu button, or "Crear regla"); if that opener is gone,
  "Buscar patrones" for a suggestion, else "Nueva regla" if enabled, else the title. A Sugerencias card whose last suggestion was used or discarded
  shows one `text-sm text-muted-foreground` line "No quedan sugerencias por revisar." *(approved,
  M4/DEC-115)*
- **Rule deleted** (after the refetch, R6): the next rule's name button, else the previous, else
  "Nueva regla" if it is enabled, else the page title (R11 c, d).
- **Descartar:** the next suggestion's "Crear regla", else the previous, else "Buscar patrones".
- **Buscar patrones answered:** focus stays on the button; the new card is announced by its
  heading when reached (no live region; R10: an answer never pulls focus).
- **Banner:** never takes focus. "Revisar" navigates from content: focus lands on Recurrentes'
  title (MASTER §7.3 R13). "Ocultar aviso", or the count reaching 0 while focus is in the banner:
  focus goes to the current page's title without a ring (R11 d; a banner action is not the page's
  primary).
- **A banner appearing or disappearing** never moves focus; if it pushes the focused element out
  of view (a grid cell near the region's bottom), that element is scrolled back into view on the
  block axis only (budget.md's rule). Under a dialog or menu, that is the element focus returns to when it closes.

## Scrolling

- Window scroll (R1: not a grid page). Rules and since-last-run lists over 50 rows virtualize
  with the window (R3); a household rarely has 50, but the rule holds.
- Dialogs are bounded to the window and scroll between header and footer; at 1024×700 the editor
  scrolls with "Guardar" visible.
- When the editor's Guardar is refused, the first field with an error scrolls into view with its
  message *(X-113; approved, Design/DEC-1004)* and takes focus, whether the form or Rust refused it
  (MASTER §7.1) *(approved, M9/DEC-967)*.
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
  (R11 a). An editor opened from a replaced card's "Crear regla" stays open; saved, focus
  goes to the new rule (Focus, "Editor saved"); cancelled, to "Buscar patrones" (its opener is
  gone, R11 a).
- **Banner count:** follows the latest since-last-run answer only; an answer that arrives after
  the user hid the banner changes nothing visible.

## M3

- **Lens (M3):** lens-independent — the rule list, detection and since-last-run show every rule
  whatever the lens (a rule is not a report). *(approved, M3/DEC-219)*
- **Split rules** (DEC-202 Q8; builder R1 `feat/recurring-shares`, after U2): a Gasto rule paid
  from a personal account shows the split editor of `pages/transactions.md` ("Compartir", rows,
  "Agregar a alguien", its Focus, Scrolling and Late results; not its preview or remainder line), with two modes
  only: **Partes iguales** and **Porcentaje**. A rule stores **weights** in basis points
  (`RecurringRuleInput.split`, `RuleSplitDto.parts[].weight` as `PercentDto`, docs/03), never
  amounts: each occurrence is split by Rust over its confirmed amount with `allocate` (M4/DEC-117:
  template legs store direction only). "Montos fijos" is not offered (a rule's amount varies); a
  rule's preview line reads "Cada ocurrencia se reparte con estos pesos." (en "Each occurrence is
  split with these weights."). Nothing is computed before save (no command previews weights,
  and the UI does no arithmetic): Partes iguales member rows show only their "Participa" checkbox and participant rows only
  their name and `X` (as `pages/transactions.md`);
  Porcentaje rows show the typed text; there is no remainder line and no `split_preview` (a rule
  has no fixed amount). On save Rust validates the weights — percentages that do not sum to
  100 % are `VALIDATION` on `split`, shown as the form-level message "Los porcentajes deben
  sumar 100 %." Editing a saved rule opens in the mode Rust derives from its weights (C0b's
  `RuleSplitDto.mode`, Q-m3-design-system-4 → A: equal when the weights are an equal split,
  else percent) — the UI never compares weights. In Partes iguales each stored member's
  "Participa" is checked and each stored participant is a row; in Porcentaje each input is seeded with the weight's exact es-CL text
  as Rust formats it (`PercentDto.display` is rounded to tenths, so seeding reads C0b's
  `RuleSplitPartDto.weightText`, Q-7 a), sent back as typed and parsed by Rust. Posting an
  occurrence from since-last-run creates a shared entry with those weights; the user edits it
  afterwards like any entry. *(approved, M3/DEC-219)*
- **Registrar a shared rule (DEC-263):** the Registrar dialog of an occurrence whose rule has a
  split (`RecurringRuleDto.split`, from the rules list the page already holds) shows one read-only
  line under the account line: "Se reparte: " then each part in `split.parts` order, a member with
  its MemberDot and name, a friend with its name, each followed by `weight.display`, parts joined by
  " · " (e.g. "Se reparte: ● Ana 50,0 % · ● Pedro 30,0 % · Carla 20,0 %"). Weights only, never
  amounts (no command previews weights; Rust splits the confirmed amount on save). A cut name
  truncates with "…" and shows the full name on hover and focus (DEC-247). An unshared rule shows
  no line. The line is plain text (not focusable, not live); Focus, Scrolling and Late results are
  the dialog's existing ones (the line follows the rules list's latest answer).
- **Focus (M3):** *(approved, M3/DEC-219)* the split editor's Focus rules of `pages/transactions.md` apply inside the
  rule dialog; save and cancel follow the rule dialog's existing rules. A lens switch changes
  nothing here (lens-independent).
- **Scrolling (M3):** *(approved, M3/DEC-219)* the rule dialog's body scrolls as the transaction dialog's does with
  Compartir on (`max-h-64` Partes region beyond 6 rows).
- **Late results (M3):** *(approved, M3/DEC-219)* the rule list does not refetch on a lens switch; rule saves follow the
  page's existing Late results (R4–R7).
- **Accessibility (axe, M3):** *(approved, M3/DEC-219)* the rule dialog's Vitest tests include an
  axe check with Compartir on in each of the two modes (M9/DEC-903 Q8).
- **Copy (M3):** *(approved, M3/DEC-219)*

| Key | es-CL | en |
|---|---|---|
| weights note | Cada ocurrencia se reparte con estos pesos. | Each occurrence is split with these weights. |
| weights sum | Los porcentajes deben sumar 100 %. | The percentages must add up to 100%. |
| post weights label | Se reparte: | Split: |
| post weights separator | " · " | " · " |
