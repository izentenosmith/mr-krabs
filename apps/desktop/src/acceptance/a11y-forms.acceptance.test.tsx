// REQ-1010 criteria 3, 6, 7 and 8 (audit F9, F12, F13, F19, M9/DEC-967): what a screen reader is told about
// a field, a table or a row, beyond its label.
import { act, fireEvent, render, screen, within } from "@testing-library/react";
import type { AccountDto, InstallmentDto, OccurrenceDto, RecurringRuleDto, RecurringSuggestionDto } from "@mr-krabs/api-client";

import { Field } from "@/components/form/Field";
import { MoneyInput } from "@/components/form/MoneyInput";
import { AccountDialog } from "@/features/accounts/AccountDialog";
import { RateDialog } from "@/features/rates/RateDialog";
import { RuleEditor } from "@/features/recurring/RuleEditor";
import { RulesTable } from "@/features/recurring/RulesTable";
import { RatesTable } from "@/features/rates/RatesTable";
import { SinceLastRunList } from "@/features/recurring/SinceLastRunList";
import { SuggestionsList } from "@/features/recurring/SuggestionsList";
import { InstallmentSchedule } from "@/features/transactions/InstallmentSchedule";
import { TransactionsTable } from "@/features/transactions/TransactionsTable";
import { TxDialog, type TxDialogProps } from "@/features/transactions/TxDialog";

import i18n from "@/i18n";

import { account, detail } from "./harness";
import { me, partner, txRow } from "./m3-fixtures";

const noop = () => {};
const reads = (el: HTMLElement) =>
  (el.getAttribute("aria-describedby") ?? "")
    .split(" ")
    .map((id) => document.getElementById(id)?.textContent ?? "")
    .join(" ");
const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const categories = { expense: [{ id: "c1", name: "Supermercado" }], income: [] };

const rule = {
  id: "r1",
  name: "Arriendo",
  kind: "bill",
  template: { type: "expense", accountId: "a1", accountName: "Cuenta Prueba", categoryId: "c1", categoryName: "Supermercado" },
  recurrence: { freq: "monthly", interval: 1, monthDay: 5 },
  nextDate: "2026-11-05",
  windowDays: 0,
  amount: { mode: "exact", amount: money("$650.000") },
  currency: "CLP",
  description: "Arriendo",
  lastPaid: null,
  split: null,
} as unknown as RecurringRuleDto;
const own: AccountDto = account("a1", "Cuenta Prueba", "checking", "$0").account;

describe("F9 · a help line is read with the field it explains", () => {
  const card = (currency: string) => {
    const summary = account("t1", "Tarjeta Prueba", "credit_card", "$0", { currency });
    render(
      <AccountDialog
        state={{ mode: "edit", status: "ready", detail: detail(summary, null) }}
        onOpenChange={noop}
        onSubmit={vi.fn()}
        onArchive={vi.fn()}
        onUnarchive={vi.fn()}
        people={{ meId: me.id, members: [me] }}
        baseCurrency="CLP"
      />,
    );
  };

  it("account: the credit limit of a dollar section, and both days", () => {
    card("USD");
    expect(reads(screen.getByLabelText("Cupo total"))).toContain("se usa el cupo de la tarjeta en pesos");
    for (const day of ["Día de facturación", "Día de pago"])
      expect(reads(screen.getByLabelText(day))).toContain("Si el mes es más corto, se usa su último día.");
  });

  const tx = (props: Partial<TxDialogProps>, type?: string) => {
    render(<TxDialog open onOpenChange={noop} mode="create" accounts={[]} categories={categories} onSubmit={vi.fn()} {...props} />);
    if (type) fireEvent.click(screen.getByRole("radio", { name: type }));
  };

  it("purchase in cuotas: no card yet, the installment's amount, and how the budget counts it", () => {
    tx({}, "En cuotas");
    expect(reads(screen.getByLabelText("Tarjeta"))).toContain("Crea una tarjeta de crédito");
    expect(reads(screen.getByLabelText("Valor cuota"))).toContain("Como aparece en tu estado de cuenta.");
    expect(reads(screen.getByLabelText("Imputación"))).toContain("Cómo se reparte en el presupuesto");
  });

  it("sharing: a household account, and an attribution that goes", () => {
    const personal = account("p1", "Personal Prueba", "checking", "$0", { scope: "personal", ownerMemberId: me.id }).account;
    const shared = account("h1", "Hogar Prueba", "checking", "$0").account;
    tx({ accounts: [personal, shared], household: { status: "ready", members: [me, partner], participants: [] } });
    fireEvent.change(screen.getByLabelText("Cuenta"), { target: { value: "p1" } });
    fireEvent.change(screen.getByLabelText("Atribuir a"), { target: { value: partner.id } });
    fireEvent.click(screen.getByRole("switch", { name: "Compartir" }));
    expect(reads(screen.getByRole("switch", { name: "Compartir" }))).toContain("Al compartir, se quita la atribución.");
    fireEvent.change(screen.getByLabelText("Cuenta"), { target: { value: "h1" } });
    expect(reads(screen.getByLabelText("Cuenta"))).toContain("Los gastos de una cuenta del hogar ya son del hogar");
  });

  it("recurring rule: the day of the month, or the frequency when weekly", () => {
    render(<RuleEditor source={{ type: "rule", rule }} accounts={[own]} categories={categories} onCancel={noop} onSubmit={vi.fn()} />);
    const d = within(screen.getByRole("dialog"));
    expect(reads(d.getByLabelText("Día"))).toContain("Si el mes es más corto, se usa su último día.");
    fireEvent.change(d.getByLabelText("Frecuencia"), { target: { value: "weekly" } });
    expect(reads(d.getByLabelText("Frecuencia"))).toContain("Se repite el mismo día de la semana que la próxima fecha.");
  });
});

describe("F13 · an amount says its currency, a count its unit", () => {
  it("the code beside the field is read with it, before its hint and its error", () => {
    render(
      <Field label="Monto" hint="Una pista" error="Un error">
        <MoneyInput currency="USD" />
      </Field>,
    );
    expect(screen.getByLabelText("Monto")).toHaveAccessibleDescription("USD Una pista Un error");
  });

  it("the unidad de fomento is UF, on screen and read, never its code CLF (X-110)", () => {
    render(<MoneyInput aria-label="Monto" currency="CLF" />);
    expect(screen.getByText("UF")).toBeInTheDocument();
    expect(screen.queryByText("CLF")).not.toBeInTheDocument();
    expect(screen.getByLabelText("Monto")).toHaveAccessibleDescription("UF");
  });

  it("without a currency yet, nothing extra is read", () => {
    const { container } = render(<MoneyInput aria-label="Monto" currency="" />);
    expect(container).toHaveTextContent(/^$/);
    expect(screen.getByLabelText("Monto")).not.toHaveAttribute("aria-describedby");
  });

  it("a rule's window says its days though it has a hint", () => {
    render(<RuleEditor source={{ type: "rule", rule: { ...rule, windowDays: 3 } }} accounts={[own]} categories={categories} onCancel={noop} onSubmit={vi.fn()} />);
    expect(screen.getByLabelText("Ventana")).toHaveAccessibleDescription(/^días Puede llegar hasta/);
    expect(screen.getByLabelText("Cada")).toHaveAccessibleDescription("mes");
  });
});

describe("F12, F19 · tables and rows", () => {
  const rows = [
    txRow("t1", "Pan", { date: "2026-12-30", categoryName: "Supermercado", accountName: "Cuenta Prueba", amount: money("−$1.000") }),
    txRow("t2", "Ahorro", { kind: "transfer", date: "2026-12-29", categoryName: null, accountName: "Cuenta Prueba", counterAccountName: "Fondo", amount: money("$5.000") }),
  ];
  const table = (hasMore: boolean) => render(<TransactionsTable rows={rows} hasMore={hasMore} loadingMore={false} onLoadMore={noop} onOpen={noop} />);

  it("Transacciones: a name, a row's own data as its name, and no total while there are more rows", () => {
    const { unmount } = table(true);
    expect(screen.getByRole("table", { name: "Transacciones" })).toHaveAttribute("aria-rowcount", "-1");
    unmount();
    table(false);
    expect(screen.getByRole("table")).toHaveAttribute("aria-rowcount", "3");
    const named = [...document.querySelectorAll("tr[data-row-id]")];
    expect(named[0]).toHaveAttribute("aria-labelledby");
    expect(named[0]).toHaveAccessibleName("2026-12-30 Pan Supermercado Cuenta Prueba −$1.000");
    expect(named[1]).toHaveAccessibleName("2026-12-29 Ahorro Transferencia con Fondo Cuenta Prueba $5.000");
  });

  it("Recurrentes and Tasas: their tables have names", () => {
    render(<RulesTable rules={[rule]} onEdit={noop} onDelete={noop} />);
    expect(screen.getByRole("table", { name: "Reglas" })).toBeInTheDocument();
    render(<RatesTable busy={false} rates={[]} currencyLabel="USD" onEdit={noop} onDelete={noop} />);
    expect(screen.getByRole("table", { name: "Tasas de cambio" })).toBeInTheDocument();
  });
});

// Texts of Design/DEC-1060, in both languages.
const occurrence = (over: Partial<OccurrenceDto> = {}): OccurrenceDto => ({
  ruleId: "r1",
  ruleName: "Luz",
  kind: "bill",
  date: "2026-11-12",
  windowEnd: "2026-11-12",
  currency: "CLP",
  expected: null,
  overdue: false,
  actionable: true,
  ruleNextDate: "2026-11-12",
  ...over,
});
const suggestion = { key: "s1", kind: "subscription", description: "Netflix", accountName: "Cuenta Prueba", categoryName: "Ocio", toAccountName: null, recurrence: { freq: "monthly", interval: 1, monthDay: 5 }, startDate: "2027-01-05", windowDays: 0, amount: { mode: "exact", amount: money("$9.990") }, count: 6 } as unknown as RecurringSuggestionDto;
const inLanguage = async (language: "es-CL" | "en") => void (await act(() => i18n.changeLanguage(language)));
afterEach(() => inLanguage("es-CL"));

describe("F10 · a row's button says what it acts on, starting with the word it shows", () => {
  it.each([
    ["es-CL", ["Registrar Luz, 12 nov", "Omitir Luz, 12 nov"], ["Crear regla para Netflix", "Descartar Netflix"]],
    ["en", ["Record Luz, Nov 12", "Skip Luz, Nov 12"], ["Create rule for Netflix", "Dismiss Netflix"]],
  ] as const)("in %s", async (language, since, suggested) => {
    await inLanguage(language);
    render(<SinceLastRunList occurrences={[occurrence()]} accountsText={() => undefined} onPost={noop} onSkip={noop} />);
    render(<SuggestionsList suggestions={[suggestion]} onCreate={noop} onDismiss={noop} dismissing={undefined} />);
    for (const name of [...since, ...suggested]) {
      const button = screen.getByRole("button", { name });
      expect(name.startsWith(button.textContent!)).toBe(true);
    }
  });
});

describe("F12 · the schedule and the split", () => {
  const schedule = [1, 2].map((number) => ({ number, dueMonth: `2027-0${number}`, amount: money("$10.000") })) as unknown as InstallmentDto[];

  it.each([
    ["es-CL", ["Cuota", "Mes", "Monto"]],
    ["en", ["Installment", "Month", "Amount"]],
  ] as const)("the cuotas schedule has column headers, unseen (%s)", async (language, headers) => {
    await inLanguage(language);
    render(<InstallmentSchedule schedule={schedule} total={money("$20.000")} interest={money("$0")} />);
    const table = within(screen.getByRole("region", { name: language === "en" ? "Installments" : "Cuotas" })).getByRole("table");
    const shown = within(table).getAllByRole("columnheader");
    expect(shown.map((h) => h.textContent)).toEqual(headers);
    for (const h of shown) expect(h.firstElementChild).toHaveClass("sr-only");
    expect(within(table).getAllByRole("row")).toHaveLength(3);
  });

  it("the split's mode choice is a named group", async () => {
    const own = account("p1", "Personal Prueba", "checking", "$0", { scope: "personal", ownerMemberId: me.id }).account;
    render(<TxDialog open onOpenChange={noop} mode="create" accounts={[own]} categories={categories} household={{ status: "ready", members: [me, partner], participants: [] }} onSubmit={vi.fn()} />);
    fireEvent.change(screen.getByLabelText("Cuenta"), { target: { value: "p1" } });
    fireEvent.click(screen.getByRole("switch", { name: "Compartir" }));
    const group = screen.getByRole("radiogroup", { name: "Forma de dividir" });
    expect(within(group).getAllByRole("radio").map((r) => r.textContent)).toEqual(["Partes iguales", "Porcentaje", "Montos fijos"]);
    await inLanguage("en");
    expect(screen.getByRole("radiogroup", { name: "How to split" })).toBe(group);
  });
});

describe("F13 · Tasas' rate field says what it compares", () => {
  const rate = (currencyLabel: string) =>
    render(<RateDialog currency={currencyLabel === "UF" ? "CLF" : "USD"} currencyLabel={currencyLabel} base="CLP" baseLabel="CLP" edit={{ date: "2026-12-01", rate: "900" }} defaultDate="2026-12-01" onOpenChange={noop} onSubmit={vi.fn()} onCloseAutoFocus={noop} />);

  it("in both languages, and with UF, never CLF", async () => {
    const { unmount } = rate("USD");
    expect(screen.getByLabelText("Valor")).toHaveAccessibleDescription("CLP por 1 USD");
    await inLanguage("en");
    expect(screen.getByLabelText("Rate")).toHaveAccessibleDescription("CLP per 1 USD");
    unmount();
    await inLanguage("es-CL");
    rate("UF");
    expect(screen.getByLabelText("Valor")).toHaveAccessibleDescription("CLP por 1 UF");
  });
});
