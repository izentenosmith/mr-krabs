// Acceptance tests for U2 (ui-budget-matrix), one per criterion of `.workflow/brief.md`
// (AC1–AC21) plus one journey. They act only through the whole App (router + query client)
// and what a user sees (roles, names, text); `@mr-krabs/api-client` is mocked at its `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import {
  ApiError,
  type BudgetMatrixDto,
  type BudgetMatrixRowDto,
  type MoneyDto,
  type PlanActualDto,
  type ReportCategoryDto,
} from "@mr-krabs/api-client";

import { renderApp, withHousehold } from "@/acceptance/harness";
import i18n from "@/i18n";
import { resetSharedMonth } from "@/features/period/sharedMonth";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  household: { create: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  category: { tree: vi.fn() },
  budget: { set: vi.fn(), copyMonth: vi.fn(), matrix: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const NOV = 10; // index of November in `months`

/** `minor` is only read for its sign; `display` is what must show, verbatim. */
const m = (minor: string, display: string): MoneyDto => ({ minor, currency: "CLP", display });
const zero = m("0", "$0");
const pa = (planned: MoneyDto, actual: MoneyDto, diff: MoneyDto): PlanActualDto => ({ planned, actual, diff });
const zeroPa = pa(zero, zero, zero);

function category(
  id: string,
  kind: ReportCategoryDto["kind"],
  name: string,
  depth: number,
  parentId: string | null,
  extra: Partial<ReportCategoryDto> = {},
): ReportCategoryDto {
  return { id, parentId, depth, kind, name, isArchived: false, isGroup: false, ...extra };
}

/** A row whose November is `nov`; other months carry a distinct actual per month. */
function row(
  cat: ReportCategoryDto,
  nov: PlanActualDto,
  extra: { own?: MoneyDto; yearActual?: MoneyDto } = {},
): BudgetMatrixRowDto {
  const months = Array.from({ length: 12 }, (_, i) =>
    i === NOV ? nov : pa(zero, m("1", `${cat.id}-a${i + 1}`), zero),
  );
  const ownPlanned = Array.from({ length: 12 }, (_, i) => (i === NOV ? (extra.own ?? nov.planned) : zero));
  return {
    category: cat,
    months,
    year: pa(zero, extra.yearActual ?? m("1", `${cat.id}-total`), zero),
    ownPlanned,
  };
}

const summaryRow = (nov: PlanActualDto) => ({
  months: Array.from({ length: 12 }, (_, i) => (i === NOV ? nov : zeroPa)),
  year: pa(zero, m("1", "sum-total"), zero),
});

const cIncomeGroup = category("i0", "income", "Ingresos fijos", 0, null, { isGroup: true });
const cSalary = category("i1", "income", "Sueldo", 1, "i0");
const cBonus = category("i2", "income", "Bono", 1, "i0");
const cFood = category("e0", "expense", "Comida", 0, null, { isGroup: true });
const cMarket = category("e1", "expense", "Supermercado", 1, "e0");
const cDelivery = category("e2", "expense", "Delivery", 1, "e0");
const cOld = category("e3", "expense", "Archivada Prueba", 1, "e0", { isArchived: true });
const cTransport = category("e4", "expense", "Transporte", 0, null);
const cHome = category("e5", "expense", "Hogar", 0, null);

function matrix(overrides: Partial<BudgetMatrixDto> = {}): BudgetMatrixDto {
  return {
    year: 2026,
    view: "combined",
    baseCurrency: "CLP",
    rows: [
      row(cIncomeGroup, pa(m("3200000", "$3.200.000"), m("3150000", "$3.150.000"), m("50000", "$50.000")), {
        own: m("200000", "$200.000"),
      }),
      // income below plan (state 6)
      row(cSalary, pa(m("3000000", "$3.000.000"), m("2900000", "$2.900.000"), m("100000", "$100.000"))),
      // income above plan (state 5)
      row(cBonus, pa(m("200000", "$200.000"), m("250000", "$250.000"), m("-50000", "-$50.000"))),
      row(cFood, pa(m("530000", "$530.000"), m("508000", "$508.000"), m("22000", "$22.000")), { own: zero }),
      // expense over budget (state 3)
      row(cMarket, pa(m("450000", "$450.000"), m("520000", "$520.000"), m("-70000", "-$70.000"))),
      // expense under budget with a credit actual (state 4)
      row(cDelivery, pa(m("80000", "$80.000"), m("-12000", "-$12.000"), m("92000", "$92.000"))),
      // archived, on plan (state 2)
      row(cOld, pa(m("5000", "$5.000"), m("5000", "$5.000"), zero)),
      // unplanned (state 1)
      row(cTransport, pa(zero, m("41000", "$41.000"), m("-41000", "-$41.000"))),
      row(cHome, pa(m("60000", "$60.000"), m("60000", "$60.001"), zero)),
    ],
    summary: {
      income: summaryRow(pa(m("3200000", "$3.200.000"), m("3150000", "$3.150.000"), m("50000", "$50.000"))),
      expense: summaryRow(pa(m("590000", "$590.000"), m("-9000", "-$9.000"), m("599000", "$599.000"))),
      saved: summaryRow(pa(zero, m("400000", "$400.000"), zero)),
      freeCashFlow: summaryRow(pa(zero, m("-340000", "-$340.000"), zero)),
    },
    excluded: [],
    ...overrides,
  };
}

/** Every planned cell zero in November (the "no plan yet" state). */
function unplannedMatrix(): BudgetMatrixDto {
  const base = matrix();
  return {
    ...base,
    rows: base.rows.map((r) => ({
      ...r,
      months: r.months.map((c, i) => (i === NOV ? { ...c, planned: zero } : c)),
      ownPlanned: r.ownPlanned.map(() => zero),
    })),
  };
}

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

// ---------- helpers ----------

async function grid() {
  return screen.findByRole("treegrid");
}

/** The row whose row header names `name`. */
function rowOf(name: string | RegExp): HTMLElement {
  const header = screen.getByRole("rowheader", { name: typeof name === "string" ? new RegExp(name) : name });
  const r = header.closest('[role="row"]');
  if (!r) throw new Error(`no row for ${String(name)}`);
  return r as HTMLElement;
}

/** The body cells after the row header (Planificado, Real, Diferencia in month mode). */
function cells(name: string | RegExp) {
  return within(rowOf(name)).getAllByRole("gridcell");
}

const plannedButton = (category: string) =>
  screen.getByRole("button", { name: new RegExp(`editar (planificado|monto propio) de ${category}, `) });

async function openBudget(path = "/budget") {
  renderApp(path);
  return grid();
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 10, 15, 12)); // 15 Nov 2026, local time
  vi.clearAllMocks();
  toast.dismiss();
  resetSharedMonth();
  void i18n.changeLanguage("es-CL");
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.category.tree.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  api.budget.matrix.mockResolvedValue(matrix());
  api.budget.set.mockResolvedValue(null);
  api.budget.copyMonth.mockResolvedValue(0);
});

afterEach(() => {
  vi.useRealTimers();
});

// ---------- criteria ----------

describe("U2 budget matrix", () => {
  it("AC1 tracer: the sidebar opens Presupuesto, which shows the current month from budget_matrix", async () => {
    renderApp("/");
    const nav = await screen.findByRole("navigation");
    const links = within(nav).getAllByRole("link").map((l) => l.textContent);
    expect(links.indexOf("Presupuesto")).toBe(links.indexOf("Transacciones") + 1);
    fireEvent.click(within(nav).getByRole("link", { name: "Presupuesto" }));

    await grid();
    expect(api.budget.matrix).toHaveBeenCalledWith({ year: 2026, view: "combined" });
    expect(screen.getByRole("heading", { name: "Presupuesto" })).toBeInTheDocument();
    expect(screen.getAllByRole("columnheader").map((h) => h.textContent)).toEqual([
      "Categoría",
      "Planificado",
      "Real",
      "Diferencia",
    ]);
    const [planned, actual, diff] = cells("Supermercado");
    expect(planned).toHaveTextContent("$450.000");
    expect(actual).toHaveTextContent("$520.000");
    expect(diff).toHaveTextContent("-$70.000");
  });

  it("AC2 rows keep the DTO order under section rows, with tree levels and collapsible groups", async () => {
    await openBudget();
    const headers = screen.getAllByRole("rowheader").map((h) => h.textContent?.trim());
    expect(headers.slice(0, 11)).toEqual([
      "Ingresos",
      "Ingresos fijos",
      "Sueldo",
      "Bono",
      "Gastos",
      "Comida",
      "Supermercado",
      "Delivery",
      expect.stringContaining("Archivada Prueba"),
      "Transporte",
      "Hogar",
    ]);
    const section = rowOf(/^Gastos$/);
    expect(section).toHaveAttribute("aria-level", "1");
    expect(section).toHaveAttribute("aria-expanded", "true");
    const food = rowOf("Comida");
    expect(food).toHaveAttribute("aria-level", "2");
    expect(food).toHaveAttribute("aria-expanded", "true");
    expect(food).toHaveAttribute("aria-setsize", "3");
    expect(food).toHaveAttribute("aria-posinset", "1");
    expect(rowOf("Delivery")).toHaveAttribute("aria-level", "3");
    expect(rowOf("Delivery")).toHaveAttribute("aria-posinset", "2");
    expect(rowOf("Delivery")).toHaveAttribute("aria-setsize", "3");

    fireEvent.click(within(food).getByRole("rowheader"));
    expect(food).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("rowheader", { name: /Supermercado/ })).not.toBeInTheDocument();
    fireEvent.click(within(food).getByRole("rowheader"));
    expect(screen.getByRole("rowheader", { name: /Supermercado/ })).toBeInTheDocument();

    fireEvent.click(within(section).getByRole("rowheader"));
    expect(section).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("rowheader", { name: /Comida/ })).not.toBeInTheDocument();
    expect(screen.getByRole("rowheader", { name: /Sueldo/ })).toBeInTheDocument();
  });

  it("AC3 archived categories show muted with the Archive icon and a hidden 'Archivada'", async () => {
    await openBudget();
    const header = screen.getByRole("rowheader", { name: /Archivada Prueba/ });
    expect(header).toHaveAccessibleName(/Archivada Prueba.*Archivada/);
    expect(within(header).getByText("Archivada Prueba")).toHaveClass("text-muted-foreground");
    expect(within(header).getByText("Archivada")).toHaveClass("sr-only");
    expect(screen.getByRole("rowheader", { name: "Supermercado" })).not.toHaveAccessibleName(/Archivada/);
  });

  it("AC4 Diferencia shows the six VarianceCell states by kind and sign", async () => {
    await openBudget();
    const diff = (name: string) => cells(name)[2];

    // 1 unplanned
    expect(diff("Transporte")).toHaveTextContent("-$41.000");
    expect(within(diff("Transporte")).getByText("sin presupuesto")).toHaveClass("sr-only");
    expect(within(diff("Transporte")).queryByText("excedido")).not.toBeInTheDocument();
    // 2 on plan
    expect(diff("Hogar")).toHaveTextContent("$0");
    expect(diff("Hogar").querySelector("svg")).toBeNull();
    expect(diff("Hogar").firstElementChild).toHaveClass("text-muted-foreground");
    // 3 over budget (expense)
    expect(within(diff("Supermercado")).getByText("excedido")).not.toHaveClass("sr-only");
    expect(diff("Supermercado").firstElementChild).toHaveClass("text-destructive");
    // 4 under budget (expense)
    expect(within(diff("Delivery")).getByText("bajo el presupuesto")).toHaveClass("sr-only");
    expect(diff("Delivery").firstElementChild).toHaveClass("text-success");
    // 5 income above plan
    expect(within(diff("Bono")).getByText("sobre lo planificado")).toHaveClass("sr-only");
    expect(diff("Bono").firstElementChild).toHaveClass("text-success");
    // 6 income below plan
    expect(within(diff("Sueldo")).getByText("bajo lo planificado")).toHaveClass("sr-only");
    expect(diff("Sueldo").firstElementChild).toHaveClass("text-muted-foreground");
  });

  it("AC5 a negative expense actual is a 'crédito'; a negative income actual or diff is not", async () => {
    await openBudget();
    const [, actual] = cells("Delivery");
    expect(actual).toHaveTextContent("-$12.000");
    expect(within(actual).getByText("crédito")).not.toHaveClass("sr-only");
    expect(within(actual).getByTitle("Las devoluciones superaron los gastos")).toBeInTheDocument();
    // Total gastos actual is negative too
    expect(within(cells("Total gastos")[1]).getByText("crédito")).toBeInTheDocument();
    // Supermercado's negative diff and Bono's negative diff never say crédito
    expect(within(cells("Supermercado")[2]).queryByText("crédito")).not.toBeInTheDocument();
    expect(within(cells("Bono")[2]).queryByText("crédito")).not.toBeInTheDocument();
  });

  it("AC6 summary rows: totals with variance, no plan for saved/free cash flow, déficit, no links", async () => {
    await openBudget();
    const headers = screen.getAllByRole("rowheader").map((h) => h.textContent?.trim());
    expect(headers.slice(-4)).toEqual(["Total ingresos", "Total gastos", "Ahorro e inversión", "Flujo libre"]);
    expect(cells("Total ingresos")[0]).toHaveTextContent("$3.200.000");
    expect(within(cells("Total ingresos")[2]).getByText("bajo lo planificado")).toBeInTheDocument();
    expect(cells("Total gastos")[2]).toHaveTextContent("$599.000");
    const [sp, sa, sd] = cells("Ahorro e inversión");
    expect(sp).toHaveTextContent("—");
    expect(within(sp).getByText("Sin presupuesto")).toHaveClass("sr-only");
    expect(sa).toHaveTextContent("$400.000");
    expect(sd).toHaveTextContent("—");
    const free = cells("Flujo libre")[1];
    expect(free).toHaveTextContent("-$340.000");
    expect(within(free).getByText("déficit")).not.toHaveClass("sr-only");
    expect(free.firstElementChild).toHaveClass("text-destructive");
    for (const name of ["Total ingresos", "Total gastos", "Ahorro e inversión", "Flujo libre"]) {
      expect(within(rowOf(name)).queryByRole("link")).not.toBeInTheDocument();
      expect(within(rowOf(name)).queryByRole("button")).not.toBeInTheDocument();
    }
  });

  it("AC7 the period stepper steps months, re-queries another year, returns to today, and is shared", async () => {
    await openBudget();
    const today = screen.getByRole("button", { name: "Ir al período actual (Noviembre 2026)" });
    expect(today).toHaveAttribute("aria-disabled", "true");

    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    expect(screen.getByRole("button", { name: /Ir al período actual \(Diciembre 2026\)/ })).toHaveAttribute(
      "aria-disabled",
      "false",
    );
    expect(screen.getByText(/Diciembre 2026/, { selector: "[aria-live='polite']" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    await waitFor(() => expect(api.budget.matrix).toHaveBeenCalledWith({ year: 2027, view: "combined" }));

    // Leaving and coming back keeps the month (one per window).
    fireEvent.click(screen.getByRole("link", { name: "Transacciones" }));
    await screen.findByRole("heading", { name: "Transacciones" });
    fireEvent.click(screen.getByRole("link", { name: "Presupuesto" }));
    expect(await screen.findByRole("button", { name: /\(Enero 2027\)/ })).toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: /\(Enero 2027\)/ }));
    expect(screen.getByRole("button", { name: "Ir al período actual (Noviembre 2026)" })).toHaveAttribute(
      "aria-disabled",
      "true",
    );
    fireEvent.click(screen.getByRole("button", { name: "Mes anterior" }));
    expect(screen.getByRole("button", { name: /\(Octubre 2026\)/ })).toBeInTheDocument();
  });

  it("AC8 year mode: actuals per month plus the year total, year stepping, current month marked", async () => {
    await openBudget();
    fireEvent.click(screen.getByRole("radio", { name: "Año" }));
    const headers = screen.getAllByRole("columnheader");
    expect(headers.map((h) => h.textContent)).toEqual([
      "Categoría",
      "Ene",
      "Feb",
      "Mar",
      "Abr",
      "May",
      "Jun",
      "Jul",
      "Ago",
      "Sep",
      "Oct",
      "Nov",
      "Dic",
      "Total",
    ]);
    expect(headers[1]).toHaveAttribute("aria-label", "Enero");
    expect(headers[11]).toHaveAttribute("aria-current", "date");
    expect(headers[10]).not.toHaveAttribute("aria-current");
    const supermarket = cells("Supermercado");
    expect(supermarket).toHaveLength(13);
    expect(supermarket[0]).toHaveTextContent("e1-a1");
    expect(supermarket[10]).toHaveTextContent("$520.000");
    expect(supermarket[12]).toHaveTextContent("e1-total");
    expect(cells("Flujo libre")[12]).toHaveTextContent("sum-total");
    expect(screen.queryByRole("button", { name: "Copiar mes anterior" })).not.toBeInTheDocument();

    fireEvent.click(screen.getByRole("button", { name: "Año siguiente" }));
    await waitFor(() => expect(api.budget.matrix).toHaveBeenCalledWith({ year: 2027, view: "combined" }));
    expect(screen.getByRole("button", { name: /Ir al período actual \(2027\)/ })).toBeInTheDocument();
    await grid();
    expect(screen.getAllByRole("columnheader")[11]).not.toHaveAttribute("aria-current");

    // Back to month mode keeps the shared month: November 2027.
    fireEvent.click(screen.getByRole("radio", { name: "Mes" }));
    expect(screen.getByRole("button", { name: /\(Noviembre 2027\)/ })).toBeInTheDocument();
  });

  it("AC9 excluded currencies are counted above the matrix, and absent when there are none", async () => {
    api.budget.matrix.mockResolvedValue(
      matrix({ excluded: [{ currency: "USD", count: 3 }, { currency: "EUR", count: 1 }] }),
    );
    await openBudget();
    expect(
      screen.getByText(
        "3 movimientos en USD sin convertir · 1 movimiento en EUR sin convertir en 2026. No se incluyen en los totales.",
      ),
    ).toBeInTheDocument();
  });

  it("AC9 contrast: no notice when nothing is excluded", async () => {
    await openBudget();
    expect(screen.queryByText(/sin convertir/)).not.toBeInTheDocument();
  });

  it("AC10 the no-plan line names the month and keeps the matrix", async () => {
    api.budget.matrix.mockResolvedValue(unplannedMatrix());
    await openBudget();
    expect(
      screen.getByText(
        "Aún no hay presupuesto para Noviembre 2026. Escribe un monto en Planificado o copia el mes anterior.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("radio", { name: "Año" }));
    expect(screen.queryByText(/Aún no hay presupuesto/)).not.toBeInTheDocument();
  });

  it("AC11 Real cells drill down to Transacciones filtered by category and month", async () => {
    await openBudget();
    const link = screen.getByRole("link", {
      name: "$520.000, ver movimientos de Supermercado, Noviembre 2026",
    });
    expect(screen.getByRole("link", { name: "-$12.000 crédito, ver movimientos de Delivery, Noviembre 2026" })).toBeInTheDocument();
    expect(within(cells("Supermercado")[0]).queryByRole("link")).not.toBeInTheDocument();
    fireEvent.click(link);
    await screen.findByRole("heading", { name: "Transacciones" });
    await waitFor(() =>
      expect(api.tx.list).toHaveBeenCalledWith(
        expect.objectContaining({ view: "combined", categoryId: "e1", from: "2026-11-01", to: "2026-11-30" }),
      ),
    );
  });

  it("AC11 year-mode month and Total cells drill down by month and by year", async () => {
    await openBudget();
    fireEvent.click(screen.getByRole("radio", { name: "Año" }));
    expect(screen.getByRole("link", { name: "e1-a2, ver movimientos de Supermercado, Febrero 2026" })).toBeInTheDocument();
    fireEvent.click(screen.getByRole("link", { name: "e1-total, ver movimientos de Supermercado, 2026" }));
    await screen.findByRole("heading", { name: "Transacciones" });
    await waitFor(() =>
      expect(api.tx.list).toHaveBeenCalledWith(
        expect.objectContaining({ categoryId: "e1", from: "2026-01-01", to: "2026-12-31" }),
      ),
    );
  });

  it("AC12 editing a Planificado cell sends budget_set with the typed text, refetches and moves focus", async () => {
    await openBudget();
    const button = plannedButton("Supermercado");
    expect(button).toHaveAccessibleName("$450.000, editar planificado de Supermercado, Noviembre 2026");
    expect(plannedButton("Transporte")).toHaveAccessibleName("Sin monto, editar planificado de Transporte, Noviembre 2026");

    fireEvent.keyDown(button, { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    expect(input).toHaveValue("$450.000");
    expect(input).toHaveFocus();
    fireEvent.change(input, { target: { value: "500.000" } });

    const answer = deferred<null>();
    api.budget.set.mockReturnValueOnce(answer.promise);
    const callsBefore = api.budget.matrix.mock.calls.length;
    fireEvent.keyDown(input, { key: "Enter" });
    expect(api.budget.set).toHaveBeenCalledWith({
      period: "2026-11",
      categoryId: "e1",
      scope: "household",
      amount: "500.000",
    });
    expect(input).toHaveAttribute("readonly");
    expect(input).toHaveAttribute("aria-busy", "true");
    // no other edit can start while saving
    fireEvent.doubleClick(plannedButton("Hogar"));
    expect(screen.getAllByRole("textbox")).toHaveLength(1);

    await act(async () => answer.resolve(null));
    await waitFor(() => expect(api.budget.matrix.mock.calls.length).toBeGreaterThan(callsBefore));
    // Enter → this column, next editable row (Delivery)
    await waitFor(() => expect(plannedButton("Delivery")).toHaveFocus());
  });

  it("AC12 a group edits its own line; digits replace; unchanged text sends nothing; Esc cancels; Tab moves on", async () => {
    await openBudget();
    const group = plannedButton("Ingresos fijos");
    expect(group).toHaveAccessibleName("$3.200.000, editar monto propio de Ingresos fijos, Noviembre 2026");
    fireEvent.doubleClick(group);
    const input = screen.getByRole("textbox", { name: /Ingresos fijos/ });
    expect(input).toHaveValue("$200.000");
    expect(screen.getByText("Monto propio del grupo; el total suma sus subcategorías.")).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Enter" }); // unchanged
    expect(api.budget.set).not.toHaveBeenCalled();
    await waitFor(() => expect(screen.queryByRole("textbox")).not.toBeInTheDocument());

    // A typed digit opens the editor replacing the seed.
    fireEvent.keyDown(plannedButton("Hogar"), { key: "7" });
    const hogar = screen.getByRole("textbox", { name: /Hogar/ });
    expect(hogar).toHaveValue("7");
    fireEvent.keyDown(hogar, { key: "Escape" });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(api.budget.set).not.toHaveBeenCalled();
    expect(plannedButton("Hogar")).toHaveFocus();

    // Tab commits and moves to the next Planificado; Shift+Tab to the previous.
    fireEvent.keyDown(plannedButton("Sueldo"), { key: "Enter" });
    const sueldo = screen.getByRole("textbox", { name: /Sueldo/ });
    fireEvent.change(sueldo, { target: { value: "" } });
    fireEvent.keyDown(sueldo, { key: "Tab" });
    expect(api.budget.set).toHaveBeenCalledWith({ period: "2026-11", categoryId: "i1", scope: "household", amount: "" });
    await waitFor(() => expect(plannedButton("Bono")).toHaveFocus());
    fireEvent.keyDown(plannedButton("Bono"), { key: "Enter" });
    const bono = screen.getByRole("textbox", { name: /Bono/ });
    fireEvent.change(bono, { target: { value: "1" } });
    fireEvent.keyDown(bono, { key: "Tab", shiftKey: true });
    await waitFor(() => expect(plannedButton("Sueldo")).toHaveFocus());
  });

  it("AC13 Copiar mes anterior copies into the shown month and reports how many", async () => {
    await openBudget();
    const answer = deferred<number>();
    api.budget.copyMonth.mockReturnValueOnce(answer.promise);
    const copy = screen.getByRole("button", { name: "Copiar mes anterior" });
    fireEvent.click(copy);
    expect(api.budget.copyMonth).toHaveBeenCalledWith({ from: "2026-10", to: "2026-11", overwrite: false });
    expect(copy).toBeDisabled();
    expect(copy).toHaveAttribute("aria-busy", "true");
    const before = api.budget.matrix.mock.calls.length;
    await act(async () => answer.resolve(4));
    expect(await screen.findByText("Se copiaron 4 montos de Octubre 2026")).toBeInTheDocument();
    await waitFor(() => expect(api.budget.matrix.mock.calls.length).toBeGreaterThan(before));
    expect(copy).toBeEnabled();

    api.budget.copyMonth.mockResolvedValueOnce(1);
    fireEvent.click(copy);
    expect(await screen.findByText("Se copió 1 monto de Octubre 2026")).toBeInTheDocument();
    api.budget.copyMonth.mockResolvedValueOnce(0);
    fireEvent.click(copy);
    expect(await screen.findByText("No había montos nuevos para copiar")).toBeInTheDocument();
    // January copies from December of the year before.
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    fireEvent.click(screen.getByRole("button", { name: "Mes siguiente" }));
    await grid();
    fireEvent.click(await screen.findByRole("button", { name: "Copiar mes anterior" }));
    expect(api.budget.copyMonth).toHaveBeenLastCalledWith({ from: "2026-12", to: "2027-01", overwrite: false });
  });

  it("AC14 edge: budget_matrix NOT_IMPLEMENTED shows 'Aún no disponible' and disables the controls", async () => {
    api.budget.matrix.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "budget_matrix"));
    renderApp("/budget");
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("treegrid")).not.toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copiar mes anterior" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Mes anterior" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "Mes siguiente" })).toBeDisabled();
    expect(screen.getByRole("radio", { name: "Año" })).toBeDisabled();
  });

  it("AC15 edge: loading shows 'Cargando…'; a load error shows its copy and Reintentar refetches", async () => {
    const first = deferred<BudgetMatrixDto>();
    api.budget.matrix.mockReturnValueOnce(first.promise);
    renderApp("/budget");
    const loading = await screen.findByText("Cargando…", { selector: "main *" });
    expect(loading.closest("[aria-busy='true']")).not.toBeNull();
    await act(async () => first.reject(new ApiError("INTERNAL", "boom")));
    expect(await screen.findByRole("alert")).toHaveTextContent("Algo salió mal. Intenta de nuevo.");
    api.budget.matrix.mockResolvedValue(matrix());
    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    expect(await grid()).toBeInTheDocument();
  });

  it("AC16 edge: VALIDATION keeps the input open with the error popover until the text changes", async () => {
    await openBudget();
    api.budget.set.mockRejectedValue(
      new ApiError("VALIDATION", "bad amount", { amount: "errors.field.invalidAmount" }),
    );
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Supermercado/ });
    fireEvent.change(input, { target: { value: "abc" } });
    fireEvent.keyDown(input, { key: "Enter" });
    const message = await screen.findByText("Monto no válido");
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(input).toHaveFocus();
    expect(input).toHaveValue("abc");
    expect(input).toHaveAccessibleDescription("Monto no válido");
    expect(message.closest("[role='alert']")).not.toBeNull();
    expect(input).not.toHaveAttribute("readonly");

    fireEvent.keyDown(input, { key: "Enter" }); // same text again
    expect(api.budget.set).toHaveBeenCalledTimes(1);
    expect(screen.getByText("Monto no válido")).toBeInTheDocument();

    fireEvent.change(input, { target: { value: "abcd" } });
    expect(screen.queryByText("Monto no válido")).not.toBeInTheDocument();
    expect(input).not.toHaveAttribute("aria-invalid", "true");
  });

  it("AC17 edge: NOT_IMPLEMENTED from an edit or a copy is the not-available toast, never an error", async () => {
    await openBudget();
    api.budget.set.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "budget_set"));
    const errorSpy = vi.spyOn(toast, "error");
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Supermercado/ });
    fireEvent.change(input, { target: { value: "1" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(plannedButton("Supermercado")).toHaveTextContent("$450.000");

    api.budget.copyMonth.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "budget_copy_month"));
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Copiar mes anterior" })).toBeEnabled());
    expect(errorSpy).not.toHaveBeenCalled();
    errorSpy.mockRestore();
  });

  it("AC17 edge: any other error from an edit or a copy restores the cell and shows toast.error", async () => {
    await openBudget();
    api.budget.set.mockRejectedValue(new ApiError("CONFLICT", "x"));
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Supermercado/ });
    fireEvent.change(input, { target: { value: "1" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(await screen.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(plannedButton("Supermercado")).toHaveTextContent("$450.000");

    toast.dismiss();
    api.budget.copyMonth.mockRejectedValue(new ApiError("TRANSPORT", "x"));
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    expect(await screen.findByText("No pudimos conectar con el núcleo. Intenta de nuevo.")).toBeInTheDocument();
  });

  it("AC18 keyboard: one tab stop, rows and cells by arrows, expand/collapse, jumps, header row", async () => {
    await openBudget();
    const g = screen.getByRole("treegrid");
    const tabbable = g.querySelectorAll('[tabindex="0"]');
    expect(tabbable).toHaveLength(1);
    const first = rowOf(/^Ingresos$/);
    first.focus();
    const key = (k: string, extra: Partial<KeyboardEventInit> = {}) =>
      fireEvent.keyDown(document.activeElement as Element, { key: k, ...extra });

    key("ArrowDown");
    expect(rowOf("Ingresos fijos")).toHaveFocus();
    key("ArrowLeft"); // expanded → collapse
    expect(rowOf("Ingresos fijos")).toHaveAttribute("aria-expanded", "false");
    key("ArrowLeft"); // collapsed → parent
    expect(rowOf(/^Ingresos$/)).toHaveFocus();
    key("ArrowLeft"); // level 1 → nothing
    expect(rowOf(/^Ingresos$/)).toHaveFocus();
    key("ArrowDown");
    key("ArrowRight"); // collapsed → expand
    expect(rowOf("Ingresos fijos")).toHaveAttribute("aria-expanded", "true");
    key("ArrowRight"); // expanded → first cell
    expect(within(rowOf("Ingresos fijos")).getByRole("rowheader")).toHaveFocus();
    key("ArrowRight");
    expect(plannedButton("Ingresos fijos")).toHaveFocus();
    key("ArrowDown");
    expect(plannedButton("Sueldo")).toHaveFocus();
    key("ArrowDown");
    key("ArrowDown"); // skips the Gastos section's empty cell
    expect(plannedButton("Comida")).toHaveFocus();
    key("End");
    expect(within(cells("Comida")[2]).getByText("$22.000").closest("[tabindex]")).toHaveFocus();
    key("Home");
    expect(within(rowOf("Comida")).getByRole("rowheader")).toHaveFocus();
    key("ArrowLeft"); // first cell → row
    expect(rowOf("Comida")).toHaveFocus();
    key("End", { ctrlKey: true });
    expect(rowOf("Flujo libre")).toHaveFocus();
    key("ArrowUp", { metaKey: true });
    expect(rowOf(/^Ingresos$/)).toHaveFocus();
    key("ArrowRight", { metaKey: true }); // last cell of a section row is empty → stays
    key("ArrowRight");
    key("ArrowRight");
    // header row is reachable with cell focus
    const sueldoCell = cells("Sueldo")[1];
    within(sueldoCell).getByRole("link").focus();
    key("ArrowUp");
    key("ArrowUp");
    key("ArrowUp");
    expect(screen.getByRole("columnheader", { name: "Real" })).toHaveFocus();
    expect(g.querySelectorAll('[tabindex="0"]')).toHaveLength(1);
    // Enter on a row toggles it
    rowOf("Comida").focus();
    key("Enter");
    expect(rowOf("Comida")).toHaveAttribute("aria-expanded", "false");
  });

  it("AC19 after a refetch caused elsewhere in the grid, focus stays on the same row and column", async () => {
    await openBudget();
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Supermercado/ });
    fireEvent.change(input, { target: { value: "9" } });
    // A refetch answers with the rows in a new order: Hogar before Transporte.
    const reordered = matrix();
    reordered.rows = [...reordered.rows.slice(0, 7), reordered.rows[8], reordered.rows[7]];
    api.budget.matrix.mockResolvedValue(reordered);
    const target = screen.getByRole("link", { name: /ver movimientos de Transporte/ });
    target.focus(); // blur commits
    fireEvent.blur(input, { relatedTarget: target });
    await waitFor(() => expect(api.budget.set).toHaveBeenCalled());
    await waitFor(() => expect(screen.getAllByRole("rowheader").map((h) => h.textContent)).toContain("Hogar"));
    await waitFor(() =>
      expect(screen.getByRole("link", { name: /ver movimientos de Transporte/ })).toHaveFocus(),
    );
  });

  it("AC20 period math through the UI: year boundaries and a leap February's last day", async () => {
    await openBudget();
    fireEvent.click(screen.getByRole("radio", { name: "Año" }));
    fireEvent.click(screen.getByRole("button", { name: "Año siguiente" }));
    fireEvent.click(screen.getByRole("button", { name: "Año siguiente" }));
    await waitFor(() => expect(api.budget.matrix).toHaveBeenCalledWith({ year: 2028, view: "combined" }));
    await grid();
    fireEvent.click(screen.getByRole("link", { name: "e1-a2, ver movimientos de Supermercado, Febrero 2028" }));
    await screen.findByRole("heading", { name: "Transacciones" });
    await waitFor(() =>
      expect(api.tx.list).toHaveBeenCalledWith(
        expect.objectContaining({ categoryId: "e1", from: "2028-02-01", to: "2028-02-29" }),
      ),
    );
  });

  it("AC21 the page speaks English when the UI language is en", async () => {
    await i18n.changeLanguage("en");
    await openBudget();
    expect(screen.getByRole("heading", { name: "Budget" })).toBeInTheDocument();
    expect(screen.getAllByRole("columnheader").map((h) => h.textContent)).toEqual([
      "Category",
      "Planned",
      "Actual",
      "Difference",
    ]);
    expect(screen.getByRole("button", { name: "Go to the current period (November 2026)" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Copy last month" })).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "$520.000, see transactions in Supermercado, November 2026" })).toBeInTheDocument();
  });

  it("Journey: plan a month — copy last month, edit a cell, then check the real spending behind it", async () => {
    api.budget.matrix.mockResolvedValueOnce(unplannedMatrix()).mockResolvedValue(matrix());
    await openBudget();
    expect(screen.getByText(/Aún no hay presupuesto para Noviembre 2026/)).toBeInTheDocument();
    api.budget.copyMonth.mockResolvedValueOnce(6);
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    expect(await screen.findByText("Se copiaron 6 montos de Octubre 2026")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByText(/Aún no hay presupuesto/)).not.toBeInTheDocument());

    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Supermercado/ });
    fireEvent.change(input, { target: { value: "520.000" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(plannedButton("Delivery")).toHaveFocus());

    fireEvent.click(screen.getByRole("link", { name: /^\$520\.000, ver movimientos de Supermercado/ }));
    await screen.findByRole("heading", { name: "Transacciones" });
    await waitFor(() =>
      expect(api.tx.list).toHaveBeenCalledWith(expect.objectContaining({ categoryId: "e1", from: "2026-11-01" })),
    );
  });
});
