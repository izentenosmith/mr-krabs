// REQ-30 (dashboard.md): Resumen — stat tiles, the 12-month cash flow (chart and table) and
// spending by group, through the whole App against a mocked `api`. Fixtures follow R1's real
// shapes: display amounts positive in their own direction, plot values signed, rates as
// PercentDto, shares null when the total is 0.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import {
  ApiError,
  type BreakdownDto,
  type CashFlowDto,
  type CashFlowMonthDto,
  type MoneyDto,
  type ReportCategoryDto,
} from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { setCashFlowView } from "@/features/dashboard/CashFlowChart";
import { chooseLens } from "@/features/lens/lens";
import { setShownMonth } from "@/features/period/usePeriod";
import { addMonths } from "@/lib/period";
import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";
import { inEnglish } from "@/test/inEnglish";
import { percent } from "@/test/percent";

import { renderApp, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  report: { cashFlow: vi.fn(), spending: vi.fn(), upcoming: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (minor: number, display: string): MoneyDto => ({ minor: String(minor), currency: "CLP", display });
const zero = money(0, "$0");

function monthOf(month: string, i: number): CashFlowMonthDto {
  // Each month differs, so a table row can be told apart: income $1.00i.000 etc.
  const income = 100_000_000 + i * 100_000;
  const expense = 30_000_000 + i * 100_000;
  const saved = 10_000_000;
  const free = income - expense - saved; // test fixture arithmetic, standing in for Rust
  const fmt = (n: number) => `$${(n / 100).toLocaleString("es-CL")}`;
  return {
    month,
    income: money(income, fmt(income)),
    expense: money(expense, fmt(expense)),
    saved: money(saved, fmt(saved)),
    freeCashFlow: money(free, fmt(free)),
    plot: {
      income: money(income, fmt(income)),
      expense: money(-expense, `-${fmt(expense)}`),
      saved: money(-saved, `-${fmt(saved)}`),
      freeCashFlow: money(free, fmt(free)),
    },
    savingsRate: percent(1000 + (i % 10) * 10, `10,${i % 10} %`),
  };
}

function cashFlowFor(from: string, to: string, overrides: Partial<CashFlowDto> = {}): CashFlowDto {
  const months: CashFlowMonthDto[] = [];
  for (let m = from, i = 0; i < 12; m = addMonths(m, 1), i++) {
    months.push(monthOf(m, i));
    if (m === to) break;
  }
  return { view: "combined", baseCurrency: "CLP", months, excluded: [], converted: [], ...overrides };
}

const cat = (id: string, depth: number, parentId: string | null): ReportCategoryDto => ({
  id,
  parentId,
  depth,
  kind: "expense",
  name: id,
  isArchived: false,
  isGroup: depth === 0,
});

function spendingFor(): BreakdownDto {
  return {
    view: "combined",
    baseCurrency: "CLP",
    total: money(80_000, "$800"),
    excluded: [],
    converted: [],
    rows: [
      { category: cat("Comida", 0, null), amount: money(60_000, "$600"), plot: money(-60_000, "-$600"), share: percent(7500, "75,0 %") },
      { category: cat("Supermercado", 1, "Comida"), amount: money(60_000, "$600"), plot: money(-60_000, "-$600"), share: percent(7500, "75,0 %") },
      { category: cat("Hogar", 0, null), amount: money(20_000, "$200"), plot: money(-20_000, "-$200"), share: percent(2500, "25,0 %") },
      { category: cat("Delivery", 0, null), amount: money(-2_000, "-$20"), plot: money(2_000, "$20"), share: percent(0, "0,0 %") },
    ],
  };
}

beforeEach(() => {
  setShownMonth("2026-11");
  setCashFlowView("chart"); // per-window state: never carried from one test to the next
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) =>
    Promise.resolve(cashFlowFor(from, to)),
  );
  api.report.spending.mockResolvedValue(spendingFor());
  // M4's Próximos (its own tests: recurring.acceptance) answers empty here, so the M2 cards'
  // state counts are theirs alone; the banner's read is a stub, as on dev until R1 lands.
  api.report.upcoming.mockResolvedValue({ items: [], excluded: [], converted: [] });
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
});
afterEach(() => vi.clearAllMocks());

const plot = () => screen.findByRole("group", { name: /^Flujo de caja de diciembre 2025 a noviembre 2026/ });

describe("Resumen (REQ-30)", () => {
  it("is the home (`/`), not a grid page; the first sidebar item, current only on itself", async () => {
    renderApp("/");
    await plot();
    expect(screen.getByRole("main")).toHaveAttribute("data-layout", "page");
    const nav = screen.getByRole("navigation", { name: "Principal" });
    expect(within(nav).getByRole("link", { name: "Resumen" })).toHaveAttribute("aria-current", "page");
    expect(within(nav).getByRole("link", { name: "Calendario" })).not.toHaveAttribute("aria-current");
  });

  it("is the first sidebar item and reads the 12-month window and the shown month's spending", async () => {
    renderApp("/");
    const nav = await screen.findByRole("navigation", { name: "Principal" });
    const links = within(nav).getAllByRole("link");
    expect(links[0]).toHaveAccessibleName("Resumen");
    expect(links[0]).toHaveAttribute("aria-current", "page");
    await plot();
    expect(api.report.cashFlow).toHaveBeenCalledWith({ from: "2025-12", to: "2026-11", view: "combined" });
    expect(api.report.spending).toHaveBeenCalledWith({ from: "2026-11", to: "2026-11", view: "combined" });
  });

  it("tiles show the shown month as received, with the savings rate line", async () => {
    renderApp("/");
    await plot();
    const nov = monthOf("2026-11", 11);
    expect(screen.getByText(nov.income.display)).toBeInTheDocument();
    expect(screen.getByText("10,1 % de los ingresos")).toBeInTheDocument();
    expect(screen.queryByText("déficit")).toBeNull();
  });

  it("a negative free cash flow is a déficit; a negative expense a credit; no income shows —", async () => {
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) => {
      const cf = cashFlowFor(from, to);
      const last = cf.months.length - 1;
      cf.months[last] = {
        ...cf.months[last]!,
        income: zero,
        expense: money(-5_000, "-$50"),
        freeCashFlow: money(-90_000, "-$900"),
        savingsRate: null,
      };
      return Promise.resolve(cf);
    });
    renderApp("/");
    await plot();
    const deficit = screen.getByText("déficit");
    expect(deficit.closest("p")).toHaveClass("text-destructive");
    expect(deficit.closest("p")).toHaveTextContent("-$900");
    expect(screen.getAllByText("crédito").length).toBeGreaterThan(0);
    expect(screen.getByText("—")).toBeInTheDocument();
  });

  it("acceptance: the table view lists the same series as the chart", async () => {
    renderApp("/");
    const group = await plot();
    const nov = monthOf("2026-11", 11);
    // The chart's summary names the shown month's four values...
    expect(group).toHaveAccessibleName(expect.stringContaining(`ingresos ${nov.income.display}`));
    fireEvent.click(screen.getByRole("radio", { name: "Tabla" }));
    const table = screen.getByRole("table", { name: "Flujo de caja, diciembre 2025 a noviembre 2026" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(12);
    // ...and the table lists every month's series, oldest first, as received.
    cashFlowFor("2025-12", "2026-11").months.forEach((m, i) => {
      const cells = within(rows[i]!).getAllByRole("cell").map((c) => c.textContent);
      expect(cells).toEqual([m.income.display, m.expense.display, m.saved.display, m.freeCashFlow.display, m.savingsRate!.display["es-CL"]]);
    });
    expect(within(rows[0]!).getByRole("rowheader")).toHaveTextContent("Diciembre 2025");
    // The choice is kept per window: back to the chart.
    fireEvent.click(screen.getByRole("radio", { name: "Gráfico" }));
    await plot();
  });

  it("the chart has a legend and a keyboard tooltip that walks the months and announces them", async () => {
    renderApp("/");
    const group = await plot();
    expect(group).toHaveAttribute("aria-roledescription", "gráfico");
    expect(group).toHaveAttribute("tabindex", "0");
    for (const name of ["Ingresos", "Gastos", "Ahorro e inversión", "Flujo libre"]) {
      expect(screen.getAllByText(name).length).toBeGreaterThan(0);
    }
    act(() => group.focus());
    expect(within(screen.getByRole("tooltip")).getByText("Noviembre 2026")).toBeInTheDocument();
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    expect(within(screen.getByRole("tooltip")).getByText("Octubre 2026")).toBeInTheDocument();
    const heard = screen.getByText(/^octubre 2026: ingresos/);
    expect(heard).toHaveAttribute("aria-live", "polite");
    await act(() => i18n.changeLanguage("en")); // F8: it follows the language
    expect(heard).toHaveTextContent(/^October 2026: income/);
    await act(() => i18n.changeLanguage("es-CL"));
    fireEvent.keyDown(group, { key: "Home" });
    expect(within(screen.getByRole("tooltip")).getByText("Diciembre 2025")).toBeInTheDocument();
    fireEvent.keyDown(group, { key: "Escape" });
    expect(screen.queryByRole("tooltip")).toBeNull();
  });

  it("X-106 (MASTER §8): the tooltip keeps its natural width and is placed so it never leaves the plot", async () => {
    renderApp("/");
    const group = await plot();
    act(() => group.focus());
    const tip = () => screen.getByRole("tooltip");
    expect(tip()).toHaveClass("w-max", "max-w-full");
    expect(tip()).not.toHaveClass("-translate-x-1/2");
    // A bar chart's band centre, (index + 0.5) ÷ 12, shifted by the same fraction of its width.
    const at = (i: number) => `${((i + 0.5) / 12) * 100}%`;
    expect(tip()).toHaveStyle({ left: at(11), transform: `translateX(-${at(11)})` }); // the last month
    fireEvent.keyDown(group, { key: "Home" });
    expect(tip()).toHaveStyle({ left: at(0), transform: `translateX(-${at(0)})` });
  });

  it("Enter makes the focused month the shown month, keeping the plot focused", async () => {
    renderApp("/");
    const group = await plot();
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "Enter" });
    await waitFor(() =>
      expect(api.report.cashFlow).toHaveBeenLastCalledWith({ from: "2025-11", to: "2026-10", view: "combined" }),
    );
    expect(screen.getByRole("button", { name: /^Octubre 2026, ir al período actual/ })).toHaveTextContent("Octubre 2026");
    const next = await screen.findByRole("group", { name: /^Flujo de caja de noviembre 2025 a octubre 2026/ });
    expect(next).toHaveFocus();
  });

  it("T1: the titles of Flujo de caja and Gastos are read with a separation before their period", async () => {
    renderApp("/");
    expect(await screen.findByRole("heading", { level: 2, name: "Flujo de caja · dic 2025 – nov 2026" })).toBeInTheDocument();
    const spending = screen.getByRole("heading", { level: 2, name: "Gastos por grupo · noviembre 2026" });
    // The dot is seen too, muted with the period (Design/DEC-1065).
    expect(within(spending).getByText("· noviembre 2026")).toHaveClass("text-muted-foreground");
  });

  it("Gastos por grupo lists the top-level groups in order with bars from the share, credits without one", async () => {
    renderApp("/");
    const table = await screen.findByRole("table", { name: "Gastos por grupo, noviembre 2026" });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows.map((r) => within(r).getByRole("rowheader").textContent)).toEqual(["Comida", "Hogar", "Delivery"]);
    const link = within(rows[0]!).getByRole("link", { name: "Comida, ver gastos de noviembre 2026" });
    expect(link).toHaveAttribute("href", expect.stringContaining("categoryId=Comida"));
    expect(link).not.toHaveAttribute("tabindex", "-1");
    const bar = within(rows[0]!).getByTestId("share-bar");
    expect(bar.style.getPropertyValue("--share-bp")).toBe("7500");
    expect(within(rows[0]!).getByText("75,0 %")).toBeInTheDocument();
    expect(within(rows[2]!).queryByTestId("share-bar")).toBeNull(); // a credit draws no bar
    // Its row's link opens the explanation, so the word takes no tab stop (DS-16).
    expect(within(rows[2]!).getByText("crédito")).not.toHaveAttribute("tabindex");
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => within(rows[2]!).getByRole("link").focus());
    expect(await screen.findByRole("tooltip")).toHaveTextContent("Las devoluciones superaron los gastos");
  });

  it("X-907: percentages follow the active language at once, without asking Rust again", async () => {
    renderApp("/");
    await plot();
    const table = await screen.findByRole("table", { name: "Gastos por grupo, noviembre 2026" });
    fireEvent.click(screen.getByRole("radio", { name: "Tabla" }));
    const asked = [api.report.cashFlow.mock.calls.length, api.report.spending.mock.calls.length];
    await inEnglish(() => {
      expect(screen.getByText("10.1% of income")).toBeInTheDocument();
      expect(within(table).getAllByText("75.0%")).not.toHaveLength(0);
      expect(screen.getAllByRole("cell", { name: "10.1%" })).not.toHaveLength(0); // the table view
      expect(document.body).not.toHaveTextContent(/\d,\d+\s%/);
    });
    expect(screen.getByText("10,1 % de los ingresos")).toBeInTheDocument();
    expect(within(table).getAllByText("75,0 %")).not.toHaveLength(0);
    expect([api.report.cashFlow.mock.calls.length, api.report.spending.mock.calls.length]).toEqual(asked);
  });

  it("X-907: the chart's tooltip and spoken summary give the rate in the active language", async () => {
    renderApp("/");
    const group = await plot();
    act(() => group.focus());
    expect(within(screen.getByRole("tooltip")).getByText("10,1 %")).toBeInTheDocument();
    await inEnglish(() => {
      expect(within(screen.getByRole("tooltip")).getByText("10.1%")).toBeInTheDocument();
      fireEvent.keyDown(group, { key: "ArrowLeft" });
      expect(screen.getByText(/^October 2026: income/)).toHaveTextContent("10.0%");
    });
  });

  it("a null share shows — and draws no bar", async () => {
    const s = spendingFor();
    s.rows = [{ ...s.rows[2]!, share: null }];
    api.report.spending.mockResolvedValue(s);
    renderApp("/");
    const table = await screen.findByRole("table", { name: "Gastos por grupo, noviembre 2026" });
    expect(within(table).getByText("—")).toBeInTheDocument();
    expect(within(table).queryByTestId("share-bar")).toBeNull();
  });

  it("each card has its own states: one not available doesn't hide the other", async () => {
    api.report.spending.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/");
    await plot();
    expect(screen.getByText("Aún no disponible")).toBeInTheDocument();
  });

  it("the tiles follow the cash-flow card: not available shows the Hourglass block", async () => {
    api.report.cashFlow.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/");
    await screen.findByRole("table", { name: "Gastos por grupo, noviembre 2026" });
    expect(screen.getAllByText("Aún no disponible").length).toBe(2); // tiles + cash-flow card
  });

  it("a load error shows its copy and Reintentar", async () => {
    api.report.cashFlow.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/");
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    await plot();
  });

  it("no amounts shows the Inbox block with Ir a Transacciones; excluded currencies name each card's period", async () => {
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) => {
      const cf = cashFlowFor(from, to);
      return Promise.resolve({
        ...cf,
        months: cf.months.map((m) => ({ ...m, income: zero, expense: zero, saved: zero, freeCashFlow: zero })),
      });
    });
    api.report.spending.mockResolvedValue({ ...spendingFor(), excluded: [{ currency: "USD", count: 2 }] });
    renderApp("/");
    expect(await screen.findByText("No hay montos en este período.")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Ir a Transacciones" })).toHaveAttribute("href", expect.stringContaining("/transactions"));
    expect(
      screen.getByText("2 movimientos en USD sin convertir en noviembre 2026 · No se incluyen en los totales."),
    ).toBeInTheDocument();
  });

  it("F17: the plot is the chart's only tab stop (Recharts adds none)", async () => {
    renderApp("/");
    const group = await plot();
    expect(group.querySelectorAll('[tabindex]:not([tabindex="-1"])')).toHaveLength(0);
    expect(group.querySelector('[role="application"]')).toBeNull();
  });

  it("F19: the cash-flow card reads title row, excluded notice, legend, plot", async () => {
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(cashFlowFor(from, to, { excluded: [{ currency: "USD", count: 1 }] })),
    );
    renderApp("/");
    const group = await plot();
    const heading = screen.getByRole("heading", { name: /^Flujo de caja/ });
    const notice = screen.getByText(/1 movimiento en USD sin convertir en dic 2025 – nov 2026/);
    const legend = group.previousElementSibling!;
    const follows = (a: Node, b: Node) => (a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING) !== 0;
    expect(follows(heading, notice)).toBe(true);
    expect(follows(notice, legend)).toBe(true);
    expect(follows(legend, group)).toBe(true);
  });

  it("F20: Enter into a window with no amounts moves focus to the stepper", async () => {
    renderApp("/");
    const group = await plot();
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) => {
      const cf = cashFlowFor(from, to);
      return Promise.resolve({
        ...cf,
        months: cf.months.map((m) => ({ ...m, income: zero, expense: zero, saved: zero, freeCashFlow: zero })),
      });
    });
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "Enter" });
    expect(await screen.findByText("No hay montos en este período.")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: /período actual/ })).toHaveFocus());
  });

  it("F4: a failed background refetch keeps the chart and tiles on screen", async () => {
    renderApp("/");
    await plot();
    api.report.cashFlow.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.report.spending.mockRejectedValue(new ApiError("INTERNAL", "x"));
    // Away and back: the cached November window refetches in the background, and that fails.
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    await screen.findAllByRole("button", { name: "Reintentar" });
    const calls = api.report.cashFlow.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    await waitFor(() => expect(api.report.cashFlow.mock.calls.length).toBeGreaterThan(calls));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByRole("group", { name: /^Flujo de caja de diciembre 2025 a noviembre 2026/ })).toBeInTheDocument();
    expect(screen.getByText(monthOf("2026-11", 11).income.display)).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Gastos por grupo, noviembre 2026" })).toBeInTheDocument();
  });

  it("F35: the legend names the series itself (not the tile captions), the Gastos tile shows its own credit", async () => {
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) => {
      const cf = cashFlowFor(from, to);
      const last = cf.months.length - 1;
      cf.months[last] = { ...cf.months[last]!, expense: money(-5_000, "-$50") };
      return Promise.resolve(cf);
    });
    api.report.spending.mockResolvedValue({ ...spendingFor(), rows: spendingFor().rows.slice(0, 2) });
    renderApp("/");
    const group = await plot();
    const legend = within(group.previousElementSibling as HTMLElement);
    for (const name of ["Ingresos", "Gastos", "Ahorro e inversión", "Flujo libre"]) {
      expect(legend.getByText(name)).toBeInTheDocument();
    }
    const gastosTile = screen.getAllByText("Gastos").find((el) => el.tagName === "P")!.parentElement!;
    expect(within(gastosTile).getByText("crédito")).toBeInTheDocument();
    // DS-16: nothing in the tile takes focus, so the word itself is the tab stop of its explanation.
    const word = within(gastosTile).getByText("crédito");
    expect(word).toHaveAttribute("tabindex", "0");
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => word.focus());
    expect(await screen.findByRole("tooltip", { name: "Las devoluciones superaron los gastos" })).toBeInTheDocument();
    act(() => word.blur());
    // The same in the table view, whose rows have no control either.
    fireEvent.click(screen.getByRole("radio", { name: "Tabla" }));
    const table = await screen.findByRole("table", { name: /^Flujo de caja, / });
    expect(within(table).getByText("crédito")).toHaveAttribute("tabindex", "0");
    expect(document.querySelector("main [title]")).toBeNull();
  });

  it("F35: End and ⌘→ jump to the last month, ⌘← to the first", async () => {
    renderApp("/");
    const group = await plot();
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "ArrowLeft", metaKey: true });
    expect(within(screen.getByRole("tooltip")).getByText("Diciembre 2025")).toBeInTheDocument();
    fireEvent.keyDown(group, { key: "End" });
    expect(within(screen.getByRole("tooltip")).getByText("Noviembre 2026")).toBeInTheDocument();
    fireEvent.keyDown(group, { key: "Home" });
    fireEvent.keyDown(group, { key: "ArrowRight", metaKey: true });
    expect(within(screen.getByRole("tooltip")).getByText("Noviembre 2026")).toBeInTheDocument();
  });

  it("F35: the Gráfico | Tabla choice is kept per window across pages", async () => {
    renderApp("/");
    await plot();
    fireEvent.click(screen.getByRole("radio", { name: "Tabla" }));
    fireEvent.click(screen.getByRole("link", { name: "Calendario" }));
    fireEvent.click(await screen.findByRole("link", { name: "Resumen" }));
    expect(await screen.findByRole("table", { name: /^Flujo de caja, / })).toBeInTheDocument();
  });

  it("F35: spending with no amounts shows the Inbox block", async () => {
    api.report.spending.mockResolvedValue({
      ...spendingFor(),
      total: zero,
      rows: spendingFor().rows.map((r) => ({ ...r, amount: zero, plot: zero, share: null })),
    });
    renderApp("/");
    await plot();
    expect(await screen.findByText("No hay montos en este período.")).toBeInTheDocument();
  });
});

describe("Resumen — refetch failures over data (tyr iteration 2)", () => {
  it("F49: a failed background refetch keeps each card and says so, with Reintentar", async () => {
    renderApp("/");
    await plot();
    api.report.cashFlow.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.report.spending.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    await screen.findAllByRole("button", { name: "Reintentar" });
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    await plot();
    await waitFor(() => expect(screen.getAllByRole("button", { name: "Reintentar" })).toHaveLength(2));
    // With both alerts up, every card still shows its data (F68).
    expect(screen.getByRole("group", { name: /^Flujo de caja de diciembre 2025 a noviembre 2026/ })).toBeInTheDocument();
    expect(screen.getByText(monthOf("2026-11", 11).income.display)).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Gastos por grupo, noviembre 2026" })).toBeInTheDocument();
    api.report.cashFlow.mockImplementation(({ from, to }: { from: string; to: string }) =>
      Promise.resolve(cashFlowFor(from, to)),
    );
    api.report.spending.mockResolvedValue(spendingFor());
    screen.getAllByRole("button", { name: "Reintentar" }).forEach((b) => fireEvent.click(b));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Reintentar" })).toBeNull());
    expect(await plot()).toBeInTheDocument();
  });

  it.each(["NOT_IMPLEMENTED", "INTERNAL"] as const)(
    "F59: Enter into a cached window whose refetch fails (%s) keeps focus on the plot",
    async (code) => {
      renderApp("/");
      const first = await plot();
      act(() => first.focus());
      fireEvent.keyDown(first, { key: "ArrowLeft" });
      fireEvent.keyDown(first, { key: "Enter" });
      const october = /^Flujo de caja de noviembre 2025 a octubre 2026/;
      await waitFor(() => expect(screen.getByRole("group", { name: october })).toHaveFocus());
      // Back to November with the stepper; October's window stays cached.
      fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
      const again = await plot();
      api.report.cashFlow.mockRejectedValue(new ApiError(code, "x"));
      act(() => again.focus());
      fireEvent.keyDown(again, { key: "End" });
      fireEvent.keyDown(again, { key: "ArrowLeft" });
      fireEvent.keyDown(again, { key: "Enter" });
      const calls = api.report.cashFlow.mock.calls.length;
      await waitFor(() => expect(api.report.cashFlow.mock.calls.length).toBeGreaterThanOrEqual(calls));
      await new Promise((r) => setTimeout(r, 80));
      expect(screen.getByRole("group", { name: october })).toHaveFocus();
    },
  );
});

describe("M3 F7 — a lens switch after a chart change", () => {
  // The lens is kept per window: put it back on Todo for the tests after this one.
  afterEach(() => act(() => chooseLens("combined")));

  it("shows Cargando…, never the previous lens's chart", async () => {
    renderApp("/");
    const group = await plot();
    api.report.cashFlow.mockImplementation(() => new Promise(() => {}));
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    fireEvent.keyDown(group, { key: "Enter" });
    // Within one lens a chart change keeps the chart on screen while the next window loads.
    expect(screen.getByRole("group", { name: /^Flujo de caja/ })).toBeInTheDocument();
    fireEvent.click(within(screen.getByRole("radiogroup", { name: "Vista" })).getByRole("radio", { name: /Mío/ }));
    await waitFor(() => expect(api.report.cashFlow).toHaveBeenLastCalledWith(expect.objectContaining({ view: "personal" })));
    expect(screen.queryByRole("group", { name: /^Flujo de caja/ })).not.toBeInTheDocument();
    expect(within(screen.getByRole("main")).getAllByText("Cargando…").length).toBeGreaterThan(0);
  });
});

describe("M3 F9 — ⌘1–3 from the page's content", () => {
  it("⌘1 with focus on the chart moves focus to the page title (the content swaps, MASTER §5.1)", async () => {
    renderApp("/");
    const group = await plot();
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "1", metaKey: true });
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toHaveFocus());
  });
});

describe("X-214: a cut group name in Gastos por grupo shows a tooltip (DEC-247, DEC-273)", () => {
  const cut = stubCut();
  const long = "Mantención y reparaciones del hogar y jardín";
  const settle = () => act(() => new Promise((r) => setTimeout(r, 20)));
  const withLong = (): BreakdownDto => {
    const s = spendingFor();
    return { ...s, rows: s.rows.map((r) => (r.category.id === "Hogar" ? { ...r, category: { ...r.category, name: long } } : r)) };
  };

  it("AC1: on row hover and when its link takes keyboard focus; the row header carries no title", async () => {
    api.report.spending.mockResolvedValue(withLong());
    cut.add(long);
    renderApp("/");
    const link = await screen.findByRole("link", { name: `${long}, ver gastos de noviembre 2026` });
    const row = link.closest("tr")!;
    expect(row.querySelector("[title]")).toBeNull();
    // The name cuts itself: a cell that clips too would cut the link's focus ring (MASTER §5, X-1049).
    expect(link.closest("th")).not.toHaveClass("overflow-hidden");
    fireEvent.mouseOver(leafWith(long, row));
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
    fireEvent.mouseLeave(row);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => link.focus());
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
  });

  it("AC1 edge: a group name that fits shows none", async () => {
    renderApp("/");
    const link = await screen.findByRole("link", { name: "Hogar, ver gastos de noviembre 2026" });
    fireEvent.mouseOver(link);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

describe("A1 — axe on Resumen (REQ-908)", () => {
  it("the chart with a month's tooltip open", async () => {
    renderApp("/");
    const group = await plot();
    act(() => group.focus());
    fireEvent.keyDown(group, { key: "ArrowLeft" });
    screen.getByRole("tooltip");
    await expectNoAxeViolations();
  });

  it("the table view", async () => {
    renderApp("/");
    await plot();
    fireEvent.click(screen.getByRole("radio", { name: "Tabla" }));
    await screen.findByRole("table", { name: /^Flujo de caja/ });
    await expectNoAxeViolations();
  });

  it("the cash flow error, with spending not available", async () => {
    api.report.cashFlow.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.report.spending.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/");
    await screen.findByRole("button", { name: "Reintentar" });
    await screen.findByText("Aún no disponible");
    await expectNoAxeViolations();
  });
});
