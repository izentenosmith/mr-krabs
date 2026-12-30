// REQ-29 (calendar.md): the month's day grid with quick-add, through the whole App at
// /calendar against a mocked `api`. Fixtures follow R1's real shapes (zero days are
// {minor: "0", display: "$0"}; amounts arrive formatted).
import { focusManager } from "@tanstack/react-query";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type CalendarDto, type MoneyDto, type ReportCategoryDto } from "@mr-krabs/api-client";

import { setShownMonth } from "@/features/period/usePeriod";
import { currentMonth, monthBounds, today } from "@/lib/period";
import { expectNoAxeViolations } from "@/test/axe";

import { account, renderApp, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  report: { monthCalendar: vi.fn() },
  tx: { create: vi.fn(), list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (minor: number, display: string): MoneyDto => ({ minor: String(minor), currency: "CLP", display });
const zero = money(0, "$0");
const cat = (id: string, kind: "income" | "expense", depth: number, parentId: string | null, extra: Partial<ReportCategoryDto> = {}) =>
  ({ id, parentId, depth, kind, name: id, isArchived: false, isGroup: false, ...extra }) as ReportCategoryDto;

/** A month's calendar; `at` puts amounts on days (1-based). */
function calendarFor(month: string, overrides: Partial<CalendarDto> = {}): CalendarDto {
  const days = Number(monthBounds(month).to.slice(8));
  const daysWith = (at: Record<number, MoneyDto> = {}) =>
    Array.from({ length: days }, (_, i) => at[i + 1] ?? zero);
  return {
    month,
    view: "combined",
    baseCurrency: "CLP",
    daysInMonth: days,
    rows: [
      { category: cat("Sueldo", "income", 0, null), days: daysWith({ 30: money(300_000_000, "$3.000.000") }), total: money(300_000_000, "$3.000.000") },
      { category: cat("Comida", "expense", 0, null, { isGroup: true }), days: daysWith({ 3: money(350_000, "$3.500") }), total: money(350_000, "$3.500") },
      { category: cat("Supermercado", "expense", 1, "Comida"), days: daysWith({ 3: money(350_000, "$3.500") }), total: money(350_000, "$3.500") },
      { category: cat("Viejo", "expense", 0, null, { isArchived: true }), days: daysWith({ 5: money(-100_000, "-$1.000") }), total: money(-100_000, "-$1.000") },
    ],
    dayTotals: {
      expense: daysWith({ 3: money(350_000, "$3.500"), 5: money(-100_000, "-$1.000") }),
      income: daysWith({ 30: money(300_000_000, "$3.000.000") }),
    },
    excluded: [],
    converted: [],
    ...overrides,
  };
}

const tree = (kind: string) =>
  kind === "income"
    ? [{ id: "Sueldo", name: "Sueldo", kind: "income", parentId: null, sortOrder: 0, isArchived: false, children: [] }]
    : [
        {
          id: "Comida",
          name: "Comida",
          kind: "expense",
          parentId: null,
          sortOrder: 0,
          isArchived: false,
          children: [{ id: "Supermercado", name: "Supermercado", kind: "expense", parentId: "Comida", sortOrder: 0, isArchived: false, children: [] }],
        },
      ];

beforeEach(() => {
  setShownMonth("2026-11");
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.category.tree.mockImplementation(({ kind }: { kind: string }) => Promise.resolve(tree(kind)));
  api.report.monthCalendar.mockImplementation(({ month }: { month: string }) => Promise.resolve(calendarFor(month)));
  api.tx.create.mockResolvedValue({});
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
});
afterEach(() => vi.clearAllMocks());

const grid = () => screen.findByRole("treegrid", { name: "Calendario de noviembre 2026" });

describe("Calendario (REQ-29)", () => {
  it("is in the sidebar, a grid page, and reads the shown month in the combined view", async () => {
    renderApp("/calendar");
    expect(await screen.findByRole("link", { name: "Calendario" })).toHaveAttribute("aria-current", "page");
    // Resumen ("/") is a prefix of every path, yet isn't current here.
    expect(screen.getByRole("link", { name: "Resumen" })).not.toHaveAttribute("aria-current");
    expect(screen.getByRole("main")).toHaveAttribute("data-layout", "grid-page");
    await grid();
    expect(api.report.monthCalendar).toHaveBeenCalledWith({ month: "2026-11", view: "combined" });
  });

  it("acceptance: quick-add on day 12's header opens the dialog with 2026-11-12", async () => {
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: "Agregar movimiento el 12 de noviembre" }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Fecha")).toHaveValue("2026-11-12");
  });

  it("a day header shows the cells' plus, hidden until hover or focus (DEC-1011), and the page has no axe violations", async () => {
    renderApp("/calendar");
    await grid();
    const plus = (name: string) => screen.getByRole("button", { name }).querySelector("svg.lucide-plus");
    const header = plus("Agregar movimiento el 12 de noviembre");
    expect(header).toHaveAttribute("aria-hidden", "true");
    expect(header).toHaveClass("opacity-0", "group-hover:opacity-100", "[th:focus-visible_&]:opacity-100");
    await expectNoAxeViolations();
  });

  it("day headers name the date and show the weekday initial; amounts read as received; zero days are blank", async () => {
    renderApp("/calendar");
    await grid();
    const first = screen.getByRole("columnheader", { name: "1 de noviembre" });
    expect(first).toHaveTextContent("1D"); // 1 Nov 2026 is a Sunday
    const superRow = screen.getByRole("row", { name: /^Supermercado/ });
    const cells = within(superRow).getAllByRole("gridcell");
    expect(cells[2]).toHaveTextContent("$3.500"); // day 3
    expect(cells[0]).toHaveTextContent(""); // day 1, zero
    expect(within(cells[0]!).getByRole("button", { name: "Vacío, agregar movimiento el 1 de noviembre, Supermercado" })).toBeInTheDocument();
    expect(within(cells[2]!).getByRole("button", { name: "$3.500, agregar movimiento el 3 de noviembre, Supermercado" })).toBeInTheDocument();
  });

  it("a negative expense is a credit, in the cell and in its accessible name", async () => {
    renderApp("/calendar");
    await grid();
    const viejo = screen.getByRole("row", { name: /^Viejo/ });
    const day5 = within(viejo).getAllByRole("gridcell")[4]!;
    expect(day5).toHaveTextContent("-$1.000crédito");
    expect(within(day5).getByRole("button", { name: "-$1.000 crédito, agregar movimiento el 5 de noviembre, Viejo" })).toBeInTheDocument();
  });

  it("a day cell quick-adds with its date, kind and category; an archived row passes no category", async () => {
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 3 de noviembre, Supermercado/ }));
    let dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Fecha")).toHaveValue("2026-11-03");
    expect(within(dialog).getByRole("radio", { name: "Gasto" })).toBeChecked();
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("Supermercado");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 20 de noviembre, Sueldo/ }));
    dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByRole("radio", { name: "Ingreso" })).toBeChecked();
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("Sueldo");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 9 de noviembre, Viejo/ }));
    dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Fecha")).toHaveValue("2026-11-09");
    expect(within(dialog).getByRole("radio", { name: "Gasto" })).toBeChecked();
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("");
  });

  it("Enter on a focused day cell opens the quick-add", async () => {
    renderApp("/calendar");
    await grid();
    const cell = within(screen.getByRole("row", { name: /^Supermercado/ })).getAllByRole("gridcell")[6]!;
    cell.focus();
    fireEvent.keyDown(cell, { key: "Enter" });
    expect(within(await screen.findByRole("dialog")).getByLabelText("Fecha")).toHaveValue("2026-11-07");
  });

  it("saving creates the transaction, closes the dialog, refetches the month and returns focus to the cell", async () => {
    renderApp("/calendar");
    await grid();
    const cell = within(screen.getByRole("row", { name: /^Supermercado/ })).getAllByRole("gridcell")[6]!;
    cell.focus();
    fireEvent.keyDown(cell, { key: "Enter" });
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "2.000" } });
    const calls = api.report.monthCalendar.mock.calls.length;
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.tx.create).toHaveBeenCalledWith({
      type: "expense",
      accountId: "a1",
      categoryId: "Supermercado",
      amount: { amount: "2.000", currency: "CLP" },
      date: "2026-11-07",
      description: null,
      memo: null,
    });
    await waitFor(() => expect(api.report.monthCalendar.mock.calls.length).toBeGreaterThan(calls));
    await waitFor(() =>
      expect(within(screen.getByRole("row", { name: /^Supermercado/ })).getAllByRole("gridcell")[6]).toHaveFocus(),
    );
  });

  it("day totals and the row Total drill down to Transacciones", async () => {
    renderApp("/calendar");
    await grid();
    const total = screen.getByRole("link", { name: "$3.500, ver movimientos de Supermercado, noviembre 2026" });
    expect(total).toHaveAttribute("href", expect.stringMatching(/categoryId=Supermercado.*month=2026-11|month=2026-11.*categoryId=Supermercado/));
    const credit = screen.getByRole("link", { name: "-$1.000 crédito, ver movimientos del 5 de noviembre" });
    expect(credit).toHaveAttribute("href", expect.stringContaining("day=2026-11-05"));
    const expenseDay = screen.getByRole("row", { name: /^Gastos del día/ });
    expect(within(expenseDay).getAllByRole("gridcell")[0]).not.toHaveAttribute("tabindex"); // zero: blank, not focusable
  });

  it("marks today's header as the current date", async () => {
    setShownMonth(currentMonth());
    renderApp("/calendar");
    const d = Number(today().slice(8));
    const header = await screen.findByRole("columnheader", { current: "date" });
    expect(header).toHaveClass("bg-accent");
    expect(header.getAttribute("aria-label")).toMatch(new RegExp(`^${d} de `));
  });

  it("says when the month has no amounts, and still renders the grid", async () => {
    api.report.monthCalendar.mockImplementation(({ month }: { month: string }) => {
      const empty = calendarFor(month);
      const blank = (r: CalendarDto["rows"][number]) => ({ ...r, days: r.days.map(() => zero), total: zero });
      return Promise.resolve({
        ...empty,
        rows: empty.rows.map(blank),
        dayTotals: { expense: empty.dayTotals.expense.map(() => zero), income: empty.dayTotals.income.map(() => zero) },
      });
    });
    renderApp("/calendar");
    expect(await screen.findByText("No hay montos en noviembre 2026. Elige un día para agregar uno.")).toBeInTheDocument();
    await grid(); // the grid still renders: blank cells are the quick-add targets
  });

  it("shows the excluded-currency notice for the month", async () => {
    api.report.monthCalendar.mockResolvedValue(calendarFor("2026-11", { excluded: [{ currency: "USD", count: 1 }] }));
    renderApp("/calendar");
    expect(
      await screen.findByText("1 movimiento en USD sin convertir en noviembre 2026 · No se incluyen en los totales."),
    ).toBeInTheDocument();
  });

  it("NOT_IMPLEMENTED shows Aún no disponible and disables the stepper", async () => {
    api.report.monthCalendar.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    renderApp("/calendar");
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Mes anterior" })).toBeDisabled();
    expect(screen.queryByRole("treegrid")).toBeNull();
  });

  it("a load error shows its copy and Reintentar retries", async () => {
    api.report.monthCalendar.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/calendar");
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    await grid();
  });

  it("loading shows Cargando… with aria-busy; the stepper moves the shown month", async () => {
    let answer!: (c: CalendarDto) => void;
    api.report.monthCalendar.mockImplementationOnce(() => new Promise<CalendarDto>((r) => (answer = r)));
    renderApp("/calendar");
    await waitFor(() =>
      expect(screen.getAllByText("Cargando…").some((el) => el.getAttribute("aria-busy") === "true")).toBe(true),
    );
    act(() => answer(calendarFor("2026-11")));
    await grid();
    act(() => fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" })));
    await screen.findByRole("treegrid", { name: "Calendario de diciembre 2026" });
    expect(api.report.monthCalendar).toHaveBeenLastCalledWith({ month: "2026-12", view: "combined" });
  });

  it("C4: a failed refetch after a save keeps the grid on screen", async () => {
    renderApp("/calendar");
    await grid();
    api.report.monthCalendar.mockRejectedValue(new ApiError("INTERNAL", "x"));
    const cell = within(screen.getByRole("row", { name: /^Supermercado/ })).getAllByRole("gridcell")[6]!;
    cell.focus();
    fireEvent.keyDown(cell, { key: "Enter" });
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "2.000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(api.report.monthCalendar.mock.calls.length).toBeGreaterThan(1));
    await new Promise((r) => setTimeout(r, 100));
    expect(screen.queryByRole("treegrid")).not.toBeNull();
  });

  it("F1: a group row's quick-add selects that group (any category takes transactions) and sends it", async () => {
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Comida/ }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("Comida");
    expect(within(dialog).getByRole("option", { name: "Comida" })).toHaveProperty("selected", true);
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "1.000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledWith(expect.objectContaining({ categoryId: "Comida" })));
  });

  it("F2: a failed category tree shows its copy with a retry above the grid", async () => {
    api.category.tree.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/calendar");
    await grid();
    expect(await screen.findByRole("alert")).toHaveTextContent("Algo salió mal. Intenta de nuevo.");
    const calls = api.category.tree.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(calls));
    await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  });
});

// Pages tyr iteration 2: ids differ from names here, so a name sent as an id fails (F52).
describe("Calendario — quick-add against the live trees (tyr iteration 2)", () => {
  const groupId = "g-comida";
  const regroup = <T extends { id: string; parentId: string | null }>(c: T): T =>
    c.id === "Comida" ? { ...c, id: groupId } : c.parentId === "Comida" ? { ...c, parentId: groupId } : c;
  const groupCalendar = (month: string) => {
    const c = calendarFor(month);
    return { ...c, rows: c.rows.map((r) => ({ ...r, category: regroup(r.category) })) };
  };
  const groupTree = (kind: string) =>
    tree(kind).map((g) => ({ ...regroup(g), children: g.children.map(regroup) }));
  const main = () => within(screen.getByRole("main"));
  const saveQuickAdd = async () => {
    const cell = within(screen.getByRole("row", { name: /^Supermercado/ })).getAllByRole("gridcell")[6]!;
    cell.focus();
    fireEvent.keyDown(cell, { key: "Enter" });
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "2.000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  };

  it("F52/F55: a group's quick-add sends the group's id, and Transferencia and back keeps it", async () => {
    api.report.monthCalendar.mockImplementation(({ month }: { month: string }) => Promise.resolve(groupCalendar(month)));
    api.category.tree.mockImplementation(({ kind }: { kind: string }) => Promise.resolve(groupTree(kind)));
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Comida/ }));
    const dialog = await screen.findByRole("dialog");
    const picker = within(dialog).getByLabelText("Categoría");
    expect(picker).toHaveValue(groupId);
    expect(within(dialog).getByRole("option", { name: "Comida" })).toHaveProperty("selected", true);
    fireEvent.click(within(dialog).getByRole("radio", { name: "Transferencia" }));
    fireEvent.click(within(dialog).getByRole("radio", { name: "Gasto" }));
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue(groupId);
    fireEvent.change(within(dialog).getByLabelText("Cuenta"), { target: { value: "a1" } });
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "1.000" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledWith(expect.objectContaining({ categoryId: groupId })));
  });

  it("F51: a category archived since the month loaded is not preselected (DEC-30)", async () => {
    api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
      Promise.resolve(
        tree(kind).map((g) => ({ ...g, children: g.children.map((c) => ({ ...c, isArchived: true })) })),
      ),
    );
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 9 de noviembre, Supermercado/ }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("");
  });

  it("F56: with the kind's tree failed, a quick-add preselects nothing it cannot name", async () => {
    api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
      kind === "expense" ? Promise.reject(new ApiError("INTERNAL", "x")) : Promise.resolve(tree(kind)),
    );
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Comida/ }));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("");
  });

  it("F32 (DEC-64): a failed tree fetched again on window focus keeps the open quick-add and what was typed", async () => {
    let expenseCalls = 0;
    api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
      kind !== "expense"
        ? Promise.resolve(tree(kind))
        : ++expenseCalls === 1
          ? Promise.reject(new ApiError("INTERNAL", "x"))
          : new Promise(() => {}),
    );
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Comida/ }));
    const dialog = await screen.findByRole("dialog");
    fireEvent.change(within(dialog).getByLabelText("Monto"), { target: { value: "2.000" } });
    act(() => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });
    try {
      await waitFor(() => expect(expenseCalls).toBe(2));
      await act(async () => {});
      expect(screen.getByRole("dialog")).toBe(dialog);
      expect(within(dialog).getByLabelText("Monto")).toHaveValue("2.000");
    } finally {
      act(() => focusManager.setFocused(undefined));
    }
  });

  it("F32 (DEC-64): only the dialog already shown stays; a later quick-add during a refetch waits", async () => {
    let expenseCalls = 0;
    let answer!: (v: unknown) => void;
    api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
      kind !== "expense"
        ? Promise.resolve(tree(kind))
        : ++expenseCalls === 1
          ? Promise.reject(new ApiError("INTERNAL", "x"))
          : new Promise((r) => (answer = r)),
    );
    renderApp("/calendar");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Supermercado/ }));
    fireEvent.keyDown(await screen.findByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(expenseCalls).toBe(2));
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Supermercado/ }));
    await act(async () => {});
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => answer(tree("expense")));
    expect(within(await screen.findByRole("dialog")).getByLabelText("Categoría")).toHaveValue("Supermercado");
  });

  it("F32 (DEC-64): a quick-add asked for while a failed tree is fetched again waits for it and keeps its preset", async () => {
    let expenseCalls = 0;
    let answer!: (v: unknown) => void;
    api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
      kind !== "expense"
        ? Promise.resolve(tree(kind))
        : ++expenseCalls === 1
          ? Promise.reject(new ApiError("INTERNAL", "x"))
          : new Promise((r) => (answer = r)),
    );
    renderApp("/calendar");
    await grid();
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(expenseCalls).toBe(2));
    fireEvent.click(screen.getByRole("button", { name: /agregar movimiento el 4 de noviembre, Supermercado/ }));
    await act(async () => {});
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => answer(tree("expense")));
    const dialog = await screen.findByRole("dialog");
    expect(within(dialog).getByLabelText("Categoría")).toHaveValue("Supermercado");
  });

  it("F60: a failed accounts list shows the alert with a retry too", async () => {
    api.account.list.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderApp("/calendar");
    await grid();
    expect(await main().findByRole("alert")).toHaveTextContent("Algo salió mal. Intenta de nuevo.");
    fireEvent.click(main().getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(main().queryByRole("alert")).toBeNull());
  });

  it("F53: a failed accounts refetch, with the accounts still on hand, shows no alert", async () => {
    renderApp("/calendar");
    await grid();
    const calls = api.account.list.mock.calls.length;
    api.account.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    await saveQuickAdd(); // a write invalidates the accounts' balances
    await waitFor(() => expect(api.account.list.mock.calls.length).toBeGreaterThan(calls));
    await new Promise((r) => setTimeout(r, 50));
    expect(main().queryByRole("alert")).toBeNull();
  });

  it("F49: a failed refetch keeps the month and says so, and Reintentar refetches it", async () => {
    renderApp("/calendar");
    await grid();
    api.report.monthCalendar.mockRejectedValue(new ApiError("INTERNAL", "x"));
    await saveQuickAdd();
    expect(await main().findByRole("alert")).toHaveTextContent("Algo salió mal. Intenta de nuevo.");
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
    api.report.monthCalendar.mockImplementation(({ month }: { month: string }) => Promise.resolve(calendarFor(month)));
    fireEvent.click(main().getByRole("button", { name: "Reintentar" }));
    await waitFor(() => expect(main().queryByRole("alert")).toBeNull());
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
  });

  it("F58: NOT_IMPLEMENTED on a refetch keeps the month and the stepper usable", async () => {
    renderApp("/calendar");
    await grid();
    api.report.monthCalendar.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    await saveQuickAdd();
    await waitFor(() => expect(api.report.monthCalendar.mock.calls.length).toBeGreaterThan(1));
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Mes anterior" })).toBeEnabled();
  });
});

describe("M3 F9 — ⌘1–3 from the page's content", () => {
  it("⌘1 with focus on a day cell moves focus to the page title (the content swaps, MASTER §5.1)", async () => {
    renderApp("/calendar");
    await grid();
    const cell = within(screen.getByRole("row", { name: /^Supermercado/ })).getAllByRole("gridcell")[6]!;
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "1", metaKey: true });
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Calendario" })).toHaveFocus());
  });
});
