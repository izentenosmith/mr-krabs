// Acceptance tests for M3 U2 (ui-split-editor): the member filters (DEC-201 Q6, X-203) —
// Transacciones' "Miembro" select as URL state (pages/transactions.md "Member filter") and the
// Resumen spending card's "Miembro" select (pages/dashboard.md "M3"). Through the whole App
// against a mocked `api`; one test per criterion of the worktree's `.workflow/brief.md`.
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type BootstrapDto, type BreakdownDto, type MemberDto, type MoneyDto } from "@mr-krabs/api-client";

import { setCashFlowView } from "@/features/dashboard/CashFlowChart";
import { chooseLens } from "@/features/lens/lens";
import { setShownMonth } from "@/features/period/usePeriod";

import { expectNoAxeViolations } from "@/test/axe";
import { percent } from "@/test/percent";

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
      share: percent(10000, "100,0 %"),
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

/** Resumen's "Gastos por grupo" card. */
const spendingCard = () => within(screen.getByRole("combobox", { name: "Miembro" }).closest("section")!);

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

  it("AC13 Transacciones: opening with ?memberId= asks for that member and names it in the filter line", async () => {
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

// ---------- tyr-verdict round 1: remediation slices (.workflow/ledger.md) ----------

describe("U2 member filters — remediation", () => {
  it("F7 while Resumen's spending is busy after a member change, the caption and links name the member whose answer is on screen", async () => {
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    await screen.findByText("$600");
    api.report.spending.mockReturnValueOnce(new Promise(() => {}));
    fireEvent.change(select, { target: { value: "m-2" } });
    await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-2" })));
    expect(screen.getByText("$600")).toBeInTheDocument();
    expect(screen.getByText("Gastos por grupo, noviembre 2026")).toBeInTheDocument();
    expect(screen.getByRole("link", { name: /Comida/ }).getAttribute("href")).not.toContain("memberId");
  });

  it("F17 with a member and a category drill-down, the filter line waits for the category tree, then names all of it", async () => {
    const tree = deferred<[]>();
    api.category.tree.mockReturnValue(tree.promise);
    renderAt("/transactions?memberId=m-2&categoryId=g1&month=2026-11");
    await waitFor(() => expect(api.tx.list).toHaveBeenCalled());
    await screen.findByRole("button", { name: "Nuevo" });
    expect(screen.queryByText("Filtrado por Pedro Prueba")).toBeNull();
    await act(async () => tree.resolve([]));
    expect(
      await screen.findByText("Filtrado por una categoría que ya no existe · noviembre 2026 · Pedro Prueba"),
    ).toBeInTheDocument();
  });

  it("F33 an unknown ?memberId= is never sent to tx_list and leaves the URL with history replaced", async () => {
    const history = renderAt("/transactions?memberId=m-9");
    const entries = history.length;
    await waitFor(() => expect(history.location.search).not.toContain("memberId"));
    await waitFor(() => expect(api.tx.list).toHaveBeenCalled());
    expect(api.tx.list.mock.calls.every(([q]) => q.memberId === undefined)).toBe(true);
    expect(history.length).toBe(entries);
  });

  it("F35 a month change on Resumen drops the previous month's spending until its answer", async () => {
    renderAt("/");
    await screen.findByText("$600");
    api.report.spending.mockReturnValueOnce(new Promise(() => {}));
    fireEvent.click(screen.getByRole("button", { name: /mes anterior/i }));
    await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ from: "2026-10" })));
    expect(screen.queryByText("$600")).toBeNull();
    expect(spendingCard().getByText("Cargando…")).toBeInTheDocument();
  });

  it("F36 with a member and a period drill-down, the filter line joins both with ' · '", async () => {
    renderAt("/transactions?memberId=m-2&month=2026-11");
    expect(await screen.findByText("Filtrado por noviembre 2026 · Pedro Prueba")).toBeInTheDocument();
  });

  it("F37 the member empty state's Quitar filtro clears the member from the URL", async () => {
    const history = renderAt("/transactions?memberId=m-2");
    await screen.findByText("No hay movimientos con este filtro.");
    const line = screen.getByText("Filtrado por Pedro Prueba").parentElement!;
    const own = screen.getAllByRole("button", { name: "Quitar filtro" }).filter((b) => !line.contains(b));
    expect(own).toHaveLength(1);
    fireEvent.click(own[0]!);
    await waitFor(() => expect(history.location.search).not.toContain("memberId"));
  });

  it("F39 opening Transacciones from Resumen does not ask app_bootstrap again", async () => {
    renderAt("/");
    await screen.findByText("$600");
    const calls = api.app.bootstrap.mock.calls.length;
    fireEvent.click(screen.getByRole("link", { name: "Transacciones" }));
    await screen.findByRole("button", { name: "Nuevo" });
    await waitFor(() => expect(api.tx.list).toHaveBeenCalled());
    expect(api.app.bootstrap.mock.calls.length).toBe(calls);
  });

  it("F40 leaving Resumen and coming back resets the spending member to Todos", async () => {
    renderAt("/");
    fireEvent.change(await screen.findByRole("combobox", { name: "Miembro" }), { target: { value: "m-2" } });
    fireEvent.click(screen.getByRole("link", { name: "Transacciones" }));
    await screen.findByRole("button", { name: "Nuevo" });
    fireEvent.click(screen.getByRole("link", { name: "Resumen" }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Nuevo" })).toBeNull());
    expect(await screen.findByRole("combobox", { name: "Miembro" })).toHaveValue("");
  });

  // ---------- tyr-verdict round 2: remediation slices ----------

  it("F48 returning to Resumen from Transacciones does not ask app_bootstrap again", async () => {
    renderAt("/transactions");
    await screen.findByRole("button", { name: "Nuevo" });
    await waitFor(() => expect(api.tx.list).toHaveBeenCalled());
    const calls = api.app.bootstrap.mock.calls.length;
    fireEvent.click(screen.getByRole("link", { name: "Resumen" }));
    await screen.findByText("$600");
    expect(api.app.bootstrap.mock.calls.length).toBe(calls);
  });

  it("F47 opening a card page from Resumen does not ask app_bootstrap again", async () => {
    const history = renderAt("/");
    await screen.findByText("$600");
    const calls = api.app.bootstrap.mock.calls.length;
    act(() => history.push("/cards/c-1"));
    await waitFor(() => expect(screen.queryByText("$600")).toBeNull());
    await new Promise((r) => setTimeout(r, 50));
    expect(api.app.bootstrap.mock.calls.length).toBe(calls);
  });

  it("F49 while a member change is asked over a kept empty answer, the empty state names the answer's member", async () => {
    api.report.spending.mockResolvedValue(noSpending);
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    await waitFor(() => expect(spendingCard().getByText("No hay montos en este período.")).toBeInTheDocument());
    api.report.spending.mockReturnValueOnce(new Promise(() => {}));
    fireEvent.change(select, { target: { value: "m-2" } });
    await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-2" })));
    expect(spendingCard().getByText("No hay montos en este período.")).toBeInTheDocument();
    expect(screen.queryByText(/atribuidos a Pedro Prueba/)).toBeNull();
  });

  it("F51 with one member, ?memberId= is not sent, not named and is dropped from the URL", async () => {
    api.app.bootstrap.mockResolvedValue(boot([ana]));
    const history = renderAt("/transactions?memberId=m-1");
    await waitFor(() => expect(history.location.search).not.toContain("memberId"));
    await waitFor(() => expect(api.tx.list).toHaveBeenCalled());
    expect(api.tx.list.mock.calls.every(([q]) => q.memberId === undefined)).toBe(true);
    expect(screen.queryByText("Filtrado por Ana Prueba")).toBeNull();
  });

  // ---------- tyr-verdict round 3: remediation slices ----------

  it("F72 a kept empty answer for Pedro, while Ana is asked, still names Pedro", async () => {
    api.report.spending.mockResolvedValue(noSpending);
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    fireEvent.change(select, { target: { value: "m-2" } });
    expect(await spendingCard().findByText("No hay gastos atribuidos a Pedro Prueba en este período.")).toBeInTheDocument();
    api.report.spending.mockReturnValueOnce(new Promise(() => {}));
    fireEvent.change(select, { target: { value: "m-1" } });
    await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-1" })));
    expect(spendingCard().getByText("No hay gastos atribuidos a Pedro Prueba en este período.")).toBeInTheDocument();
  });

  it("AC20 axe: Resumen with two members and the Miembro select shown", async () => {
    renderAt("/");
    await screen.findByRole("combobox", { name: "Miembro" });
    await screen.findByText("$600");
    await expectNoAxeViolations();
  });

  it("V3 a lens switch drops the spending card's previous answer, even with a member chosen", async () => {
    renderAt("/");
    const select = await screen.findByRole("combobox", { name: "Miembro" });
    fireEvent.change(select, { target: { value: "m-2" } });
    await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-2" })));
    await spendingCard().findByText("$600");
    api.report.spending.mockReturnValueOnce(new Promise(() => {}));
    try {
      act(() => chooseLens("personal"));
      await waitFor(() => expect(api.report.spending).toHaveBeenLastCalledWith(expect.objectContaining({ view: "personal", memberId: "m-2" })));
      expect(spendingCard().queryByText("$600")).toBeNull();
      expect(spendingCard().getByText("Cargando…")).toBeInTheDocument();
    } finally {
      act(() => chooseLens("combined"));
      localStorage.clear();
    }
  });
});
