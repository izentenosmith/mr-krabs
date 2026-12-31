// Acceptance tests for M5 F1 (refunds, REQ-503): the "Es una devolución" switch and the refund
// row, one per criterion of the worktree's `.workflow/brief.md` (spec: pages/transactions.md
// "M5: refunds", approved DEC-513; the switch's place, N-522). Through `TransactionsPage` only;
// `@mr-krabs/api-client` is mocked at its public `api`.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";
import type {
  AccountDto,
  AccountSummaryDto,
  BootstrapDto,
  CategoryNodeDto,
  MemberDto,
  Page,
  ParticipantDto,
  SplitPreviewDto,
  TxDetailDto,
  TxRowDto,
} from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";
import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";
import { percent } from "@/test/percent";
import { setField } from "@/test/setField";

import { TransactionsPage } from "./TransactionsPage";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  household: { create: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  installment: { preview: vi.fn() },
  split: { preview: vi.fn() },
  participant: { list: vi.fn(), rename: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  category: { tree: vi.fn() },
  recurring: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const money = (display: string, currency = "CLP") => ({ minor: "7", currency, display });

const ana: MemberDto = { id: "m-1", displayName: "Ana Prueba", color: "member_a" };
const pedro: MemberDto = { id: "m-2", displayName: "Pedro Prueba", color: "member_b" };
const household = { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" as const };
const boot = (members: MemberDto[]): BootstrapDto => ({
  household,
  members,
  me: members[0] ?? null,
  settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" },
  schemaVersion: 3,
});
const twoMembers = boot([ana, pedro]);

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

const anaCard = account("pa", "Visa Ana", { kind: "credit_card", scope: "personal", ownerMemberId: "m-1", visibility: "shared_summary", statementDay: 20, dueDay: 5 });
const pedroAccount = account("pp", "Cuenta Pedro", { scope: "personal", ownerMemberId: "m-2", visibility: "shared_summary" });
const homeAccount = account("hh", "Corriente Hogar");
const accounts = [anaCard, pedroAccount, homeAccount];

function node(id: string, kind: CategoryNodeDto["kind"], name: string): CategoryNodeDto {
  return { id, parentId: null, kind, name, icon: null, isArchived: false, sortOrder: 0, children: [] };
}
const trees = {
  expense: [node("c1", "expense", "Supermercado"), node("c3", "expense", "Intereses")],
  income: [node("c9", "income", "Sueldo")],
};

const javiera: ParticipantDto = { id: "p-1", name: "Javiera Prueba", inUse: true } as ParticipantDto;

const evenTwo: SplitPreviewDto = {
  total: money("$12.000"),
  parts: [ana, pedro].map((m) => ({
    memberId: m.id,
    participantId: null,
    newParticipantName: null,
    amount: money("$6.000"),
    percent: percent(5000, "50,0 %"),
  })),
  remainder: money("$0"),
  remainderKind: null,
  isValid: true,
};

function row(id: string, extra: Partial<TxRowDto> = {}): TxRowDto {
  return {
    id,
    date: "2026-12-20",
    kind: "expense",
    description: `Movimiento ${id}`,
    accountId: "pa",
    accountName: "Visa Ana",
    categoryId: "c1",
    categoryName: "Supermercado",
    counterAccountId: null,
    counterAccountName: null,
    amount: money("−$30.000"),
    status: "pending",
    payerMemberId: null,
    attributedMemberId: null,
    isShared: false,
    isSettlement: false,
    myShare: null,
    ...extra,
  } as TxRowDto;
}

function detail(extra: Partial<TxDetailDto> = {}): TxDetailDto {
  return {
    id: "e1",
    kind: "expense",
    date: "2026-12-20",
    description: "Supermercado Prueba",
    memo: "",
    accountId: "pa",
    categoryId: "c1",
    toAccountId: null,
    amount: money("$30.000"),
    status: "pending",
    deleted: false,
    recurringRuleId: null,
    installment: null,
    toAmount: null,
    payerMemberId: null,
    attributedMemberId: null,
    split: null,
    isSettlement: false,
    ...extra,
  };
}

const half = (m: MemberDto) => ({
  id: `s-${m.id}`,
  memberId: m.id,
  participantId: null,
  participantName: null,
  amount: money("$6.000"),
  settledEntryId: null,
});
const evenSplit: TxDetailDto["split"] = { mode: "equal", shares: [half(ana), half(pedro)] };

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

type Scope = ReturnType<typeof within>;

async function openNew(): Promise<Scope> {
  const button = await screen.findByRole("button", { name: "Nuevo" });
  await waitFor(() => expect(button).toBeEnabled());
  button.focus();
  fireEvent.click(button);
  return within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
}

function control(d: Scope, label: string) {
  const el = d.getAllByLabelText(label).find((e: HTMLElement) => e.matches("input, select, textarea, [role=combobox]"));
  if (!el) throw new Error(`no form control labelled ${label}`);
  return el;
}
const fill = (d: Scope, label: string, value: string) => setField(control(d, label), value);

beforeEach(() => {
  vi.resetAllMocks();
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.account.list.mockResolvedValue(accounts);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.split.preview.mockResolvedValue(evenTwo);
  api.participant.list.mockResolvedValue([javiera]);
  api.recurring.list.mockResolvedValue([
    { id: "r0", name: "Internet" },
    { id: "r1", name: "Arriendo" },
  ]);
  api.tx.list.mockResolvedValue({ items: [row("e1")], nextCursor: null } satisfies Page<TxRowDto>);
  api.tx.create.mockResolvedValue(detail({ id: "n1" }));
  api.tx.update.mockResolvedValue(detail());
  api.tx.get.mockResolvedValue(detail());
  api.tx.delete.mockResolvedValue(null);
  api.tx.restore.mockResolvedValue(null);
  api.category.tree.mockImplementation(async (q: { kind: "expense" | "income" }) => trees[q.kind]);
});

afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});


const refundSwitch = (d: Scope) => d.getByRole("switch", { name: "Es una devolución" });
const shareSwitch = (d: Scope) => d.getByRole("switch", { name: "Compartir" });
const toggle = (el: HTMLElement) => {
  el.focus();
  fireEvent.click(el);
};
const save = (d: Scope) => fireEvent.click(d.getByRole("button", { name: "Guardar" }));
const HINT = "Te devolvieron dinero de un gasto: baja lo gastado en esa categoría.";
const NO_SHARE = "Una devolución no se comparte; apaga Compartir para guardar.";
const CLEARED = "Al marcarla como devolución, se quita la atribución.";

/** A filled new Gasto from Ana's personal card. */
async function newExpense(accountId = "pa"): Promise<Scope> {
  const d = await openNew();
  await d.findByLabelText("Atribuir a"); // the members have answered
  fill(d, "Cuenta", accountId);
  fill(d, "Categoría", "c1");
  // Picking returns focus to the field a moment later.
  await waitFor(() => expect(control(d, "Categoría")).toHaveFocus());
  fill(d, "Monto", "12.000");
  fill(d, "Fecha", "2026-12-20");
  return d;
}

/** Opens the listed entry, whose stored detail is `stored`. */
async function openEdit(stored: TxDetailDto): Promise<Scope> {
  api.tx.get.mockResolvedValue(stored);
  renderPage();
  fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
  return within(await screen.findByRole("dialog"));
}

/** The page applies the language in the household's settings, so both must be English. */
async function englishHousehold() {
  api.app.bootstrap.mockResolvedValue({ ...twoMembers, settings: { ...twoMembers.settings!, locale: "en" } });
  await i18n.changeLanguage("en");
}

const refundRow = row("r1", {
  kind: "refund",
  description: "Cambio de talla",
  amount: money("+$12.000"),
});

// ---------- criteria ----------

describe("M5 F1 refunds — the dialog", () => {
  it("AC19 the switch makes a Gasto a refund: title, hint and one refund input with the amount as typed", async () => {
    renderPage();
    const d = await newExpense();
    expect(refundSwitch(d)).not.toBeChecked();
    expect(d.queryByText(HINT)).toBeNull();
    toggle(refundSwitch(d));
    expect(refundSwitch(d)).toBeChecked();
    expect(refundSwitch(d)).toHaveAccessibleDescription(HINT);
    expect(screen.getByRole("dialog", { name: "Nueva devolución" })).toBeInTheDocument();
    save(d);
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create).toHaveBeenCalledWith({
      type: "refund",
      accountId: "pa",
      categoryId: "c1",
      amount: { amount: "12.000", currency: "CLP" },
      date: "2026-12-20",
      description: null,
      memo: null,
    });
  });

  it("AC19 switched off again, Gasto is an expense as before", async () => {
    renderPage();
    const d = await newExpense();
    toggle(refundSwitch(d));
    toggle(refundSwitch(d));
    expect(screen.getByRole("dialog", { name: "Nueva transacción" })).toBeInTheDocument();
    expect(d.queryByText(HINT)).toBeNull();
    save(d);
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create.mock.calls[0]![0]).toMatchObject({ type: "expense", amount: { amount: "12.000" } });
  });

  it("AC20 a refund opens on Gasto with the switch on, and saves as a refund or, switched off, an expense", async () => {
    const d = await openEdit(detail({ kind: "refund", amount: money("$12.000"), memo: "boleta" }));
    expect(screen.getByRole("dialog", { name: "Editar devolución" })).toBeInTheDocument();
    expect(d.getByRole("radio", { name: "Gasto" })).toBeChecked();
    expect(refundSwitch(d)).toBeChecked();
    expect(control(d, "Cuenta")).toHaveValue("pa");
    expect(control(d, "Categoría")).toHaveTextContent("Supermercado");
    expect(control(d, "Monto")).toHaveValue("$12.000");
    expect(control(d, "Nota")).toHaveValue("boleta");
    api.tx.update.mockRejectedValueOnce(new ApiError("VALIDATION", "x"));
    save(d);
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    expect(api.tx.update.mock.calls[0]).toMatchObject(["e1", { type: "refund", categoryId: "c1" }]);
    await d.findByText("Revisa los datos ingresados.");
    toggle(refundSwitch(d));
    expect(screen.getByRole("dialog", { name: "Editar transacción" })).toBeInTheDocument();
    save(d);
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(2));
    expect(api.tx.update.mock.calls[1]).toMatchObject(["e1", { type: "expense", categoryId: "c1" }]);
  });

  it("AC21 it takes the attribution away and says so; the field comes back on Nadie", async () => {
    renderPage();
    const d = await newExpense();
    fill(d, "Atribuir a", "m-2");
    toggle(refundSwitch(d));
    expect(d.queryByLabelText("Atribuir a")).toBeNull();
    expect(d.getByText(CLEARED)).toBeInTheDocument();
    toggle(refundSwitch(d));
    expect(d.queryByText(CLEARED)).toBeNull();
    expect(control(d, "Atribuir a")).toHaveValue("");
    // With nobody chosen there is nothing to say.
    toggle(refundSwitch(d));
    expect(d.queryByText(CLEARED)).toBeNull();
  });

  it("AC22 Compartir off from the start hides with the switch", async () => {
    renderPage();
    const d = await newExpense();
    expect(shareSwitch(d)).toBeInTheDocument();
    toggle(refundSwitch(d));
    expect(d.queryByRole("switch", { name: "Compartir" })).toBeNull();
    toggle(refundSwitch(d));
    expect(shareSwitch(d)).toBeInTheDocument();
  });

  it("AC22 with Compartir on, Guardar sends nothing and says why; turned off, the refund is sent", async () => {
    renderPage();
    const d = await newExpense();
    toggle(shareSwitch(d));
    toggle(refundSwitch(d));
    expect(shareSwitch(d)).toBeChecked();
    expect(d.getByRole("group", { name: "Partes" })).toBeInTheDocument();
    expect(d.queryByText(NO_SHARE)).toBeNull();
    save(d);
    expect(await d.findByText(NO_SHARE)).toBeInTheDocument();
    expect(refundSwitch(d)).toHaveFocus();
    expect(refundSwitch(d)).toHaveAccessibleDescription(expect.stringContaining(NO_SHARE));
    expect(api.tx.create).not.toHaveBeenCalled();

    toggle(shareSwitch(d));
    expect(shareSwitch(d)).not.toBeChecked();
    expect(shareSwitch(d)).toHaveFocus();
    expect(d.queryByText(NO_SHARE)).toBeNull();
    expect(d.queryByLabelText("Atribuir a")).toBeNull();
    save(d);
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    const sent = api.tx.create.mock.calls[0]![0];
    expect(sent.type).toBe("refund");
    expect(sent).not.toHaveProperty("split");
    expect(sent).not.toHaveProperty("attributedMemberId");
  });

  it("AC10 a stored shared expense, Compartir turned off, is unshared and made a refund by one save", async () => {
    const d = await openEdit(detail({ split: evenSplit }));
    toggle(refundSwitch(d));
    save(d);
    expect(await d.findByText(NO_SHARE)).toBeInTheDocument();
    expect(api.tx.update).not.toHaveBeenCalled();
    toggle(shareSwitch(d));
    expect(shareSwitch(d)).toHaveFocus();
    save(d);
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    const [id, sent] = api.tx.update.mock.calls[0]!;
    expect([id, sent.type]).toEqual(["e1", "refund"]);
    expect(sent).not.toHaveProperty("split");
  });

  it("AC10 refused because a friend paid back, with another Cuenta chosen: the form's CONFLICT, not the owner move's", async () => {
    api.tx.update.mockRejectedValue(new ApiError("CONFLICT", "x"));
    const d = await openEdit(detail({ split: evenSplit }));
    toggle(refundSwitch(d));
    toggle(shareSwitch(d));
    fill(d, "Cuenta", "pp");
    save(d);
    expect(await d.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    expect(d.queryByText(/No se puede cambiar de dueño/)).toBeNull();
  });

  it("AC22 Compartir, once on, stays through a change of Cuenta", async () => {
    renderPage();
    const d = await newExpense();
    toggle(shareSwitch(d));
    toggle(refundSwitch(d));
    toggle(shareSwitch(d));
    fill(d, "Cuenta", "pp");
    expect(shareSwitch(d)).not.toBeChecked();
  });

  it("AC22 the sharing refusal marks the switch invalid, and goes with the refund or the type", async () => {
    renderPage();
    const d = await newExpense();
    toggle(shareSwitch(d));
    toggle(refundSwitch(d));
    expect(refundSwitch(d)).not.toHaveAttribute("aria-invalid");
    save(d);
    await d.findByText(NO_SHARE);
    expect(refundSwitch(d)).toHaveAttribute("aria-invalid", "true");
    toggle(refundSwitch(d));
    toggle(refundSwitch(d));
    expect(d.queryByText(NO_SHARE)).toBeNull();
    save(d);
    await d.findByText(NO_SHARE);
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    fireEvent.click(d.getByRole("radio", { name: "Gasto" }));
    expect(refundSwitch(d)).toBeChecked();
    expect(d.queryByText(NO_SHARE)).toBeNull();
  });

  it("AC23 nobody paid a refund: the Pagó line is hidden and keeps its height", async () => {
    renderPage();
    const d = await newExpense();
    expect(d.getByText("Pagó Ana Prueba")).not.toHaveClass("invisible");
    toggle(refundSwitch(d));
    // `invisible` keeps the box and takes the text from screen and screen reader alike.
    expect(d.getByText("Pagó Ana Prueba")).toHaveClass("invisible");
    toggle(refundSwitch(d));
    expect(d.getByText("Pagó Ana Prueba")).not.toHaveClass("invisible");
  });

  it("AC24 an expense that paid a recurring item: the switch says what happens to it before Guardar", async () => {
    const LATEST = "Al marcarla como devolución, Arriendo vuelve a quedar pendiente.";
    const d = await openEdit(detail({ recurringRuleId: "r1", refundReopensDate: true }));
    await waitFor(() => expect(api.recurring.list).toHaveBeenCalled());
    expect(d.queryByText(LATEST)).toBeNull();
    toggle(refundSwitch(d));
    expect(await d.findByText(LATEST)).toBeInTheDocument();
    expect(refundSwitch(d)).toHaveAccessibleDescription(expect.stringContaining(LATEST));
    toggle(refundSwitch(d));
    expect(d.queryByText(LATEST)).toBeNull();
    expect(api.tx.update).not.toHaveBeenCalled();
  });

  it("AC24 an older date only stops being paid, and an unnamed item reads un pago recurrente", async () => {
    api.recurring.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    const d = await openEdit(detail({ recurringRuleId: "r1", refundReopensDate: false }));
    toggle(refundSwitch(d));
    expect(d.getByText("Al marcarla como devolución, deja de pagar un pago recurrente.")).toBeInTheDocument();
  });

  it("AC24 an expense that pays nothing says nothing and asks for no items", async () => {
    const d = await openEdit(detail());
    toggle(refundSwitch(d));
    expect(d.getByText(HINT)).toBeInTheDocument();
    expect(d.queryByText(/pendiente|deja de pagar/)).toBeNull();
    expect(api.recurring.list).not.toHaveBeenCalled();
  });

  it("AC25 another type hides the switch and sends its own input; back on Gasto it is as it was", async () => {
    renderPage();
    const d = await newExpense();
    toggle(refundSwitch(d));
    for (const type of ["Transferencia", "En cuotas", "Cambio de moneda", "Ingreso"]) {
      fireEvent.click(d.getByRole("radio", { name: type }));
      expect(d.queryByRole("switch", { name: "Es una devolución" })).toBeNull();
      expect(screen.getByRole("dialog", { name: "Nueva transacción" })).toBeInTheDocument();
    }
    fireEvent.click(d.getByRole("radio", { name: "Gasto" }));
    expect(refundSwitch(d)).toBeChecked();
    expect(screen.getByRole("dialog", { name: "Nueva devolución" })).toBeInTheDocument();
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    fill(d, "Categoría", "c9");
    save(d);
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create.mock.calls[0]![0]).toMatchObject({ type: "income", categoryId: "c9" });
  });

  it("AC26 Rust's refusals show in the form, a wrong category in a refund's words, and the values stay", async () => {
    renderPage();
    const d = await newExpense();
    toggle(refundSwitch(d));
    api.tx.create.mockRejectedValueOnce(
      new ApiError("VALIDATION", "x", { categoryId: "errors.field.wrongKind", amount: "errors.field.invalidAmount" }),
    );
    save(d);
    await waitFor(() => expect(control(d, "Categoría")).toHaveAccessibleDescription("Elige una categoría de gasto."));
    expect(control(d, "Monto")).toHaveAccessibleDescription("CLP Monto no válido");
    expect(control(d, "Monto")).toHaveValue("12.000");
    expect(refundSwitch(d)).toBeChecked();
  });

  it("AC27 the switch comes between Monto and Fecha and keeps focus both ways", async () => {
    renderPage();
    const d = await newExpense();
    const order = [control(d, "Monto"), refundSwitch(d), control(d, "Fecha")];
    for (const [a, b] of [order.slice(0, 2), order.slice(1)] as [HTMLElement, HTMLElement][])
      expect(a.compareDocumentPosition(b) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    const el = refundSwitch(d);
    expect(el.tagName).toBe("BUTTON"); // Space is the browser's own click
    expect(el.tabIndex).toBe(0);
    for (const on of [true, false]) {
      toggle(el);
      expect(el.getAttribute("aria-checked")).toBe(String(on));
      expect(el).toHaveFocus();
    }
  });
});

describe("M5 F1 refunds — the list", () => {
  it("AC28 a refund row: its category, Devolución after the description, + in the normal text colour", async () => {
    const pay = row("i1", { kind: "income", description: "Sueldo", amount: money("+$900.000") });
    api.tx.list.mockResolvedValue({ items: [refundRow, pay], nextCursor: null });
    renderPage();
    const listed = await screen.findByRole("row", { name: /Cambio de talla/ });
    const mark = within(listed).getByText("Devolución");
    expect(mark).toHaveClass("text-xs", "text-muted-foreground", "shrink-0");
    const text = within(listed).getByText("Cambio de talla");
    expect(text.compareDocumentPosition(mark) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(within(listed).getByText("Supermercado")).toBeInTheDocument();
    expect(within(listed).getByText("+$12.000")).toHaveClass("text-foreground");
    expect(within(listed).getByText("+$12.000")).not.toHaveClass("text-success");
    expect(within(screen.getByRole("row", { name: /Sueldo/ })).queryByText("Devolución")).toBeNull();
  });

  it("AC29 axe finds nothing on a list with a refund, on the refund dialog and on the sharing message", async () => {
    api.tx.list.mockResolvedValue({ items: [refundRow], nextCursor: null });
    renderPage();
    await screen.findByText("Devolución");
    await expectNoAxeViolations(screen.getByRole("table"));
    const d = await newExpense();
    toggle(shareSwitch(d));
    toggle(refundSwitch(d));
    await expectNoAxeViolations(screen.getByRole("dialog"));
    save(d);
    await d.findByText(NO_SHARE);
    await expectNoAxeViolations(screen.getByRole("dialog"));
  });

  it("AC29 every new text exists in English", async () => {
    await englishHousehold();
    api.tx.list.mockResolvedValue({ items: [refundRow], nextCursor: null });
    renderPage();
    expect(await screen.findByText("Refund")).toBeInTheDocument();
    const button = await screen.findByRole("button", { name: "New" });
    await waitFor(() => expect(button).toBeEnabled());
    fireEvent.click(button);
    const d = within(await screen.findByRole("dialog"));
    const attribute = (await d.findByLabelText("Attribute to")) as HTMLSelectElement;
    fireEvent.change(d.getByLabelText("Account"), { target: { value: "pa" } });
    setField(d.getByLabelText("Category"), "c1");
    fireEvent.change(d.getByLabelText("Amount"), { target: { value: "12.000" } });
    fireEvent.change(attribute, { target: { value: "m-2" } });
    fireEvent.click(d.getByRole("switch", { name: "It is a refund" }));
    expect(screen.getByRole("dialog", { name: "New refund" })).toBeInTheDocument();
    expect(
      d.getByText("You got money back from an expense: it lowers what you spent in that category."),
    ).toBeInTheDocument();
    expect(d.getByText("Marking it as a refund removes the attribution.")).toBeInTheDocument();
    api.tx.create.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { categoryId: "errors.field.wrongKind" }));
    fireEvent.click(d.getByRole("button", { name: "Save" }));
    expect(await d.findByText("Choose an expense category.")).toBeInTheDocument();
  });

  it("AC29 the sharing message and the edit title in English", async () => {
    await englishHousehold();
    const d = await openEdit(detail({ kind: "refund", amount: money("$12.000") }));
    expect(screen.getByRole("dialog", { name: "Edit refund" })).toBeInTheDocument();
    fireEvent.click(d.getByRole("switch", { name: "It is a refund" }));
    fireEvent.click(await d.findByRole("switch", { name: "Share" }));
    fireEvent.click(d.getByRole("switch", { name: "It is a refund" }));
    fireEvent.click(d.getByRole("button", { name: "Save" }));
    expect(await d.findByText("A refund can't be shared; turn Share off to save.")).toBeInTheDocument();
  });

  it("AC29 what happens to the bill, in English, named or not", async () => {
    await englishHousehold();
    let d = await openEdit(detail({ recurringRuleId: "r1", refundReopensDate: true }));
    fireEvent.click(d.getByRole("switch", { name: "It is a refund" }));
    expect(await d.findByText("Marking it as a refund makes Arriendo unpaid again.")).toBeInTheDocument();
    cleanup();
    api.recurring.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    d = await openEdit(detail({ recurringRuleId: "r1", refundReopensDate: false }));
    fireEvent.click(d.getByRole("switch", { name: "It is a refund" }));
    expect(d.getByText("Marking it as a refund means it no longer pays a recurring payment.")).toBeInTheDocument();
  });
});
