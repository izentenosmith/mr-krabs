// X-22 (pages/transactions.md "The filter line", DEC-61): a report drill-down says what it
// filters by, and "Quitar filtro" widens the list again, keeping the chosen account.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

import { ApiError } from "@mr-krabs/api-client";

import App from "@/App";
import "@/acceptance/harness"; // an app that never locks

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  account: { list: vi.fn() },
  tx: { list: vi.fn() },
  category: { tree: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const account = (id: string, name: string) => ({
  account: {
    id, name, kind: "checking", currency: "CLP", scope: "household", ownerMemberId: null,
    visibility: "shared_full", institution: null, numberMask: null, isArchived: false, sortOrder: 0,
  },
  balance: { minor: "1", currency: "CLP", display: "$1" },
});
const node = (id: string, name: string, kind: string, parentId: string | null, children: unknown[] = [], isArchived = false) =>
  ({ id, name, kind, parentId, icon: null, isArchived, sortOrder: 0, children });
const trees: Record<string, unknown[]> = {
  expense: [
    node("g1", "Comida", "expense", null, [
      node("c1", "Supermercado", "expense", "g1", [node("c2", "Feria", "expense", "c1")]),
    ]),
    node("old", "Antigua", "expense", null, [], true),
  ],
  income: [node("i1", "Sueldo", "income", null)],
};

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue({
    household: { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
    members: [],
    me: null,
    settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
    schemaVersion: 3,
  });
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba"), account("a2", "Ahorro Prueba")]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  api.category.tree.mockImplementation(({ kind }: { kind: string }) => Promise.resolve(trees[kind]));
});
afterEach(() => vi.clearAllMocks());

let client: QueryClient;
function renderAt(url: string, from?: string) {
  const history = createMemoryHistory({ initialEntries: from ? [from, url] : [url], initialIndex: from ? 1 : 0 });
  client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <App history={history} />
    </QueryClientProvider>,
  );
  return history;
}

/** Each category tree answers with what `answers[kind]` returns (default: the fixture tree). */
function treesAnswer(answers: Partial<Record<"expense" | "income", () => Promise<unknown>>>) {
  api.category.tree.mockImplementation(({ kind }: { kind: "expense" | "income" }) =>
    (answers[kind] ?? (() => Promise.resolve(trees[kind])))(),
  );
}
const fail = (code: "INTERNAL" | "NOT_IMPLEMENTED") => () => Promise.reject(new ApiError(code, "x"));
const expenseCalls = () => api.category.tree.mock.calls.filter(([a]) => a.kind === "expense").length;

/** The filter line's own "Quitar filtro": an empty filtered list offers one too (DEC-1011). */
const lineClear = async () =>
  within((await screen.findByText(/^Filtrado por/)).parentElement!).getByRole("button", { name: "Quitar filtro" });

describe("Transacciones drill-down filter line (X-22, DEC-61)", () => {
  it("names the category and the month", async () => {
    renderAt("/transactions?categoryId=g1&month=2026-11");
    expect(await screen.findByText("Filtrado por Comida · noviembre 2026")).toBeInTheDocument();
    expect(await lineClear()).toBeInTheDocument();
  });

  it.each([
    ["/transactions?categoryId=c2", "Filtrado por Feria"], // a descendant, at any depth
    ["/transactions?categoryId=i1", "Filtrado por Sueldo"], // an income category
    ["/transactions?categoryId=old", "Filtrado por Antigua"], // archived still has its name
    ["/transactions?month=2026-11", "Filtrado por noviembre 2026"],
    ["/transactions?day=2026-11-12", "Filtrado por 12 de noviembre de 2026"],
    ["/transactions?year=2026", "Filtrado por 2026"],
    ["/transactions?categoryId=gone&year=2026", "Filtrado por una categoría que ya no existe · 2026"],
  ])("%s reads %s", async (url, text) => {
    renderAt(url);
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it("is not shown without a drill-down, even with an account filter", async () => {
    renderAt("/transactions?accountId=a1");
    await screen.findByText("Aún no hay transacciones");
    expect(screen.queryByText(/^Filtrado por/)).toBeNull();
    expect(screen.queryByRole("button", { name: "Quitar filtro" })).toBeNull();
  });

  it("Quitar filtro drops the category and the period, keeps the account, and focuses the title", async () => {
    const history = renderAt("/transactions?accountId=a1&categoryId=g1&month=2026-11");
    await screen.findByText("Filtrado por Comida · noviembre 2026");
    const clear = await lineClear();
    act(() => fireEvent.click(clear));
    await waitFor(() => expect(screen.queryByText(/^Filtrado por/)).toBeNull());
    expect(history.location.search).toContain("accountId=a1");
    expect(history.location.search).not.toContain("categoryId");
    expect(history.location.search).not.toContain("month");
    await waitFor(() => expect(screen.getByRole("heading", { name: "Transacciones" })).toHaveFocus());
    expect(api.tx.list).toHaveBeenLastCalledWith({ view: "combined", accountId: "a1", limit: 100, cursor: null });
  });

  it("DEC-65: Quitar filtro replaces the history entry, so Back goes to the page the user came from", async () => {
    const history = renderAt("/transactions?categoryId=g1&month=2026-11", "/calendar");
    await screen.findByText("Filtrado por Comida · noviembre 2026");
    const clear = await lineClear();
    act(() => fireEvent.click(clear));
    await waitFor(() => expect(screen.queryByText(/^Filtrado por/)).toBeNull());
    expect(history.location.search).toBe("");
    act(() => history.back());
    await waitFor(() => expect(history.location.pathname).toBe("/calendar"));
  });

  it("DEC-65: after an account was chosen on the drill-down, Back returns to the drill-down", async () => {
    const history = renderAt("/transactions?categoryId=g1&month=2026-11", "/calendar");
    await screen.findByText("Filtrado por Comida · noviembre 2026");
    const accounts = screen.getByLabelText("Filtrar por cuenta");
    await within(accounts).findByRole("option", { name: "Corriente Prueba" });
    fireEvent.change(accounts, { target: { value: "a1" } });
    await waitFor(() => expect(history.location.search).toContain("accountId=a1"));
    const clear = await lineClear();
    act(() => fireEvent.click(clear));
    await waitFor(() => expect(history.location.search).toBe("?accountId=a1"));
    act(() => history.back());
    await waitFor(() => expect(history.location.search).toBe("?categoryId=g1&month=2026-11"));
  });

  it("DEC-66: the title takes focus without a focus ring", async () => {
    renderAt("/transactions?categoryId=g1");
    await screen.findByText("Filtrado por Comida");
    const title = screen.getByRole("heading", { name: "Transacciones" });
    expect(title).toHaveClass("focus-visible:outline-hidden"); // forced-colors draws one only while focused
    expect(title.className).not.toMatch(/ring/);
  });

  it("choosing an account narrows within the drill-down; the line stays", async () => {
    const history = renderAt("/transactions?categoryId=g1&month=2026-11");
    await screen.findByText("Filtrado por Comida · noviembre 2026");
    const accounts = screen.getByLabelText("Filtrar por cuenta");
    await within(accounts).findByRole("option", { name: "Ahorro Prueba" });
    fireEvent.change(accounts, { target: { value: "a2" } });
    await waitFor(() => expect(history.location.search).toContain("accountId=a2"));
    expect(history.location.search).toContain("categoryId=g1");
    expect(screen.getByText("Filtrado por Comida · noviembre 2026")).toBeInTheDocument();
    await waitFor(() =>
      expect(api.tx.list).toHaveBeenLastCalledWith(
        expect.objectContaining({ accountId: "a2", categoryId: "g1", from: "2026-11-01", to: "2026-11-30" }),
      ),
    );
  });

  it("is plain information: no alert or live region", async () => {
    renderAt("/transactions?categoryId=g1");
    const line = await screen.findByText("Filtrado por Comida");
    expect(line.closest("[role=alert],[role=status],[aria-live]")).toBeNull();
  });

  // F1/F2, F3, F11: an id the answering trees don't hold, while another tree can't answer, is
  // "una categoría", never "ya no existe"; the period and Quitar filtro stay.
  it.each([
    ["expense INTERNAL", "g1", { expense: fail("INTERNAL") }],
    ["expense NOT_IMPLEMENTED", "g1", { expense: fail("NOT_IMPLEMENTED") }],
    ["income INTERNAL, id not in expense", "i1", { income: fail("INTERNAL") }],
    ["both NOT_IMPLEMENTED", "g1", { expense: fail("NOT_IMPLEMENTED"), income: fail("NOT_IMPLEMENTED") }],
  ] as const)("a tree that can't answer (%s) still shows the period and Quitar filtro", async (_, id, answers) => {
    treesAnswer(answers);
    renderAt(`/transactions?categoryId=${id}&month=2026-11`);
    expect(await screen.findByText("Filtrado por una categoría · noviembre 2026")).toBeInTheDocument();
    expect(await lineClear()).toBeInTheDocument();
    expect(screen.queryByText(/ya no existe/)).toBeNull();
  });

  // F5, F4, F7: while either tree is still loading the whole line waits, period included, so
  // it never says something the tree is about to contradict.
  it.each([
    ["expense loading", "g1", "expense", {}, "Filtrado por Comida · noviembre 2026"],
    ["income loading, id not in expense", "i1", "income", {}, "Filtrado por Sueldo · noviembre 2026"],
    ["expense loading, income failed", "g1", "expense", { income: fail("INTERNAL") }, "Filtrado por Comida · noviembre 2026"],
  ] as const)("waits while a tree loads (%s)", async (_, id, slow, others, settled) => {
    let answer!: (v: unknown) => void;
    treesAnswer({ ...others, [slow]: () => new Promise((r) => (answer = r)) });
    renderAt(`/transactions?categoryId=${id}&month=2026-11`);
    await screen.findByText("No hay movimientos con este filtro.");
    expect(screen.queryByText(/^Filtrado por/)).toBeNull();
    act(() => answer(trees[slow]));
    expect(await screen.findByText(settled)).toBeInTheDocument();
  });

  it("F5: a failed tree being fetched again keeps the line it had", async () => {
    let calls = 0;
    treesAnswer({ expense: () => (++calls === 1 ? fail("INTERNAL")() : new Promise(() => {})) });
    renderAt("/transactions?categoryId=g1&month=2026-11");
    await screen.findByText("Filtrado por una categoría · noviembre 2026");
    act(() => void client.refetchQueries());
    await waitFor(() => expect(expenseCalls()).toBe(2));
    expect(screen.getByText("Filtrado por una categoría · noviembre 2026")).toBeInTheDocument();
  });

  it("F6: a failed refetch keeps naming the category from the tree it already has", async () => {
    let calls = 0;
    treesAnswer({ expense: () => (++calls === 1 ? Promise.resolve(trees.expense) : fail("INTERNAL")()) });
    const history = renderAt("/transactions?categoryId=g1&month=2026-11");
    await screen.findByText("Filtrado por Comida · noviembre 2026");
    await act(() => client.refetchQueries());
    expect(expenseCalls()).toBe(2);
    expect(client.getQueryState(["categories", "tree", "expense"])?.status).toBe("error");
    // An account choice re-renders the page over the failed tree.
    const accounts = screen.getByLabelText("Filtrar por cuenta");
    fireEvent.change(accounts, { target: { value: "a2" } });
    await waitFor(() => expect(history.location.search).toContain("accountId=a2"));
    expect(screen.getByText("Filtrado por Comida · noviembre 2026")).toBeInTheDocument();
  });

  it.each(["day=2026-11-12", "year=2026"])("F6: Quitar filtro drops a %s period too", async (period) => {
    const history = renderAt(`/transactions?accountId=a1&${period}`);
    const clear = await lineClear();
    act(() => fireEvent.click(clear));
    await waitFor(() => expect(screen.queryByText(/^Filtrado por/)).toBeNull());
    expect(history.location.search).toBe("?accountId=a1");
  });
});
