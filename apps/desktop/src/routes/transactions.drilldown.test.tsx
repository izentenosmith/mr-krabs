// X-22 (pages/transactions.md "The filter line", DEC-61): a report drill-down says what it
// filters by, and "Quitar filtro" widens the list again, keeping the chosen account.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

import { ApiError } from "@mr-krabs/api-client";

import App from "@/App";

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

function renderAt(url: string) {
  const history = createMemoryHistory({ initialEntries: [url] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <App history={history} />
    </QueryClientProvider>,
  );
  return history;
}

describe("Transacciones drill-down filter line (X-22, DEC-61)", () => {
  it("names the category and the month", async () => {
    renderAt("/transactions?categoryId=g1&month=2026-11");
    expect(await screen.findByText("Filtrado por Comida · noviembre 2026")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Quitar filtro" })).toBeInTheDocument();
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
    act(() => fireEvent.click(screen.getByRole("button", { name: "Quitar filtro" })));
    await waitFor(() => expect(screen.queryByText(/^Filtrado por/)).toBeNull());
    expect(history.location.search).toContain("accountId=a1");
    expect(history.location.search).not.toContain("categoryId");
    expect(history.location.search).not.toContain("month");
    await waitFor(() => expect(screen.getByRole("heading", { name: "Transacciones" })).toHaveFocus());
    expect(api.tx.list).toHaveBeenLastCalledWith({ view: "combined", accountId: "a1", limit: 100, cursor: null });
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

  it.each(["INTERNAL", "NOT_IMPLEMENTED"] as const)(
    "F1/F2: a tree that can't answer (%s) still shows the period and Quitar filtro",
    async (code) => {
      api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
        kind === "expense" ? Promise.reject(new ApiError(code, "x")) : Promise.resolve(trees[kind]),
      );
      renderAt("/transactions?categoryId=g1&month=2026-11");
      expect(await screen.findByText("Filtrado por una categoría · noviembre 2026")).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "Quitar filtro" })).toBeInTheDocument();
      expect(screen.queryByText(/ya no existe/)).toBeNull(); // it may exist: the tree didn't say
    },
  );

  it("F5: while the trees load, a valid category is never called missing", async () => {
    let answer!: (v: unknown[]) => void;
    api.category.tree.mockImplementation(({ kind }: { kind: string }) =>
      kind === "expense" ? new Promise((r) => (answer = r)) : Promise.resolve(trees[kind]),
    );
    renderAt("/transactions?categoryId=g1&month=2026-11");
    await screen.findByText("Aún no hay transacciones");
    expect(screen.queryByText(/ya no existe/)).toBeNull();
    expect(screen.queryByText(/^Filtrado por\s*$/)).toBeNull();
    act(() => answer(trees.expense!));
    expect(await screen.findByText("Filtrado por Comida · noviembre 2026")).toBeInTheDocument();
  });

  it.each(["day=2026-11-12", "year=2026"])("F6: Quitar filtro drops a %s period too", async (period) => {
    const history = renderAt(`/transactions?accountId=a1&${period}`);
    const clear = await screen.findByRole("button", { name: "Quitar filtro" });
    act(() => fireEvent.click(clear));
    await waitFor(() => expect(screen.queryByText(/^Filtrado por/)).toBeNull());
    expect(history.location.search).toBe("?accountId=a1");
  });
});
