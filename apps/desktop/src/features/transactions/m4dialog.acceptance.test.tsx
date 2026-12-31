// Acceptance tests for U1 (ui-cards-dialog, M4): the transaction dialog's "En cuotas" and
// "Cambio de moneda", their read-only summary (DEC-109), save focus (DEC-112) and list rows,
// one per criterion of the worktree's `.workflow/brief.md` (specs: pages/transactions.md at
// a940d86). Through `TransactionsPage` only; `@mr-krabs/api-client` is mocked at `api`.
// `TxRowDto.installments` / `fxAmounts` are K1's/F1's additive fields (Q-ui-cards-dialog-2 A).
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";
import type {
  AccountDto,
  AccountSummaryDto,
  CategoryNodeDto,
  InstallmentPreviewDto,
  Page,
  TxDetailDto,
  TxRowDto,
} from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";
import i18n from "@/i18n";
import { setField } from "@/test/setField";

import { TransactionsPage } from "./TransactionsPage";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  household: { create: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  installment: { preview: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  category: { tree: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const money = (display: string, currency = "CLP") => ({ minor: "7", currency, display });

function account(id: string, name: string, extra: Partial<AccountDto> = {}): AccountSummaryDto {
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
      ...extra,
    },
    balance: money("$1"),
  };
}

const card = account("k1", "Visa Prueba", { kind: "credit_card", statementDay: 20, dueDay: 5 });
const usdCard = account("k2", "Visa Prueba USD", { kind: "credit_card", currency: "USD" });
const checking = account("a1", "Corriente Prueba");
const usdAccount = account("a3", "Dólares Prueba", { currency: "USD" });
const accounts = [checking, card, usdCard, usdAccount];

function node(id: string, kind: CategoryNodeDto["kind"], name: string): CategoryNodeDto {
  return { id, parentId: null, kind, name, icon: null, isArchived: false, sortOrder: 0, children: [] };
}
const trees = {
  expense: [node("c1", "expense", "Hogar"), node("c3", "expense", "Intereses")],
  income: [node("c9", "income", "Sueldo")],
};

function row(id: string, extra: Partial<TxRowDto> & Record<string, unknown> = {}): TxRowDto {
  return {
    id,
    date: "2026-11-20",
    kind: "expense",
    description: `Movimiento ${id}`,
    accountId: "a1",
    accountName: "Corriente Prueba",
    categoryId: "c1",
    categoryName: "Hogar",
    counterAccountId: null,
    counterAccountName: null,
    amount: money("−$1.000"),
    status: "pending",
    ...extra,
  } as TxRowDto;
}

const purchaseRow = row("p1", {
  description: "Refrigerador",
  accountId: "k1",
  accountName: "Visa Prueba",
  amount: money("−$627.000"),
  installments: 6,
});
const fxRow = row("f1", {
  kind: "transfer",
  description: "Cambio de moneda",
  accountId: "a3",
  accountName: "Dólares Prueba",
  categoryId: null,
  categoryName: null,
  counterAccountId: "a1",
  counterAccountName: "Corriente Prueba",
  amount: money("−US$100,00", "USD"),
  fxAmounts: { out: money("US$100,00", "USD"), in: money("$95.000") },
});
const plainRow = row("e1", { description: "Supermercado Prueba" });

const purchaseDetail: TxDetailDto = {
  id: "p1",
  kind: "expense",
  date: "2026-11-12",
  description: "Refrigerador",
  memo: "",
  accountId: "k1",
  categoryId: "c1",
  toAccountId: null,
  amount: money("$627.000"),
  status: "pending",
  deleted: false,
  recurringRuleId: null,
  installment: {
    id: "plan1",
    price: money("$600.000"),
    installments: 6,
    installmentAmount: money("$104.500"),
    total: money("$627.000"),
    interest: money("$27.000"),
    interestCategoryId: "c3",
    interestRate: null,
    budgetMode: "per_installment",
    firstDueMonth: "2026-12",
    schedule: [
      { number: 1, dueMonth: "2026-12", amount: money("$104.500") },
      { number: 2, dueMonth: "2027-01", amount: money("$104.500") },
    ],
  },
  toAmount: null,
  payerMemberId: null,
  attributedMemberId: null,
  split: null,
  isSettlement: false,
};

const fxDetail: TxDetailDto = {
  id: "f1",
  kind: "transfer",
  date: "2026-11-20",
  description: "Cambio de moneda",
  memo: "",
  accountId: "a3",
  categoryId: null,
  toAccountId: "a1",
  amount: money("US$100,00", "USD"),
  status: "pending",
  deleted: false,
  recurringRuleId: null,
  installment: null,
  toAmount: money("$95.000"),
  payerMemberId: null,
  attributedMemberId: null,
  split: null,
  isSettlement: false,
};

const preview = (total: string): InstallmentPreviewDto => ({
  schedule: [
    { number: 1, dueMonth: "2026-12", amount: money("$104.500") },
    { number: 2, dueMonth: "2027-01", amount: money("$104.500") },
  ],
  total: money(total),
  interest: money("$27.000"),
  defaultInterestCategoryId: "c3",
});

const notImplemented = () => new ApiError("NOT_IMPLEMENTED", "x");

// ---------- harness ----------

function client() {
  return new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
}

function renderPage() {
  render(
    <QueryClientProvider client={client()}>
      <TransactionsPage onAccountIdChange={vi.fn()} />
      <Toaster />
    </QueryClientProvider>,
  );
}

async function openNew() {
  const button = await screen.findByRole("button", { name: "Nuevo" });
  await waitFor(() => expect(button).toBeEnabled());
  button.focus();
  fireEvent.click(button);
  return within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
}

async function openInstallments() {
  const d = await openNew();
  fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
  return d;
}

/** The form control with that label ("Cuotas" also names the preview region). */
function control(d: ReturnType<typeof within>, label: string) {
  const el = d.getAllByLabelText(label).find((e: HTMLElement) => e.matches("input, select, textarea, [role=combobox]"));
  if (!el) throw new Error(`no form control labelled ${label}`);
  return el;
}

function fill(d: ReturnType<typeof within>, label: string, value: string) {
  setField(control(d, label), value);
}

function fillPurchase(d: ReturnType<typeof within>) {
  fill(d, "Tarjeta", "k1");
  fill(d, "Precio", "600.000");
  fill(d, "Cuotas", "6");
  fill(d, "Valor cuota", "104.500");
  fill(d, "Fecha de compra", "2026-11-12");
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

const pause = (ms: number) => act(() => new Promise((r) => setTimeout(r, ms)));

beforeEach(() => {
  vi.resetAllMocks(); // also drops a once-value an aborted test left queued
  // M3: the dialog reads the members from app_bootstrap; none here, so no Compartir (U2).
  api.app.bootstrap.mockResolvedValue({ household: null, members: [], me: null, settings: null, schemaVersion: 3 });
  api.account.list.mockResolvedValue(accounts);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "per_installment" });
  api.installment.preview.mockResolvedValue(preview("$627.000"));
  api.tx.list.mockResolvedValue({ items: [plainRow, purchaseRow, fxRow], nextCursor: null } satisfies Page<TxRowDto>);
  api.tx.create.mockResolvedValue({ ...purchaseDetail, id: "n1" });
  api.tx.get.mockImplementation(async (id: string) => (id === "f1" ? fxDetail : purchaseDetail));
  api.tx.delete.mockResolvedValue(null);
  api.tx.restore.mockResolvedValue(null);
  api.category.tree.mockImplementation(async (q: { kind: "expense" | "income" }) => trees[q.kind]);
});

afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

// ---------- criteria ----------

describe("U1 transaction dialog M4 types — acceptance", () => {
  it("type group: five types in spec order, one radio group that the arrow keys move through", async () => {
    renderPage();
    const d = await openNew();
    const radios = d.getAllByRole("radio");
    expect(radios.map((r) => r.closest("label")?.textContent)).toEqual([
      "Gasto",
      "Ingreso",
      "Transferencia",
      "En cuotas",
      "Cambio de moneda",
    ]);
    expect(new Set(radios.map((r) => r.getAttribute("name"))).size).toBe(1);
    expect(screen.getByRole("dialog").className).toMatch(/sm:max-w-xl/);
  });

  it("preview: asked once, 300 ms after the last change, with the purchase date and no firstDueMonth; rows and total line from display strings", async () => {
    renderPage();
    const d = await openInstallments();
    expect(d.getByText("Completa tarjeta, precio, cuotas, valor cuota y fecha para ver el calendario.")).toBeInTheDocument();
    fillPurchase(d);
    expect(api.installment.preview).not.toHaveBeenCalled();
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalledTimes(1));
    expect(api.installment.preview).toHaveBeenCalledWith({
      accountId: "k1",
      price: { amount: "600.000", currency: "CLP" },
      installments: 6,
      installmentAmount: { amount: "104.500", currency: "CLP" },
      date: "2026-11-12",
    });
    const region = within(d.getByRole("region", { name: "Cuotas" }));
    expect(await region.findByText("dic 2026")).toBeInTheDocument();
    expect(region.getByText("ene 2027")).toBeInTheDocument();
    expect(region.getAllByText("$104.500")).toHaveLength(2);
    expect(d.getByText("Total $627.000 · Intereses $27.000")).toBeInTheDocument();
    await pause(400);
    expect(api.installment.preview).toHaveBeenCalledTimes(1);

    // Emptying one input returns to the "Completa…" line at once.
    fill(d, "Cuotas", "");
    expect(d.getByText("Completa tarjeta, precio, cuotas, valor cuota y fecha para ver el calendario.")).toBeInTheDocument();
    expect(d.queryByText("Total $627.000 · Intereses $27.000")).not.toBeInTheDocument();
  });

  it("preview: only the answer for the current values shows; the previous one stays with aria-busy meanwhile", async () => {
    const first = deferred<InstallmentPreviewDto>();
    const second = deferred<InstallmentPreviewDto>();
    api.installment.preview.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalledTimes(1));
    await act(async () => first.resolve(preview("$627.000")));
    expect(await d.findByText("Total $627.000 · Intereses $27.000")).toBeInTheDocument();

    fill(d, "Valor cuota", "105.000");
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalledTimes(2));
    expect(d.getByRole("region", { name: "Cuotas" })).toHaveAttribute("aria-busy", "true");
    expect(d.getByText("Total $627.000 · Intereses $27.000")).toBeInTheDocument();
    await act(async () => second.resolve(preview("$630.000")));
    expect(await d.findByText("Total $630.000 · Intereses $27.000")).toBeInTheDocument();
  });

  it("preview states: VALIDATION, NOT_IMPLEMENTED and other errors show their lines and never block Guardar", async () => {
    renderPage();
    const d = await openInstallments();
    api.installment.preview.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { installments: "errors.field.invalid" }));
    fillPurchase(d);
    expect(await d.findByText("Revisa los datos de la compra para ver el calendario.")).toBeInTheDocument();
    expect(control(d, "Cuotas")).not.toHaveAttribute("aria-invalid", "true");

    api.installment.preview.mockRejectedValueOnce(notImplemented());
    fill(d, "Cuotas", "7");
    expect(await d.findByText("Vista previa aún no disponible.")).toBeInTheDocument();

    api.installment.preview.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    fill(d, "Cuotas", "8");
    expect(await d.findByText("No se pudo calcular el calendario.")).toBeInTheDocument();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();

    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
  });

  it("Imputación: preset to the household's budgetMode; 'Como en Ajustes' while unknown sends no budgetMode", async () => {
    const settings = deferred<unknown>();
    api.settings.get.mockReturnValue(settings.promise);
    renderPage();
    const d = await openInstallments();
    const mode = d.getByLabelText("Imputación");
    expect(mode).toHaveValue("");
    expect(within(mode).getAllByRole("option").map((o) => o.textContent)).toEqual([
      "Como en Ajustes",
      "En cada cuota",
      "Al comprar",
    ]);
    expect(d.getByText("Cómo se reparte en el presupuesto; el saldo de la tarjeta no cambia.")).toBeInTheDocument();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create.mock.calls[0]![0]).not.toHaveProperty("budgetMode");
  });

  it("Imputación: a late household budgetMode never overwrites the user's choice; untouched it takes it", async () => {
    const settings = deferred<unknown>();
    api.settings.get.mockReturnValue(settings.promise);
    renderPage();
    const d = await openInstallments();
    fill(d, "Imputación", "at_purchase");
    await act(async () => settings.resolve({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "per_installment" }));
    expect(d.getByLabelText("Imputación")).toHaveValue("at_purchase");

    // A second dialog, untouched: takes the household's value.
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const d2 = await openInstallments();
    expect(d2.getByLabelText("Imputación")).toHaveValue("per_installment");
  });

  it("Categoría de intereses: preset from the preview's default only while the user has not chosen", async () => {
    renderPage();
    let d = await openInstallments();
    expect(d.getByLabelText("Categoría de intereses")).toHaveValue("");
    fillPurchase(d);
    await waitFor(() => expect(d.getByLabelText("Categoría de intereses")).toHaveTextContent("Intereses"));

    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    d = await openInstallments();
    fill(d, "Categoría de intereses", "c1");
    fillPurchase(d);
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalledTimes(2));
    await pause(10);
    expect(d.getByLabelText("Categoría de intereses")).toHaveTextContent("Hogar");
  });

  it("Cambio de moneda: sends the fx_exchange input in each account's currency; VALIDATION shows under the named field", async () => {
    api.tx.create.mockRejectedValueOnce(
      new ApiError("VALIDATION", "x", { "fromAmount.amount": "errors.field.invalid", toAccountId: "errors.field.invalid" }),
    );
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "Cambio de moneda" }));
    fill(d, "Desde", "a3");
    fill(d, "Monto que sale", "100,00");
    fill(d, "Hacia", "a1");
    fill(d, "Monto que entra", "95.000");
    fill(d, "Fecha", "2026-11-20");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create).toHaveBeenCalledWith({
      type: "fx_exchange",
      fromAccountId: "a3",
      fromAmount: { amount: "100,00", currency: "USD" },
      toAccountId: "a1",
      toAmount: { amount: "95.000", currency: "CLP" },
      date: "2026-11-20",
      description: null,
      memo: null,
    });
    await waitFor(() => expect(d.getByLabelText("Monto que sale")).toHaveAttribute("aria-invalid", "true"));
    expect(d.getByLabelText("Hacia")).toHaveAttribute("aria-invalid", "true");
  });

  it("switching type keeps every typed value; only the visible fields are sent", async () => {
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fill(d, "Descripción", "Lavadora");
    fireEvent.click(d.getByRole("radio", { name: "Gasto" }));
    expect(d.getByLabelText("Descripción")).toHaveValue("Lavadora");
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-11-12");
    // A real click focuses the radio (jsdom's click doesn't); the fields that appear don't take it.
    d.getByRole("radio", { name: "En cuotas" }).focus();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    expect(d.getByLabelText("Tarjeta")).toHaveValue("k1");
    expect(d.getByLabelText("Precio")).toHaveValue("600.000");
    expect(control(d, "Cuotas")).toHaveValue("6");
    expect(d.getByLabelText("Valor cuota")).toHaveValue("104.500");
    expect(d.getByLabelText("Categoría")).toHaveTextContent("Hogar");
    expect(d.getByRole("radio", { name: "En cuotas" })).toHaveFocus();
  });

  it("read-only summary (DEC-109): a purchase opens as text with its schedule; focus on Cerrar; Eliminar deletes with undo and focuses the next row", async () => {
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Refrigerador/ }));
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.")).toBeInTheDocument();
    expect(d.queryByRole("textbox")).not.toBeInTheDocument();
    expect(d.queryByRole("combobox")).not.toBeInTheDocument();
    expect(d.queryByRole("button", { name: "Guardar" })).not.toBeInTheDocument();
    expect(d.getByText("$600.000")).toBeInTheDocument();
    expect(d.getByText("Total $627.000 · Intereses $27.000")).toBeInTheDocument();
    expect(d.getByText("dic 2026")).toBeInTheDocument();
    await waitFor(() => expect(d.getByRole("button", { name: "Cerrar" })).toHaveFocus());

    api.tx.list.mockResolvedValue({ items: [plainRow, fxRow], nextCursor: null });
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.tx.delete).toHaveBeenCalledWith("p1"));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(await screen.findByRole("button", { name: "Deshacer" })).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("row", { name: /Cambio de moneda/ })).toHaveFocus());
  });

  it("read-only summary: an FX exchange shows both amounts and no inputs", async () => {
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Cambio de moneda/ }));
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("US$100,00")).toBeInTheDocument();
    expect(d.getByText("$95.000")).toBeInTheDocument();
    expect(d.getByText("Dólares Prueba")).toBeInTheDocument();
    expect(d.queryByRole("textbox")).not.toBeInTheDocument();
    expect(d.getByRole("button", { name: "Eliminar" })).toBeInTheDocument();
  });

  it("save focus (DEC-112): a new entry's row takes focus once the refetch shows it; an edit whose row left goes to the next row", async () => {
    const created = row("n1", { description: "Nuevo Prueba" });
    api.tx.create.mockResolvedValue({ ...purchaseDetail, id: "n1", installment: null });
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "a1");
    fill(d, "Categoría", "c1");
    fill(d, "Monto", "1.000");
    api.tx.list.mockResolvedValue({ items: [created, plainRow, purchaseRow, fxRow], nextCursor: null });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("row", { name: /Nuevo Prueba/ })).toHaveFocus());

    // Edit whose date left the filter: the next row.
    api.tx.get.mockResolvedValue({ ...purchaseDetail, id: "e1", installment: null, description: "Supermercado Prueba" });
    api.tx.update.mockResolvedValue({ ...purchaseDetail, id: "e1", installment: null });
    fireEvent.click(screen.getByRole("row", { name: /Supermercado Prueba/ }));
    const e = within(await screen.findByRole("dialog", { name: "Editar transacción" }));
    api.tx.list.mockResolvedValue({ items: [created, purchaseRow, fxRow], nextCursor: null });
    fireEvent.click(e.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("row", { name: /Refrigerador/ })).toHaveFocus());
  });

  it("save focus: if the user moved focus during the refetch, nothing moves (R10)", async () => {
    // Contrast: untouched, the saved row takes focus (DEC-112).
    api.tx.list.mockResolvedValue({ items: [row("n0", { description: "Primero Prueba" }), plainRow], nextCursor: null });
    api.tx.create.mockResolvedValueOnce({ ...purchaseDetail, id: "n0", installment: null });
    renderPage();
    let d = await openNew();
    fill(d, "Cuenta", "a1");
    fill(d, "Categoría", "c1");
    fill(d, "Monto", "1.000");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.getByRole("row", { name: /Primero Prueba/ })).toHaveFocus());

    const refetch = deferred<Page<TxRowDto>>();
    d = await openNew();
    fill(d, "Cuenta", "a1");
    fill(d, "Categoría", "c1");
    fill(d, "Monto", "1.000");
    api.tx.list.mockReturnValue(refetch.promise);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const elsewhere = screen.getByRole("combobox", { name: /Cuenta|cuentas/i });
    elsewhere.focus();
    await act(async () => refetch.resolve({ items: [row("n1", { description: "Nuevo Prueba" }), plainRow], nextCursor: null }));
    await pause(20);
    expect(elsewhere).toHaveFocus();
  });

  it("list rows: '{n} cuotas' after a purchase's description; an FX exchange shows '{sale} → {entra}' unsigned; plain rows otherwise", async () => {
    renderPage();
    const purchase = within(await screen.findByRole("row", { name: /Refrigerador/ }));
    expect(purchase.getByText("6 cuotas")).toBeInTheDocument();
    const fx = within(screen.getByRole("row", { name: /Cambio de moneda/ }));
    expect(fx.getByText("US$100,00 → $95.000")).toBeInTheDocument();
    expect(fx.queryByText("−US$100,00")).not.toBeInTheDocument();
    const plain = within(screen.getByRole("row", { name: /Supermercado Prueba/ }));
    expect(plain.queryByText(/cuotas/)).not.toBeInTheDocument();
    expect(plain.getByText("−$1.000")).toBeInTheDocument();
  });

  it("edge: tx_create NOT_IMPLEMENTED for an installment purchase shows the dialog's 'Aún no disponible'", async () => {
    api.tx.create.mockRejectedValue(notImplemented());
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText(/Aún no disponible/)).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("edge: with no live credit card, Tarjeta is empty and says how to get one", async () => {
    api.account.list.mockResolvedValue([checking, usdAccount]);
    renderPage();
    const d = await openInstallments();
    expect(within(d.getByLabelText("Tarjeta")).queryAllByRole("option").filter((o) => o.getAttribute("value"))).toHaveLength(0);
    expect(d.getByText("Crea una tarjeta de crédito para registrar compras en cuotas.")).toBeInTheDocument();
  });

  it("late results: a save in flight cannot be closed and Guardar is aria-disabled + aria-busy; a second Guardar sends nothing", async () => {
    const save = deferred<TxDetailDto>();
    api.tx.create.mockReturnValue(save.promise);
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    const guardar = d.getByRole("button", { name: "Guardar" });
    fireEvent.click(guardar);
    await waitFor(() => expect(guardar).toHaveAttribute("aria-busy", "true"));
    expect(guardar).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(guardar);
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.tx.create).toHaveBeenCalledTimes(1);
    await act(async () => save.resolve({ ...purchaseDetail, id: "n1" }));
  });

  it("copy: the new types and fields render in English", async () => {
    await i18n.changeLanguage("en");
    renderPage();
    const button = await screen.findByRole("button", { name: "New" });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(d.getByRole("radio", { name: "Installments" }));
    expect(d.getByLabelText("Card")).toBeInTheDocument();
    expect(d.getByLabelText("Installment amount")).toBeInTheDocument();
    fireEvent.click(d.getByRole("radio", { name: "Currency exchange" }));
    expect(d.getByLabelText("Amount out")).toBeInTheDocument();
  });

  it("journey (REQ-51): record an FX exchange and see it listed with both amounts", async () => {
    api.tx.create.mockResolvedValue(fxDetail);
    api.tx.list.mockResolvedValueOnce({ items: [plainRow], nextCursor: null });
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "Cambio de moneda" }));
    fill(d, "Desde", "a3");
    fill(d, "Monto que sale", "100,00");
    fill(d, "Hacia", "a1");
    fill(d, "Monto que entra", "95.000");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const fx = within(await screen.findByRole("row", { name: /Cambio de moneda/ }));
    expect(fx.getByText("US$100,00 → $95.000")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("row", { name: /Cambio de moneda/ })).toHaveFocus());
  });
});

// ---------- remediation (tyr-verdict iteration 1) ----------

const M4_FIELDS = ["price", "installments", "installmentAmount", "interestCategoryId", "budgetMode"];
const FX_FIELDS = ["fromAccountId", "fromAmount", "toAccountId", "toAmount"];

describe("U1 transaction dialog M4 types — remediation", () => {
  it("F5: after typing a purchase, a Gasto saves none of the purchase's fields", async () => {
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("radio", { name: "Gasto" }));
    fill(d, "Cuenta", "a1");
    fill(d, "Monto", "1.000");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    const sent = api.tx.create.mock.calls[0]![0] as Record<string, unknown>;
    expect(sent.type).toBe("expense");
    for (const f of [...M4_FIELDS, ...FX_FIELDS]) expect(sent).not.toHaveProperty(f);
  });

  it("F5: after typing a purchase, a Cambio de moneda saves none of the purchase's fields", async () => {
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("radio", { name: "Cambio de moneda" }));
    fill(d, "Desde", "a3");
    fill(d, "Monto que sale", "100,00");
    fill(d, "Hacia", "a1");
    fill(d, "Monto que entra", "95.000");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    const sent = api.tx.create.mock.calls[0]![0] as Record<string, unknown>;
    expect(sent.type).toBe("fx_exchange");
    for (const f of [...M4_FIELDS, "accountId", "categoryId", "amount"]) expect(sent).not.toHaveProperty(f);
  });

  it("F7: an untouched Imputación open while settings load takes the household's mode and Guardar sends it", async () => {
    const settings = deferred<unknown>();
    api.settings.get.mockReturnValue(settings.promise);
    renderPage();
    const d = await openInstallments();
    expect(d.getByLabelText("Imputación")).toHaveValue("");
    await act(async () => settings.resolve({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" }));
    await waitFor(() => expect(d.getByLabelText("Imputación")).toHaveValue("at_purchase"));
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create.mock.calls[0]![0]).toHaveProperty("budgetMode", "at_purchase");
  });

  it("F8: the preview waits 300 ms after the last change, and a change inside the window restarts the wait", async () => {
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    await pause(200);
    expect(api.installment.preview).not.toHaveBeenCalled();
    fill(d, "Valor cuota", "105.000");
    await pause(200);
    expect(api.installment.preview).not.toHaveBeenCalled();
    await pause(200);
    expect(api.installment.preview).toHaveBeenCalledTimes(1);
    expect(api.installment.preview).toHaveBeenCalledWith(
      expect.objectContaining({ installmentAmount: { amount: "105.000", currency: "CLP" } }),
    );
  });

  it("F10: 'Como en Ajustes' chosen before the household's mode arrives stays shown, and Guardar sends no budgetMode", async () => {
    const settings = deferred<unknown>();
    api.settings.get.mockReturnValue(settings.promise);
    renderPage();
    const d = await openInstallments();
    fill(d, "Imputación", "");
    await act(async () => settings.resolve({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" }));
    await pause(50); // the household's mode reaches the open dialog
    const mode = d.getByLabelText("Imputación") as HTMLSelectElement;
    expect(mode).toHaveValue("");
    expect(mode.selectedOptions[0]?.textContent).toBe("Como en Ajustes");
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create.mock.calls[0]![0]).not.toHaveProperty("budgetMode");
  });

  it("F11: an interest category filled by a suggestion, untouched, follows a later preview's suggestion", async () => {
    api.installment.preview
      .mockResolvedValueOnce(preview("$627.000"))
      .mockResolvedValueOnce({ ...preview("$627.000"), defaultInterestCategoryId: "c1" });
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    await waitFor(() => expect(d.getByLabelText("Categoría de intereses")).toHaveTextContent("Intereses"));
    fill(d, "Cuotas", "12");
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(d.getByLabelText("Categoría de intereses")).toHaveTextContent("Hogar"));
  });

  it.each([
    ["VALIDATION", () => new ApiError("VALIDATION", "x", { installments: "errors.field.invalid" }), "Revisa los datos de la compra para ver el calendario."],
    ["NOT_IMPLEMENTED", notImplemented, "Vista previa aún no disponible."],
  ])("F19: with the preview in %s, Guardar still saves", async (_code, error, line) => {
    api.installment.preview.mockRejectedValue(error());
    renderPage();
    const d = await openInstallments();
    fillPurchase(d);
    fill(d, "Categoría", "c1");
    expect(await d.findByText(line)).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
  });
});

describe("U1 transaction dialog M4 types — iteration 2 remediation", () => {
  it("F28: Transacciones' read-only summary names an archived category by its stored name", async () => {
    api.category.tree.mockImplementation(async (q: { kind: "expense" | "income" }) =>
      q.kind === "income" ? trees.income : [{ ...node("c1", "expense", "Hogar"), isArchived: true }, node("c3", "expense", "Intereses")],
    );
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Refrigerador/ }));
    const d = within(await screen.findByRole("dialog"));
    await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.");
    expect(await d.findByText("Hogar")).toBeInTheDocument();
  });

  it("F36: the preview is asked exactly 300 ms after the last change", async () => {
    renderPage();
    const d = await openInstallments();
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      fillPurchase(d);
      act(() => vi.advanceTimersByTime(299));
      expect(api.installment.preview).not.toHaveBeenCalled();
      act(() => vi.advanceTimersByTime(1));
      expect(api.installment.preview).toHaveBeenCalledTimes(1);
    } finally {
      vi.useRealTimers();
    }
  });
});
