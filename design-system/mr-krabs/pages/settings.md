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
- **Saving:** choosing an option sends `settings_update {budgetMode}` at once (no Save button).
  While it is in flight the group is `aria-busy` but stays usable (an override of MASTER §7.3 R4,
  see Late results). Saved: a
  `text-xs text-muted-foreground` `role="status"` line "Guardado" with a `Check` icon at the end
  of the card, kept until the next change. `NOT_IMPLEMENTED`: the choice returns to the saved
  value and the not-available toast shows. Other errors: the choice returns to the saved value
  and `toast.error` (MASTER §7.2).
- **Hogar → Moneda base:** read-only text "{código} — {nombre}" (the base currency is fixed at
  onboarding; changing it is not in M4).

## States (MASTER §7.2)

- **Loading:** "Cargando…" with `aria-busy` in each card.
- **Not yet available** (`settings_get`): the Hourglass block in each card.
- **Load error:** `ErrorAlert` + outline "Reintentar".

## Copy (es-CL / en)

| Key | es-CL | en |
|---|---|---|
| title / nav label | Ajustes | Settings |
| budget card | Presupuesto | Budget |
| budget mode | Imputación de cuotas | Installment purchases in the budget |
| per installment | En cada cuota | Each installment |
| per installment desc | Cada mes cuenta solo la cuota de ese mes. | Each month counts only that month's installment. |
| at purchase | Al comprar | At purchase |
| at purchase desc | Toda la compra cuenta en el mes en que se hizo. | The whole purchase counts in the month it was made. |
| applies to new | Se aplica a las compras en cuotas nuevas; las ya registradas mantienen la suya. | Applies to new installment purchases; recorded ones keep their own. |
| saved | Guardado | Saved |
| household card | Hogar | Household |
| base currency | Moneda base | Base currency |

## Keyboard

- The radio group is one tab stop; ↑ ↓ / ← → move **and select** (native radios), so each arrow
  press saves. That is the platform's radio behaviour and the save is cheap and reversible.

## Focus (MASTER §7.3)

- Focus stays on the chosen radio through the save; a failure returns the selection, and focus
  stays on the group (on the radio now checked).
- Arriving from the footer button: the router's default (no move).

## Scrolling

- Window scroll (R1). Two short cards: nothing scrolls inside.

## Late results

- **Two quick changes** (arrow presses): only one `settings_update` is in flight at a time (R5);
  a change while one is in flight is applied after it answers, with the latest choice, so the
  stored value is always the last one chosen. The "Guardado" line shows only after the last
  answer. *(proposed, pending owner approval: "latest choice wins" instead of locking the group
  between presses.)*
- **Changed on the other device** (sync): the next `settings_get` refetch shows its value unless a
  local change is in flight (the local one answers last and wins, as LWW).
