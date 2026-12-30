# Glossary (EN ⇄ ES-CL)

| Term | Español | Meaning in Mr Krabs |
|---|---|---|
| Account | Cuenta | Asset or liability holding money (checking, card, loan…). |
| Backup | Respaldo | An encrypted copy of all the household's data in one file (`.mrkbackup`), written to a folder the user picks; opened only with its passphrase (ADR-0017 "backup file format v1"). |
| Bank statement | Cartola / Estado de cuenta | Periodic document from the bank; *estado de cuenta* usually refers to credit cards. |
| Billing date | Fecha de facturación | Card statement cut-off day. |
| Due date | Fecha de pago / vencimiento | Day the card bill must be paid. |
| Export | Exportar | Write the transactions list, under its lens and filters, to a CSV file the user picks (M9/DEC-902 Q5). |
| Installments | Cuotas | Purchase paid in N monthly parts. |
| Common expenses | Gastos comunes | Building/condo maintenance fee. |
| Rent / mortgage payment | Arriendo / Dividendo | Housing costs. |
| Restore | Restaurar | Replace all current data with a backup's; the replaced data is kept as a pre-restore copy in the app's folder. |
| UF | Unidad de Fomento (CLF) | Inflation-indexed unit of account, 4 decimals. |
| RUT | Rol Único Tributario | Chilean tax ID (never stored in fixtures). |
| Emergency fund | Fondo de emergencia | Savings goal; contributions are transfers, not expenses. |
| Household | Hogar | The two members and their shared finances. |
| Scope | Ámbito | `personal` or `household`. |
| Journal entry | Asiento | A transaction with ≥2 postings. |
| Posting | Movimiento / línea | One leg of an entry (account or category). |
| HLC | Reloj lógico híbrido | Clock used to order sync changes. |
| Tombstone | Lápida | Soft-delete marker kept for sync. |
| Staging | Área de revisión | Imported rows awaiting approval. |
| Actual | Real | What a category really moved in a period: the net of its category legs by entry date (expenses minus refunds; income likewise), in the base currency. Transfers never count (DEC-29 Q7). |
| Planned (budget) | Planificado (presupuesto) | The amount set for a category in a month and scope (`budget_line`); one live line per slot (DEC-30 Q9). |
| Saved / invested | Ahorro e inversión | Net transfers from non-savings accounts into savings/investment-kind accounts in a period. Card payments are not saving (DEC-29 Q7). An FX exchange into a savings account counts its base-currency side when one side is the base currency, else its converted amount (DEC-104 Q10). |
| Free cash flow | Flujo libre | Income − expenses − saved/invested for a period (DEC-29 Q7). |
| Savings rate | Tasa de ahorro | Saved/invested ÷ income, computed and formatted in Rust (`PercentDto`); none when income is 0 (DEC-29 Q7, X-17). |
| Roll-up | Consolidación (subtotal) | A parent category's planned and actual amounts include its own and all its descendants', at any depth (FR-BU-08, DEC-30 Q9). |
| Credit (in a category) | Crédito | An actual below zero: refunds larger than spending in the period. |
| Billed amount | Monto facturado | What a card cycle asks to be paid on its due date: the cycle's card postings that are not installment purchases, plus the installments due that month, minus the payments that reach it. A payment pays the oldest unpaid statement first; only the excess lowers the next cycle (DEC-132). Derived in Rust, never stored (DEC-102 Q4). |
| Used / available limit | Cupo utilizado / disponible | Used = everything a card owes, future installments included; available = the credit limit − used (DEC-102 Q4). |
| Budget mode | Imputación de cuotas | How reports place an installment purchase: at purchase (`at_purchase`) or in each installment's month (`per_installment`). Each plan keeps its own; the household setting is the default for new plans; the ledger never changes with it (DEC-100 Q2, ADR-0013). |
| Occurrence | Ocurrencia | One expected date of a recurring rule, with its window (date … date + window days); paid only when an entry carries the rule (DEC-102 Q6, DEC-103 Q7). |
| Since last run | Desde la última vez | Every unpaid occurrence from a rule's next date up to today, offered to record, link or skip (DEC-103 Q7). |
| Converted | Convertido | A posting or balance in another currency counted in a report after conversion with the latest rate on or before its date, rounded half to even (DEC-100 Q3, ADR-0014). Its opposite is *sin convertir* (the UI's wording; the reason, no rate on or before the date, is *sin tasa*): left out of totals. |
| FX exchange | Cambio de moneda | A transfer between two accounts in different currencies (`kind = fx_exchange`, four legs): an amount leaves one and another arrives in the other; never income or expense (DEC-104 Q10). |
| Share | Parte | One person's amount of a shared expense (`entry_share`): a member's or an external participant's; the parts sum exactly to the amount paid from the paying account — the category legs plus any "Por cobrar" leg (DEC-200 Q3, docs/03). *(approved, DEC-219)* |
| Usual split | "Usar siempre para {cuenta}" | How the purchases imported into a personal account arrive shared (`account.usual_split_json`, M5/DEC-550). The Spanish is the control's text; it has no name of its own yet. |
| Receivable | Por cobrar | A system `other_asset` account per owner and currency (`system_role = receivable`) holding what external participants owe; created by core on first need (DEC-201 Q5, [ADR-0020](adr/0020-por-cobrar-system-account.md)). *(approved, DEC-219)* |
| External participant | Participante externo | A person outside the household (a friend) who takes a share of an expense; their share goes to the payer's Por cobrar until reimbursed (DEC-201 Q5). *(approved, DEC-219)* |
| Lens (view) | Vista (Mío / Hogar / Todo) | Which money a screen counts: Personal, Household or Combined; chosen with the sidebar switcher, per window (DEC-200 Q2, DEC-203 Q10). *(approved, DEC-219)* |
| Attribution | Atribución | A label naming the member an unshared expense is for; feeds the member filter, never changes a view (DEC-201 Q6). *(approved, DEC-219)* |
| Settlement | Pago entre miembros | A transfer from the debtor member's personal account to the creditor's that lowers the settle-up balance (`kind = settlement`); never an expense (DEC-201 Q4). *(approved, DEC-219)* |
| Settle up | Liquidar cuentas | The page and the per-currency running balance of what one member owes the other; a row's button is "Saldar" (DEC-203 Q11). *(approved, DEC-219)* |
| Net worth | Patrimonio | Assets − liabilities at a month end (today for the current month), each balance converted at that date; cards include future installments (DEC-103 Q9). |
| Refund | Devolución | Money that comes back on an expense category. Worked out from the entry, never stored; it lowers what was spent there and is not income (DEC-501, ADR-0009). |
| Import (batch) | Importación | One file brought in through staging: committed whole and undone whole (DEC-502, DEC-505). |
| Import profile | Perfil de importación (UI: Formato guardado) | How to read one bank's file: its columns, separator and date format, with the categories remembered for it (DEC-501, DEC-504). |
| Rule | Regla | Conditions on a transaction's description, amount, account or date that set its category, note or status on import, or on saved transactions after a preview (DEC-503). |
| Learned suggestion | Sugerencia | A category proposed from the household's own categorized transactions, computed on the device; only what the user ignores is stored (DEC-503). |
| Match score | Puntaje de coincidencia | 0 to 100: how alike a row and a recorded transaction are, by date and words (DEC-501). |
| Reconciliation | Conciliación | Marking a statement balance as checked, which locks its transactions (FR-AC-06). Not part of the import (DEC-503). |
| Household workbook | Planilla del hogar | The spreadsheet the household used before Mr Krabs; its history can be imported, its planned budgets not (FR-IM-06). |
