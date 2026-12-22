// Acceptance tests for M3 U2 (ui-split-editor): the member filters (DEC-201 Q6, X-203) —
// Transacciones' "Miembro" select as URL state (pages/transactions.md "Member filter") and the
// Resumen spending card's "Miembro" select (pages/dashboard.md "M3"). Through the whole App
// against a mocked `api`; one test per criterion of the worktree's `.workflow/brief.md`.
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, screen, waitFor } from "@testing-library/react";
import { ApiError, type BootstrapDto, type BreakdownDto, type MemberDto, type MoneyDto } from "@mr-krabs/api-client";

import { setCashFlowView } from "@/features/dashboard/CashFlowChart";
import { setShownMonth } from "@/features/period/usePeriod";

import { household, renderApp, testQueryClient } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  settings: { get: vi.fn() },
  report: { cashFlow: vi.fn(), spending: vi.fn(), upcoming: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  tx: { list: vi.fn() },
  category: { tree: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const ana: MemberDto = { id: "m-1", displayName: "Ana Prueba", color: "member_a" };
const pedro: MemberDto = { id: "m-2", displayName: "Pedro Prueba", color: "member_b" };
const boot = (members: MemberDto[]): BootstrapDto => ({
  household,
  members,
  me: members[0] ?? null,
  settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
  schemaVersion: 3,
});

const money = (minor: number, display: string): MoneyDto => ({ minor: String(minor), currency: "CLP", display });
const spendingWith = (amount: string): BreakdownDto => ({
  view: "combined",
  baseCurrency: "CLP",
  total: money(1, amount),
  excluded: [],
  converted: [],
  rows: [
    {
      category: { id: "g1", parentId: null, depth: 0, kind: "expense", name: "Comida", isArchived: false, isGroup: true },
      amount: money(1, amount),
      plot: money(-1, `-${amount}`),
      share: { bp: 10000, display: "100,0 %" },
    },
  ],
});
const noSpending: BreakdownDto = { ...spendingWith("$0"), total: money(0, "$0"), rows: [] };

function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((res) => (resolve = res));
  return { promise, resolve };
}

beforeEach(() => {
  setShownMonth("2026-11");
  setCashFlowView("chart");
  api.app.bootstrap.mockResolvedValue(boot([ana, pedro]));
  api.account.list.mockResolvedValue([]);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.report.cashFlow.mockResolvedValue({ view: "combined", baseCurrency: "CLP", months: [], excluded: [], converted: [] });
  api.report.spending.mockResolvedValue(spendingWith("$600"));
  api.report.upcoming.mockResolvedValue({ items: [], excluded: [], converted: [] });
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  api.category.tree.mockResolvedValue([]);
});
afterEach(() => vi.clearAllMocks());

function renderAt(url: string) {
  const history = createMemoryHistory({ initialEntries: [url] });
  renderApp(url, testQueryClient(), history);
  return history;
}

describe("M3 U2 member filters — acceptance", () => {
  it("AC13 Transacciones: Miembro is URL state sent as tx_list memberId, named in the filter line and cleared by Quitar filtro", async () => {
    const history = renderAt("/transactions");
    const select = (await screen.findByRole("combobox", { name: "Miembro" })) as HTMLSelectElement;
    expect(Array.from(select.options).map((o) => o.text)).toEqual(["Todos", "Ana Prueba", "Pedro Prueba"]);
    select.focus();
    fireEvent.change(select, { target: { value: "m-2" } });
    await waitFor(() => expect(history.location.search).toContain("memberId=m-2"));
    await waitFor(() => expect(api.tx.list).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-2" })));
    expect(screen.getByRole("combobox", { name: "Miembro" })).toHaveFocus();
    expect(await screen.findByText("Filtrado por Pedro Prueba")).toBeInTheDocument();
    expect(await screen.findByText("No hay movimientos con este filtro.")).toBeInTheDocument();

    const entries = history.length;
    fireEvent.click(screen.getAllByRole("button", { name: "Quitar filtro" })[0]!);
    await waitFor(() => expect(history.location.search).not.toContain("memberId"));
    expect(history.length).toBe(entries); // replaced, not pushed (R12)
    expect(screen.getByRole("combobox", { name: "Miembro" })).toHaveValue("");
  });

  it("AC13 Transacciones: opening with ?memberId= asks for that member; one member shows no select", async () => {
    renderAt("/transactions?memberId=m-1");
    await waitFor(() => expect(api.tx.list).toHaveBeenCalledWith(expect.objectContaining({ memberId: "m-1" })));
    expect(await screen.findByText("Filtrado por Ana Prueba")).toBeInTheDocument();
  });

  it("AC13 Transacciones: the Miembro select shows with two members and not with one", async () => {
    renderAt("/transactions");
    expect(await screen.findByRole("combobox", { name: "Miembro" })).toBeInTheDocument();
    cleanup();
    api.app.bootstrap.mockResolvedValue(boot([ana]));
    renderAt("/transactions");
    await screen.findByRole("button", { name: "Nuevo" });
    await waitFor(() => expect(api.tx.list).toHaveBeenCalled());
    expect(screen.queryByRole("combobox", { name: "Miembro" })).toBeNull();
  });

  it("AC14 Resumen: the spending card's Miembro select sends memberId, keeps focus, keeps the plot aria-busy until the answer and names the member", async () => {
    renderAt("/");
    const select = (await screen.findByRole("combobox", { name: "Miembro" })) as HTMLSelectElement;
    expect(Array.from(select.options).map((o) => o.text)).toEqual(["Todos", "Ana Prueba", "Pedro Prueba"]);
    expect(select).toHaveValue("");
    await screen.findByText("$600");
    const cashFlowCalls = api.report.cashFlow.mock.calls.length;

    const answer = deferred<BreakdownDto>();
    api.report.spending.mockReturnValueOnce(answer.promise);
    select.focus();
    fireEvent.change(select, { target: { value: "m-2" } });
    await waitFor(() =>
      expect(api.report.spending).toHaveBeenLastCalledWith({ from: "2026-11", to: "2026-11", view: "combined", memberId: "m-2" }),
    );
    expect(select).toHaveFocus();
    expect(screen.getByText("$600")).toBeInTheDocument();
    expect(screen.getByText("$600").closest("[aria-busy]")).toHaveAttribute("aria-busy", "true");
    await act(async () => answer.resolve(spendingWith("$250")));
    expect(await screen.findByText("$250")).toBeInTheDocument();
    expect(screen.getByText("Gastos por grupo de Pedro Prueba, noviembre 2026")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Comida/ }).getAttribute("href")).toContain("memberId=m-2");
    // Only this card reads memberId: the tiles and the cash flow are never asked again.
    expect(api.report.cashFlow.mock.calls.length).toBe(cashFlowCalls);
    expect(api.report.cashFlow.mock.calls.every(([q]) => !("memberId" in q))).toBe(true);
  });

  it("AC14 Resumen: an answer for a previous member is dropped", async () => {
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    await screen.findByText("$600");
    const forAna = deferred<BreakdownDto>();
    const forPedro = deferred<BreakdownDto>();
    api.report.spending.mockReturnValueOnce(forAna.promise).mockReturnValueOnce(forPedro.promise);
    fireEvent.change(select, { target: { value: "m-1" } });
    fireEvent.change(select, { target: { value: "m-2" } });
    await act(async () => forPedro.resolve(spendingWith("$250")));
    await act(async () => forAna.resolve(spendingWith("$999")));
    expect(await screen.findByText("$250")).toBeInTheDocument();
    expect(screen.queryByText("$999")).toBeNull();
  });

  it("AC14 Resumen: no attributed spending names the member, and its link carries memberId", async () => {
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    api.report.spending.mockResolvedValue(noSpending);
    fireEvent.change(select, { target: { value: "m-1" } });
    expect(await screen.findByText("No hay gastos atribuidos a Ana Prueba en este período.")).toBeInTheDocument();
    const go = screen.getAllByRole("link", { name: "Ir a Transacciones" }).at(-1)!;
    expect(go.getAttribute("href")).toContain("memberId=m-1");
  });

  it("AC14 Resumen: the choice survives a month change", async () => {
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    fireEvent.change(select, { target: { value: "m-2" } });
    await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-2" })));
    fireEvent.click(screen.getByRole("button", { name: /mes anterior/i }));
    await waitFor(() =>
      expect(api.report.spending).toHaveBeenLastCalledWith({ from: "2026-10", to: "2026-10", view: "combined", memberId: "m-2" }),
    );
    expect(screen.getByRole("combobox", { name: "Miembro" })).toHaveValue("m-2");
  });

  it("AC14 Resumen: the select shows with two members; with one member there is none and spending is asked without memberId", async () => {
    renderAt("/");
    expect(await screen.findByRole("combobox", { name: "Miembro" })).toBeInTheDocument();
    cleanup();
    api.report.spending.mockClear();
    api.app.bootstrap.mockResolvedValue(boot([ana]));
    renderAt("/");
    await screen.findByText("$600");
    expect(screen.queryByRole("combobox", { name: "Miembro" })).toBeNull();
    expect(api.report.spending.mock.calls.every(([q]) => !q.memberId)).toBe(true);
  });
});
