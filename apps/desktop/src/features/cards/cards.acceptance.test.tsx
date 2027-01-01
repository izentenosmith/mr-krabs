// Acceptance tests for U1 (ui-cards-dialog, M4): the account form's card fields and the card
// page, one per criterion of the worktree's `.workflow/brief.md` (specs: pages/cards.md at
// a940d86, approved by DEC-115). They act only through what a user sees, through `App` and its routes;
// `@mr-krabs/api-client` is mocked at its public `api`. `card_summary`'s `plans` and
// `linked.state`, `usedShare` and `limitState` follow K1's additive shape (Q-cards-installments-3,
// DEC-118), not yet in bindings.
import { QueryClient, QueryClientProvider, focusManager } from "@tanstack/react-query";
import { createMemoryHistory } from "@tanstack/react-router";
import { act, cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";
import type {
  AccountDetailDto,
  AccountDto,
  AccountSummaryDto,
  CardSummaryDto,
  CategoryNodeDto,
  TxDetailDto,
} from "@mr-krabs/api-client";

import App from "@/App";
import "@/acceptance/harness"; // an app that never locks
import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";
import { inEnglish } from "@/test/inEnglish";
import { percent } from "@/test/percent";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn(), update: vi.fn() },
  household: { create: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  card: { summary: vi.fn() },
  installment: { preview: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  category: { tree: vi.fn() },
  budget: { matrix: vi.fn(), set: vi.fn(), copyMonth: vi.fn() },
  report: { monthCalendar: vi.fn(), cashFlow: vi.fn(), spending: vi.fn(), upcoming: vi.fn(), netWorth: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const money = (display: string, currency = "CLP") => ({ minor: "7", currency, display });

function account(id: string, name: string, extra: Partial<AccountDto> = {}): AccountDto {
  return {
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
  };
}

const card = account("k1", "Visa Prueba", {
  kind: "credit_card",
  institution: "Banco Prueba",
  numberMask: "4242",
  creditLimit: money("$2.000.000"),
  statementDay: 20,
  dueDay: 5,
  linkedAccountId: "k2",
});
const usdSection = account("k2", "Visa Prueba USD", { kind: "credit_card", currency: "USD" });
const otherUsdCard = account("k3", "Master Prueba USD", { kind: "credit_card", currency: "USD" });
const checking = account("a1", "Corriente Prueba");

const summaryOf = (a: AccountDto): AccountSummaryDto => ({ account: a, balance: money("$1") });
const detailOf = (a: AccountDto): AccountDetailDto => ({ account: a, balance: money("$1"), openingBalance: null });

const plan = (entryId: string, description: string, extra: Record<string, unknown> = {}) => ({
  entryId,
  accountId: "k1",
  description,
  purchaseDate: "2026-11-12",
  categoryId: "c1",
  nextNumber: 2,
  nextDueMonth: "2027-01",
  installments: 6,
  installmentAmount: money("$104.500"),
  remaining: money("$418.000"),
  ...extra,
});

/** `card_summary` for k1, with K1's additive `plans` and `linked.state`. */
function cardSummary(extra: Record<string, unknown> = {}): CardSummaryDto {
  return {
    accountId: "k1",
    currency: "CLP",
    creditLimit: money("$2.000.000"),
    statementDay: 20,
    dueDay: 5,
    used: money("$1.240.000"),
    available: money("$760.000"),
    closed: { from: "2026-10-21", to: "2026-11-20", dueDate: "2026-12-05", billed: money("$412.300") },
    open: { from: "2026-11-21", to: "2026-12-20", dueDate: "2027-01-05", billed: money("$96.000") },
    linked: {
      accountId: "k2",
      currency: "USD",
      used: money("US$155,00", "USD"),
      closed: { from: "2026-10-21", to: "2026-11-20", dueDate: "2026-12-05", billed: money("US$120,00", "USD") },
      open: { from: "2026-11-21", to: "2026-12-20", dueDate: "2027-01-05", billed: money("US$35,00", "USD") },
      state: "noRate",
    },
    usedShare: percent(6200, "62,0 %"),
    limitState: "ok",
    excluded: [],
    converted: [],
    plans: [
      plan("p1", "Refrigerador"),
      plan("p2", "Hotel Prueba", {
        accountId: "k2",
        purchaseDate: "2026-10-02",
        categoryId: "c2",
        nextNumber: 3,
        nextDueMonth: "2026-12",
        installments: 3,
        installmentAmount: money("US$50,00", "USD"),
        remaining: money("US$50,00", "USD"),
      }),
    ],
    ...extra,
  } as CardSummaryDto;
}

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
    schedule: [1, 2, 3, 4, 5, 6].map((n) => ({
      number: n,
      dueMonth: `2027-0${n}`,
      amount: money("$104.500"),
    })),
  },
  toAmount: null,
  payerMemberId: null,
  attributedMemberId: null,
  split: null,
  isSettlement: false,
};

function node(id: string, name: string, extra: Partial<CategoryNodeDto> = {}): CategoryNodeDto {
  return { id, parentId: null, kind: "expense", name, icon: null, isArchived: false, sortOrder: 0, children: [], ...extra };
}
const expenseTree = [node("c1", "Hogar"), node("c2", "Viajes"), node("c3", "Intereses")];

const notImplemented = () => new ApiError("NOT_IMPLEMENTED", "x");

// ---------- harness ----------

function client() {
  return new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
}

function renderAt(path: string) {
  const history = createMemoryHistory({ initialEntries: [path] });
  // The app runs on hash history (router.tsx): its links render "#/…"; memory history would
  // render "/…". Only the href text changes; navigation stays the memory history's.
  history.createHref = (href) => `#${href}`;
  render(
    <QueryClientProvider client={client()}>
      <App history={history} />
    </QueryClientProvider>,
  );
  return history;
}

const title = () => screen.findByRole("heading", { level: 1, name: "Visa Prueba" });
const main = () => within(screen.getByRole("main"));

/** The form control with that label ("Cuotas" also names the preview region). */
function control(d: ReturnType<typeof within>, label: string) {
  const el = d.getAllByLabelText(label).find((e: HTMLElement) => e.matches("input, select, textarea"));
  if (!el) throw new Error(`no form control labelled ${label}`);
  return el;
}

function fill(d: ReturnType<typeof within>, label: string, value: string) {
  fireEvent.change(control(d, label), { target: { value } });
}

/** A promise the test resolves later (late results). */
function deferred<T>() {
  let resolve!: (v: T) => void;
  const promise = new Promise<T>((r) => (resolve = r));
  return { promise, resolve };
}

beforeEach(() => {
  vi.resetAllMocks(); // also drops a once-value an aborted test left queued
  api.app.health.mockResolvedValue({ status: "ok", version: "0", schemaVersion: 3, latestSchemaVersion: 3, dbPath: null });
  api.app.bootstrap.mockResolvedValue({
    household: { id: "h1", name: "Casa Prueba", baseCurrency: "CLP", locale: "es-CL" },
    members: [{ id: "m1", displayName: "Persona Prueba", color: null }],
    me: { id: "m1", displayName: "Persona Prueba", color: null },
    settings: { baseCurrency: "CLP", locale: "es-CL", budgetMode: "per_installment" },
    schemaVersion: 3,
  });
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "per_installment" });
  api.account.list.mockResolvedValue([card, usdSection, otherUsdCard, checking].map(summaryOf));
  api.account.get.mockImplementation(async (id: string) => {
    const a = [card, usdSection, otherUsdCard, checking].find((x) => x.id === id);
    if (!a) throw new ApiError("NOT_FOUND", "x");
    return detailOf(a);
  });
  api.account.update.mockResolvedValue(card);
  api.account.create.mockResolvedValue(card);
  api.card.summary.mockResolvedValue(cardSummary());
  api.installment.preview.mockRejectedValue(notImplemented());
  api.category.tree.mockImplementation(async (q: { kind?: string }) => (q.kind === "income" ? [] : expenseTree));
  api.tx.get.mockResolvedValue(purchaseDetail);
  api.tx.create.mockResolvedValue({ ...purchaseDetail, id: "p9" });
  api.tx.delete.mockResolvedValue(null);
  api.tx.restore.mockResolvedValue(null);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  // Pages the tests only pass through never answer (Resumen, reports).
  for (const f of Object.values(api.report)) f.mockReturnValue(new Promise(() => {}));
  api.budget.matrix.mockReturnValue(new Promise(() => {}));
});

afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

// ---------- criteria ----------

describe("U1 card fields and card page — acceptance", () => {
  it("account form: a credit card shows the card fields and saves them as AccountInput", async () => {
    renderAt("/cards/k1");
    await title();
    expect(document.title).toBe("Visa Prueba · Mr Krabs");
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    expect(await d.findByText("Tarjeta de crédito", { selector: "p, h3, legend, span" })).toBeInTheDocument();
    expect(d.getByLabelText("Cupo total")).toHaveValue("$2.000.000");
    expect(d.getByLabelText("Día de facturación")).toHaveValue("20");
    expect(d.getByLabelText("Día de pago")).toHaveValue("5");
    expect(d.getAllByText("Si el mes es más corto, se usa su último día.").length).toBeGreaterThan(0);
    const section = d.getByLabelText("Sección en dólares");
    expect(section).toHaveValue("k2");
    // Live USD credit cards other than this one, plus "Ninguna"; not the checking account.
    const options = within(section).getAllByRole("option").map((o) => o.textContent);
    expect(options).toEqual(["Ninguna", "Visa Prueba USD", "Master Prueba USD"]);

    fill(d, "Cupo total", "2.500.000");
    fill(d, "Día de facturación", "25");
    fill(d, "Sección en dólares", "k3");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));

    await waitFor(() => expect(api.account.update).toHaveBeenCalledTimes(1));
    expect(api.account.update).toHaveBeenCalledWith(
      "k1",
      expect.objectContaining({
        kind: "credit_card",
        creditLimit: { amount: "2.500.000", currency: "CLP" },
        statementDay: 25,
        dueDay: 5,
        linkedAccountId: "k3",
      }),
    );
  });

  it("account form: changing Tipo away from a card hides and clears the four fields; none is sent", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    fill(d, "Tipo", "checking");
    expect(d.queryByLabelText("Cupo total")).not.toBeInTheDocument();
    expect(d.queryByLabelText("Día de facturación")).not.toBeInTheDocument();
    fill(d, "Tipo", "credit_card");
    // Cleared, not restored.
    expect(d.getByLabelText("Cupo total")).toHaveValue("");
    expect(d.getByLabelText("Día de facturación")).toHaveValue("");
    fill(d, "Tipo", "checking");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.account.update).toHaveBeenCalledTimes(1));
    const input = api.account.update.mock.calls[0]![1] as Record<string, unknown>;
    for (const key of ["creditLimit", "statementDay", "dueDay", "linkedAccountId"]) {
      expect(input[key] ?? null).toBeNull();
    }
  });

  it("account form: VALIDATION on a card field shows under it; a USD card has no section field and shows the limit hint", async () => {
    api.account.update.mockRejectedValueOnce(
      new ApiError("VALIDATION", "x", { statementDay: "errors.field.invalid" }),
    );
    renderAt("/cards/k1");
    await title();
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Día de facturación");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(d.getByLabelText("Día de facturación")).toHaveAttribute("aria-invalid", "true"));
    expect(screen.getByRole("dialog")).toBeInTheDocument();

    // Currency USD (not the base): no "Sección en dólares", the limit hint shows.
    fill(d, "Moneda", "USD");
    expect(d.queryByLabelText("Sección en dólares")).not.toBeInTheDocument();
    expect(
      d.getByText("Si es la sección en dólares de otra tarjeta, déjalo vacío: se usa el cupo de la tarjeta en pesos."),
    ).toBeInTheDocument();
  });

  it("edge: card fields answered NOT_IMPLEMENTED on save show the form-level 'Aún no disponible'; the dialog stays", async () => {
    api.account.update.mockRejectedValue(notImplemented());
    renderAt("/cards/k1");
    await title();
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText(/Aún no disponible/)).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("sidebar: a card's row links to its card page; its linked USD section's row links to the CLP card", async () => {
    renderAt("/transactions");
    const nav = within(await screen.findByRole("complementary"));
    expect(await nav.findByRole("link", { name: "Visa Prueba" })).toHaveAttribute("href", "#/cards/k1");
    expect(nav.getByRole("link", { name: "Visa Prueba USD" })).toHaveAttribute("href", "#/cards/k1");
    expect(nav.getByRole("link", { name: "Master Prueba USD" })).toHaveAttribute("href", "#/cards/k3");
    // A non-card row is not a link.
    expect(nav.queryByRole("link", { name: "Corriente Prueba" })).not.toBeInTheDocument();
  });

  it("route: /cards/{linked USD section} redirects to its CLP card, replacing history", async () => {
    const history = renderAt("/cards/k2");
    await title();
    expect(history.location.pathname).toBe("/cards/k1");
    expect(history.length).toBe(1);
  });

  it("card page: header and tiles show card_summary's strings", async () => {
    renderAt("/cards/k1");
    const h = await title();
    expect(h).toHaveAttribute("tabindex", "-1");
    const m = main();
    expect(m.getByText(/Banco Prueba/)).toBeInTheDocument();
    expect(m.getByText(/4242/)).toBeInTheDocument();
    expect(m.getByRole("link", { name: "Ver movimientos" })).toHaveAttribute("href", "#/transactions?accountId=k1");
    expect(m.getByRole("button", { name: "Editar tarjeta" })).toBeInTheDocument();
    expect(await m.findByRole("button", { name: "Nueva compra en cuotas" })).toBeInTheDocument();

    expect(await m.findByText("$412.300")).toBeInTheDocument();
    expect(m.getByText(/Pagar hasta el 5 de diciembre/)).toBeInTheDocument();
    expect(m.getByText(/Ciclo 21 de octubre – 20 de noviembre/)).toBeInTheDocument();
    expect(m.getByText("$96.000")).toBeInTheDocument();
    expect(m.getByText(/cierra el 20 de diciembre/)).toBeInTheDocument();
    expect(m.getByText("Cupo utilizado")).toBeInTheDocument();
    expect(m.getByText("$1.240.000")).toBeInTheDocument();
    expect(m.getByText("Cupo disponible")).toBeInTheDocument();
    expect(m.getByText("$760.000")).toBeInTheDocument();
    expect(m.getByText("de $2.000.000")).toBeInTheDocument();
    // Meter from Rust's usedShare/limitState (DEC-115, DEC-118), no TS comparison.
    const meter = m.getByRole("meter", { name: "Cupo utilizado" });
    expect(meter).toHaveAttribute("aria-valuetext", "62,0 %");
    expect(m.getByText("62,0 %")).toBeInTheDocument();
    expect(m.queryByText("Cerca del límite")).not.toBeInTheDocument();
  });

  it("X-907: the used share follows the active language, on screen and read aloud, without asking Rust again", async () => {
    renderAt("/cards/k1");
    await title();
    expect(await main().findByText("62,0 %")).toBeInTheDocument();
    const asked = api.card.summary.mock.calls.length;
    await inEnglish(() => {
      expect(main().getByRole("meter")).toHaveAttribute("aria-valuetext", "62.0%");
      expect(main().getByText("62.0%")).toBeInTheDocument();
    });
    expect(main().getByRole("meter")).toHaveAttribute("aria-valuetext", "62,0 %");
    expect(api.card.summary).toHaveBeenCalledTimes(asked);
  });

  it("card page: limitState near and over show their visible labels whatever the share says", async () => {
    // Contrast: the labels follow Rust's state, not the share (a TS comparison would disagree).
    api.card.summary.mockResolvedValueOnce(cardSummary({ usedShare: percent(1000, "10,0 %"), limitState: "near" }));
    renderAt("/cards/k1");
    await title();
    expect(await screen.findByText("Cerca del límite")).toBeInTheDocument();
    expect(screen.queryByText("Sobre el cupo")).not.toBeInTheDocument();
    cleanup();
    api.card.summary.mockResolvedValueOnce(cardSummary({ usedShare: percent(9950, "99,5 %"), limitState: "over" }));
    renderAt("/cards/k1");
    await title();
    expect(await screen.findByText("Sobre el cupo")).toBeInTheDocument();
    expect(screen.queryByText("Cerca del límite")).not.toBeInTheDocument();
  });

  it("M3 F2: in Mío the card page still reads the combined accounts: its USD section keeps its name", async () => {
    localStorage.setItem("mrk.lens", "personal");
    api.account.list.mockImplementation(async ({ view }: { view: string }) =>
      (view === "combined" ? [card, usdSection, otherUsdCard, checking] : [checking]).map(summaryOf),
    );
    try {
      renderAt("/cards/k1");
      await title();
      expect(await screen.findByRole("region", { name: /Sección en dólares.*Visa Prueba USD/ })).toBeInTheDocument();
    } finally {
      localStorage.removeItem("mrk.lens");
    }
  });

  it("card page: the USD section card shows its strings and the note for its state; Cuotas pendientes lists both cards' plans in order", async () => {
    renderAt("/cards/k1");
    await title();
    const section = within(await screen.findByRole("region", { name: /Sección en dólares/ }));
    expect(section.getByText(/US\$120,00/)).toBeInTheDocument();
    expect(section.getByText(/US\$35,00/)).toBeInTheDocument();
    expect(
      section.getByText("Sin tasa hasta hoy: no está incluida en el cupo utilizado."),
    ).toBeInTheDocument();

    const table = within(screen.getByRole("table", { name: "Cuotas pendientes" }));
    const rows = table.getAllByRole("row").slice(1);
    expect(rows).toHaveLength(2);
    const first = within(rows[0]!);
    expect(first.getByRole("button", { name: /^Ver compra Refrigerador, 12 de noviembre de 2026$/ })).toBeInTheDocument();
    expect(first.getByText("Hogar")).toBeInTheDocument();
    expect(first.getByText("2 de 6")).toBeInTheDocument();
    expect(first.getByText("$104.500")).toBeInTheDocument();
    expect(first.getByText("$418.000")).toBeInTheDocument();
    const second = within(rows[1]!);
    expect(second.getByText("3 de 3")).toBeInTheDocument();
    expect(second.getAllByText("US$50,00")).toHaveLength(2);
  });

  it("card page: 'Ver compra' opens the read-only purchase; Cerrar returns focus to its button", async () => {
    renderAt("/cards/k1");
    await title();
    const view = await screen.findByRole("button", { name: /Ver compra Refrigerador/ });
    view.focus();
    fireEvent.click(view);
    const d = within(await screen.findByRole("dialog"));
    expect(api.tx.get).toHaveBeenCalledWith("p1");
    expect(await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.")).toBeInTheDocument();
    expect(d.queryByRole("textbox")).not.toBeInTheDocument();
    await waitFor(() => expect(d.getByRole("button", { name: "Cerrar" })).toHaveFocus());
    fireEvent.click(d.getByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: /Ver compra Refrigerador/ })).toHaveFocus());
  });

  it("card page: Eliminar from 'Ver compra' deletes with undo; focus goes to the next row once the refetch drops it", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    const d = within(await screen.findByRole("dialog"));
    api.card.summary.mockResolvedValue(cardSummary({ plans: [plan("p2", "Hotel Prueba", { accountId: "k2" })] }));
    fireEvent.click(await d.findByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.tx.delete).toHaveBeenCalledWith("p1"));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: /Ver compra Hotel Prueba/ })).toHaveFocus());
    expect(await screen.findByRole("button", { name: "Deshacer" })).toBeInTheDocument();
  });

  it("tracer: 'Nueva compra en cuotas' opens the dialog on this card; Guardar sends the purchase without firstDueMonth and focuses the new plan", async () => {
    renderAt("/cards/k1");
    await title();
    const opener = await screen.findByRole("button", { name: "Nueva compra en cuotas" });
    fireEvent.click(opener);
    const d = within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
    expect(d.getByRole("radio", { name: "En cuotas" })).toBeChecked();
    expect(d.getByLabelText("Tarjeta")).toHaveValue("k1");
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "6");
    fill(d, "Valor cuota", "104.500");
    fill(d, "Categoría de intereses", "c3");
    fill(d, "Fecha de compra", "2026-11-12");
    fill(d, "Descripción", "Lavadora");
    api.card.summary.mockResolvedValue(
      cardSummary({ plans: [plan("p1", "Refrigerador"), plan("p9", "Lavadora")] }),
    );
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));

    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(api.tx.create).toHaveBeenCalledWith({
      type: "installment_purchase",
      accountId: "k1",
      categoryId: "c1",
      price: { amount: "600.000", currency: "CLP" },
      installments: 6,
      installmentAmount: { amount: "104.500", currency: "CLP" },
      interestCategoryId: "c3",
      budgetMode: "per_installment",
      date: "2026-11-12",
      description: "Lavadora",
      memo: null,
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: /Ver compra Lavadora/ })).toHaveFocus());
  });

  it("edge: a saved purchase that is not listed focuses 'Nueva compra en cuotas'; Cancelar returns to it", async () => {
    renderAt("/cards/k1");
    await title();
    const opener = await screen.findByRole("button", { name: "Nueva compra en cuotas" });
    opener.focus();
    fireEvent.click(opener);
    let d = within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: "Nueva compra en cuotas" })).toHaveFocus());

    fireEvent.click(screen.getByRole("button", { name: "Nueva compra en cuotas" }));
    d = within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "1");
    fill(d, "Valor cuota", "600.000");
    fill(d, "Fecha de compra", "2026-11-12");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(api.card.summary.mock.calls.length).toBeGreaterThanOrEqual(2));
    await waitFor(() => expect(screen.getByRole("button", { name: "Nueva compra en cuotas" })).toHaveFocus());
  });

  it("edge: Editar tarjeta saved returns focus to it after the refetch; cancelled returns to it", async () => {
    renderAt("/cards/k1");
    await title();
    const edit = main().getByRole("button", { name: "Editar tarjeta" });
    edit.focus();
    fireEvent.click(edit);
    let d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(api.card.summary.mock.calls.length).toBeGreaterThanOrEqual(2));
    await waitFor(() => expect(main().getByRole("button", { name: "Editar tarjeta" })).toHaveFocus());

    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(main().getByRole("button", { name: "Editar tarjeta" })).toHaveFocus());
  });

  it("edge: card_summary NOT_IMPLEMENTED shows the not-available block; 'Nueva compra en cuotas' stays enabled", async () => {
    api.card.summary.mockRejectedValue(notImplemented());
    renderAt("/cards/k1");
    await title();
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.queryByText("Cupo utilizado")).not.toBeInTheDocument();
    expect(screen.queryByRole("table", { name: "Cuotas pendientes" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Nueva compra en cuotas" })).toBeEnabled();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("edge: no statement day, no limit and no plans show their states", async () => {
    api.card.summary.mockResolvedValue(
      cardSummary({ statementDay: null, closed: null, open: null, creditLimit: null, available: null, usedShare: null, linked: null, plans: [] }),
    );
    renderAt("/cards/k1");
    await title();
    expect(await screen.findByText("Configura el día de facturación para ver el ciclo.")).toBeInTheDocument();
    expect(main().getAllByRole("button", { name: "Editar tarjeta" })).toHaveLength(2);
    expect(screen.getByText("Sin cupo definido")).toBeInTheDocument();
    expect(screen.queryByRole("meter")).not.toBeInTheDocument();
    expect(screen.getByText("No hay compras en cuotas pendientes.")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: /Sección en dólares/ })).not.toBeInTheDocument();
  });

  it("edge: a card that is gone shows 'no longer available' with Ir a Resumen and hides the controls", async () => {
    api.card.summary.mockRejectedValue(new ApiError("NOT_FOUND", "x"));
    renderAt("/cards/k9");
    expect(await screen.findByText("Esta tarjeta ya no está disponible.")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Ir a Resumen" })).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Nueva compra en cuotas" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Editar tarjeta" })).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Ir a Resumen" }));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Resumen" })).toHaveFocus());
  });

  it("edge: a load error shows the error alert with Reintentar, which asks again", async () => {
    api.card.summary.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderAt("/cards/k1");
    await title();
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    fireEvent.click(retry);
    expect(await screen.findByText("$412.300")).toBeInTheDocument();
  });

  it("late results: an answer for the previous card is dropped; a refetch keeps the tiles with aria-busy", async () => {
    const first = deferred<CardSummaryDto>();
    api.card.summary.mockImplementation(async (q: { accountId: string }) =>
      q.accountId === "k1" ? first.promise : cardSummary({ accountId: "k3", used: money("US$9,00", "USD") }),
    );
    const history = renderAt("/cards/k1");
    await title();
    act(() => history.push("/cards/k3"));
    expect(await screen.findByText("US$9,00")).toBeInTheDocument();
    await act(async () => first.resolve(cardSummary()));
    expect(screen.queryByText("$1.240.000")).not.toBeInTheDocument();

    // Refetch after a write keeps values with aria-busy (no "Cargando…").
    const again = deferred<CardSummaryDto>();
    api.card.summary.mockImplementation(async () => again.promise);
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(screen.getByText("US$9,00").closest("[aria-busy='true']")).not.toBeNull();
    expect(screen.queryByText("Cargando…")).not.toBeInTheDocument();
  });

  it("navigation: Ver movimientos lands focus on the Transacciones title (R13)", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(main().getByRole("link", { name: "Ver movimientos" }));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Transacciones" })).toHaveFocus());
  });

  it("copy: the card page renders in English", async () => {
    // The household's locale applies at bootstrap (i18n/language.ts), so English comes from it.
    const boot = await api.app.bootstrap();
    api.app.bootstrap.mockResolvedValue({
      ...boot,
      household: { ...boot.household, locale: "en" },
      settings: { ...boot.settings, locale: "en" },
    });
    await i18n.changeLanguage("en");
    renderAt("/cards/k1");
    await title();
    expect(await screen.findByText("Limit used")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "New installment purchase" })).toBeInTheDocument();
    expect(screen.getByRole("table", { name: "Pending installments" })).toBeInTheDocument();
  });

  it("journey (REQ-51): create a card, buy in 6 cuotas, see it on the card page", async () => {
    // Start with no cards; the created one is returned by the next list.
    api.account.list.mockResolvedValueOnce([checking].map(summaryOf));
    api.account.create.mockResolvedValue(card);
    renderAt("/transactions");
    fireEvent.click(await screen.findByRole("button", { name: "Nueva cuenta" }));
    const a = within(await screen.findByRole("dialog", { name: "Nueva cuenta" }));
    fill(a, "Nombre", "Visa Prueba");
    fill(a, "Tipo", "credit_card");
    fill(a, "Cupo total", "2.000.000");
    fill(a, "Día de facturación", "20");
    fill(a, "Día de pago", "5");
    fireEvent.click(a.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.account.create).toHaveBeenCalledWith(
        expect.objectContaining({
          name: "Visa Prueba",
          kind: "credit_card",
          creditLimit: { amount: "2.000.000", currency: "CLP" },
          statementDay: 20,
          dueDay: 5,
        }),
      ),
    );

    fireEvent.click(await screen.findByRole("link", { name: "Visa Prueba" }));
    await title();
    fireEvent.click(await screen.findByRole("button", { name: "Nueva compra en cuotas" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "6");
    fill(d, "Valor cuota", "104.500");
    fill(d, "Categoría de intereses", "c3");
    fill(d, "Fecha de compra", "2026-11-12");
    fill(d, "Descripción", "Refrigerador");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.tx.create).toHaveBeenCalledWith(expect.objectContaining({ type: "installment_purchase", installments: 6 })),
    );
    expect(await screen.findByRole("button", { name: /Ver compra Refrigerador/ })).toBeInTheDocument();
  });
});

// ---------- remediation (tyr-verdict iteration 1) ----------

describe("U1 card page — remediation", () => {
  it("F1: a card whose account is archived shows 'no longer available' and hides the controls", async () => {
    api.account.get.mockImplementation(async () => detailOf({ ...card, isArchived: true }));
    renderAt("/cards/k1");
    expect(await screen.findByText("Esta tarjeta ya no está disponible.")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Editar tarjeta" })).not.toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Nueva compra en cuotas" })).not.toBeInTheDocument();
  });

  it("F1: Archivar from Editar tarjeta shows the gone block and focus lands on the title", async () => {
    renderAt("/cards/k1");
    await title();
    const edit = main().getByRole("button", { name: "Editar tarjeta" });
    edit.focus();
    fireEvent.click(edit);
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    api.account.get.mockImplementation(async () => detailOf({ ...card, isArchived: true }));
    fireEvent.click(d.getByRole("button", { name: "Archivar" }));
    expect(await screen.findByText("Esta tarjeta ya no está disponible.")).toBeInTheDocument();
    await waitFor(() => expect(main().getByRole("heading", { level: 1 })).toHaveFocus());
  });

  it("F3: Editar tarjeta saved as a non-card shows the gone block and focus lands on the title", async () => {
    renderAt("/cards/k1");
    await title();
    const edit = main().getByRole("button", { name: "Editar tarjeta" });
    edit.focus();
    fireEvent.click(edit);
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    api.account.get.mockImplementation(async () => detailOf({ ...card, kind: "checking" }));
    api.card.summary.mockRejectedValue(new ApiError("VALIDATION", "x"));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await screen.findByText("Esta tarjeta ya no está disponible.")).toBeInTheDocument();
    await waitFor(() => expect(main().getByRole("heading", { level: 1 })).toHaveFocus());
  });

  it.each([
    ["included", "Incluida en el cupo utilizado, convertida con la última tasa hasta hoy.", false],
    ["noRate", "Sin tasa hasta hoy: no está incluida en el cupo utilizado.", true],
  ])("F6: the USD section with state %s shows its own note", async (state, note, addRates) => {
    const base = cardSummary();
    api.card.summary.mockResolvedValue(cardSummary({ linked: { ...base.linked!, state } }));
    renderAt("/cards/k1");
    const section = within(await screen.findByRole("region", { name: /Sección en dólares/ }));
    expect(section.getByText(note)).toBeInTheDocument();
    const link = section.queryByRole("link", { name: "Agregar tasas" });
    if (addRates) expect(link).toHaveAttribute("href", "#/rates");
    else expect(link).not.toBeInTheDocument();
  });

  it("F4: Cuotas pendientes with more than 50 plans renders a window of rows and states the full count", async () => {
    const many = Array.from({ length: 60 }, (_, i) => plan(`q${i}`, `Compra ${i + 1}`));
    api.card.summary.mockResolvedValue(cardSummary({ plans: many }));
    renderAt("/cards/k1");
    await title();
    const table = await screen.findByRole("table", { name: "Cuotas pendientes" });
    expect(table).toHaveAttribute("aria-rowcount", "61");
    const buttons = within(table).getAllByRole("button", { name: /^Ver compra / });
    expect(buttons.length).toBeGreaterThan(0);
    expect(buttons.length).toBeLessThan(60);
    expect(within(table).getByRole("button", { name: /^Ver compra Compra 1,/ })).toBeInTheDocument();
  });

  it("F21: after Tipo leaves credit card and comes back, all four card fields are empty; the day selects offer —, 1–31", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    for (const label of ["Día de facturación", "Día de pago"]) {
      const days = within(d.getByLabelText(label)).getAllByRole("option").map((o) => o.textContent);
      expect(days).toEqual(["—", ...Array.from({ length: 31 }, (_, i) => String(i + 1))]);
    }
    expect(d.getByLabelText("Día de pago")).not.toHaveValue("");
    expect(d.getByLabelText("Sección en dólares")).not.toHaveValue("");
    fill(d, "Tipo", "checking");
    fill(d, "Tipo", "credit_card");
    for (const label of ["Cupo total", "Día de facturación", "Día de pago", "Sección en dólares"]) {
      expect(d.getByLabelText(label)).toHaveValue("");
    }
  });

  it("F2: a Ver compra answer that arrives after another dialog opened is dropped", async () => {
    const late = deferred<TxDetailDto>();
    api.tx.get.mockReturnValueOnce(late.promise);
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    fireEvent.click(screen.getByRole("button", { name: "Nueva compra en cuotas" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
    fill(d, "Precio", "600.000");
    late.resolve(purchaseDetail);
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.getByRole("dialog", { name: "Nueva transacción" })).toBeInTheDocument();
    expect(control(d, "Precio")).toHaveValue("600.000");
  });

  it("F2: of two Ver compra clicks, only the later one's answer opens", async () => {
    const first = deferred<TxDetailDto>();
    api.tx.get.mockReturnValueOnce(first.promise).mockResolvedValueOnce({ ...purchaseDetail, id: "p2", description: "Hotel Prueba" });
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    fireEvent.click(screen.getByRole("button", { name: /Ver compra Hotel Prueba/ }));
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("Hotel Prueba")).toBeInTheDocument();
    first.resolve(purchaseDetail);
    await new Promise((r) => setTimeout(r, 50));
    expect(d.queryByText("Refrigerador")).not.toBeInTheDocument();
  });

  it("F12: a card whose account detail fails shows the error alert with Reintentar, which asks again", async () => {
    api.account.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderAt("/cards/k1");
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    fireEvent.click(retry);
    expect(await title()).toBeInTheDocument();
  });

  it("F14: a plan whose category is archived is named by its stored name, on the page and in Ver compra", async () => {
    api.category.tree.mockImplementation(async (q: { kind?: string }) =>
      q.kind === "income" ? [] : [node("c1", "Hogar", { isArchived: true }), node("c2", "Viajes"), node("c3", "Intereses")],
    );
    renderAt("/cards/k1");
    await title();
    const rows = within(screen.getByRole("table", { name: "Cuotas pendientes" })).getAllByRole("row").slice(1);
    expect(await within(rows[0]!).findByText("Hogar")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: /Ver compra Refrigerador/ }));
    const d = within(await screen.findByRole("dialog"));
    expect(await d.findByText("Hogar")).toBeInTheDocument();
  });

  it("F16: navigating to a card page whose account list is still loading lands focus on its title", async () => {
    const list = deferred<ReturnType<typeof summaryOf>[]>();
    api.account.list.mockReturnValue(list.promise);
    const history = renderAt("/");
    await screen.findByRole("heading", { level: 1, name: "Resumen" });
    (document.activeElement as HTMLElement | null)?.blur();
    history.push("/cards/k1");
    await new Promise((r) => setTimeout(r, 50));
    expect(screen.queryByRole("heading", { level: 1, name: "Visa Prueba" })).not.toBeInTheDocument();
    list.resolve([card, usdSection, otherUsdCard, checking].map(summaryOf));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Visa Prueba" })).toHaveFocus());
  });

  it("F20: Eliminar on the last plan focuses the previous one; on the only plan, 'Nueva compra en cuotas'", async () => {
    renderAt("/cards/k1");
    await title();
    api.tx.get.mockResolvedValue({ ...purchaseDetail, id: "p2", description: "Hotel Prueba" });
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Hotel Prueba/ }));
    let d = within(await screen.findByRole("dialog"));
    api.card.summary.mockResolvedValue(cardSummary({ plans: [plan("p1", "Refrigerador")] }));
    fireEvent.click(await d.findByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: /Ver compra Refrigerador/ })).toHaveFocus());

    api.tx.get.mockResolvedValue(purchaseDetail);
    fireEvent.click(screen.getByRole("button", { name: /Ver compra Refrigerador/ }));
    d = within(await screen.findByRole("dialog"));
    api.card.summary.mockResolvedValue(cardSummary({ plans: [] }));
    fireEvent.click(await d.findByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: "Nueva compra en cuotas" })).toHaveFocus());
  });
});

describe("U1 card page — iteration 2 remediation", () => {
  const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));
  const many = () => Array.from({ length: 60 }, (_, i) => plan(`q${i}`, `Compra ${i + 1}`));
  const plansTable = () => within(screen.getByRole("table", { name: "Cuotas pendientes" }));

  describe("past 50 plans (virtualized)", () => {
    // jsdom has no layout or scrolling: window.scrollTo moves scrollY and fires scroll, as a browser.
    const scrollTo = async (y: number) => {
      Object.defineProperty(window, "scrollY", { value: y, configurable: true });
      Object.defineProperty(window, "pageYOffset", { value: y, configurable: true });
      await act(async () => window.dispatchEvent(new Event("scroll")));
    };
    beforeEach(() => {
      Object.defineProperty(document.documentElement, "scrollHeight", { value: 100_000, configurable: true });
      vi.spyOn(window, "scrollTo").mockImplementation(((opts: ScrollToOptions) => void scrollTo(opts.top ?? 0)) as never);
    });
    afterEach(async () => {
      await scrollTo(0);
      Object.defineProperty(document.documentElement, "scrollHeight", { value: 0, configurable: true });
    });

    it("F24: a saved purchase listed outside the window is scrolled into view and its 'Ver compra' takes focus", async () => {
      api.card.summary.mockResolvedValue(cardSummary({ plans: many() }));
      renderAt("/cards/k1");
      await title();
      await plansTable().findByRole("button", { name: /^Ver compra Compra 1,/ });
      expect(plansTable().queryByRole("button", { name: /^Ver compra Lavadora/ })).not.toBeInTheDocument();
      fireEvent.click(main().getByRole("button", { name: "Nueva compra en cuotas" }));
      const d = within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
      fill(d, "Categoría", "c1");
      fill(d, "Precio", "600.000");
      fill(d, "Cuotas", "6");
      fill(d, "Valor cuota", "104.500");
      fill(d, "Categoría de intereses", "c3");
      fill(d, "Fecha de compra", "2026-11-12");
      fill(d, "Descripción", "Lavadora");
      api.card.summary.mockResolvedValue(cardSummary({ plans: [...many(), plan("p9", "Lavadora")] }));
      fireEvent.click(d.getByRole("button", { name: "Guardar" }));
      await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
      await waitFor(() => expect(screen.getByRole("button", { name: /^Ver compra Lavadora/ })).toHaveFocus());
    });

    it("F25/F36: the row whose 'Ver compra' has focus stays rendered while the window scrolls; a late plan renders with its row index", async () => {
      api.card.summary.mockResolvedValue(cardSummary({ plans: many() }));
      renderAt("/cards/k1");
      await title();
      const first = await plansTable().findByRole("button", { name: /^Ver compra Compra 1,/ });
      first.focus();
      expect(plansTable().queryByRole("button", { name: /^Ver compra Compra 60,/ })).not.toBeInTheDocument();
      await scrollTo(2000);
      const last = await plansTable().findByRole("button", { name: /^Ver compra Compra 60,/ });
      expect(last.closest("tr")).toHaveAttribute("aria-rowindex", "61");
      expect(first).toBeInTheDocument();
      expect(first).toHaveFocus();
      expect(first.closest("tr")).toHaveAttribute("aria-rowindex", "2");
    });
  });

  it("F26: a failed account refetch after Eliminar keeps the tiles and plans, with no error alert", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    const d = within(await screen.findByRole("dialog"));
    api.account.get.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.card.summary.mockResolvedValue(cardSummary({ plans: [plan("p2", "Hotel Prueba", { accountId: "k2" })] }));
    fireEvent.click(await d.findByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.account.get.mock.results.at(-1)?.type).toBe("return"));
    await waitFor(() => expect(screen.getByRole("button", { name: /Ver compra Hotel Prueba/ })).toHaveFocus());
    await pause(50);
    expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: /Ver compra Hotel Prueba/ })).toHaveFocus();
    expect(main().getByText("Cupo utilizado")).toBeInTheDocument();
  });

  it("F27: a dialog open when the card goes away, once closed, leaves focus on the page title", async () => {
    renderAt("/cards/k1");
    await title();
    const view = await screen.findByRole("button", { name: /Ver compra Refrigerador/ });
    view.focus();
    fireEvent.click(view);
    const d = within(await screen.findByRole("dialog"));
    await d.findByText("Para cambiar este movimiento, elimínalo y regístralo de nuevo.");
    api.account.get.mockImplementation(async () => detailOf({ ...card, isArchived: true }));
    await act(async () => {
      focusManager.setFocused(false);
      focusManager.setFocused(true);
    });
    expect(await screen.findByText("Esta tarjeta ya no está disponible.")).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Cerrar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(main().getByRole("heading", { level: 1 })).toHaveFocus());
    focusManager.setFocused(undefined);
  });

  it("F29: when the account and the summary both fail, one Reintentar asks both again", async () => {
    api.account.get.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    api.card.summary.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    renderAt("/cards/k1");
    fireEvent.click(await screen.findByRole("button", { name: "Reintentar" }));
    await title();
    expect(await main().findByText("Cupo utilizado")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
  });

  it("F30: after a navigation the page's title has focus and the layout keeps no observer on the page", async () => {
    const observe = MutationObserver.prototype.observe;
    const disconnect = MutationObserver.prototype.disconnect;
    const live = new Set<MutationObserver>();
    vi.spyOn(MutationObserver.prototype, "observe").mockImplementation(function (this: MutationObserver, target, options) {
      if ((target as Element).tagName === "MAIN") live.add(this);
      return observe.call(this, target, options);
    });
    vi.spyOn(MutationObserver.prototype, "disconnect").mockImplementation(function (this: MutationObserver) {
      live.delete(this);
      return disconnect.call(this);
    });
    const history = renderAt("/cards/k1");
    await title();
    (document.activeElement as HTMLElement | null)?.blur();
    history.push("/categories");
    const arrived = await screen.findByRole("heading", { level: 1, name: "Categorías" });
    await pause(50);
    expect(arrived).toHaveFocus(); // every page's title takes it now (R13)
    expect(live.size).toBe(0);
  });

  it("F33: Archivar whose summary refetch fails still lands focus on the title", async () => {
    renderAt("/cards/k1");
    await title();
    const edit = main().getByRole("button", { name: "Editar tarjeta" });
    edit.focus();
    fireEvent.click(edit);
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    api.account.get.mockImplementation(async () => detailOf({ ...card, isArchived: true }));
    api.card.summary.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fireEvent.click(d.getByRole("button", { name: "Archivar" }));
    expect(await screen.findByText("Esta tarjeta ya no está disponible.")).toBeInTheDocument();
    await waitFor(() => expect(main().getByRole("heading", { level: 1 })).toHaveFocus());
  });

  it("F34: a Ver compra that fails after another dialog opened shows no error toast", async () => {
    let fail!: (e: unknown) => void;
    api.tx.get.mockReturnValueOnce(new Promise((_, reject) => (fail = reject)));
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    fireEvent.click(screen.getByRole("button", { name: "Nueva compra en cuotas" }));
    await screen.findByRole("dialog", { name: "Nueva transacción" });
    await act(async () => fail(new ApiError("INTERNAL", "x")));
    await pause(50);
    expect(screen.queryByText("Algo salió mal. Intenta de nuevo.")).not.toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Nueva transacción" })).toBeInTheDocument();
  });

  it("REQ-909: a Ver compra that the lock refused shows no error toast", async () => {
    api.tx.get.mockRejectedValueOnce(new ApiError("APP_LOCKED", "x"));
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    await pause(50);
    expect(api.tx.get).toHaveBeenCalled();
    expect(document.querySelector("[data-sonner-toast]")).toBeNull();
  });
});

describe("X-214: a cut card name in the page title shows a tooltip (DEC-247, DEC-273)", () => {
  const cut = stubCut();
  const long = "Visa Prueba Banco Internacional Platinum Viajes";
  const settle = () => act(() => new Promise((r) => setTimeout(r, 20)));

  it("AC4: on hover and on keyboard focus of the title", async () => {
    const named = { ...card, name: long };
    api.account.list.mockResolvedValue([named, checking].map(summaryOf));
    api.account.get.mockResolvedValue(detailOf(named));
    cut.add(long);
    renderAt("/cards/k1");
    const heading = await screen.findByRole("heading", { level: 1, name: long });
    expect(heading.querySelector("[title]")).toBeNull();
    fireEvent.mouseOver(leafWith(long, heading));
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
    // The title's row is the whole header: its buttons are the row's controls (MASTER §5.1).
    fireEvent.mouseLeave(heading.closest("header")!);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => heading.focus());
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
  });

  it("Design P4: keyboard focus on the header's controls shows the cut title and the cut owner", async () => {
    const owner = { id: "m2", displayName: "Pareja Prueba de Nombre Larguísimo", color: "member_b" };
    const boot = await api.app.bootstrap();
    api.app.bootstrap.mockResolvedValue({ ...boot, members: [...boot.members, owner] });
    const named = { ...card, name: long, scope: "personal" as const, ownerMemberId: "m2" };
    api.account.get.mockResolvedValue(detailOf(named));
    cut.add(long);
    cut.add(owner.displayName);
    renderAt("/cards/k1");
    await screen.findByText(owner.displayName);
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => screen.getByRole("link", { name: "Ver movimientos" }).focus());
    const tip = await screen.findByRole("tooltip");
    expect(tip).toHaveTextContent(long);
    expect(tip).toHaveTextContent(owner.displayName);
  });

  it("AC4 edge: a title that fits shows none", async () => {
    renderAt("/cards/k1");
    const heading = await title();
    fireEvent.mouseOver(heading);
    await settle();
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});

// ---------- Design alignment (REQ-1007) ----------

describe("Design P4 — card page", () => {
  const cut = stubCut();
  const plansTable = () => screen.findByRole("table", { name: "Cuotas pendientes" });

  it("SC-9: a long purchase and category are cut, and the row's one tooltip lists both by column", async () => {
    const long = "Refrigerador de dos puertas con dispensador de agua";
    const group = "Electrodomésticos y equipamiento de la casa";
    api.card.summary.mockResolvedValue(cardSummary({ plans: [plan("p1", long)] }));
    api.category.tree.mockImplementation(async (q: { kind?: string }) => (q.kind === "income" ? [] : [node("c1", group)]));
    cut.add(long).add(group);
    renderAt("/cards/k1");
    const table = await plansTable();
    await within(table).findByText(group);
    const button = within(table).getByRole("button", { name: `Ver compra ${long}, 12 de noviembre de 2026` });
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => button.focus());
    expect(await screen.findByRole("tooltip")).toHaveTextContent(`Compra: ${long}Categoría: ${group}`);
    // The date is not part of what is cut.
    expect(leafWith(long, table)).toHaveClass("truncate");
    expect(within(button).getByText("12 de noviembre")).not.toHaveClass("truncate");
  });

  it("SC-10, SC-13: column headers are weight 500 and card titles 16/24, 600", async () => {
    renderAt("/cards/k1");
    const table = await plansTable();
    for (const th of within(table).getAllByRole("columnheader")) expect(th).toHaveClass("font-medium");
    for (const name of [/Sección en dólares/, "Cuotas pendientes"])
      expect(screen.getByRole("heading", { level: 2, name })).toHaveClass("text-base", "font-semibold");
  });

  describe("SC-11: the owner after the title", () => {
    const pareja = { id: "m2", displayName: "Pareja Prueba", color: "member_b" };
    const own = (extra: Partial<AccountDto>) =>
      api.account.get.mockImplementation(async () => detailOf({ ...card, scope: "personal", ownerMemberId: "m2", ...extra }));
    const withTwo = async () => {
      const boot = await api.app.bootstrap();
      api.app.bootstrap.mockResolvedValue({ ...boot, members: [...boot.members, pareja] });
    };
    const header = async () => (await title()).closest("header")!;

    it("a personal card shows its owner's dot and name, outside the title's own name", async () => {
      await withTwo();
      own({});
      renderAt("/cards/k1");
      const h = await header();
      expect(within(h).getByText("Pareja Prueba")).toBeInTheDocument();
      expect(h.querySelector(".bg-member-b")).toHaveAttribute("aria-hidden", "true");
    });

    it("a household card, or a single member, shows none", async () => {
      own({});
      renderAt("/cards/k1");
      expect(within(await header()).queryByText("Pareja Prueba")).not.toBeInTheDocument();
      cleanup();
      await withTwo();
      own({ scope: "household", ownerMemberId: null });
      renderAt("/cards/k1");
      expect((await header()).querySelector("[class*=bg-member]")).toBeNull();
    });
  });

  it("SA-25: 'Agregar tasas' is drawn as the app's links, with its focus ring", async () => {
    const base = cardSummary();
    api.card.summary.mockResolvedValue(cardSummary({ linked: { ...base.linked!, state: "noRate" } }));
    renderAt("/cards/k1");
    expect(await screen.findByRole("link", { name: "Agregar tasas" })).toHaveClass("text-primary", "underline", "focus-visible:ring-[3px]");
  });
});

describe("A1 — axe on the card page (REQ-908)", () => {
  it("the page with a USD section and pending plans", async () => {
    renderAt("/cards/k1");
    await title();
    await screen.findByRole("button", { name: /Ver compra Refrigerador/ });
    screen.getByRole("region", { name: /Sección en dólares/ });
    await expectNoAxeViolations();
  });

  it("no cycle, no limit and no plans", async () => {
    api.card.summary.mockResolvedValue(
      cardSummary({ statementDay: null, closed: null, open: null, creditLimit: null, available: null, usedShare: null, linked: null, plans: [] }),
    );
    renderAt("/cards/k1");
    await screen.findByText("No hay compras en cuotas pendientes.");
    await expectNoAxeViolations();
  });

  it("a card that is gone", async () => {
    api.card.summary.mockRejectedValue(new ApiError("NOT_FOUND", "x"));
    renderAt("/cards/k9");
    await screen.findByText("Esta tarjeta ya no está disponible.");
    await expectNoAxeViolations();
  });

  it("the Ver compra dialog, with its schedule", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: /Ver compra Refrigerador/ }));
    await within(await screen.findByRole("dialog")).findByRole("table");
    await expectNoAxeViolations();
  });

  it("the Nueva compra en cuotas dialog", async () => {
    renderAt("/cards/k1");
    await title();
    fireEvent.click(await screen.findByRole("button", { name: "Nueva compra en cuotas" }));
    await within(await screen.findByRole("dialog", { name: "Nueva transacción" })).findByLabelText("Precio");
    await expectNoAxeViolations();
  });

  it("the Editar tarjeta dialog, with a field error", async () => {
    api.account.update.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { statementDay: "errors.field.invalid" }));
    renderAt("/cards/k1");
    await title();
    fireEvent.click(main().getByRole("button", { name: "Editar tarjeta" }));
    const d = within(await screen.findByRole("dialog", { name: "Editar cuenta" }));
    await d.findByLabelText("Cupo total");
    await expectNoAxeViolations();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(d.getByLabelText("Día de facturación")).toHaveAttribute("aria-invalid", "true"));
    await expectNoAxeViolations();
  });
});
