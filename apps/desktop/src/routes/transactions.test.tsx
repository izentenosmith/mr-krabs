// The /transactions route keeps the account filter in the URL (F5).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";

import App from "@/App";
import "@/acceptance/harness"; // an app that never locks

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  account: { list: vi.fn() },
  tx: { list: vi.fn() },
  category: { tree: vi.fn().mockResolvedValue([]) },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const account = (id: string, name: string) => ({
  account: {
    id,
    name,
    kind: "checking",
    currency: "CLP",
    scope: "household",
    ownerMemberId: null,
    visibility: "shared_full",
    institution: null,
    numberMask: null,
    isArchived: false,
    sortOrder: 0,
  },
  balance: { minor: "1", currency: "CLP", display: "$1" },
});

it("choosing an account writes accountId into the URL, and Todas removes it", async () => {
  api.app.bootstrap.mockResolvedValue({
    household: { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
    members: [],
    me: null,
    settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
    schemaVersion: 3,
  });
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba"), account("a2", "Ahorro Prueba")]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  const history = createMemoryHistory({ initialEntries: ["/transactions"] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <App history={history} />
    </QueryClientProvider>,
  );
  const filter = await screen.findByLabelText("Filtrar por cuenta");
  await within(filter).findByRole("option", { name: "Ahorro Prueba" });
  fireEvent.change(filter, { target: { value: "a2" } });
  await waitFor(() => expect(history.location.search).toContain("accountId=a2"));
  await waitFor(() =>
    expect(api.tx.list).toHaveBeenLastCalledWith(expect.objectContaining({ accountId: "a2" })),
  );
  fireEvent.change(filter, { target: { value: "" } });
  await waitFor(() => expect(history.location.search).not.toContain("accountId"));
});

function renderAt(url: string) {
  api.app.bootstrap.mockResolvedValue({
    household: { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
    members: [],
    me: null,
    settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
    schemaVersion: 3,
  });
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba"), account("a2", "Ahorro Prueba")]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  const history = createMemoryHistory({ initialEntries: [url] });
  render(
    <QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false } } })}>
      <App history={history} />
    </QueryClientProvider>,
  );
  return history;
}

it("a drill-down link filters tx_list by category and the month's civil days", async () => {
  api.tx.list.mockClear();
  renderAt("/transactions?categoryId=c9&month=2028-02");
  await waitFor(() =>
    expect(api.tx.list).toHaveBeenLastCalledWith({
      view: "combined",
      categoryId: "c9",
      from: "2028-02-01",
      to: "2028-02-29",
      limit: 100,
      cursor: null,
    }),
  );
});

it("a day drill-down asks for that day only; a malformed period is ignored", async () => {
  api.tx.list.mockClear();
  renderAt("/transactions?day=2026-11-12&month=bad");
  await waitFor(() =>
    expect(api.tx.list).toHaveBeenLastCalledWith(
      expect.objectContaining({ from: "2026-11-12", to: "2026-11-12" }),
    ),
  );
  api.tx.list.mockClear();
  cleanupAndRender("/transactions?month=2026-13&year=2026");
  await waitFor(() =>
    expect(api.tx.list).toHaveBeenLastCalledWith(
      expect.objectContaining({ from: "2026-01-01", to: "2026-12-31" }),
    ),
  );
});

function cleanupAndRender(url: string) {
  cleanup();
  return renderAt(url);
}
it("an accountId the household doesn't have is dropped from the URL (F33)", async () => {
  const history = renderAt("/transactions?accountId=gone&categoryId=c9");
  const filter = await screen.findByLabelText("Filtrar por cuenta");
  await within(filter).findByRole("option", { name: "Ahorro Prueba" });
  await waitFor(() => expect(history.location.search).not.toContain("accountId"));
  expect(history.location.search).toContain("categoryId=c9");
  expect(filter).toHaveValue("");
  await waitFor(() =>
    expect(api.tx.list).toHaveBeenLastCalledWith(expect.not.objectContaining({ accountId: "gone" })),
  );
});

it("#31 F52: the Transacciones nav link is current on /transactions, with its search", async () => {
  renderAt("/transactions?accountId=a2");
  const nav = await screen.findByRole("navigation", { name: "Principal" });
  const link = within(nav).getByRole("link", { name: "Transacciones" });
  expect(link).toHaveAttribute("aria-current", "page");
  expect(link).toHaveAttribute("href", expect.stringContaining("/transactions"));
});
