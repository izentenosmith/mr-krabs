// U3 (REQ-53) acceptance A1–A5: the reports' other-currency notes (budget.md "Other currencies:
// converted and no-rate notes", specs @ 9fb334a), through the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type BreakdownDto, type CalendarDto, type CashFlowDto, type MoneyDto } from "@mr-krabs/api-client";

import { setCashFlowView } from "@/features/dashboard/CashFlowChart";
import { setShownMonth } from "@/features/period/usePeriod";
import { addMonths, monthBounds } from "@/lib/period";

import { renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  settings: { get: vi.fn() },
  fx: { list: vi.fn() },
  report: { cashFlow: vi.fn(), spending: vi.fn(), monthCalendar: vi.fn(), upcoming: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  tx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (minor: number, display: string): MoneyDto => ({ minor: String(minor), currency: "CLP", display });
const some = money(100, "$1");

function cashFlowFor(from: string, to: string, overrides: Partial<CashFlowDto> = {}): CashFlowDto {
  const months = [];
  for (let m = from; ; m = addMonths(m, 1)) {
    months.push({
      month: m,
      income: some,
      expense: some,
      saved: some,
      freeCashFlow: some,
      plot: { income: some, expense: some, saved: some, freeCashFlow: some },
      savingsRate: null,
    });
    if (m === to) break;
  }
  return { view: "combined", baseCurrency: "CLP", months, excluded: [], converted: [], ...overrides };
}

const spending = (overrides: Partial<BreakdownDto> = {}): BreakdownDto => ({
  view: "combined",
  baseCurrency: "CLP",
  total: some,
  rows: [],
  excluded: [],
  converted: [],
  ...overrides,
});

function calendarFor(month: string, overrides: Partial<CalendarDto> = {}): CalendarDto {
  const days = Number(monthBounds(month).to.slice(8));
  const zeros = Array.from({ length: days }, () => money(0, "$0"));
  return {
    month,
    view: "combined",
    baseCurrency: "CLP",
    daysInMonth: days,
    rows: [],
    dayTotals: { expense: zeros, income: zeros },
    excluded: [],
    converted: [],
    ...overrides,
  };
}

beforeEach(() => {
  setShownMonth("2026-11");
  setCashFlowView("chart");
  // LaunchBanner (every shell page) reads this; NOT_IMPLEMENTED hides it, as in the shell suites.
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  // Resumen renders Próximos: an empty answer, as dashboard.acceptance stubs it.
  api.report.upcoming.mockResolvedValue({ items: [], excluded: [], converted: [] });
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.category.tree.mockResolvedValue([]);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.fx.list.mockResolvedValue([]);
  api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) =>
    Promise.resolve(cashFlowFor(from, to)),
  );
  api.report.spending.mockResolvedValue(spending());
  api.report.monthCalendar.mockImplementation(({ month }: { month: string }) => Promise.resolve(calendarFor(month)));
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
// Reset, not clear: a failed test's queued once-answers must not reach the next test.
afterEach(() => vi.resetAllMocks());

describe("U3 A — other-currency notes on the reports", () => {
  it("A1: the no-rate line keeps M2's wording and adds «Agregar tasas» to the first currency", async () => {
    api.report.spending.mockResolvedValue(
      spending({ excluded: [{ currency: "EUR", count: 1 }, { currency: "USD", count: 3 }] }),
    );
    renderApp("/");
    const line = await screen.findByText(
      "1 movimiento en EUR sin convertir · 3 movimientos en USD sin convertir en noviembre 2026 · No se incluyen en los totales.",
    );
    const link = within(line.closest("p")!).getByRole("link", { name: "Agregar tasas" });
    expect(link).toHaveAttribute("href", expect.stringMatching(/\/rates\?currency=EUR$/));
  });

  it("X-110: the notes name the UF as «UF», never «CLF»; «Agregar tasas» still opens the CLF rates", async () => {
    api.report.spending.mockResolvedValue(
      spending({
        excluded: [{ currency: "CLF", count: 2 }],
        converted: [{ currency: "CLF", count: 1 }],
      }),
    );
    renderApp("/");
    const line = await screen.findByText(
      "2 movimientos en UF sin convertir en noviembre 2026 · No se incluyen en los totales.",
    );
    expect(screen.getByText(/^1 movimiento en UF convertido a CLP/)).toBeInTheDocument();
    const notes = line.closest("p")!.parentElement!;
    expect(notes).not.toHaveTextContent(/CLF/);
    const link = within(line.closest("p")!).getByRole("link", { name: "Agregar tasas" });
    expect(link).toHaveAttribute("href", expect.stringMatching(/\/rates\?currency=CLF$/));
  });

  it("A2: the converted line names the base currency, singular and plural, after the no-rate line", async () => {
    api.report.spending.mockResolvedValue(
      spending({
        excluded: [{ currency: "EUR", count: 2 }],
        converted: [{ currency: "USD", count: 1 }, { currency: "CLF", count: 4 }],
      }),
    );
    renderApp("/");
    const converted = await screen.findByText(
      // X-110: the UF reads «UF» (it asserted «CLF» before).
      "1 movimiento en USD convertido · 4 movimientos en UF convertidos a CLP con la última tasa a su fecha en noviembre 2026.",
    );
    const noRate = screen.getByText(/2 movimientos en EUR sin convertir en noviembre 2026/);
    // The no-rate line comes first; both are information (muted), never warning or destructive.
    expect(noRate.compareDocumentPosition(converted) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(converted.closest("p")).toHaveClass("text-muted-foreground");
  });

  it("A2 contrast: nothing excluded and nothing converted shows no notice", async () => {
    renderApp("/");
    await screen.findByRole("group", { name: /^Flujo de caja/ });
    expect(screen.queryByText(/sin convertir|convertido/)).not.toBeInTheDocument();
    expect(screen.queryByRole("link", { name: "Agregar tasas" })).not.toBeInTheDocument();
  });

  it("A3: Calendario and Resumen's cash flow show the converted line for their own period", async () => {
    api.report.monthCalendar.mockResolvedValue(
      calendarFor("2026-11", { converted: [{ currency: "USD", count: 2 }] }),
    );
    renderApp("/calendar");
    expect(
      await screen.findByText("2 movimientos en USD convertidos a CLP con la última tasa a su fecha en noviembre 2026."),
    ).toBeInTheDocument();
  });

  it("A3: Resumen's cash-flow card shows its window's converted line", async () => {
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(cashFlowFor(from, to, { converted: [{ currency: "USD", count: 5 }] })),
    );
    renderApp("/");
    expect(
      await screen.findByText(/^5 movimientos en USD convertidos a CLP con la última tasa a su fecha en dic 2025 – nov 2026\.$/),
    ).toBeInTheDocument();
  });

  it("A5: following «Agregar tasas» lands on Tasas de cambio's title with the currency chosen", async () => {
    api.report.spending.mockResolvedValue(spending({ excluded: [{ currency: "USD", count: 1 }] }));
    renderApp("/");
    fireEvent.click(await screen.findByRole("link", { name: "Agregar tasas" }));
    const title = await screen.findByRole("heading", { level: 2, name: "Tasas de cambio" });
    await waitFor(() => expect(title).toHaveFocus());
    expect(screen.getByRole("radio", { name: "USD" })).toHaveAttribute("aria-checked", "true");
  });

  it("A5: a refetch that removes the notice while its link has focus moves focus to the page title", async () => {
    api.report.spending.mockResolvedValue(spending({ excluded: [{ currency: "USD", count: 1 }] }));
    const qc = testQueryClient();
    renderApp("/", qc);
    const link = await screen.findByRole("link", { name: "Agregar tasas" });
    act(() => link.focus());
    api.report.spending.mockResolvedValue(spending());
    await act(() => qc.invalidateQueries({ queryKey: ["report", "spending"] }));
    await waitFor(() => expect(screen.queryByRole("link", { name: "Agregar tasas" })).not.toBeInTheDocument());
    expect(screen.getByRole("heading", { level: 2, name: "Resumen" })).toHaveFocus();
  });

  it("F23: following a focused «Agregar tasas» (the keyboard path) lands on Tasas de cambio's title", async () => {
    api.report.spending.mockResolvedValue(spending({ excluded: [{ currency: "USD", count: 1 }] }));
    renderApp("/");
    const link = await screen.findByRole("link", { name: "Agregar tasas" });
    act(() => link.focus());
    fireEvent.click(link);
    const title = await screen.findByRole("heading", { level: 2, name: "Tasas de cambio" });
    await waitFor(() => expect(title).toHaveFocus());
  });

  it("F25: a refetch that removes the notice while focus is elsewhere leaves focus where it is", async () => {
    api.report.spending.mockResolvedValue(spending({ excluded: [{ currency: "USD", count: 1 }] }));
    const qc = testQueryClient();
    renderApp("/", qc);
    await screen.findByRole("link", { name: "Agregar tasas" });
    const next = screen.getByRole("button", { name: "Mes siguiente" });
    act(() => next.focus());
    api.report.spending.mockResolvedValue(spending());
    await act(() => qc.invalidateQueries({ queryKey: ["report", "spending"] }));
    await waitFor(() => expect(screen.queryByRole("link", { name: "Agregar tasas" })).not.toBeInTheDocument());
    expect(next).toHaveFocus();
  });

  it("F32/F24: an empty cash-flow window still shows its converted line; it never carries «Agregar tasas»", async () => {
    const zero = money(0, "$0");
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) => {
      const dto = cashFlowFor(from, to, { converted: [{ currency: "USD", count: 2 }] });
      for (const m of dto.months) Object.assign(m, { income: zero, expense: zero, saved: zero, freeCashFlow: zero });
      return Promise.resolve(dto);
    });
    renderApp("/");
    const line = await screen.findByText(
      /^2 movimientos en USD convertidos a CLP con la última tasa a su fecha en dic 2025 – nov 2026\.$/,
    );
    // The window is empty (no chart), and with `excluded` empty there is no link to lose.
    expect(screen.queryByRole("group", { name: /Flujo de caja/ })).not.toBeInTheDocument();
    expect(within(line.closest("section")!).queryByRole("link", { name: "Agregar tasas" })).toBeNull();
  });
});
