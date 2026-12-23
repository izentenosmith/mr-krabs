// M9 E1 acceptance (REQ-906): the Transacciones "Exportar CSV…" control as approved in
// M9/DEC-913 (`design-system/mr-krabs/pages/transactions.md`, section "M9"). One test per
// criterion of the UI line of `.workflow/brief.md`, through what a user sees (roles, labels,
// text) on `TransactionsPage`; `@mr-krabs/api-client` is mocked at its public `api`.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";
import type { AccountSummaryDto, CategoryNodeDto, Page, TxRowDto } from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";
import i18n from "@/i18n";
import { chooseLens } from "@/features/lens/lens";

import { TransactionsPage, type TxFilter } from "./TransactionsPage";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  household: { create: vi.fn() },
  dialog: { openFile: vi.fn(), saveFile: vi.fn() },
  participant: { list: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  tx: {
    create: vi.fn(),
    get: vi.fn(),
    list: vi.fn(),
    update: vi.fn(),
    delete: vi.fn(),
    restore: vi.fn(),
    exportCsv: vi.fn(),
  },
  category: { tree: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

function summary(id: string, name: string): AccountSummaryDto {
  return {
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
      creditLimit: null,
      statementDay: null,
      dueDay: null,
      linkedAccountId: null,
      systemRole: null,
    },
    balance: { minor: "1", currency: "CLP", display: "$1" },
  };
}

const node = (id: string, kind: CategoryNodeDto["kind"], name: string): CategoryNodeDto => ({
  id,
  parentId: null,
  kind,
  name,
  icon: null,
  isArchived: false,
  sortOrder: 0,
  children: [],
});

function row(id: string): TxRowDto {
  return {
    id,
    date: "2026-11-20",
    kind: "expense",
    description: `Movimiento ${id}`,
    accountId: "a1",
    accountName: "Corriente Prueba",
    categoryId: "c1",
    categoryName: "Supermercado",
    counterAccountId: null,
    counterAccountName: null,
    amount: { minor: "-1000", currency: "CLP", display: "−$1.000" },
    status: "cleared",
    installments: null,
    payerMemberId: null,
    attributedMemberId: null,
    isShared: false,
    myShare: null,
    isSettlement: false,
  };
}

const page = (items: TxRowDto[]): Page<TxRowDto> => ({ items, nextCursor: null });

const PATH = "/Users/prueba/Documentos/movimientos.csv";

function deferred<T>() {
  let resolve!: (v: T) => void;
  let reject!: (e: unknown) => void;
  const promise = new Promise<T>((res, rej) => {
    resolve = res;
    reject = rej;
  });
  return { promise, resolve, reject };
}

// ---------- harness ----------

function renderPage(props: { accountId?: string; filter?: TxFilter; memberId?: string } = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  return render(
    <QueryClientProvider client={client}>
      <TransactionsPage
        accountId={props.accountId}
        filter={props.filter}
        memberId={props.memberId}
        onAccountIdChange={vi.fn()}
        onMemberIdChange={vi.fn()}
      />
      <Toaster />
    </QueryClientProvider>,
  );
}

async function exportButton() {
  const button = await screen.findByRole("button", { name: /Exportar CSV/ });
  await waitFor(() => expect(button).not.toHaveAttribute("aria-disabled", "true"));
  return button;
}

beforeEach(() => {
  vi.clearAllMocks();
  chooseLens("combined");
  api.account.list.mockResolvedValue([summary("a1", "Corriente Prueba")]);
  api.settings.get.mockResolvedValue({ budgetMode: "per_installment" });
  api.tx.list.mockResolvedValue(page([row("t1"), row("t2")]));
  api.category.tree.mockImplementation(async (q: { kind?: CategoryNodeDto["kind"] }) =>
    q.kind === "income" ? [node("c9", "income", "Sueldo")] : [node("c1", "expense", "Supermercado")],
  );
  api.dialog.saveFile.mockResolvedValue(PATH);
  api.tx.exportCsv.mockResolvedValue({ rows: 2 });
});

afterEach(async () => {
  toast.dismiss();
  chooseLens("combined");
  await i18n.changeLanguage("es-CL");
});

// ---------- criteria (M9/DEC-913) ----------

describe("E1 UI — Exportar CSV… (M9/DEC-913)", () => {
  it("U1 an outline button sits in the header after the account select and before Nuevo", async () => {
    renderPage();
    const button = await exportButton();
    const header = button.closest("header")!;
    const order = Array.from(header.querySelectorAll("select, button")).map(
      (el) => el.getAttribute("id") ?? el.textContent?.trim(),
    );
    expect(order.indexOf("tx-filter")).toBeLessThan(order.indexOf("Exportar CSV…"));
    expect(order.indexOf("Exportar CSV…")).toBeLessThan(order.indexOf("Nuevo"));
    expect(order[order.length - 1]).toBe("Nuevo");
  });

  it("U2 it saves through the dialog, exports the list's query and toasts the file name only", async () => {
    renderPage();
    const button = await exportButton();
    button.focus();
    fireEvent.click(button);
    await screen.findByText("Se exportaron 2 transacciones a movimientos.csv.");
    expect(api.dialog.saveFile).toHaveBeenCalledWith({
      defaultPath: "transacciones.csv",
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
    expect(api.tx.exportCsv).toHaveBeenCalledTimes(1);
    expect(api.tx.exportCsv).toHaveBeenCalledWith({ query: { view: "combined" }, path: PATH });
    expect(screen.queryByText(/\/Users\/prueba/)).toBeNull();
    expect(button).toHaveFocus();
  });

  it("U2b with a member filter the export sends the memberId the list sends, and an unknown one neither (F18)", async () => {
    const members = [
      { id: "m-1", displayName: "Ana Prueba", color: "member_a" as const },
      { id: "m-2", displayName: "Pedro Prueba", color: "member_b" as const },
    ];
    api.app.bootstrap.mockResolvedValue({ members, me: members[0] });
    api.participant.list.mockResolvedValue([]);
    for (const [memberId, sent] of [
      ["m-2", "m-2"],
      ["m-9", undefined],
    ] as const) {
      const { unmount } = renderPage({ memberId });
      await screen.findByRole("combobox", { name: "Miembro" });
      fireEvent.click(await exportButton());
      await waitFor(() => expect(api.tx.exportCsv).toHaveBeenCalledTimes(1));
      const exported = api.tx.exportCsv.mock.calls[0]![0].query;
      expect(exported.memberId).toBe(sent);
      const listed = api.tx.list.mock.calls.at(-1)![0];
      expect(listed.memberId).toBe(sent);
      unmount();
      api.tx.exportCsv.mockClear();
    }
  });

  it("U3 a cancelled save dialog sends nothing, toasts nothing and keeps focus", async () => {
    api.dialog.saveFile.mockResolvedValue(null);
    renderPage();
    const button = await exportButton();
    button.focus();
    fireEvent.click(button);
    await waitFor(() => expect(api.dialog.saveFile).toHaveBeenCalledTimes(1));
    await act(async () => {});
    expect(api.tx.exportCsv).not.toHaveBeenCalled();
    expect(screen.queryByText(/exportaron|exportó/)).toBeNull();
    expect(button).toHaveFocus();
  });

  it("U4 in flight it reads Exportando…, is aria-disabled + aria-busy, keeps focus, and a second click does nothing", async () => {
    const answer = deferred<{ rows: number }>();
    api.tx.exportCsv.mockReturnValue(answer.promise);
    renderPage();
    const button = await exportButton();
    button.focus();
    fireEvent.click(button);
    await waitFor(() => expect(button).toHaveTextContent("Exportando…"));
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).toHaveAttribute("aria-busy", "true");
    expect(button).not.toBeDisabled(); // never native `disabled` (R4)
    expect(button).toHaveFocus();
    fireEvent.click(button);
    expect(api.dialog.saveFile).toHaveBeenCalledTimes(1);
    expect(api.tx.exportCsv).toHaveBeenCalledTimes(1);
    await act(async () => answer.resolve({ rows: 2 }));
    await waitFor(() => expect(button).toHaveTextContent("Exportar CSV…"));
    expect(button).not.toHaveAttribute("aria-disabled", "true");
    expect(button).toHaveFocus();
  });

  it("U5 with no rows (empty list) the button is aria-disabled and a click does nothing", async () => {
    api.tx.list.mockResolvedValue(page([]));
    renderPage();
    await screen.findByText("Aún no hay transacciones");
    const button = screen.getByRole("button", { name: /Exportar CSV/ });
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).not.toBeDisabled();
    fireEvent.click(button);
    await act(async () => {});
    expect(api.dialog.saveFile).not.toHaveBeenCalled();
  });

  it("U5 while the list loads the button is aria-disabled", async () => {
    api.tx.list.mockReturnValue(new Promise(() => {}));
    renderPage();
    const button = await screen.findByRole("button", { name: /Exportar CSV/ });
    expect(button).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(button);
    await act(async () => {});
    expect(api.dialog.saveFile).not.toHaveBeenCalled();
  });

  it("U6 a refused path toasts the save copy; any other code toasts its generic copy; the button is ready again", async () => {
    api.tx.exportCsv.mockRejectedValueOnce(new ApiError("VALIDATION", "path", { path: "unwritable" }));
    renderPage();
    const button = await exportButton();
    fireEvent.click(button);
    await screen.findByText("No se pudo guardar el archivo. Elige otra carpeta o nombre.");
    await waitFor(() => expect(button).toHaveTextContent("Exportar CSV…"));
    api.tx.exportCsv.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    fireEvent.click(button);
    await screen.findByText("Algo salió mal. Intenta de nuevo.");
  });

  it("U7 one row says it in the singular", async () => {
    api.tx.exportCsv.mockResolvedValue({ rows: 1 });
    renderPage();
    fireEvent.click(await exportButton());
    await screen.findByText("Se exportó 1 transacción a movimientos.csv.");
  });

  it("U8 in English the copy and the proposed file name are English", async () => {
    await i18n.changeLanguage("en");
    renderPage();
    const button = await screen.findByRole("button", { name: /Export CSV/ });
    await waitFor(() => expect(button).not.toHaveAttribute("aria-disabled", "true"));
    fireEvent.click(button);
    await screen.findByText("Exported 2 transactions to movimientos.csv.");
    expect(api.dialog.saveFile).toHaveBeenCalledWith({
      defaultPath: "transactions.csv",
      filters: [{ name: "CSV", extensions: ["csv"] }],
    });
  });

  it("U9 it exports under the lens and every filter the list has, without paging", async () => {
    chooseLens("personal");
    const filter: TxFilter = { categoryId: "c1", from: "2026-11-01", to: "2026-11-30" };
    renderPage({ accountId: "a1", filter });
    fireEvent.click(await exportButton());
    await waitFor(() => expect(api.tx.exportCsv).toHaveBeenCalledTimes(1));
    const [{ query }] = api.tx.exportCsv.mock.calls[0] as [{ query: Record<string, unknown> }];
    expect(query).toEqual({ view: "personal", accountId: "a1", categoryId: "c1", from: "2026-11-01", to: "2026-11-30" });
    expect(query).not.toHaveProperty("cursor");
    expect(query).not.toHaveProperty("limit");
  });

  it("U10 an answer after leaving the page still toasts (R7, toast only)", async () => {
    const answer = deferred<{ rows: number }>();
    api.tx.exportCsv.mockReturnValue(answer.promise);
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    const view = render(
      <QueryClientProvider client={client}>
        <TransactionsPage onAccountIdChange={vi.fn()} />
      </QueryClientProvider>,
    );
    fireEvent.click(await exportButton());
    await waitFor(() => expect(api.tx.exportCsv).toHaveBeenCalledTimes(1));
    view.unmount();
    render(<Toaster />);
    await act(async () => answer.resolve({ rows: 2 }));
    await screen.findByText("Se exportaron 2 transacciones a movimientos.csv.");
  });
});
