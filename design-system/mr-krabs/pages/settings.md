# Page: Ajustes (household settings)

> **Status:** pending the owner's content approval (DEC-104 Q11). Builder: U3
> `feat/ui-fx-networth` (DEC-105).

Overrides and extends [MASTER.md](../MASTER.md) for household settings (DEC-104 Q11, DEC-100 Q2,
ADR-0013). Data: `settings_get` → `SettingsDto` (`budgetMode` and the household's base currency),
`settings_update` (C0's patch shape). M4 has one setting to change; the page is built so later
milestones add sections, not pages.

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
  *(proposed, pending owner approval)*. While it is in flight the group is `aria-busy` +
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
- Arriving from the footer button: focus stays on it (the sidebar is not unmounted, MASTER §7.3 R13).

## Scrolling

- Window scroll (R1). Two short cards: nothing scrolls inside.

## Late results

- **One save at a time (R4, R5):** while a `settings_update` is in flight the group is read-only,
  so there is never a second change to order. On failure the selection returns to the saved
  value, then the group is usable again.
- **Changed on the other device** (sync): the next `settings_get` refetch shows its value; a
  refetch that answers while a local save is in flight is ignored, and the group refetches after
  the save answers.
