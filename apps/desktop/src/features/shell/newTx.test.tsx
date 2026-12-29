// ⌘N, a new transaction from anywhere (MASTER §5 Keyboard, Design/DEC-1003, DEC-1035), through the App.
import { StrictMode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import App from "@/App";
import { account, renderApp, testQueryClient, withHousehold } from "@/acceptance/harness";
import { deferred, never, txPage, txRow } from "@/acceptance/m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  category: { tree: vi.fn() },
  tx: { list: vi.fn(), get: vi.fn() },
  recurring: { list: vi.fn(), sinceLastRun: vi.fn() },
  fx: { list: vi.fn() },
}));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

beforeEach(() => {
  localStorage.clear();
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1")]);
  api.category.tree.mockResolvedValue([]);
  api.tx.list.mockResolvedValue(txPage(txRow("t1", "Fila Prueba"), txRow("t2", "Otra Prueba")));
  api.fx.list.mockImplementation(never);
});
afterEach(() => vi.resetAllMocks());

const cmdN = (target: Element = document.activeElement ?? document.body, init = {}) =>
  fireEvent.keyDown(target, { key: "n", metaKey: true, ...init });
const title = (name: string) => screen.findByRole("heading", { level: 2, name });
const nuevo = () => screen.getByRole("button", { name: "Nuevo" });
const newTx = () => screen.findByRole("dialog", { name: "Nueva transacción" });
const closed = () => waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
/** Lets navigation, reads and effects run: what must not appear has had its chance. */
const settle = () => act(() => new Promise<void>((r) => setTimeout(r, 50)));
/** Transacciones, once "Nuevo" can be pressed. */
const ready = async () => {
  await screen.findByText("Fila Prueba");
  await waitFor(() => expect(nuevo()).toBeEnabled());
};

describe("⌘N in Transacciones", () => {
  it("opens the dialog as Nuevo does, keeps the filter, and stops the key", async () => {
    const history = createMemoryHistory({ initialEntries: ["/transactions?accountId=a1"] });
    renderApp("", testQueryClient(), history);
    await ready();
    expect(cmdN(document.body)).toBe(false); // prevented
    await newTx();
    expect(history.location.href).toContain("accountId=a1");
    expect(history.length).toBe(1);
  });

  it("a cancel gives focus back to the row that had it, else to Nuevo (§7.3 R11)", async () => {
    renderApp("/transactions");
    await ready();
    const row = screen.getByText("Otra Prueba").closest<HTMLElement>("[data-row-id]")!;
    const nuevo_ = nuevo(); // a dialog hides the page from queries by role
    act(() => row.focus());
    cmdN();
    fireEvent.click(within(await newTx()).getByRole("button", { name: "Cancelar" }));
    await closed();
    await waitFor(() => expect(row).toHaveFocus());

    // Nothing, the page's title, or Nuevo itself (where a first cancel leaves it) had it. The list
    // may be scrolled: it keeps its place.
    for (const from of [document.body, await title("Transacciones"), nuevo_]) {
      act(() => (document.activeElement as HTMLElement).blur());
      act(() => from.focus());
      cmdN(from);
      const dialog = await newTx();
      const focus = vi.spyOn(nuevo_, "focus");
      fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
      await closed();
      await waitFor(() => expect(nuevo()).toHaveFocus());
      expect(focus.mock.calls).toEqual([[{ preventScroll: true }]]);
      focus.mockRestore();
    }
  });

  it("opens nothing while the list is not available, as Nuevo", async () => {
    api.tx.list.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
    renderApp("/transactions");
    await screen.findByText("Aún no disponible");
    expect(nuevo()).toBeDisabled();
    cmdN(document.body);
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("does nothing, and lets the key through, under a dialog, a menu or a field; never a second dialog", async () => {
    renderApp("/transactions");
    await ready();
    for (const held of [
      <div key="m" role="menu" />,
      <div key="a" role="alertdialog" aria-label="x" />,
      <input key="i" aria-label="campo" />,
      <textarea key="t" aria-label="campo" />,
    ]) {
      const layer = render(held);
      expect(cmdN(layer.container.firstElementChild!)).toBe(true);
      await settle();
      expect(screen.queryByRole("dialog")).toBeNull();
      layer.unmount();
    }
    cmdN(document.body);
    cmdN(document.body);
    const dialog = await newTx();
    expect(cmdN(within(dialog).getAllByRole("combobox")[0]!)).toBe(true);
    await settle();
    expect(screen.getAllByRole("dialog")).toEqual([dialog]);
  });

  it.each([{ shiftKey: true }, { ctrlKey: true }, { altKey: true }, { metaKey: false }, { repeat: true }])(
    "%o is another key",
    async (init) => {
      renderApp("/transactions");
      await ready();
      expect(cmdN(document.body, init)).toBe(true);
      await settle();
      expect(screen.queryByRole("dialog")).toBeNull();
    },
  );
});

describe("⌘N from another page (DEC-1035)", () => {
  it("goes to Transacciones with no filter and opens it there; a cancel focuses Nuevo; Back and Forward open nothing", async () => {
    const history = createMemoryHistory({ initialEntries: ["/rates"] });
    renderApp("", testQueryClient(), history);
    await title("Tasas de cambio");
    const link = screen.getByRole("link", { name: "Tasas de cambio" });
    act(() => link.focus());
    cmdN();
    const dialog = await newTx();
    expect(history.location.href).toBe("/transactions");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await closed();
    await waitFor(() => expect(nuevo()).toHaveFocus());

    act(() => history.back());
    await title("Tasas de cambio");
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
    act(() => history.forward());
    await ready();
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a reload on that entry opens nothing", async () => {
    const history = createMemoryHistory({ initialEntries: ["/rates"] });
    const first = renderApp("", testQueryClient(), history);
    await title("Tasas de cambio");
    cmdN(document.body);
    await newTx();
    first.unmount();
    renderApp("", testQueryClient(), createMemoryHistory({ initialEntries: [history.location.href] }));
    await ready();
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("waits for what Nuevo waits for; leaving before that drops it", async () => {
    const tree = deferred<[]>();
    api.category.tree.mockReturnValue(tree.promise);
    const history = createMemoryHistory({ initialEntries: ["/rates"] });
    renderApp("", testQueryClient(), history);
    await title("Tasas de cambio");
    cmdN(document.body);
    await screen.findByText("Fila Prueba");
    expect(nuevo()).toBeDisabled();
    expect(screen.queryByRole("dialog")).toBeNull();

    fireEvent.click(screen.getByRole("link", { name: "Tasas de cambio" }));
    await title("Tasas de cambio");
    await act(async () => tree.resolve([]));
    fireEvent.click(screen.getByRole("link", { name: "Transacciones" }));
    await ready();
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("opens once its lists answer, one dialog, under StrictMode too", async () => {
    const tree = deferred<[]>();
    api.category.tree.mockReturnValue(tree.promise);
    render(
      <StrictMode>
        <QueryClientProvider client={testQueryClient()}>
          <App history={createMemoryHistory({ initialEntries: ["/rates"] })} />
        </QueryClientProvider>
      </StrictMode>,
    );
    await title("Tasas de cambio");
    cmdN(document.body);
    await screen.findByText("Fila Prueba");
    await act(async () => tree.resolve([]));
    await newTx();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("another navigation right after it wins, and nothing opens later", async () => {
    const history = createMemoryHistory({ initialEntries: ["/rates"] });
    renderApp("", testQueryClient(), history);
    await title("Tasas de cambio");
    cmdN(document.body);
    fireEvent.click(screen.getByRole("link", { name: "Ajustes" }));
    await waitFor(() => expect(history.location.pathname).toBe("/settings"));
    await settle();
    fireEvent.click(screen.getByRole("link", { name: "Transacciones" }));
    await ready();
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("a row opened while it waits wins", async () => {
    const tree = deferred<[]>();
    api.category.tree.mockReturnValue(tree.promise);
    api.tx.get.mockImplementation(never);
    renderApp("/rates");
    await title("Tasas de cambio");
    cmdN(document.body);
    fireEvent.click((await screen.findByText("Fila Prueba")).closest("[data-row-id]")!);
    await act(async () => tree.resolve([]));
    await settle();
    expect(api.tx.get).toHaveBeenCalledWith("t1");
    expect(screen.queryByRole("dialog")).toBeNull(); // the row's own waits for its answer
  });

  it("something else opened meanwhile wins: no second dialog", async () => {
    const tree = deferred<[]>();
    api.category.tree.mockReturnValue(tree.promise);
    renderApp("/rates");
    await title("Tasas de cambio");
    cmdN(document.body);
    await screen.findByText("Fila Prueba");
    fireEvent.click(screen.getByRole("button", { name: "Nueva cuenta" }));
    const other = await screen.findByRole("dialog");
    await act(async () => tree.resolve([]));
    await settle();
    expect(screen.getAllByRole("dialog")).toEqual([other]);
    fireEvent.click(within(other).getByRole("button", { name: "Cancelar" }));
    await closed();
    await settle();
    expect(screen.queryByRole("dialog")).toBeNull();
  });
});
