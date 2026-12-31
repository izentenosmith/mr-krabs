# Page: Ajustes (household settings)

> **Status:** approved (M4/DEC-115; DEC-104 Q11). Builder: U3
> `feat/ui-fx-networth` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for household settings (DEC-104 Q11, DEC-100 Q2,
ADR-0013). Data: `settings_get` → `SettingsDto` (`budgetMode` and the household's base currency),
`settings_update` (C0's patch shape). The page has four cards: Presupuesto, Hogar (its members in
"M3: Hogar — miembros"), Otro Mac ("M8: Otro Mac", not built) and Respaldo ("M9: Respaldo"). Later settings add sections, not pages.

## Layout

```
Ajustes
┌ Presupuesto ───────────────────────────────────────────────────────────┐
│ Imputación de cuotas                                                   │
│ (•) En cada cuota                                                       │
│     Cada mes cuenta solo la cuota de ese mes.                          │
│ ( ) Al comprar                                                          │
│     Toda la compra cuenta en el mes en que se hizo.                    │
│ Se aplica a las compras en cuotas nuevas; las ya registradas mantienen │
│ la suya.                                              ✓ Guardado        │
└────────────────────────────────────────────────────────────────────────┘
┌ Hogar ─────────────────────────────────────────────────────────────────┐
│ Moneda base   CLP — peso chileno                                       │
│ (members, below)                                                       │
└────────────────────────────────────────────────────────────────────────┘
┌ Otro Mac ──────────────────────────────────────────────────────────────┐
│ (below)                                                                │
└────────────────────────────────────────────────────────────────────────┘
┌ Respaldo ──────────────────────────────────────────────────────────────┐
│ (below)                                                                │
└────────────────────────────────────────────────────────────────────────┘
```

- Route `/settings`, reached from the sidebar footer's `Settings` button (MASTER §5.4). Not a
  grid page. Header row: the page title only (no primary button: settings save as they change).
- `Card`s max width 720px, stacked 24px apart, title `text-base font-semibold`.
- **Presupuesto → Imputación de cuotas:** a radio group (`role="radiogroup"`, `aria-labelledby`
  its label) with two options, each a label (`text-sm font-medium`) over a description (`text-xs
  text-muted-foreground`): "En cada cuota" (`per_installment`) and "Al comprar" (`at_purchase`).
  Under the group: "Se aplica a las compras en cuotas nuevas; las ya registradas mantienen la
  suya." (DEC-100 Q2: each plan keeps its own `budget_mode`; the household setting is the default
  for new plans, which the transaction dialog presets, `pages/transactions.md`).
- **Saving:** choosing an option sends `settings_update {budgetMode}` at once (no Save button)
  *(approved, M4/DEC-115)*. While it is in flight the group is `aria-busy` +
  `aria-disabled` and locked (MASTER §7.3 R4): radios have no read-only state and native
  `disabled` would drop focus, so the group ignores its `change` events and arrow keys (the
  checked radio stays the one being saved) until Rust answers; focus stays on the checked radio,
  and a mouse click on the other radio during the save is ignored too: if the engine moves focus
  to the clicked radio (Chromium does; WebKit does not), focus is put back on the checked one. Saved: a
  `text-xs text-muted-foreground` `role="status"` line "Guardado" with a `Check` icon at the end
  of the card, kept until the next change. `NOT_IMPLEMENTED`: the choice returns to the saved
  value and the not-available toast shows. Other errors: the choice returns to the saved value
  and `toast.error` (MASTER §7.2).
- **Hogar → Moneda base:** read-only text "{código} — {nombre}", the name from the existing
  currency names in the i18n catalogue (the account form's currency list) (the base currency is
  fixed at onboarding; changing it is not in M4).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card.
- **Not yet available** (`settings_get`): the Hourglass block in each card.
- **Load error:** `ErrorAlert` + outline "Reintentar".

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav label | Ajustes | Settings |
| budget card | Presupuesto | Budget |
| budget mode | Imputación de cuotas | Budget mode |
| per installment | En cada cuota | Each installment |
| per installment desc | Cada mes cuenta solo la cuota de ese mes. | Each month counts only that month's installment. |
| at purchase | Al comprar | At purchase |
| at purchase desc | Toda la compra cuenta en el mes en que se hizo. | The whole purchase counts in the month it was made. |
| applies to new | Se aplica a las compras en cuotas nuevas; las ya registradas mantienen la suya. | Applies to new installment purchases; recorded ones keep their own. |
| saved | Guardado | Saved |
| household card | Hogar | Household |
| base currency | Moneda base | Base currency |

## Keyboard

- The radio group is one tab stop; ↑ ↓ / ← → move **and select** (native radios), so an arrow
  press saves; further presses do nothing until that save answers (R4).

## Focus (MASTER §7.3)

- Focus stays on the chosen radio through the save; a failure returns the selection, and focus
  stays on the group (on the radio now checked).
- Arriving at a card (`?section=hogar` from Liquidar cuentas, `?section=respaldo` from the backup notice): the title takes focus without scrolling, and the card's top comes into view once the cards above it have loaded, unless the user has gone to another control by then. The parameter is then dropped.
- Arriving from the footer button: focus stays on it (the sidebar is not unmounted, MASTER §7.3 R13).

## Scrolling

- Window scroll (R1). Four short cards: nothing scrolls inside.

## Late results

- **One save at a time (R4, R5):** while a `settings_update` is in flight the group is read-only,
  so there is never a second change to order. On failure the selection returns to the saved
  value, then the group is usable again.
- **Changed on the other device** (sync): the next `settings_get` refetch shows its value; a
  refetch that answers while a local save is in flight is ignored, and the group refetches after
  the save answers.

# M3: Hogar — miembros

*(approved, M3/DEC-219)* — ruled by DEC-200 Q1 (the partner is added on my Mac with no device;
exactly two members; add only while there is one; name and colour editable; no delete in M3) and
DEC-203 Q10/Q11. Data: `app_bootstrap` → `members`, `me` (refetched after each write);
`member_add {input: {displayName, color}}`, `member_update {input: {id, displayName?, color?}}`
→ `MemberDto` (C0's names). Builder: U1 `feat/ui-lens-members` (DEC-204). The sections above (M4,
and any added by other milestones) are unchanged; this adds rows to the existing "Hogar" card.

- **Lens (M3):** lens-independent — Ajustes shows the household and its members whatever the lens;
  a lens switch does nothing here *(approved, M3/DEC-219)*.

## Layout

```
┌ Hogar ─────────────────────────────────────────────────────────────────┐
│ Moneda base   CLP — peso chileno                                       │
│                                                                        │
│ Miembros                                                               │
│ ● Ana  (tú)                                               [Editar]     │
│ ● Pedro  Aún sin Mac vinculado                            [Editar]     │
│                                                                        │
│ [+ Agregar miembro]          (only while the household has one member) │
└────────────────────────────────────────────────────────────────────────┘
```

- **Miembros** (`text-sm font-medium`) under Moneda base, in the same card. One row per member,
  in `members` order (me first): the member dot (MASTER §2 "Member colours"), the name
  (`text-sm`, truncate), then `text-xs text-muted-foreground` "(tú)" on me, or "Aún sin Mac
  vinculado" on a member no device is linked to yet (ADR-0015: a second Mac links to that member
  when it joins, M8). At the row's end an outline small button "Editar" (`aria-label` "Editar
  {nombre}").
- **Agregar miembro:** an outline small button with `Plus`, shown only while the household has
  one member (DEC-200 Q1). With two members it is not rendered (no disabled button, no
  explanation: two is the household).
- **No delete** in M3: no menu, no Eliminar.
- **Member dialog** (`Dialog`, `sm:max-w-md`), title "Agregar miembro" or "Editar miembro",
  fields in this order (MASTER §7.1):
  - **Nombre** — text input, required (the form's shape check); length and blank-after-trim
    are Rust's `VALIDATION` on `displayName`.
  - **Color** — a radio group (`role="radiogroup"`, label "Color") with two options, each the
    member dot at 12px plus its name: "Magenta" (`member_a`, token `member-a`) and "Azul pizarra" (`member_b`, token
    `member-b`).
    Adding the partner presets the colour me does not hold (`member_b` when me is `member_a` or
    `null`), and the colour me holds is `aria-disabled`, dimmed to 50% opacity
    *(approved, Design/DEC-1011)* and described by (MASTER "Disabled with a
    reason") a `text-xs text-muted-foreground` line "{yo} ya usa este color." (Q-m3-design-system-6
    Q-6 b = Q-m3-contract-2-3: `member_add` with a colour in use is `VALIDATION`). Editing presets
    the member's own colour.
  - **Editing: choosing the colour the other member holds** shows under the group, in
    `text-xs text-muted-foreground`, "{otro} pasará a usar {color}." and on save the two members
    swap colours: a requirement on K1 (`member_update` with the other member's colour swaps both
    in one write), sent to the nexus as a cross-slice finding. The two members never share a
    colour.
  - Footer: "Cancelar" (outline) and "Guardar" (primary).
- Names are shown as typed everywhere (sidebar dots, split editor rows, settle-up lines);
  member names are never logged (DEC-202 Q9) — a UI concern only in that error toasts never
  quote a name Rust did not send.

## States (MASTER §7.2)

- **Loading / Load error / Not yet available:** as the card's other rows (above): "Cargando…",
  `ErrorAlert` + "Reintentar", the Hourglass block.
- **Saving:** Guardar `aria-disabled` + `aria-busy`, the dialog cannot be closed (R4); a second
  Guardar does nothing (R5).
- **`VALIDATION`:** the field Rust names shows its message (MASTER §7.1); the dialog stays open.
- **`CONFLICT`** on add (a third member — another window or a sync added the partner meanwhile,
  DEC-203 Q11.5): form-level message "El hogar ya tiene dos miembros." with `CircleAlert`; the
  members refetch behind the dialog; Guardar is no longer rendered (a retry always fails), and
  "Cerrar" replaces "Cancelar" *(approved, M3/DEC-219)*.
- **`NOT_IMPLEMENTED`:** the dialog's form-level "Aún no disponible" message (Hourglass), as the
  transaction dialog.

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| members | Miembros | Members |
| me suffix | (tú) | (you) |
| no device | Aún sin Mac vinculado | No Mac linked yet |
| add member | Agregar miembro | Add member |
| edit | Editar | Edit |
| edit name | Editar {nombre} | Edit {name} |
| dialog add | Agregar miembro | Add member |
| dialog edit | Editar miembro | Edit member |
| name | Nombre | Name |
| colour | Color | Colour |
| colour a | Magenta | Magenta |
| colour b | Azul pizarra | Slate blue |
| swap note | {otro} pasará a usar {color}. | {other} will use {colour}. |
| colour taken | {yo} ya usa este color. | {me} already uses this colour. |
| third member | El hogar ya tiene dos miembros. | The household already has two members. |
| cancel / save / close | Cancelar / Guardar / Cerrar | Cancel / Save / Close |

## Keyboard

- Tab order in the card: the budget-mode group (above), each row's "Editar", "Agregar miembro".
- Dialog: Nombre → Color (a radio group: one tab stop; ← → move focus and select, as native
  radios) → Cancelar → Guardar. Enter in
  Nombre submits; Esc cancels (not while saving).

## Focus (MASTER §7.3)

- Dialog opens with focus in Nombre.
- **Cancel** (Cancelar, Esc, overlay): focus returns to the opener — "Agregar miembro" or that
  row's "Editar" (R11 b).
- **Save** (R6, M4/DEC-112): the dialog closes, focus rests on the opener while `app_bootstrap`
  refetches; once the list shows the result it moves to the **saved member's "Editar"** (by the
  id Rust returned). After an add, the opener "Agregar miembro" is still rendered while the
  dialog closes, so focus rests on it; it unmounts in the same render that shows the partner's
  row, and focus moves in that render to the new row's "Editar" — R6 as written, no override. If
  the refetch fails the opener stays and keeps focus *(approved, M3/DEC-219)*.
- `VALIDATION`: focus goes to the first field Rust names; `CONFLICT`: focus stays on Guardar,
  and the form-level message is announced (`role="alert"`) — except the add `CONFLICT`, where
  Guardar unmounts, so focus moves to "Cerrar" (R11 a: the dialog's own next control) and Enter
  in Nombre no longer submits *(approved, M3/DEC-219)*. After the add `CONFLICT` every close
  ("Cerrar", Esc, overlay) sends focus to the page title (R11 d: the opener is gone)
  *(approved, M3/DEC-219)*.
- Arriving from Liquidar cuentas' empty-state link: R13 — the page title takes focus with
  `preventScroll`, then the "Hogar" card is scrolled into view (`/settings?section=hogar`: a
  search param, since the app uses hash history; the param is removed after scrolling, replacing
  history, R12) *(approved, M3/DEC-219)*.

## Scrolling

- Window scroll (R1); the card grows by two rows, nothing scrolls inside. At 1024×700 the page
  may scroll; arriving with `section=hogar` scrolls the card's top into view.

## Late results

- **One member write at a time (R4, R5):** the dialog is locked while saving.
- **Members change elsewhere** (sync from the other Mac at M8, another window): the next
  `app_bootstrap` refetch shows them; an open dialog keeps what the user typed. A row that
  disappears never happens in M3 (no delete).
- **The page is left before a refetch answers** (the dialog is modal, so only the refetch after a
  save can be late): the answer is dropped (R9) and focus does not move (R7).
- **Colour swap:** the two rows' dots change together when the refetch answers; nothing is drawn
  from the dialog's choice before Rust answers (no optimistic paint).

## Accessibility (axe)

- The settings page's Vitest tests include an axe check with one member (Agregar shown), with
  two members, and with the member dialog open (M9/DEC-903 Q8). Colour radios carry their names,
  so identity is never colour alone (MASTER §2).

# M9: Respaldo

*(approved, DEC-908)* — ruled by DEC-902 Q4 (a passphrase typed at every backup and restore; a
forgotten one is unrecoverable and the UI says so), DEC-903 Q7 (the restore codes) and DEC-907 (a
backup passphrase has at least 8 characters, Rust's `VALIDATION` on `passphrase`; restore does not
check the length). Data: `backup_create {input: {folder, passphrase}}` → `BackupDto {fileName,
schemaVersion, appVersion}`; `backup_restore {input: {path, passphrase}}` → `RestoreDto
{backupSchemaVersion, schemaVersion, preRestoreFileName}`; shell-only pickers `dialog.openFolder`
and `dialog.openFile`. Builder: B1 `feat/backup-restore`. The last backup's date and the notice
*(approved, M9/DEC-963)*: `backup_status` → `BackupStatusDto {lastBackup, reminderDue}`; builder:
`feat/backup-reminder`. The sections above (M4, M3) are
unchanged; this adds the last card. Lens-independent (M3).

While a backup or restore is in flight, its fields and buttons are `aria-disabled` and ignore
input, the form is `aria-busy`, and nothing is native `disabled`, which would drop focus
(MASTER §7.3 R4, DEC-908).

## Layout

```
┌ Respaldo ──────────────────────────────────────────────────────────────┐
│ Guarda una copia cifrada de todos los datos en la carpeta que elijas   │
│ (por ejemplo, iCloud Drive).                                            │
│ Si creas un respaldo con una importación en revisión, el archivo       │
│ conserva su texto del banco, aunque después termines o descartes la    │
│ revisión.                                                              │
│ Último respaldo   28 de noviembre de 2026                              │
│ [Crear respaldo…]  [Restaurar…]                                         │
│ ✓ Respaldo guardado: mrkrabs-20261221-174500.mrkbackup                  │
└────────────────────────────────────────────────────────────────────────┘
```

- The card matches the others (`SettingsCard`): max width 720px, title `text-base font-semibold`. Description in `text-sm text-muted-foreground`.
- Under the description, `text-xs text-muted-foreground`: what a backup keeps of an import under review *(DEC-936)*. It always shows.
- **Last backup** *(approved, M9/DEC-963)*: one line under every text of the card (those of a paired Mac included) and right above the buttons, drawn like "Moneda base": `text-sm`, the label in `muted-foreground`, then the date in words or "Ninguno registrado".
  - Loading: "Cargando…". Failed, a later read included: `LoadError` with "Reintentar" in its place, since the date kept from before may be old. The two buttons work in both.
  - When "Reintentar" goes away while it holds focus (pressed, or the date is read again), focus goes to "Crear respaldo…" if it worked, or back to "Reintentar" if it didn't; never if the user moved it.
  - It changes as soon as a backup or a restore finishes. After a restore it is the day the restored backup was made.
- Buttons: "Crear respaldo…" is `default`, "Restaurar…" is `outline`. The ellipsis says a dialog follows. They sit side by side, 8px apart.
- Result line: `text-xs text-muted-foreground`, `role="status"`, with a `Check` icon. It shows the file name only, never the folder path, and stays until the next action.

## Crear respaldo (Dialog)

1. Clicking opens the shell's folder picker (`dialog.openFolder`). On cancel nothing happens and focus goes back to the button.
2. Dialog "Crear respaldo" contains, in order:
   - the chosen folder's last path segment, as read-only text ("Carpeta: Respaldos");
   - **Contraseña** and **Repetir contraseña** (`type="password"`, `autocomplete="new-password"`);
   - a warning paragraph with a `TriangleAlert` icon, in `text-sm`: "Si olvidas esta contraseña no hay forma de recuperar el respaldo. Nadie puede restablecerla.";
   - footer: "Cancelar" (`outline`, MASTER §7.4; Design/DEC-1006 replaces DEC-908's ghost) and "Crear respaldo" (default).
3. Validation (form shape, zod): both fields are required. On submit, a mismatch shows "Las contraseñas no coinciden." under the second field. A rule Rust rejects (`VALIDATION`) shows its i18n message under the first field.
4. While submitting:
   - the button reads "Cifrando…", with no spinner;
   - fields and buttons are `aria-disabled` and ignore input, and the form has `aria-busy`. They are never native `disabled`, which drops focus (MASTER §7.3 R4). Focus stays where it was;
   - Esc and an overlay click do not close the dialog (R4).
5. On success the dialog closes, both fields are cleared, the result line shows, and focus returns to "Crear respaldo…".
6. On error the dialog stays open with an `ErrorAlert` above the footer and focus on the alert. The fields keep their values so the user can retry.

## Restaurar (destructive confirmation dialog)

1. Clicking opens the shell's file picker, filtered to `*.mrkbackup`. On cancel nothing happens and focus goes back to the button.
2. A `Dialog` with `role="alertdialog"` titled "¿Restaurar este respaldo?" contains, in order:
   - "Se reemplazarán todos los datos actuales por los del respaldo {archivo}. Se guardará una copia de los datos actuales en la carpeta de la aplicación.";
   - **Contraseña** (`autocomplete="current-password"`);
   - the same can't-be-recovered note, in `text-xs text-muted-foreground`;
   - footer: "Cancelar" (`outline`, with initial focus, as in the dialogs that confirm a deletion) and "Restaurar" (`destructive`).
3. While submitting: "Restaurando…". The field and buttons are `aria-disabled` and ignore input, and the form has `aria-busy`. They are never native `disabled` (MASTER §7.3 R4). Esc and an overlay click do not close the dialog.
4. On success the dialog closes and every query is reset and refetched, so the whole app shows the restored data at once. A plain toast (MASTER §7.2) says "Datos restaurados desde el respaldo." and focus goes to "Restaurar…".
5. Errors stay in the dialog as an `ErrorAlert`, and the data on screen does not change:
   - `BACKUP_PASSPHRASE`: "La contraseña no es correcta o el archivo está dañado."
   - `BACKUP_TOO_NEW`: "Este respaldo es de una versión más nueva de Mr Krabs. Actualiza la aplicación para restaurarlo."
   - `BACKUP_INVALID`: "El archivo no es un respaldo válido de Mr Krabs."
   - any other code: the generic error message (MASTER §7.2).

## The backup notice

*(approved, M9/DEC-963)*

```
┌──────────────────────────────────────────────────────────────────────────────┐
│ ⛁  El último respaldo es del 28 de noviembre de 2026,      Ver en Ajustes  ✕ │
│    hace más de 30 días.                                                      │
└──────────────────────────────────────────────────────────────────────────────┘
```

- **When:** from day 31 after the last backup, or after this Mac's first recorded change when no backup is recorded. Rust decides (`reminderDue`).
- **Where:** at the top of the content column, above the header row, on every page but Ajustes, whose card has the date. A visit to Ajustes doesn't hide it elsewhere, unlike the launch banner and Recurrentes.
- **Look:** the launch banner's (`pages/recurring.md`), with Lucide `DatabaseBackup`. Information, never `warning`. Its text wraps and is never cut.
- **One notice at a time**, after the launch banner (MASTER §7.2).
- **"Ver en Ajustes"** opens Ajustes at this card (`?section=respaldo`, Focus above).
- **"Ocultar aviso"** hides it until the app is opened again: kept in memory, never stored or synced.
- **Read out** once per launch from its own hidden `role="status"` with `aria-live="polite"`, so also under an open dialog (MASTER §7.2), in the active language; a later change of date is only shown. It never takes focus.
- **Focus:** when it goes away holding focus, the page title takes it (R11 d). A focused control it pushes out of view as it appears comes back into view, as under the launch banner.
- **Late results:** the latest answer decides. A failed read shows no notice and no toast.

## In the browser (devserver)

Dev only: the HTTP transport has no native picker, so both pickers are the dev path prompt the
rates import already uses (`createPromptOpenFile`): the developer types a path on the devserver's
machine; empty or cancelled sends nothing. The flows are proven over HTTP and on the Mac (owner
check #2).

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| backup card | Respaldo | Backup |
| backup desc | Guarda una copia cifrada de todos los datos en la carpeta que elijas (por ejemplo, iCloud Drive). | Save an encrypted copy of all your data to a folder you choose (for example, iCloud Drive). |
| import under review (DEC-936) | Si creas un respaldo con una importación en revisión, el archivo conserva su texto del banco, aunque después termines o descartes la revisión. | If you create a backup while an import is under review, the file keeps its bank text, even if you later finish or discard the review. |
| last backup | Último respaldo | Last backup |
| none recorded | Ninguno registrado | None recorded |
| notice, old backup | El último respaldo es del {date}, hace más de 30 días. | The last backup is from {date}, more than 30 days ago. |
| notice, none recorded | No hay ningún respaldo registrado de los datos de este Mac. | There is no recorded backup of this Mac's data. |
| notice link | Ver en Ajustes | See in Settings |
| notice hide | Ocultar aviso | Hide notice |
| create button | Crear respaldo… | Create backup… |
| restore button | Restaurar… | Restore… |
| create title | Crear respaldo | Create backup |
| folder | Carpeta: {name} | Folder: {name} |
| passphrase | Contraseña | Passphrase |
| passphrase repeat | Repetir contraseña | Repeat passphrase |
| mismatch | Las contraseñas no coinciden. | The passphrases don't match. |
| unrecoverable | Si olvidas esta contraseña no hay forma de recuperar el respaldo. Nadie puede restablecerla. | If you forget this passphrase the backup cannot be recovered. No one can reset it. |
| encrypting | Cifrando… | Encrypting… |
| created | Respaldo guardado: {file} | Backup saved: {file} |
| restore title | ¿Restaurar este respaldo? | Restore this backup? |
| restore body | Se reemplazarán todos los datos actuales por los del respaldo {file}. Se guardará una copia de los datos actuales en la carpeta de la aplicación. | All current data will be replaced by the backup {file}. A copy of the current data is kept in the app's folder. |
| restore confirm | Restaurar | Restore |
| restoring | Restaurando… | Restoring… |
| restored | Datos restaurados desde el respaldo. | Data restored from the backup. |
| BACKUP_PASSPHRASE | La contraseña no es correcta o el archivo está dañado. | The passphrase is wrong or the file is damaged. |
| BACKUP_TOO_NEW | Este respaldo es de una versión más nueva de Mr Krabs. Actualiza la aplicación para restaurarlo. | This backup is from a newer version of Mr Krabs. Update the app to restore it. |
| BACKUP_INVALID | El archivo no es un respaldo válido de Mr Krabs. | This file isn't a valid Mr Krabs backup. |
| errors.field.passphraseTooShort *(approved, DEC-914)* | La contraseña debe tener al menos 8 caracteres. | The passphrase must be at least 8 characters. |

## Keyboard and focus (MASTER §7.3)

- When a dialog opens, focus goes to the first passphrase field (create) or to "Cancelar" (restore, destructive).
- Tab order: fields, warning, Cancel, confirm. Enter submits.
- However a dialog closes, focus returns to the button that opened it. On an error, focus goes to the `ErrorAlert`.

## Scrolling

Window scroll (R1). Both dialogs fit at 1024×700 without scrolling inside.

# M8: Otro Mac

*(approved, M8/DEC-822; not built)* — ruled by M8/DEC-807 (unpairing only cuts access), DEC-809 (sync only while the app is open), DEC-810 (the paired
Mac always shows, a second one is refused, no extra password), DEC-813 (it is the partner's) and M7/DEC-706 Q9 (a restored Mac is paired again).
Builder: U1 `feat/ui-sync`; data from C1 and N4. A card between Hogar and Respaldo. Lens-independent (M3). Pairing itself is `pages/vincular.md`; the states
and the problems, with their icons and texts, are MASTER §5.6's.

## Layout

```
┌ Otro Mac ──────────────────────────────────────────────────────────────┐   not paired
│ Vincula el Mac de tu pareja para llevar el hogar entre los dos. Se     │
│ sincronizan por tu red, sin internet, mientras Mr Krabs está abierto   │
│ en los dos.                                                            │
│ [Vincular otro Mac…]  [Escribir un código…]                            │
└────────────────────────────────────────────────────────────────────────┘
┌ Otro Mac ──────────────────────────────────────────────────────────────┐   paired
│ Mac de Pedro                                                           │
│ MacBook Pro · vinculado el 28 dic                                      │
│ ✓ Al día · Última sincronización: hoy, 18:40                           │
│ [Sincronizar ahora]  [Desvincular…]                                    │
│ Solo puede haber uno. Para vincular otro, desvincula este primero.     │
└────────────────────────────────────────────────────────────────────────┘
┌ Otro Mac ──────────────────────────────────────────────────────────────┐   needs you
│ Mac de Pedro                                                           │
│ MacBook Pro · vinculado el 28 dic                                      │
│ ! Revisar · Última sincronización: 20 dic, 09:15                       │
│   El Mac de Pedro tiene una versión anterior de Mr Krabs. Actualízalo  │
│   allá; aquí no hay que hacer nada.                                    │
│ [Sincronizar ahora]  [Desvincular…]                                    │
└────────────────────────────────────────────────────────────────────────┘
```

- The card is as the others (`SettingsCard`). Buttons are `outline`, 8px apart: the page's filled button stays "Crear respaldo…". "Desvincular…" isn't coloured here; its dialog's button is.
- **Not paired:** "Vincular otro Mac…" shows a code here, "Escribir un código…" joins the household of the other Mac. Under them, `text-xs text-muted-foreground`, one line says which is which.
- **Paired:** "Mac de {nombre}" (`text-sm font-medium`); under it, `text-xs text-muted-foreground`, the computer name, which came from that Mac after the code, and the day of pairing. Every date here has its year when it isn't this one.
- **The status line** (`text-sm`): MASTER §5.6's icon and word, then the last sync. A problem's text goes under it, `text-sm`, with what to do. It is all in view, never in a tooltip.
- **"Sincronizar ahora"** looks for the other Mac at once. While it looks, the button reads "Buscando…" and is locked (R4). Not found: "No se encontró el Mac de {nombre}." and the help of "Sin conexión" (below). Found: the status line says the rest. It isn't
  shown while the Macs have to be paired again (MASTER §5.6: another household, unpaired by the other, pair again on either Mac), nor while the key can't be read, is gone or is being waited for.
- **"Sin conexión"** shows MASTER §5.6's sentence for it, `text-xs text-muted-foreground`. After a "Sincronizar ahora" that found nothing, the help is a list: Mr Krabs open there; the same network, not the guest Wi-Fi; a VPN or the
  local network permission, together (X-803); and that it may have been unpaired or restored from a backup there, which this Mac isn't always told (X-806).
- **First sync not finished** (the other Mac is still copying, or its copy was interrupted): "Primera sincronización sin terminar" in the place of the last sync, here and in the footer's popover.
- **Pair again** (this Mac went back to an earlier copy): the card and its unpairing dialog name no Mac *(M8/DEC-824)* (MASTER §5.6); it has the reason, "Volver a vincular…" (`pages/vincular.md`, it types a code) and "Vincular otro Mac…", for when the other Mac is the one that will type it.
  "Desvincular…" is third, for who no longer wants to sync: it ends the notice, and the card shows "not paired".
- **A second Mac:** while one is paired neither pairing button shows, and the line "Solo puede haber uno…" says why (DEC-810).
- **Hogar card:** "Aún sin Mac vinculado" beside the partner goes while their Mac is paired, and comes back after unpairing.

## Desvincular (destructive confirmation dialog)

`Dialog` with `role="alertdialog"` (`sm:max-w-md`), titled "¿Desvincular el Mac de {nombre}?":

- "Desde ahora no recibe ni envía nada. Se queda con la copia que ya tiene: desde aquí no se puede borrar." and "Lo de este Mac no cambia. Para volver a vincularlos necesitarás un código nuevo."
- Footer: "Cancelar" (`outline`, initial focus) and "Desvincular" (`destructive`).
- It works with the other Mac away. It cuts a sync in progress. No password is asked (DEC-810).
- Done: the card shows "not paired", and a plain toast "Mac de {nombre} desvinculado."

## Respaldo, while a Mac is paired

One more sentence in the restore dialog (it adds to the text approved in M9/DEC-908), after "Se reemplazarán…": "Este Mac está vinculado con el de {nombre}: después de restaurar tendrás que desvincularlo allá y vincularlos de nuevo."

## States (MASTER §7.2)

- **Loading / Load error / Not yet available:** as the other cards.
- **The key can't be read, or is gone** (REQ-804): MASTER §5.6; the rest of the app works.
- **Unpairing fails:** the dialog stays open with its `ErrorAlert`. The Mac is still paired and the card says so.

## Copy (es-CL / en)

The states' and problems' texts are in MASTER §5.6.

| Key | es-CL | en |
|---|---|---|
| card | Otro Mac | Other Mac |
| not paired | Vincula el Mac de tu pareja para llevar el hogar entre los dos. Se sincronizan por tu red, sin internet, mientras Mr Krabs está abierto en los dos. | Pair your partner's Mac to run the household together. They sync over your network, without the internet, while Mr Krabs is open on both. |
| pair | Vincular otro Mac… | Pair another Mac… |
| type a code | Escribir un código… | Type a code… |
| which is which | Un Mac muestra un código («Vincular otro Mac…») y el otro lo escribe («Escribir un código…»). El que lo escribe se une al hogar del que lo muestra. | One Mac shows a code (“Pair another Mac…”) and the other types it (“Type a code…”). The one that types it joins the household of the one that shows it. |
| paired name | Mac de {nombre} | {name}'s Mac |
| paired detail | {equipo} · vinculado el {día} | {computer} · paired on {day} |
| last sync | Última sincronización: {día}, {hora} | Last sync: {day}, {time} |
| today / yesterday | hoy / ayer | today / yesterday |
| first sync unfinished | Primera sincronización sin terminar | First sync not finished |
| sync now / looking | Sincronizar ahora / Buscando… | Sync now / Looking… |
| not found | No se encontró el Mac de {nombre}. | {name}'s Mac wasn't found. |
| help open | Mr Krabs tiene que estar abierto en ese Mac. | Mr Krabs has to be open on that Mac. |
| help network | Los dos en la misma red, y ninguno en la Wi-Fi de invitados. | Both on the same network, and neither on the guest Wi-Fi. |
| help vpn | Una VPN encendida, o Mr Krabs apagado en Ajustes del Sistema → Privacidad y seguridad → Red local, también lo impiden, en cualquiera de los dos. | A VPN that is on, or Mr Krabs turned off in System Settings → Privacy & Security → Local Network, also prevents it, on either of them. |
| help unpaired | Si allá lo desvincularon o restauraron un respaldo, desvincúlalo aquí y vincúlalos de nuevo. | If it was unpaired there or a backup was restored, unpair it here and pair them again. |
| only one | Solo puede haber uno. Para vincular otro, desvincula este primero. | There can be only one. To pair another, unpair this one first. |
| pair again | Volver a vincular… | Pair again… |
| unpair | Desvincular… | Unpair… |
| unpair title | ¿Desvincular el Mac de {nombre}? | Unpair {name}'s Mac? |
| unpair body | Desde ahora no recibe ni envía nada. Se queda con la copia que ya tiene: desde aquí no se puede borrar. | From now on it receives and sends nothing. It keeps the copy it already has: it can't be erased from here. |
| unpair body, this Mac | Lo de este Mac no cambia. Para volver a vincularlos necesitarás un código nuevo. | Nothing on this Mac changes. To pair them again you will need a new code. |
| unpair title, pair again *(M8/DEC-824)* | ¿Desvincular el otro Mac? | Unpair the other Mac? |
| unpaired, pair again *(M8/DEC-824)* | Otro Mac desvinculado. | Other Mac unpaired. |
| unpair confirm | Desvincular | Unpair |
| unpaired | Mac de {nombre} desvinculado. | {name}'s Mac unpaired. |
| restore while paired | Este Mac está vinculado con el de {nombre}: después de restaurar tendrás que desvincularlo allá y vincularlos de nuevo. | This Mac is paired with {name}'s: after restoring you will have to unpair it there and pair them again. |

## Keyboard

- Tab: the card's buttons, left to right. Enter in the unpairing dialog presses the focused button, "Cancelar" at first; Esc cancels.

## Focus (MASTER §7.3)

- **Unpairing:** cancelled, back to "Desvincular…" (R11 b). Done, "Vincular otro Mac…", once the card shows it (R6).
- **"Sincronizar ahora":** focus stays on it; the result is announced (`role="status"`).
- **A button that goes because of the other Mac** (it unpaired, or a problem began) while it had focus: the first button the card has now, else the page title (R11).
- **Arriving from the footer's popover:** the page title, then the card is scrolled into view (`/settings?section=otro-mac`, as the M3 section does with `hogar`; R12, R13).

## Scrolling

- Window scroll (R1). Nothing scrolls inside the card; the unpairing dialog fits at 1024×700.

## Late results

- The card and the footer show one state: they change together, when Rust says so. Nothing is drawn before it answers.
- **The other Mac unpairs while the dialog is open here:** the dialog stays; "Desvincular" then ends in the same place, without an error.
- "Sincronizar ahora" in flight when the user leaves the page: nothing is announced (R7); the footer shows how it went.
- A sync that ends while the user is in the card moves no focus (R10).

## Accessibility (axe)

- The settings page's axe checks (M9/DEC-903 Q8) add the card not paired, paired, with a problem, and the unpairing dialog.
