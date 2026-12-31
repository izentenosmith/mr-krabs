// Acceptance tests for the design alignment of Transacciones and its dialog (REQ-1004), one block
// per criterion of the slice (pages/transactions.md, MASTER §5.1, §7.3). Synthetic data only.
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type SplitPreviewDto, type TxDetailDto, type TxRowDto } from "@mr-krabs/api-client";

import { account } from "@/acceptance/harness";
import { deferred, never, partner, twoMembers, txPage, txRow } from "@/acceptance/m3-fixtures";
import { Toaster } from "@/components/ui/sonner";
import { expectNoAxeViolations } from "@/test/axe";
import { stubCut } from "@/test/cutText";
import { percent } from "@/test/percent";
import { setField } from "@/test/setField";

import { TransactionsPage, type TransactionsPageProps } from "./TransactionsPage";

const api = vi.hoisted(() => ({
  app: { bootstrap: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  participant: { list: vi.fn() },
  installment: { preview: vi.fn() },
  split: { preview: vi.fn() },
  rule: { propose: vi.fn() },
  recurring: { list: vi.fn() },
  dialog: { saveFile: vi.fn() },
  tx: {
    list: vi.fn(),
    get: vi.fn(),
    create: vi.fn(),
    update: vi.fn(),
    editDetails: vi.fn(),
    delete: vi.fn(),
    restore: vi.fn(),
    exportCsv: vi.fn(),
  },
}));
vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const money = (display: string) => ({ minor: "7", currency: "CLP", display });
const mine = account("a1", "Corriente Prueba", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" });
const home = account("hh", "Cuenta Hogar Prueba", "checking", "$1");
const card = account("k1", "Visa Prueba", "credit_card", "$1", { scope: "personal", ownerMemberId: "m-1" });
const leaf = (id: string, kind: "expense" | "income", name: string) => ({
  id, parentId: null, kind, name, icon: null, isArchived: false, sortOrder: 0, children: [],
});
const even: SplitPreviewDto = {
  total: money("$30.000"),
  parts: ["m-1", "m-2"].map((memberId) => ({
    memberId, participantId: null, newParticipantName: null, amount: money("$15.000"), percent: percent(5000, "50,0 %"),
  })),
  remainder: money("$0"),
  remainderKind: null,
  isValid: true,
};
const detail = (extra: Partial<TxDetailDto> = {}) =>
  ({
    id: "t1", kind: "expense", date: "2026-11-20", description: "Feria Prueba", memo: "", accountId: "a1",
    categoryId: "e1", toAccountId: null, amount: money("$45.990"), status: "cleared", deleted: false,
    recurringRuleId: null, installment: null, toAmount: null, payerMemberId: null, attributedMemberId: null,
    split: null, isSettlement: false, reimbursedParticipantId: null, refundReopensDate: false,
    isAccountHidden: false, hiddenAccountMemberId: null, isCounterAccountHidden: false, hiddenCounterAccountMemberId: null,
    ...extra,
  }) as TxDetailDto;
const splitInvalid = () => new ApiError("VALIDATION", "x", { "split.parts.0": "errors.field.invalidPercent" });

beforeEach(() => {
  vi.resetAllMocks();
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.account.list.mockResolvedValue([mine, home, card]);
  api.participant.list.mockResolvedValue([{ id: "p-1", name: "Javiera Prueba", inUse: true }]);
  api.category.tree.mockImplementation(async (q: { kind: string }) =>
    q.kind === "expense" ? [leaf("e1", "expense", "Supermercado")] : [leaf("i1", "income", "Sueldo")],
  );
  api.split.preview.mockResolvedValue(even);
  api.recurring.list.mockResolvedValue([]);
  api.rule.propose.mockResolvedValue(null);
  api.tx.list.mockResolvedValue(txPage(txRow("t1", "Feria Prueba"), txRow("t2", "Luz Prueba")));
  api.tx.get.mockResolvedValue(detail());
});
afterEach(() => void toast.dismiss());

function renderPage(props: Partial<TransactionsPageProps> = {}) {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  render(
    <QueryClientProvider client={client}>
      <TransactionsPage onAccountIdChange={vi.fn()} onMemberIdChange={vi.fn()} onClearDrillDown={vi.fn()} {...props} />
      <Toaster />
    </QueryClientProvider>,
  );
  return client;
}
type Scope = ReturnType<typeof within>;
const button = (name: string, d: Scope = screen as unknown as Scope) => d.getByRole("button", { name });
const row = (name: RegExp) => screen.findByRole("row", { name });
const fill = (d: Scope, label: string, value: string) => {
  const el = d.getAllByLabelText(label).find((e: HTMLElement) => e.matches("input, select, [role=combobox]"))!;
  setField(el, value);
};
const pressable = async () => {
  await screen.findByRole("table");
  await waitFor(() => expect(button("Nuevo")).toBeEnabled());
};
async function openNew() {
  await pressable();
  fireEvent.click(button("Nuevo"));
  return within(await screen.findByRole("dialog", { name: "Nueva transacción" }));
}
async function filledExpense() {
  const d = await openNew();
  fill(d, "Cuenta", "a1");
  fill(d, "Categoría", "e1");
  fill(d, "Monto", "30.000");
  fill(d, "Fecha", "2026-11-20");
  return d;
}
async function shared() {
  const d = await filledExpense();
  fireEvent.click(await d.findByRole("switch", { name: "Compartir" }));
  await waitFor(() => expect(d.getAllByText("$15.000")).toHaveLength(2));
  return d;
}
const line = (d: Scope) => within(d.getByRole("group", { name: "Partes" })).getByRole("status");
const closed = () => waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
const settle = () => act(() => new Promise((r) => setTimeout(r, 30)));
/** Locked as MASTER §7.3 R4 says: it can hold focus, and a press does nothing. */
const expectLocked = (el: HTMLElement) => {
  expect(el).toHaveAttribute("aria-disabled", "true");
  expect(el).not.toHaveAttribute("disabled");
  act(() => el.focus());
  expect(el).toHaveFocus();
};

describe("1 · the header row fits the window (SB-1)", () => {
  it("both selects can shrink and cut their text; the title and the buttons can't", async () => {
    renderPage();
    await pressable();
    // jsdom has no layout: the widths are measured in the browser (session log).
    expect(await screen.findByLabelText("Miembro")).toHaveClass("max-w-40", "shrink-0", "truncate");
    expect(document.getElementById("tx-filter")).toHaveClass("min-w-0", "truncate");
    expect(screen.getByRole("heading", { name: "Transacciones" })).toHaveClass("shrink-0");
  });
});

/** jsdom has no layout: gives the description column a width, under 256 for a narrow list. */
function stubDescriptionWidth() {
  const rect = Element.prototype.getBoundingClientRect;
  let width = 0;
  beforeEach(() => {
    Element.prototype.getBoundingClientRect = function (this: Element) {
      return this.matches("th[data-col=description]") ? ({ ...rect.call(this), width } as DOMRect) : rect.call(this);
    };
  });
  afterEach(() => void (Element.prototype.getBoundingClientRect = rect));
  return (w: number) => void (width = w);
}

describe("2 · a shared row in a narrow list (Design/DEC-1040)", () => {
  const cut = stubCut();
  const description = "Cena de cumpleaños Prueba";
  const setWidth = stubDescriptionWidth();
  beforeEach(() => {
    api.tx.list.mockResolvedValue(
      txPage(txRow("s1", description, { isShared: true, payerMemberId: partner.id, categoryName: "Restaurantes y cafés" })),
    );
  });
  const mark = (r: HTMLElement) => r.querySelector<HTMLElement>("[data-shared-mark]")!;

  it("shows the payer's mark and the icon; the word is still read, and is the mark's tooltip", async () => {
    setWidth(144);
    renderPage();
    const r = await row(/Cena de cumpleaños/);
    await waitFor(() => expect(within(r).getByText("Compartido")).toHaveClass("sr-only"));
    expect(within(r).getByText("Pagó Pareja Prueba")).toHaveClass("sr-only");
    expect(mark(r).querySelector("svg.lucide-users")).toBeInTheDocument();
    fireEvent.mouseOver(mark(r));
    expect((await screen.findByRole("tooltip")).textContent).toBe("Compartido");
    await expectNoAxeViolations(screen.getByRole("table"));
  });

  it("keyboard focus lists it after the row's cut names", async () => {
    setWidth(144);
    cut.add(description).add("Restaurantes y cafés");
    renderPage();
    const r = await row(/Cena de cumpleaños/);
    await waitFor(() => expect(within(r).getByText("Compartido")).toHaveClass("sr-only"));
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => r.focus());
    const tip = await screen.findByRole("tooltip");
    expect([...tip.querySelectorAll("span.block")].map((s) => s.textContent)).toEqual([
      `Descripción: ${description}`,
      "Categoría: Restaurantes y cafés",
      "Compartido",
    ]);
  });

  it.each([[255, true], [256, false]])("a %ipx description column: narrow is %s", async (px, isNarrow) => {
    setWidth(px);
    renderPage();
    const word = within(await row(/Cena de cumpleaños/)).getByText("Compartido");
    await waitFor(() => expect(word.classList.contains("sr-only")).toBe(isNarrow));
  });

  it("in a wide list the word stays and the mark has no tooltip", async () => {
    setWidth(320);
    renderPage();
    const r = await row(/Cena de cumpleaños/);
    expect(within(r).getByText("Compartido")).not.toHaveClass("sr-only");
    fireEvent.mouseOver(mark(r));
    await settle();
    expect(screen.queryByRole("tooltip")).toBeNull();
  });
});

describe("3 · an invalid split shows no old amounts (Design/DEC-1009)", () => {
  it.each(["Partes iguales", "Porcentaje", "Montos fijos"])("%s: — in each part and Revisa las partes.; valid again shows the new answer", async (mode) => {
    renderPage();
    const d = await shared();
    fireEvent.click(d.getByRole("radio", { name: mode }));
    api.split.preview.mockRejectedValue(splitInvalid());
    fill(d, "Monto", "31.000");
    await waitFor(() => expect(line(d)).toHaveTextContent(/^Revisa las partes\.$/));
    expect(d.queryByText("$15.000")).toBeNull();
    expect(d.queryByText("50,0 %")).toBeNull();
    expect(within(d.getByRole("group", { name: "Persona Prueba" })).getByText("—")).toBeInTheDocument();
    expect(within(d.getByRole("group", { name: "Pareja Prueba" })).getByText("—")).toBeInTheDocument();
    expect(line(d)).not.toHaveAttribute("aria-busy");

    api.split.preview.mockResolvedValue({ ...even, total: money("$32.000") });
    fill(d, "Monto", "32.000");
    await waitFor(() => expect(line(d)).toHaveTextContent(/Total \$32\.000.*Cuadra/));
  });
});

describe("4 · empty and filtered lists (SB-6, Design/DEC-1011)", () => {
  beforeEach(() => void api.tx.list.mockResolvedValue(txPage()));
  it.each<[string, Partial<TransactionsPageProps>]>([
    ["category", { filter: { categoryId: "e1" }, drillDown: { categoryId: "e1" } }],
    ["period", { filter: { from: "2026-11-01", to: "2026-11-30" }, drillDown: { month: "2026-11" } }],
    ["member", { memberId: "m-2" }],
  ])("a %s filter with no rows says so and offers Quitar filtro", async (_, props) => {
    const onClearDrillDown = vi.fn();
    renderPage({ ...props, onClearDrillDown });
    const text = await screen.findByText("No hay movimientos con este filtro.");
    expect(screen.queryByText("Aún no hay transacciones")).toBeNull();
    const block = text.parentElement!;
    expect(block).not.toHaveClass("flex-1");
    fireEvent.click(within(block).getByRole("button", { name: "Quitar filtro" }));
    expect(onClearDrillDown).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("heading", { name: "Transacciones" })).toHaveFocus();
  });
  it("a member filter says so even when the household can't be read", async () => {
    api.app.bootstrap.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.tx.list.mockResolvedValue(txPage());
    renderPage({ memberId: "m-2" });
    expect(await screen.findByText("No hay movimientos con este filtro.")).toBeInTheDocument();
    expect(api.tx.list).toHaveBeenLastCalledWith(expect.objectContaining({ memberId: "m-2" }));
  });
  it("with no filter the list invites to record the first one", async () => {
    renderPage();
    expect(await screen.findByText("Aún no hay transacciones")).toBeInTheDocument();
  });
});

describe("5 · the total line's message goes with the line (Design/DEC-1016 rule 7)", () => {
  const mismatch = "Las partes no suman el total; revisa la línea de total.";
  it.each<[string, (d: Scope) => void, (d: Scope) => void]>([
    ["a household account", (d) => fill(d, "Cuenta", "hh"), (d) => fill(d, "Cuenta", "a1")],
    [
      "a type that can't share",
      (d) => fireEvent.click(d.getByRole("radio", { name: "Transferencia" })),
      (d) => fireEvent.click(d.getByRole("radio", { name: "Gasto" })),
    ],
  ])("%s hides the line and the message, which doesn't come back with it", async (_, hide, show) => {
    api.tx.create.mockRejectedValue(new ApiError("VALIDATION", "x", { split: "errors.field.missing" }));
    renderPage();
    const d = await shared();
    fireEvent.click(button("Guardar", d));
    expect(await d.findByText(mismatch)).toBeInTheDocument();
    hide(d);
    await waitFor(() => expect(d.queryByText(mismatch)).toBeNull());
    show(d);
    await settle();
    expect(d.queryByText(mismatch)).toBeNull();
  });
  it("a refusal that arrives once the line is gone still says the save failed", async () => {
    const answer = deferred<never>();
    api.tx.create.mockReturnValue(answer.promise);
    const client = renderPage();
    const d = await shared();
    fireEvent.click(button("Guardar", d));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalled());
    // The form is locked while it saves (MASTER §7.3 R4), so the line goes by the account: it became the household's.
    fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
    // Still a Gasto. Not read from the radio: jsdom unchecks the whole group on a cancelled press, browsers don't.
    expect(d.queryByLabelText("Desde")).toBeNull();
    expect(d.getByLabelText("Categoría")).toBeInTheDocument();
    expect(line(d)).toBeInTheDocument();
    api.account.list.mockResolvedValue([account("a1", "Corriente Prueba", "checking", "$1"), home, card]);
    await act(() => client.invalidateQueries());
    await waitFor(() => expect(within(d.getByRole("group", { name: "Partes" })).queryByRole("status")).toBeNull());
    await act(async () => answer.reject(new ApiError("VALIDATION", "x", { split: "errors.field.missing" })));
    expect(await d.findByText("Revisa los datos ingresados.")).toBeInTheDocument();
    expect(d.queryByText(mismatch)).toBeNull();
  });
});

describe("6 · the Cuotas preview (Design/DEC-1011)", () => {
  it("shows its title, which names the region, inside the box that scrolls", async () => {
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    const region = d.getByRole("region", { name: "Cuotas" });
    expect(region).not.toHaveAttribute("aria-label");
    expect(within(region).getByText("Cuotas")).toBeVisible();
    expect(region).toHaveClass("overflow-y-auto", "max-h-36");
    await expectNoAxeViolations(screen.getByRole("dialog"));
  });
});

describe("7 · shapes (SB-22, DS-12)", () => {
  it("a friend's × comes before the amount, and their list is on the in-form layer", async () => {
    renderPage();
    const d = await shared();
    fireEvent.click(button("Agregar a alguien", d));
    const friend = within(d.getByRole("group", { name: "Nombre" }));
    const remove = friend.getByRole("button", { name: /^Quitar a / });
    expect(remove.compareDocumentPosition(friend.getByText("—")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    fireEvent.change(friend.getByRole("combobox", { name: "Nombre" }), { target: { value: "javi" } });
    expect(friend.getByRole("listbox")).toHaveClass("z-40");
  });
});

describe("7 · the table's shapes (SB-22)", () => {
  it("the header follows the card's corners, and Estado's text is not set on the line's baseline", async () => {
    renderPage();
    const r = await row(/Feria Prueba/);
    expect(screen.getByRole("table").querySelector("thead")).toHaveClass("rounded-t-lg");
    expect(within(r).getByText("Liquidado").closest("span.items-center")).toHaveClass("flex");
  });
});

describe("8 · saving and deleting keep focus (Design/DEC-1005, X-1018)", () => {
  it("while a save runs, Cancelar and Guardar can hold focus and do nothing", async () => {
    api.tx.create.mockImplementation(never);
    renderPage();
    const d = await filledExpense();
    fireEvent.click(button("Guardar", d));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(button("Guardar", d)).toHaveAttribute("aria-busy", "true");
    for (const name of ["Cancelar", "Guardar"]) {
      expectLocked(button(name, d));
      fireEvent.click(button(name, d));
    }
    await settle();
    expect(api.tx.create).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("while a delete runs, Cancelar and Guardar are locked, and Enter in a field saves nothing", async () => {
    api.tx.delete.mockImplementation(never);
    renderPage();
    fireEvent.click(await row(/Feria Prueba/));
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(button("Eliminar", d));
    for (const name of ["Cancelar", "Guardar"]) {
      expectLocked(button(name, d));
      fireEvent.click(button(name, d)); // Enter in a field presses Guardar
    }
    await settle();
    expect(api.tx.update).not.toHaveBeenCalled();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("the read-only summary's Cerrar is locked while its delete runs", async () => {
    api.tx.get.mockResolvedValue(detail({ kind: "transfer", categoryId: null, toAccountId: "hh", isSettlement: true }));
    api.tx.delete.mockImplementation(never);
    renderPage();
    fireEvent.click(await row(/Feria Prueba/));
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(await d.findByRole("button", { name: "Eliminar" }));
    expectLocked(button("Cerrar", d));
    fireEvent.click(button("Cerrar", d));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("the details of an entry with a hidden account: Cancelar and Guardar are locked while they save", async () => {
    api.tx.get.mockResolvedValue(detail({ accountId: "", isAccountHidden: true, hiddenAccountMemberId: "m-2" }));
    api.tx.editDetails.mockImplementation(never);
    renderPage();
    fireEvent.click(await row(/Feria Prueba/));
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(button("Guardar", d));
    await waitFor(() => expect(api.tx.editDetails).toHaveBeenCalledTimes(1));
    for (const name of ["Cancelar", "Guardar"]) {
      expectLocked(button(name, d));
      fireEvent.click(button(name, d));
    }
    await settle();
    expect(api.tx.editDetails).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  // A mouse press gives a button no focus in the Mac app's engine: nothing here focuses Nuevo first.
  it("after a save from Nuevo focus rests on Nuevo, then goes to the saved row once the list shows it", async () => {
    const reload = deferred<ReturnType<typeof txPage>>();
    api.tx.create.mockResolvedValue(detail({ id: "n1" }));
    renderPage();
    const d = await filledExpense();
    api.tx.list.mockReturnValue(reload.promise);
    fireEvent.click(button("Guardar", d));
    await closed();
    await waitFor(() => expect(button("Nuevo")).toHaveFocus());
    await act(async () => reload.resolve(txPage(txRow("n1", "Nueva Prueba"), txRow("t1", "Feria Prueba"))));
    await waitFor(() => expect(screen.getByRole("row", { name: /Nueva Prueba/ })).toHaveFocus());
  });

  it("a cancel from Nuevo gives it focus back", async () => {
    renderPage();
    const d = await openNew();
    fireEvent.click(button("Cancelar", d));
    await closed();
    await waitFor(() => expect(button("Nuevo")).toHaveFocus());
  });

  it("an entry opened by a link has no opener here: after a save focus rests on the title, then the row", async () => {
    const reload = deferred<ReturnType<typeof txPage>>();
    api.tx.update.mockResolvedValue(detail());
    renderPage({ entryId: "t1", onEntryDone: vi.fn() });
    const d = within(await screen.findByRole("dialog"));
    await d.findByRole("button", { name: "Guardar" });
    await screen.findByText("Luz Prueba");
    api.tx.list.mockReturnValue(reload.promise);
    fireEvent.click(button("Guardar", d));
    await closed();
    await waitFor(() => expect(screen.getByRole("heading", { name: "Transacciones" })).toHaveFocus());
    await act(async () => reload.resolve(txPage(txRow("t1", "Feria Prueba"), txRow("t2", "Luz Prueba"))));
    await waitFor(() => expect(screen.getByRole("row", { name: /Feria Prueba/ })).toHaveFocus());
  });

  it("a row that left the list while its dialog was open: after the save focus rests on the title", async () => {
    api.tx.update.mockResolvedValue(detail());
    renderPage();
    const opener = await row(/Feria Prueba/);
    act(() => opener.focus());
    fireEvent.click(opener);
    const d = within(await screen.findByRole("dialog"));
    opener.remove();
    api.tx.list.mockImplementation(never);
    fireEvent.click(button("Guardar", d));
    await waitFor(() => expect(api.tx.update).toHaveBeenCalled());
    await waitFor(() => expect(screen.getByRole("heading", { name: "Transacciones", hidden: true })).toHaveFocus());
  });
});

describe("8 · focus after a rule that can't open", () => {
  it("goes back to the page from the toast that offered it, which is leaving", async () => {
    api.category.tree.mockImplementation(async (q?: { kind?: string }) =>
      q?.kind === "income" ? [leaf("i1", "income", "Sueldo")] : [leaf("e1", "expense", "Supermercado"), leaf("e2", "expense", "Farmacia")],
    );
    api.rule.propose.mockResolvedValue({ texts: ["Feria"], categoryId: "e2", scope: "household", isCovered: false });
    api.tx.update.mockResolvedValue(detail({ categoryId: "e2" }));
    renderPage();
    await pressable();
    const r = await row(/Feria Prueba/);
    act(() => r.focus());
    fireEvent.click(r);
    const d = within(await screen.findByRole("dialog"));
    fill(d, "Categoría", "e2");
    fireEvent.click(button("Guardar", d));
    const offer = await screen.findByRole("button", { name: "Crear regla" });
    await waitFor(() => expect(r).toHaveFocus());
    api.account.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    api.category.tree.mockRejectedValue(new ApiError("INTERNAL", "x"));
    act(() => offer.focus());
    fireEvent.click(offer);
    await waitFor(() => expect(r).toHaveFocus());
  });
});

describe("10 · hidden accounts (M7/X-729)", () => {
  const both = { kind: "transfer" as const, categoryId: null, categoryName: null, ...{
    isAccountHidden: true, hiddenAccountMemberId: "m-2", isCounterAccountHidden: true, hiddenCounterAccountMemberId: "m-2",
  } } satisfies Partial<TxRowDto>;
  it("the transfer icon never shrinks, and with both sides hidden the hint is said once", async () => {
    api.tx.list.mockResolvedValue(txPage(txRow("h1", "Pago Prueba", both)));
    renderPage();
    const r = await row(/Pago Prueba/);
    await waitFor(() => expect(within(r).getAllByText("Cuenta de Pareja Prueba")).toHaveLength(2));
    expect(r.querySelector("svg.lucide-arrow-left-right")).toHaveClass("shrink-0");
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => r.focus());
    expect((await screen.findByRole("tooltip")).textContent).toBe("Solo Pareja Prueba ve cuál es.");
  });

  const cut = stubCut();
  const setWidth = stubDescriptionWidth();
  const oneSide = {
    "the account": { ...both, isCounterAccountHidden: false, hiddenCounterAccountMemberId: null, counterAccountName: "Cuenta Hogar Prueba" },
    "the counterpart": { ...both, isAccountHidden: false, hiddenAccountMemberId: null, accountName: "Corriente Prueba" },
  };
  it.each([
    ["the account", "narrow", 144],
    ["the counterpart", "narrow", 144],
    ["the account", "wide", 320],
    ["the counterpart", "wide", 320],
  ] as const)("a transfer with only %s hidden says whose it is, in a %s list (X-1026)", async (side, size, w) => {
    setWidth(w);
    if (size === "narrow") cut.add("Cuenta de Pareja Prueba");
    api.tx.list.mockResolvedValue(txPage(txRow("h1", "Traspaso Prueba", oneSide[side])));
    renderPage();
    const r = await row(/Traspaso Prueba/);
    const name = await within(r).findByText("Cuenta de Pareja Prueba"); // once: the other side has its own name
    expect(name).not.toHaveClass("sr-only");
    expect(within(r).getByText(side === "the account" ? "Cuenta Hogar Prueba" : "Corriente Prueba")).toBeInTheDocument();
    fireEvent.mouseOver(name);
    const tip = await screen.findByRole("tooltip");
    expect(tip).toHaveTextContent("Solo Pareja Prueba ve cuál es.");
    if (size === "narrow") expect(tip).toHaveTextContent("Cuenta de Pareja Prueba");
  });
});

describe("11 · the export's message (Design/DEC-1007)", () => {
  it("is a plain toast", async () => {
    api.dialog.saveFile.mockResolvedValue("/Users/prueba/movimientos.csv");
    api.tx.exportCsv.mockResolvedValue({ rows: 2 });
    renderPage();
    await pressable();
    fireEvent.click(button("Exportar CSV…"));
    const text = await screen.findByText("Se exportaron 2 transacciones a movimientos.csv.");
    expect(text.closest("[data-sonner-toast]")).not.toHaveAttribute("data-type", "success");
  });
});
