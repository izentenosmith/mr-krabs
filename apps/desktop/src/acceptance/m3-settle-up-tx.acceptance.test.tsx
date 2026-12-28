// M3 U3 acceptance — Transacciones' settlement and reimbursement rows and `/transactions?entryId=`
// (brief AC11/AC12; pages/transactions.md "Settlement or reimbursement", "Opening one entry by id";
// N-202, DEC-242). Through the whole App against a mocked `api`. `reimbursedParticipantId` is
// DEC-242's field, in K2's bindings. Synthetic data.
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { StrictMode } from "react";
import { QueryClientProvider } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { toast } from "sonner";
import { ApiError, type TxDetailDto, type TxRowDto } from "@mr-krabs/api-client";

import App from "@/App";
import i18n from "@/i18n";

import { account, renderApp, testQueryClient } from "./harness";
import { deferred, twoMembers, txPage, txRow } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  category: { tree: vi.fn() },
  participant: { list: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (display: string) => ({ minor: "7", currency: "CLP", display });

const accounts = [
  account("a-me", "Corriente Persona", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" }),
  account("a-pa", "Corriente Pareja", "checking", "$1", { scope: "personal", ownerMemberId: "m-2" }),
  account("r-me", "Por cobrar", "other_asset", "$1", { scope: "personal", ownerMemberId: "m-1", systemRole: "receivable" }),
];

const settlementRow = txRow("st1", "Pago entre miembros", {
  kind: "transfer",
  accountId: "a-pa",
  accountName: "Corriente Pareja",
  counterAccountId: "a-me",
  counterAccountName: "Corriente Persona",
  categoryId: null,
  categoryName: null,
  amount: money("$15.000"),
  isSettlement: true,
});
/** DEC-242: a reimbursement is `isSettlement: false` and carries `reimbursedParticipantId`. */
const reimbursementRow = txRow("rb1", "Reembolso de Amiga Prueba", {
  kind: "transfer",
  accountId: "r-me",
  accountName: "Por cobrar",
  counterAccountId: "a-me",
  counterAccountName: "Corriente Persona",
  categoryId: null,
  categoryName: null,
  amount: money("$18.000"),
  isSettlement: false,
  reimbursedParticipantId: "p-1",
} as Partial<TxRowDto>);
const plainTransfer = txRow("tr1", "Traspaso Prueba", {
  kind: "transfer",
  accountId: "a-me",
  accountName: "Corriente Persona",
  counterAccountId: "a-pa",
  counterAccountName: "Corriente Pareja",
  categoryId: null,
  categoryName: null,
  amount: money("$1.000"),
});
const expenseRow = txRow("ex1", "Supermercado Prueba");

const baseDetail = {
  memo: "",
  categoryId: null,
  status: "cleared",
  deleted: false,
  recurringRuleId: null,
  installment: null,
  toAmount: null,
  payerMemberId: null,
  attributedMemberId: null,
  split: null,
} as const;
const settlementDetail: TxDetailDto = {
  ...baseDetail,
  id: "st1",
  kind: "transfer",
  date: "2026-12-18",
  description: "Pago entre miembros",
  accountId: "a-pa",
  toAccountId: "a-me",
  amount: money("$15.000"),
  isSettlement: true,
};
const reimbursementDetail = {
  ...baseDetail,
  id: "rb1",
  kind: "transfer",
  date: "2026-12-21",
  description: "Reembolso de Amiga Prueba",
  accountId: "r-me",
  toAccountId: "a-me",
  amount: money("$18.000"),
  isSettlement: false,
  reimbursedParticipantId: "p-1",
} as TxDetailDto;
const expenseDetail: TxDetailDto = {
  ...baseDetail,
  id: "ex1",
  kind: "expense",
  date: "2026-12-20",
  description: "Supermercado Prueba",
  accountId: "a-me",
  categoryId: "c1",
  toAccountId: null,
  amount: money("$45.990"),
  isSettlement: false,
};
const details: Record<string, TxDetailDto> = { st1: settlementDetail, rb1: reimbursementDetail, ex1: expenseDetail };

const rowOf = (name: RegExp) => screen.findByRole("row", { name });
const nuevo = () => screen.getByRole("button", { name: "Nuevo" });

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 23, 12));
  toast.dismiss();
  localStorage.clear();
  void i18n.changeLanguage("es-CL");
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.account.list.mockResolvedValue(accounts);
  api.category.tree.mockResolvedValue([{ id: "c1", parentId: null, kind: "expense", name: "Supermercado", icon: null, isArchived: false, sortOrder: 0, children: [] }]);
  api.participant.list.mockResolvedValue([{ id: "p-1", name: "Amiga Prueba", inUse: true }]);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.tx.list.mockResolvedValue(txPage(settlementRow, reimbursementRow, plainTransfer, expenseRow));
  api.tx.get.mockImplementation((id: string) => (details[id] ? Promise.resolve(details[id]) : Promise.reject(new ApiError("NOT_FOUND", "gone"))));
  api.tx.delete.mockResolvedValue(null);
});
afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

describe("M3 U3 — Transacciones: settlements, reimbursements and ?entryId= (REQ-215)", () => {
  it("AC11 a settlement row is a muted transfer with HandCoins (not ⇄), no sign, Rust's description; it opens the read-only summary (Eliminar + Cerrar)", async () => {
    renderApp("/transactions");
    const row = await rowOf(/Pago entre miembros/);
    expect(row.querySelector("svg.lucide-hand-coins")).not.toBeNull();
    expect(row).not.toHaveTextContent("⇄");
    const amount = within(row).getByText("$15.000");
    expect(amount).toHaveClass("text-muted-foreground");
    expect(row).not.toHaveTextContent(/[+−-]\$15\.000/);
    // Contrast: an ordinary transfer keeps ⇄ and no HandCoins.
    const plain = await rowOf(/Traspaso Prueba/);
    expect(plain.querySelector("svg.lucide-hand-coins")).toBeNull();

    fireEvent.click(row);
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.")).toBeInTheDocument();
    expect(d.queryByRole("textbox")).toBeNull();
    expect(d.queryByRole("button", { name: "Guardar" })).toBeNull();
    expect(d.getByRole("button", { name: "Eliminar" })).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Cerrar" })).toBeInTheDocument();

    // Contrast: an ordinary expense still opens the editable dialog.
    fireEvent.click(d.getByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(await rowOf(/Supermercado Prueba/));
    expect(await within(await screen.findByRole("dialog")).findByRole("button", { name: "Guardar" })).toBeInTheDocument();
  });

  it("AC11 a reimbursement row (reimbursedParticipantId, isSettlement false) reads 'Reembolso de {nombre}' with HandCoins and opens the read-only summary", async () => {
    api.tx.list.mockResolvedValue(txPage({ ...reimbursementRow, description: "" } as TxRowDto, expenseRow));
    renderApp("/transactions");
    const row = await rowOf(/Reembolso de Amiga Prueba/);
    expect(row.querySelector("svg.lucide-hand-coins")).not.toBeNull();
    expect(within(row).getByText("$18.000")).toHaveClass("text-muted-foreground");
    fireEvent.click(row);
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.")).toBeInTheDocument();
    expect(d.queryByRole("textbox")).toBeNull();
    expect(d.getByRole("button", { name: "Eliminar" })).toBeInTheDocument();
  });

  it("AC12 ?entryId= opens that entry's dialog at once: title 'Movimiento' then the entry's own in the same node, body Cargando… aria-busy, focus on the title once", async () => {
    const get = deferred<TxDetailDto>();
    api.tx.get.mockImplementationOnce(() => get.promise);
    renderApp("/transactions?entryId=st1");
    const dialog = await screen.findByRole("dialog");
    const heading = within(dialog).getByText("Movimiento");
    expect(within(dialog).getByText("Cargando…")).toBeInTheDocument();
    expect(dialog.querySelector('[aria-busy="true"]')).not.toBeNull();
    await waitFor(() => expect(heading).toHaveFocus());
    expect(heading).toHaveAttribute("tabindex", "-1");
    await act(async () => get.resolve(settlementDetail));
    await within(dialog).findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.");
    expect(heading.isConnected).toBe(true); // never replaced
    expect(heading).not.toHaveTextContent(/^Movimiento$/);
    expect(heading).toHaveFocus(); // does not move when the body renders
    expect(api.tx.get).toHaveBeenCalledWith("st1");
  });

  it("AC12 an editable entry by id opens its edit dialog with focus on its title", async () => {
    renderApp("/transactions?entryId=ex1");
    const dialog = await screen.findByRole("dialog");
    expect(await within(dialog).findByRole("button", { name: "Guardar" })).toBeInTheDocument();
    expect(within(dialog).getByRole("heading")).toHaveFocus();
  });

  it("AC12 closing removes the param, replacing history (R12), and focuses Nuevo", async () => {
    const history = createMemoryHistory({ initialEntries: ["/settle-up", "/transactions?entryId=st1"], initialIndex: 1 });
    renderApp("/transactions?entryId=st1", testQueryClient(), history);
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(await d.findByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(history.location.search).not.toContain("entryId"));
    expect(history.location.pathname).toBe("/transactions");
    await waitFor(() => expect(nuevo()).toHaveFocus());
    act(() => history.back());
    await waitFor(() => expect(history.location.pathname).toBe("/settle-up")); // replaced, not pushed
  });

  it("AC12 an unknown id (NOT_FOUND) closes the dialog, removes the param, toast.error 'No se encontró el movimiento.', focuses Nuevo", async () => {
    const history = createMemoryHistory({ initialEntries: ["/transactions?entryId=zz"] });
    const error = vi.spyOn(toast, "error");
    renderApp("/transactions?entryId=zz", testQueryClient(), history);
    await waitFor(() => expect(error).toHaveBeenCalledWith("No se encontró el movimiento."));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(history.location.search).not.toContain("entryId");
    await waitFor(() => expect(nuevo()).toHaveFocus());
  });

  it("AC12 R9: a tx_get answer after the user opened another dialog is dropped", async () => {
    const get = deferred<TxDetailDto>();
    api.tx.get.mockImplementation((id: string) => (id === "st1" ? get.promise : Promise.resolve(details[id]!)));
    renderApp("/transactions?entryId=st1");
    await screen.findByRole("dialog");
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(await rowOf(/Supermercado Prueba/));
    const d = within(await screen.findByRole("dialog"));
    await d.findByRole("button", { name: "Guardar" });
    await act(async () => get.resolve(settlementDetail));
    expect(d.queryByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.")).toBeNull();
    expect(screen.getAllByRole("dialog")).toHaveLength(1);
  });

  it("AC12 R9: a tx_get answer after the user left the page is dropped (no dialog on the next page)", async () => {
    const get = deferred<TxDetailDto>();
    api.tx.get.mockImplementationOnce(() => get.promise);
    const history = createMemoryHistory({ initialEntries: ["/transactions?entryId=st1"] });
    renderApp("/transactions?entryId=st1", testQueryClient(), history);
    await screen.findByRole("dialog");
    act(() => history.push("/net-worth"));
    await waitFor(() => expect(history.location.pathname).toBe("/net-worth"));
    await act(async () => get.resolve(settlementDetail));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("AC12 R9 (F1, F27): a tx_get answer after the user closed the loading dialog is dropped: nothing reopens", async () => {
    const get = deferred<TxDetailDto>();
    api.tx.get.mockImplementation((id: string) => (id === "st1" ? get.promise : Promise.resolve(details[id]!)));
    renderApp("/transactions?entryId=st1");
    await screen.findByRole("dialog");
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await act(async () => get.resolve(settlementDetail));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("AC12 R9 (F1): a NOT_FOUND after the user closed the loading dialog shows no toast", async () => {
    const get = deferred<TxDetailDto>();
    api.tx.get.mockImplementation(() => get.promise);
    const error = vi.spyOn(toast, "error");
    renderApp("/transactions?entryId=gone");
    await screen.findByRole("dialog");
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await act(async () => get.reject(new ApiError("NOT_FOUND", "not found")));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(error).not.toHaveBeenCalled();
  });

  it("AC12 (F2): under React StrictMode the entry opened by id shows once tx_get answers", async () => {
    render(
      <StrictMode>
        <QueryClientProvider client={testQueryClient()}>
          <App history={createMemoryHistory({ initialEntries: ["/transactions?entryId=st1"] })} />
        </QueryClientProvider>
      </StrictMode>,
    );
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.")).toBeInTheDocument();
  });

  it("AC12 (F13): saving an entry opened by id focuses its row once the list refetches, not Nuevo", async () => {
    api.tx.update.mockImplementation((id: string) => Promise.resolve({ id }));
    renderApp("/transactions?entryId=ex1");
    const d = within(await screen.findByRole("dialog"));
    const save = await d.findByRole("button", { name: "Guardar" });
    vi.setSystemTime(Date.now() + 1000); // the refetch lands later than the first load
    fireEvent.click(save);
    await waitFor(() => expect(api.tx.update).toHaveBeenCalled());
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const row = await rowOf(/Supermercado Prueba/);
    await waitFor(() => expect(row).toHaveFocus());
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(row).toHaveFocus();
  });

  it("AC12 (F13): deleting an entry opened by id focuses the next row, not Nuevo", async () => {
    renderApp("/transactions?entryId=st1");
    const d = within(await screen.findByRole("dialog"));
    api.tx.list.mockResolvedValue(txPage(reimbursementRow, plainTransfer, expenseRow));
    const del = await d.findByRole("button", { name: "Eliminar" });
    vi.setSystemTime(Date.now() + 1000); // the refetch lands later than the first load
    fireEvent.click(del);
    const confirm = await screen.findByRole("alertdialog").catch(() => null);
    if (confirm) fireEvent.click(within(confirm).getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.tx.delete).toHaveBeenCalled());
    const next = await rowOf(/Reembolso de Amiga Prueba|Amiga/);
    await waitFor(() => expect(next).toHaveFocus());
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(next).toHaveFocus();
  });

  it("AC12 (F17, F18): the shell's title becomes the entry's own title, and a settlement's summary lists Desde, Hacia, Monto and Fecha", async () => {
    renderApp("/transactions?entryId=st1");
    const dialog = await screen.findByRole("dialog");
    const d = within(dialog);
    await d.findByRole("button", { name: "Cerrar" });
    expect(d.getByRole("heading")).toHaveTextContent(/^Editar transacción$/);
    const terms = d.getAllByRole("term").map((el) => el.textContent);
    const defs = d.getAllByRole("definition").map((el) => el.textContent);
    expect(terms.slice(0, 4)).toEqual(["Desde", "Hacia", "Monto", "Fecha"]);
    expect(defs.slice(0, 3)).toEqual(["Corriente Pareja", "Corriente Persona", "$15.000"]);
  });
});

describe("M3 U3 — Transacciones: a settlement without a description (Q-4, K2 A-1)", () => {
  it("AC11 a settlement Rust sent with no description reads 'Pago entre miembros' (en 'Payment between members'); an ordinary transfer without one stays blank", async () => {
    const blankTransfer = { ...plainTransfer, id: "tr2", description: "" } as TxRowDto;
    api.tx.list.mockResolvedValue(txPage({ ...settlementRow, description: "" } as TxRowDto, blankTransfer, expenseRow));
    renderApp("/transactions");
    const row = await rowOf(/Pago entre miembros/);
    expect(row.querySelector("svg.lucide-hand-coins")).not.toBeNull();
    // Contrast: the fallback is a settlement's alone; a blank transfer gets no copy.
    const rows = screen.getAllByRole("row");
    const transfer = rows.find((r) => r.textContent?.includes("Corriente Persona") && !r.querySelector("svg.lucide-hand-coins") && r !== row);
    expect(transfer).toBeDefined();
    expect(transfer).not.toHaveTextContent("Pago entre miembros");

    await act(async () => i18n.changeLanguage("en"));
    expect(await rowOf(/Payment between members/)).toBeInTheDocument();
  });
});

describe("DEC-273 — Transacciones: a shared expense without a description (U3 F48, F50)", () => {
  const cellText = (row: HTMLElement) => within(row).getAllByRole("cell")[1]!.textContent ?? "";

  it("AC1 a shared row Rust sent with no description reads 'Gasto compartido' (en 'Shared expense'), before its shared mark", async () => {
    const shared = txRow("sh1", "", { isShared: true, payerMemberId: "m-1", amount: money("−$30.000") });
    api.tx.list.mockResolvedValue(txPage(shared, expenseRow));
    renderApp("/transactions");
    const row = await rowOf(/\$30\.000/);
    expect(cellText(row)).toMatch(/^Gasto compartido/);

    await act(async () => i18n.changeLanguage("en"));
    await waitFor(() => expect(cellText(row)).toMatch(/^Shared expense/));
  });

  it("AC1 contrast (F50): a blank expense that is not shared and a blank ordinary transfer get no copy; a typed shared description shows as typed", async () => {
    const blankExpense = txRow("bx1", "", { amount: money("−$11.111") });
    const blankTransfer = { ...plainTransfer, id: "tr3", description: "", amount: money("$22.222") } as TxRowDto;
    const typed = txRow("sh2", "Cena Prueba", { isShared: true, amount: money("−$33.333") });
    api.tx.list.mockResolvedValue(txPage(blankExpense, blankTransfer, typed));
    renderApp("/transactions");
    expect(cellText(await rowOf(/\$11\.111/))).toBe("");
    expect(cellText(await rowOf(/\$22\.222/))).toBe("");
    expect(cellText(await rowOf(/\$33\.333/))).toMatch(/^Cena Prueba/);
  });
});
