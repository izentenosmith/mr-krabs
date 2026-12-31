// Acceptance tests for M3 U2 (ui-split-editor): the transaction dialog's split editor,
// attribution and the shared/attributed list rows, one per criterion of the worktree's
// `.workflow/brief.md` (specs: pages/transactions.md "M3", approved DEC-219; DEC-210).
// Through `TransactionsPage` only; `@mr-krabs/api-client` is mocked at its public `api`.
// Test seams chosen here (recorded in the brief's Revisions): each person row of the Partes
// region is a `group` named by the person; its value input is "Porcentaje" or "Monto".
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";
import type {
  AccountDto,
  AccountSummaryDto,
  BootstrapDto,
  CategoryNodeDto,
  InstallmentPreviewDto,
  MemberDto,
  Page,
  ParticipantDto,
  SplitPreviewDto,
  SplitPreviewPartDto,
  TxDetailDto,
  TxRowDto,
} from "@mr-krabs/api-client";

import { Toaster } from "@/components/ui/sonner";
import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";
import { inEnglish } from "@/test/inEnglish";
import { percent } from "@/test/percent";

import { bootstrapKey } from "@/features/shell/bootstrap";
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
const oneMember = boot([ana]);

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

type Who = { memberId?: string; participantId?: string; newParticipantName?: string };
const part = (who: Who, amount: string, share: string): SplitPreviewPartDto => ({
  memberId: who.memberId ?? null,
  participantId: who.participantId ?? null,
  newParticipantName: who.newParticipantName ?? null,
  amount: money(amount),
  percent: percent(1, share),
});
function splitPreview(
  parts: SplitPreviewPartDto[],
  extra: Partial<SplitPreviewDto> = {},
): SplitPreviewDto {
  return { total: money("$30.000"), parts, remainder: money("$0"), remainderKind: null, isValid: true, ...extra };
}
const evenTwo = splitPreview([part({ memberId: "m-1" }, "$15.000", "50,0 %"), part({ memberId: "m-2" }, "$15.000", "50,0 %")]);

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

const sharedDetail = detail({
  payerMemberId: "m-1",
  split: {
    mode: "fixed",
    shares: [
      { memberId: "m-1", participantId: null, participantName: null, amount: money("$20.000") },
      { memberId: "m-2", participantId: null, participantName: null, amount: money("$6.000") },
      { memberId: null, participantId: "p-1", participantName: "Javiera Prueba", amount: money("$4.000") },
    ],
  } as TxDetailDto["split"],
});

const installmentPreview = (total: string): InstallmentPreviewDto => ({
  schedule: [{ number: 1, dueMonth: "2027-01", amount: money("$104.500") }],
  total: money(total),
  interest: money("$27.000"),
  defaultInterestCategoryId: "c3",
});

const notImplemented = () => new ApiError("NOT_IMPLEMENTED", "x");
const splitInvalid = (reason: string) => new ApiError("VALIDATION", "x", { split: `errors.field.${reason}` });
// X-206 (Q-ui-split-editor-4 A): a per-part refusal names the part's index in the sent `parts`.
const partInvalid = (i: number, reason: string) =>
  new ApiError("VALIDATION", "x", { [`split.parts.${i}`]: `errors.field.${reason}` });

// ---------- harness ----------

function client() {
  return new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
}

function renderPage() {
  const qc = client();
  render(
    <QueryClientProvider client={qc}>
      <TransactionsPage onAccountIdChange={vi.fn()} />
      <Toaster />
    </QueryClientProvider>,
  );
  return qc;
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

/** A new Gasto from Ana's personal card, 30.000, with Compartir switched on. */
async function sharedExpense(accountId = "pa"): Promise<Scope> {
  const d = await openNew();
  fill(d, "Cuenta", accountId);
  fill(d, "Categoría", "c1");
  fill(d, "Monto", "30.000");
  fill(d, "Fecha", "2026-12-20");
  fireEvent.click(await d.findByRole("switch", { name: "Compartir" }));
  return d;
}

const parts = (d: Scope) => within(d.getByRole("group", { name: "Partes" }));
const person = (d: Scope, name: string) => within(parts(d).getByRole("group", { name }));
const remainderLine = (d: Scope) => parts(d).getByRole("status");
const mode = (d: Scope, name: string) => parts(d).getByRole("radio", { name });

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
const lastPreview = () => api.split.preview.mock.calls.at(-1)?.[0];
const createdInput = () => api.tx.create.mock.calls.at(-1)?.[0];

beforeEach(() => {
  vi.resetAllMocks();
  api.app.bootstrap.mockResolvedValue(twoMembers);
  api.account.list.mockResolvedValue(accounts);
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.installment.preview.mockResolvedValue(installmentPreview("$627.000"));
  api.split.preview.mockResolvedValue(evenTwo);
  api.participant.list.mockResolvedValue([javiera]);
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

// ---------- criteria ----------

describe("M3 U2 split editor and attribution — acceptance", () => {
  it("AC1 tracer: Compartir on a personal Gasto splits equally between both members, previews in Rust and saves the split", async () => {
    renderPage();
    const d = await sharedExpense();
    expect(mode(d, "Partes iguales")).toHaveAttribute("aria-checked", "true");
    const people = parts(d).getAllByRole("group");
    expect(people.map((g) => g.getAttribute("aria-label") ?? g.textContent)).toEqual([
      expect.stringContaining("Ana Prueba"),
      expect.stringContaining("Pedro Prueba"),
    ]);
    expect(person(d, "Ana Prueba").getByText("(pagó)")).toBeInTheDocument();
    expect(person(d, "Ana Prueba").getByRole("checkbox", { name: /^Participa: / })).toBeChecked();
    expect(person(d, "Pedro Prueba").getByRole("checkbox", { name: /^Participa: / })).toBeChecked();

    expect(api.split.preview).not.toHaveBeenCalled();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    expect(lastPreview()).toEqual({
      accountId: "pa",
      amount: { amount: "30.000", currency: "CLP" },
      split: { mode: "equal", parts: [{ memberId: "m-1" }, { memberId: "m-2" }] },
    });
    expect(await person(d, "Ana Prueba").findByText("$15.000")).toBeInTheDocument();
    expect(person(d, "Pedro Prueba").getByText("$15.000")).toBeInTheDocument();
    expect(remainderLine(d)).toHaveTextContent(/Total \$30\.000.*Cuadra/);
    await pause(400);
    expect(api.split.preview).toHaveBeenCalledTimes(1);

    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    const input = createdInput();
    expect(input).toMatchObject({
      type: "expense",
      accountId: "pa",
      split: { mode: "equal", parts: [{ memberId: "m-1" }, { memberId: "m-2" }] },
    });
    expect(input.attributedMemberId ?? null).toBeNull();
  });

  it("AC2 Partes iguales: an unchecked member shows — and is left out of the preview and the save", async () => {
    renderPage();
    const d = await sharedExpense();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    api.split.preview.mockResolvedValue(splitPreview([part({ memberId: "m-1" }, "$30.000", "100,0 %")]));
    fireEvent.click(person(d, "Pedro Prueba").getByRole("checkbox", { name: /^Participa: / }));
    expect(person(d, "Pedro Prueba").getByText("—")).toBeInTheDocument();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(2));
    expect(lastPreview().split).toEqual({ mode: "equal", parts: [{ memberId: "m-1" }] });
    // Nothing about how many rows remain is checked in TS: Guardar still sends it.
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(createdInput().split).toEqual({ mode: "equal", parts: [{ memberId: "m-1" }] });
  });

  it("AC3 Porcentaje: es-CL text sent as typed, Rust's amounts shown, the remainder word follows remainderKind", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Porcentaje"));
    api.split.preview.mockResolvedValue(
      splitPreview([part({ memberId: "m-1" }, "$15.000", "50,0 %"), part({ memberId: "m-2" }, "$9.000", "30,0 %")], {
        remainder: money("$6.000"),
        remainderKind: "missing",
        isValid: false,
      }),
    );
    fireEvent.change(person(d, "Ana Prueba").getByRole("textbox", { name: /^Porcentaje de / }), { target: { value: "50" } });
    fireEvent.change(person(d, "Pedro Prueba").getByRole("textbox", { name: /^Porcentaje de / }), { target: { value: "33,33" } });
    await waitFor(() =>
      expect(lastPreview()?.split).toEqual({
        mode: "percent",
        parts: [
          { memberId: "m-1", value: "50" },
          { memberId: "m-2", value: "33,33" },
        ],
      }),
    );
    expect(await person(d, "Pedro Prueba").findByText("$9.000")).toBeInTheDocument();
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Faltan $6.000"));

    api.split.preview.mockResolvedValue(splitPreview([], { remainder: money("$3.000"), remainderKind: "over", isValid: false }));
    fireEvent.change(person(d, "Pedro Prueba").getByRole("textbox", { name: /^Porcentaje de / }), { target: { value: "60" } });
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Sobran $3.000"));

    api.split.preview.mockResolvedValue(splitPreview([], { remainderKind: null, isValid: false }));
    fireEvent.change(person(d, "Pedro Prueba").getByRole("textbox", { name: /^Porcentaje de / }), { target: { value: "" } });
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Revisa las partes."));
    // An empty input is sent with no value.
    expect(lastPreview().split.parts[1]).toEqual({ memberId: "m-2" });
  });

  it("AC4 Montos fijos: amounts in the account's currency, Rust's percentages shown; a mode change keeps focus and starts values empty", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Porcentaje"));
    fireEvent.change(person(d, "Ana Prueba").getByRole("textbox", { name: /^Porcentaje de / }), { target: { value: "50" } });
    const fixed = mode(d, "Montos fijos");
    fixed.focus();
    fireEvent.click(fixed);
    expect(fixed).toHaveFocus();
    expect(fixed).toHaveAttribute("aria-checked", "true");
    expect(person(d, "Ana Prueba").getByRole("textbox", { name: /^Monto de / })).toHaveValue("");
    api.split.preview.mockResolvedValue(
      splitPreview([part({ memberId: "m-1" }, "$12.000", "40,0 %"), part({ memberId: "m-2" }, "$10.000", "33,3 %")], {
        remainder: money("$8.000"),
        remainderKind: "missing",
        isValid: false,
      }),
    );
    fireEvent.change(person(d, "Ana Prueba").getByRole("textbox", { name: /^Monto de / }), { target: { value: "12.000" } });
    fireEvent.change(person(d, "Pedro Prueba").getByRole("textbox", { name: /^Monto de / }), { target: { value: "10.000" } });
    await waitFor(() =>
      expect(lastPreview()?.split).toEqual({
        mode: "fixed",
        parts: [
          { memberId: "m-1", value: "12.000" },
          { memberId: "m-2", value: "10.000" },
        ],
      }),
    );
    expect(await person(d, "Ana Prueba").findByText("40,0 %")).toBeInTheDocument();
    expect(person(d, "Pedro Prueba").getByText("33,3 %")).toBeInTheDocument();
    await inEnglish(() => expect(d.getByText("33.3%")).toBeInTheDocument());
    expect(remainderLine(d)).toHaveTextContent("Faltan $8.000");
  });

  it("AC5 friends: Agregar a alguien adds a Nombre combobox fed by participant_list; pick → participantId, free text → newParticipantName; X removes with focus moving on", async () => {
    renderPage();
    const d = await sharedExpense();
    const add = parts(d).getByRole("button", { name: "Agregar a alguien" });
    fireEvent.click(add);
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    expect(name).toHaveFocus();
    fireEvent.change(name, { target: { value: "jav" } });
    const option = await screen.findByRole("option", { name: "Javiera Prueba" });
    // Members are never offered.
    expect(screen.queryByRole("option", { name: "Pedro Prueba" })).toBeNull();
    fireEvent.click(option);
    const friend = person(d, "Javiera Prueba");
    expect(friend.getByText("Por cobrar")).toBeInTheDocument();
    // Partes iguales: the name keeps focus after a pick.
    expect(friend.getByRole("combobox", { name: "Nombre" })).toHaveFocus();
    await waitFor(() =>
      expect(lastPreview()?.split.parts).toEqual([{ memberId: "m-1" }, { memberId: "m-2" }, { participantId: "p-1" }]),
    );

    // A name already on a row is not offered again; free text becomes a new participant.
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const second = parts(d).getAllByRole("combobox", { name: "Nombre" }).at(-1)!;
    fireEvent.change(second, { target: { value: "Javi" } });
    await pause(50);
    expect(screen.queryByRole("option", { name: "Javiera Prueba" })).toBeNull();
    fireEvent.change(second, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(second, { key: "Enter" });
    await waitFor(() =>
      expect(lastPreview()?.split.parts).toEqual([
        { memberId: "m-1" },
        { memberId: "m-2" },
        { participantId: "p-1" },
        { newParticipantName: "Tomás Prueba" },
      ]),
    );

    // X on the last row → focus to the previous row's first control.
    fireEvent.click(person(d, "Tomás Prueba").getByRole("button", { name: "Quitar a Tomás Prueba" }));
    expect(parts(d).queryByRole("group", { name: "Tomás Prueba" })).toBeNull();
    expect(person(d, "Javiera Prueba").getByRole("combobox", { name: "Nombre" })).toHaveFocus();
  });

  it("AC5 friends: participant_list failing still accepts a new name", async () => {
    api.participant.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(name, { key: "Enter" });
    await waitFor(() => expect(lastPreview()?.split.parts).toContainEqual({ newParticipantName: "Tomás Prueba" }));
  });

  it("AC6 one member: Compartir shows my row and Agregar a alguien; no Pagó and no Atribuir a", async () => {
    api.app.bootstrap.mockResolvedValue(oneMember);
    renderPage();
    const d = await sharedExpense();
    expect(parts(d).getAllByRole("group").map((g) => g.getAttribute("aria-label"))).toEqual(["Ana Prueba"]);
    expect(parts(d).getByRole("button", { name: "Agregar a alguien" })).toBeInTheDocument();
    expect(d.queryByText(/^Pagó /)).toBeNull();
    fireEvent.click(d.getByRole("switch", { name: "Compartir" }));
    expect(d.queryByLabelText("Atribuir a")).toBeNull();
  });

  it("AC7 Pagó follows the account's owner; another member's account moves its owner first and asks again", async () => {
    renderPage();
    const d = await sharedExpense();
    expect(d.getByText("Pagó Ana Prueba")).toBeInTheDocument();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    fill(d, "Cuenta", "pp");
    expect(await d.findByText("Pagó Pedro Prueba")).toBeInTheDocument();
    expect(parts(d).getAllByRole("group").map((g) => g.getAttribute("aria-label"))).toEqual(["Pedro Prueba", "Ana Prueba"]);
    expect(person(d, "Pedro Prueba").getByText("(pagó)")).toBeInTheDocument();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(2));
    expect(lastPreview()).toMatchObject({ accountId: "pp", split: { parts: [{ memberId: "m-2" }, { memberId: "m-1" }] } });
  });

  it("AC8 Atribuir a: sent while Compartir is off; Compartir on hides and clears it with a note, off shows it on Nadie", async () => {
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Monto", "30.000");
    fill(d, "Fecha", "2026-12-20");
    const attribute = (await d.findByLabelText("Atribuir a")) as HTMLSelectElement;
    expect(Array.from(attribute.options).map((o) => o.text)).toEqual(["Nadie", "Ana Prueba", "Pedro Prueba"]);
    fireEvent.change(attribute, { target: { value: "m-2" } });

    const share = d.getByRole("switch", { name: "Compartir" });
    share.focus();
    fireEvent.click(share);
    expect(d.queryByLabelText("Atribuir a")).toBeNull();
    expect(d.getByText("Al compartir, se quita la atribución.")).toBeInTheDocument();
    expect(share).toHaveFocus();
    fireEvent.click(share);
    expect(d.getByLabelText("Atribuir a")).toHaveValue("");

    fireEvent.change(d.getByLabelText("Atribuir a"), { target: { value: "m-2" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(createdInput()).toMatchObject({ type: "expense", attributedMemberId: "m-2" });
    expect(createdInput().split ?? null).toBeNull();
  });

  it("AC9 edit: a shared entry reopens with Compartir on, Rust's mode and stored parts, and resends what is shown", async () => {
    api.tx.get.mockResolvedValue(sharedDetail);
    api.tx.list.mockResolvedValue({ items: [row("e1", { isShared: true, payerMemberId: "m-1" })], nextCursor: null });
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    const d = within(await screen.findByRole("dialog", { name: "Editar transacción" }));
    expect(await d.findByRole("switch", { name: "Compartir" })).toBeChecked();
    expect(mode(d, "Montos fijos")).toHaveAttribute("aria-checked", "true");
    expect(person(d, "Ana Prueba").getByRole("textbox", { name: /^Monto de / })).toHaveValue("$20.000");
    expect(person(d, "Pedro Prueba").getByRole("textbox", { name: /^Monto de / })).toHaveValue("$6.000");
    expect(person(d, "Javiera Prueba").getByText("Por cobrar")).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    const [, input] = api.tx.update.mock.calls[0]!;
    expect(input.split).toEqual({
      mode: "fixed",
      parts: [
        { memberId: "m-1", value: "$20.000" },
        { memberId: "m-2", value: "$6.000" },
        { participantId: "p-1", value: "$4.000" },
      ],
    });
  });

  it("AC9 edit: an attributed entry shows its member; Compartir off resends neither split nor a stale attribution", async () => {
    api.tx.get.mockResolvedValue(detail({ attributedMemberId: "m-2" }));
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    const d = within(await screen.findByRole("dialog", { name: "Editar transacción" }));
    const attribute = await d.findByLabelText("Atribuir a");
    expect(attribute).toHaveValue("m-2");
    fireEvent.change(attribute, { target: { value: "" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    const [, input] = api.tx.update.mock.calls[0]!;
    expect(input.split ?? null).toBeNull();
    expect(input.attributedMemberId ?? null).toBeNull();
  });

  it("AC10 En cuotas: the split preview waits for the installment total, uses its text, and the split is saved on the purchase", async () => {
    const installment = deferred<InstallmentPreviewDto>();
    api.installment.preview.mockReturnValueOnce(installment.promise);
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    fill(d, "Tarjeta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "6");
    fill(d, "Valor cuota", "104.500");
    fill(d, "Fecha de compra", "2026-12-20");
    fireEvent.click(await d.findByRole("switch", { name: "Compartir" }));
    expect(remainderLine(d)).toHaveTextContent("Corrige las cuotas para repartirlas.");
    await pause(400);
    expect(api.split.preview).not.toHaveBeenCalled();
    await act(async () => installment.resolve(installmentPreview("$627.000")));
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    expect(lastPreview()).toMatchObject({ accountId: "pa", amount: { amount: "$627.000", currency: "CLP" } });

    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(createdInput()).toMatchObject({
      type: "installment_purchase",
      split: { mode: "equal", parts: [{ memberId: "m-1" }, { memberId: "m-2" }] },
    });
  });

  it("AC11 members pending: no Compartir, Pagó or Atribuir a, and Guardar is aria-disabled on a Gasto", async () => {
    api.app.bootstrap.mockReturnValue(new Promise(() => {}));
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "pa");
    expect(d.queryByRole("switch", { name: "Compartir" })).toBeNull();
    expect(d.queryByLabelText("Atribuir a")).toBeNull();
    expect(d.queryByText(/^Pagó /)).toBeNull();
    expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-disabled", "true");
  });

  it("AC11 members failed: Guardar stays aria-disabled except on a new household Gasto; the alert retries", async () => {
    api.app.bootstrap.mockRejectedValueOnce(new ApiError("INTERNAL", "x")).mockResolvedValue(twoMembers);
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "pa");
    expect(await d.findByText("No se pudieron cargar los miembros.")).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-disabled", "true");
    fill(d, "Cuenta", "hh");
    expect(d.getByRole("button", { name: "Guardar" })).not.toHaveAttribute("aria-disabled", "true");
    fill(d, "Cuenta", "pa");
    const retry = d.getByRole("button", { name: "Reintentar" });
    retry.focus();
    fireEvent.click(retry);
    expect(await d.findByRole("switch", { name: "Compartir" })).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Guardar" })).not.toHaveAttribute("aria-disabled", "true");
    expect(d.getByRole("button", { name: "Guardar" })).toHaveFocus(); // Reintentar left (States, R11 a)
  });

  it("AC12 list rows: a shared row names its payer and says Compartido at the full amount; an attributed row names its member", async () => {
    api.tx.list.mockResolvedValue({
      items: [
        row("s1", { description: "Cena Prueba", isShared: true, payerMemberId: "m-2", amount: money("−$30.000") }),
        row("t1", { description: "Farmacia Prueba", attributedMemberId: "m-1" }),
        row("u1", { description: "Luz Prueba" }),
      ],
      nextCursor: null,
    });
    renderPage();
    const shared = within(await screen.findByRole("row", { name: /Cena Prueba/ }));
    expect(shared.getByText("Compartido")).toBeInTheDocument();
    expect(shared.getByText("Pagó Pedro Prueba")).toHaveClass("sr-only");
    expect(shared.getByText("−$30.000")).toBeInTheDocument();
    const attributed = within(screen.getByRole("row", { name: /Farmacia Prueba/ }));
    expect(attributed.getByText("Ana Prueba")).toBeInTheDocument();
    const plain = within(screen.getByRole("row", { name: /Luz Prueba/ }));
    expect(plain.queryByText("Compartido")).toBeNull();
    expect(plain.queryByText(/Prueba$/, { selector: "span.text-xs" })).toBeNull();
  });

  // ---------- edge cases ----------

  it("AC15 preview states: empty amount, NOT_IMPLEMENTED, other errors; none blocks Guardar", async () => {
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Fecha", "2026-12-20");
    fireEvent.click(await d.findByRole("switch", { name: "Compartir" }));
    expect(remainderLine(d)).toHaveTextContent("Completa el monto para repartirlo.");
    expect(person(d, "Ana Prueba").getByText("—")).toBeInTheDocument();
    await pause(400);
    expect(api.split.preview).not.toHaveBeenCalled();

    api.split.preview.mockRejectedValue(notImplemented());
    fill(d, "Monto", "30.000");
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Vista previa aún no disponible."));

    api.split.preview.mockRejectedValue(new ApiError("INTERNAL", "x"));
    fill(d, "Monto", "31.000");
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("No se pudo calcular el reparto."));

    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
  });

  it("AC15 a preview VALIDATION after a mode change leaves no earlier answer on screen (Design/DEC-1009)", async () => {
    renderPage();
    const d = await sharedExpense();
    expect(await person(d, "Ana Prueba").findByText("$15.000")).toBeInTheDocument();
    fireEvent.click(mode(d, "Porcentaje"));
    api.split.preview.mockRejectedValue(splitInvalid("invalidPercent"));
    fireEvent.change(person(d, "Ana Prueba").getByRole("textbox", { name: /^Porcentaje de / }), { target: { value: "abc" } });
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(2));
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent(/^Revisa las partes\.$/));
    expect(person(d, "Ana Prueba").getByText("—")).toBeInTheDocument();
    expect(parts(d).queryByText("$15.000")).toBeNull();
  });

  it("AC15 a preview VALIDATION naming a part (split.parts.<i>) shows its message under that row until the values answer", async () => {
    renderPage();
    const d = await sharedExpense();
    expect(await person(d, "Ana Prueba").findByText("$15.000")).toBeInTheDocument();
    fireEvent.click(mode(d, "Montos fijos"));
    await waitFor(() => expect(lastPreview()?.split.mode).toBe("fixed"));
    api.split.preview.mockRejectedValue(partInvalid(1, "invalidAmount"));
    const pedro = person(d, "Pedro Prueba").getByRole("textbox", { name: /^Monto de / });
    fireEvent.change(pedro, { target: { value: "abc" } });
    expect(await person(d, "Pedro Prueba").findByText("Monto no válido")).toBeInTheDocument();
    expect(person(d, "Ana Prueba").queryByText("Monto no válido")).toBeNull();
    expect(pedro).toHaveAttribute("aria-invalid", "true");
    expect(remainderLine(d)).toHaveTextContent(/^Revisa las partes\.$/); // Design/DEC-1009

    api.split.preview.mockResolvedValue(evenTwo);
    fireEvent.change(pedro, { target: { value: "15.000" } });
    await waitFor(() => expect(person(d, "Pedro Prueba").queryByText("Monto no válido")).toBeNull());
    expect(pedro).not.toHaveAttribute("aria-invalid", "true");
  });

  it("AC18 a save VALIDATION on a part (split.parts.<i>): the row's message and focus on its input, no form-level message", async () => {
    api.tx.create.mockRejectedValue(partInvalid(2, "externalZero"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Montos fijos"));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(name, { key: "Enter" });
    const save = d.getByRole("button", { name: "Guardar" });
    save.focus();
    fireEvent.click(save);
    const friend = person(d, "Tomás Prueba");
    expect(await friend.findByText("Quita a esta persona o asígnale un monto.")).toBeInTheDocument();
    await waitFor(() => expect(friend.getByRole("textbox", { name: /^Monto de / })).toHaveFocus());
    expect(d.queryByText("Revisa los datos ingresados.")).toBeNull();
  });

  it("AC16 late preview: an answer for changed values is dropped; the last one stays aria-busy; focus never moves", async () => {
    const first = deferred<SplitPreviewDto>();
    const second = deferred<SplitPreviewDto>();
    api.split.preview.mockReturnValueOnce(first.promise).mockReturnValueOnce(second.promise);
    renderPage();
    const d = await sharedExpense();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    const amount = control(d, "Monto");
    amount.focus();
    fill(d, "Monto", "40.000");
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(2));
    // The answer for 30.000 arrives after 40.000 was asked: dropped.
    await act(async () => first.resolve(evenTwo));
    expect(person(d, "Ana Prueba").queryByText("$15.000")).toBeNull();
    await act(async () =>
      second.resolve(
        splitPreview([part({ memberId: "m-1" }, "$20.000", "50,0 %"), part({ memberId: "m-2" }, "$20.000", "50,0 %")], {
          total: money("$40.000"),
        }),
      ),
    );
    expect(await person(d, "Ana Prueba").findByText("$20.000")).toBeInTheDocument();
    expect(remainderLine(d)).not.toHaveAttribute("aria-busy", "true");
    expect(remainderLine(d)).toHaveAttribute("aria-live", "polite");
    expect(amount).toHaveFocus();

    // While the next one is in flight, the last answer stays with aria-busy.
    const third = deferred<SplitPreviewDto>();
    api.split.preview.mockReturnValueOnce(third.promise);
    fill(d, "Monto", "50.000");
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(3));
    expect(person(d, "Ana Prueba").getByText("$20.000")).toBeInTheDocument();
    expect(remainderLine(d)).toHaveAttribute("aria-busy", "true");
  });

  it("AC17 household account with Compartir on: region stays, note under Cuenta, no Pagó, no preview; Rust's refusal shows under Cuenta with focus there", async () => {
    api.tx.create.mockRejectedValue(splitInvalid("householdAccount"));
    renderPage();
    const d = await sharedExpense();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    fill(d, "Cuenta", "hh");
    expect(d.getByText("Los gastos de una cuenta del hogar ya son del hogar; no se comparten.")).toBeInTheDocument();
    expect(d.getByRole("switch", { name: "Compartir" })).toBeChecked();
    expect(d.queryByText(/^Pagó /)).toBeNull();
    expect(parts(d).queryByText("(pagó)")).toBeNull();
    expect(parts(d).queryByRole("status")).toBeNull();
    await pause(400);
    expect(api.split.preview).toHaveBeenCalledTimes(1);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(createdInput()).toMatchObject({ accountId: "hh", split: { mode: "equal" } });
    await waitFor(() => expect(control(d, "Cuenta")).toHaveFocus());
    expect(control(d, "Cuenta")).toHaveAttribute("aria-invalid", "true");
  });

  it("AC17 Transferencia with Compartir on: no request, the type message, focus on Tipo; Compartir off from the start hides the switch", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
    expect(d.getByRole("switch", { name: "Compartir" })).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Solo los gastos se comparten; apaga Compartir para guardar.")).toBeInTheDocument();
    expect(api.tx.create).not.toHaveBeenCalled();
    expect(d.getByRole("radio", { name: "Transferencia" })).toHaveFocus();

    fireEvent.click(d.getByRole("switch", { name: "Compartir" }));
    fireEvent.click(d.getByRole("radio", { name: "Gasto" }));
    fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
    expect(d.queryByRole("switch", { name: "Compartir" })).toBeNull();
  });

  it("AC17 Ingreso with Compartir on: the split is sent and Rust's refusal shows under Tipo", async () => {
    api.tx.create.mockRejectedValue(splitInvalid("notAnExpense"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    fill(d, "Categoría", "c9");
    // Picking returns focus to the field a moment later.
    await waitFor(() => expect(d.getByLabelText("Categoría")).toHaveFocus());
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(createdInput()).toMatchObject({ type: "income", split: { mode: "equal" } });
    await waitFor(() => expect(d.getByRole("radio", { name: "Ingreso" })).toHaveFocus());
  });

  it.each([
    ["missing", "Las partes no suman el total; revisa la línea de total."],
    ["over", "Las partes no suman el total; revisa la línea de total."],
    ["noSecondPerson", "Agrega a alguien para compartir o apaga Compartir."],
  ])("AC18 a split VALIDATION (%s) is the form-level message and focus stays on Guardar", async (reason, message) => {
    api.tx.create.mockRejectedValue(splitInvalid(reason));
    renderPage();
    const d = await sharedExpense();
    const save = d.getByRole("button", { name: "Guardar" });
    save.focus();
    fireEvent.click(save);
    expect(await d.findByText(message)).toBeInTheDocument();
    expect(save).toHaveFocus();
    expect(d.getByRole("switch", { name: "Compartir" })).not.toHaveFocus();
  });

  it("AC18 an owner move refused for a reimbursed share: the form message and focus on Cuenta (DEC-210)", async () => {
    api.tx.get.mockResolvedValue(sharedDetail);
    api.tx.update.mockRejectedValue(new ApiError("CONFLICT", "x"));
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    const d = within(await screen.findByRole("dialog", { name: "Editar transacción" }));
    await d.findByRole("switch", { name: "Compartir" });
    fill(d, "Cuenta", "pp");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(
      await d.findByText("No se puede cambiar de dueño: ya hay un reembolso de una de sus partes."),
    ).toBeInTheDocument();
    await waitFor(() => expect(control(d, "Cuenta")).toHaveFocus());
  });

  it("AC19 deleting a shared entry from the dialog waits for Rust; a CONFLICT keeps the dialog, its message and focus on Eliminar", async () => {
    const answer = deferred<null>();
    api.tx.get.mockResolvedValue(sharedDetail);
    api.tx.delete.mockReturnValueOnce(answer.promise);
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    const dialog = await screen.findByRole("dialog", { name: "Editar transacción" });
    const d = within(dialog);
    await d.findByRole("switch", { name: "Compartir" });
    const remove = d.getByRole("button", { name: "Eliminar" });
    remove.focus();
    fireEvent.click(remove);
    expect(dialog).toHaveAttribute("aria-busy", "true");
    expect(screen.queryByText("Transacción eliminada")).toBeNull();
    await act(async () => answer.reject(new ApiError("CONFLICT", "x")));
    expect(
      await d.findByText("No se puede eliminar: ya hay un reembolso de una de sus partes. Elimina primero el reembolso."),
    ).toBeInTheDocument();
    expect(screen.getByRole("dialog", { name: "Editar transacción" })).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Eliminar" })).toHaveFocus();
    expect(screen.queryByText("Transacción eliminada")).toBeNull();
  });

  // ---------- journey ----------

  it("Journey: share a dinner three ways with a new friend, save, and see it marked Compartido in the list", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(name, { key: "Enter" });
    api.tx.list.mockResolvedValue({
      items: [row("n1", { description: "Cena Prueba", isShared: true, payerMemberId: "m-1" })],
      nextCursor: null,
    });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expect(createdInput().split).toEqual({
      mode: "equal",
      parts: [{ memberId: "m-1" }, { memberId: "m-2" }, { newParticipantName: "Tomás Prueba" }],
    });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const shared = within(await screen.findByRole("row", { name: /Cena Prueba/ }));
    expect(shared.getByText("Compartido")).toBeInTheDocument();
    expect(shared.getByText("Pagó Ana Prueba")).toBeInTheDocument();
  });
});

// ---------- tyr-verdict round 1: remediation slices (.workflow/ledger.md) ----------

describe("U2 remediation", () => {
  const zero = "Quita a esta persona o asígnale un monto.";

  /** Montos fijos with a typed friend, Tomás Prueba, after Ana and Pedro. */
  async function fixedWithFriend(): Promise<Scope> {
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Montos fijos"));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(name, { key: "Enter" });
    return d;
  }

  /**
   * The split on screen can still stop being the one that was sent, though the form is locked while
   * it saves (MASTER §7.3 R4, Design/DEC-1071): Pedro joins Ana's household, and gets a row.
   */
  async function pedroJoins(qc: QueryClient, d: Scope) {
    api.app.bootstrap.mockResolvedValue(twoMembers);
    await act(() => qc.invalidateQueries({ queryKey: bootstrapKey }));
    await parts(d).findByRole("group", { name: "Pedro Prueba" });
  }

  /** What the split shows: each row with its fields, and what is on. */
  const splitOnScreen = (d: Scope) => ({
    share: d.getByRole("switch", { name: "Compartir" }).getAttribute("aria-checked"),
    rows: parts(d).getAllByRole("group").map((g) => g.getAttribute("aria-label") ?? g.textContent),
    fields: parts(d).queryAllByRole("textbox").map((f) => (f as HTMLInputElement).value),
    checked: parts(d).queryAllByRole("checkbox").map((c) => c.getAttribute("aria-checked") ?? (c as HTMLInputElement).checked),
    names: parts(d).queryAllByRole("combobox").length,
  });

  /** During a save, these presses change nothing. */
  function expectLockedTo(d: Scope, press: () => void) {
    const before = splitOnScreen(d);
    press();
    expect(splitOnScreen(d)).toEqual(before);
  }

  async function openShared(extra: Partial<TxDetailDto> = {}): Promise<Scope> {
    api.tx.get.mockResolvedValue({ ...sharedDetail, ...extra });
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    return within(await screen.findByRole("dialog", { name: "Editar transacción" }));
  }

  it("F2 members pending: Guardar on a filled Gasto from a personal card sends nothing", async () => {
    api.app.bootstrap.mockReturnValue(new Promise(() => {}));
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Monto", "30.000");
    fill(d, "Fecha", "2026-12-20");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await pause(50);
    expect(api.tx.create).not.toHaveBeenCalled();
  });

  it("F2 members pending: Guardar on an edit sends nothing", async () => {
    api.app.bootstrap.mockReturnValue(new Promise(() => {}));
    api.tx.get.mockResolvedValue(sharedDetail);
    renderPage();
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    const d = within(await screen.findByRole("dialog", { name: "Editar transacción" }));
    await waitFor(() => expect(control(d, "Monto")).toHaveValue("$30.000"));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await pause(50);
    expect(api.tx.update).not.toHaveBeenCalled();
  });

  it("F3 Partes iguales with a member unchecked: a refusal on split.parts.<i> shows under the i-th row sent", async () => {
    api.tx.create.mockRejectedValue(partInvalid(1, "externalZero"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(person(d, "Pedro Prueba").getByRole("checkbox", { name: /^Participa: / }));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(name, { key: "Enter" });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await person(d, "Tomás Prueba").findByText(zero)).toBeInTheDocument();
    expect(person(d, "Pedro Prueba").queryByText(zero)).toBeNull();
  });

  it("F6 a whole-split refusal whose reason has its own errors.field copy shows that copy", async () => {
    api.tx.create.mockRejectedValue(splitInvalid("currencyMismatch"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("No coincide con la moneda de la cuenta")).toBeInTheDocument();
  });

  it("F9 after a save that created a friend, the next Nombre combobox offers that friend", async () => {
    const tomas = { id: "p-2", name: "Tomás Prueba", inUse: true } as ParticipantDto;
    api.participant.list.mockResolvedValueOnce([javiera]).mockResolvedValue([javiera, tomas]);
    renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    const next = await sharedExpense();
    fireEvent.click(parts(next).getByRole("button", { name: "Agregar a alguien" }));
    fireEvent.change(parts(next).getByRole("combobox", { name: "Nombre" }), { target: { value: "tom" } });
    expect(await screen.findByRole("option", { name: "Tomás Prueba" })).toBeInTheDocument();
  });

  it("the names suggested, and a refused part with its message, come into view (Design/DEC-1070)", async () => {
    const shown: Element[] = [];
    const spy = vi.spyOn(Element.prototype, "scrollIntoView").mockImplementation(function (this: Element) {
      shown.push(this);
    });
    onTestFinished(() => spy.mockRestore());
    api.tx.create.mockRejectedValue(partInvalid(2, "externalZero"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Montos fijos"));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    shown.length = 0;
    fireEvent.change(name, { target: { value: "jav" } });
    await waitFor(() => expect(shown).toContain(screen.getByRole("listbox")));
    fireEvent.click(screen.getByRole("option", { name: "Javiera Prueba" }));
    shown.length = 0;
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const message = await person(d, "Javiera Prueba").findByText(zero);
    expect(shown.some((e) => e.contains(message))).toBe(true);
  });

  it("F11 turning Compartir off and on after a refused save shows no row message until a new refusal", async () => {
    api.tx.create.mockRejectedValue(partInvalid(2, "externalZero"));
    renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await person(d, "Tomás Prueba").findByText(zero)).toBeInTheDocument();
    const share = d.getByRole("switch", { name: "Compartir" });
    fireEvent.click(share);
    fireEvent.click(share);
    expect(person(d, "Tomás Prueba").queryByText(zero)).toBeNull();
  });

  it("F12 with Compartir on and Ingreso, the Partes region does not ask for the amount while Monto is filled", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    expect(parts(d).queryByText("Completa el monto para repartirlo.")).toBeNull();
  });

  it("F13 a save refusal of a split no longer on screen shows the form-level split message and moves no focus", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expectLockedTo(d, () => fireEvent.click(person(d, "Tomás Prueba").getByRole("button", { name: "Quitar a Tomás Prueba" })));
    await pedroJoins(qc, d);
    const focused = document.activeElement;
    await act(async () => answer.reject(partInvalid(1, "externalZero")));
    expect(await within(await d.findByRole("alert")).findByText(zero)).toBeInTheDocument();
    expect(document.activeElement).toBe(focused);
  });

  it("F14 En cuotas: while the installment preview is busy for a new total, the split's remainder line is aria-busy until the split for it answers", async () => {
    const next = deferred<InstallmentPreviewDto>();
    api.installment.preview.mockResolvedValueOnce(installmentPreview("$627.000")).mockReturnValueOnce(next.promise);
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    fill(d, "Tarjeta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "6");
    fill(d, "Valor cuota", "104.500");
    fill(d, "Fecha de compra", "2026-12-20");
    fireEvent.click(await d.findByRole("switch", { name: "Compartir" }));
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(1));
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Total $30.000"));
    fill(d, "Cuotas", "12");
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalledTimes(2));
    expect(remainderLine(d)).toHaveAttribute("aria-busy", "true");
  });

  it("F16 a CONFLICT on an edit of a reconciled entry shows the CONFLICT copy, not the owner-move refusal", async () => {
    api.tx.update.mockRejectedValue(new ApiError("CONFLICT", "x"));
    const d = await openShared({ status: "reconciled" });
    await d.findByRole("switch", { name: "Compartir" });
    fill(d, "Cuenta", "pp");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    expect(d.queryByText("No se puede cambiar de dueño: ya hay un reembolso de una de sus partes.")).toBeNull();
  });

  it("F19 a late preview refusal for values changed since is dropped, and the last answer stays aria-busy", async () => {
    const late = deferred<SplitPreviewDto>();
    const current = deferred<SplitPreviewDto>();
    api.split.preview.mockResolvedValueOnce(evenTwo).mockReturnValueOnce(late.promise).mockReturnValueOnce(current.promise);
    renderPage();
    const d = await sharedExpense();
    expect(await person(d, "Ana Prueba").findByText("$15.000")).toBeInTheDocument();
    fill(d, "Monto", "40.000");
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(2));
    fill(d, "Monto", "50.000");
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledTimes(3));
    await act(async () => late.reject(partInvalid(0, "invalidAmount")));
    expect(person(d, "Ana Prueba").queryByText("Monto no válido")).toBeNull();
    expect(person(d, "Ana Prueba").getByText("$15.000")).toBeInTheDocument();
    expect(remainderLine(d)).toHaveAttribute("aria-busy", "true");
  });

  it("F20 picking a friend in Porcentaje moves focus to that row's value input", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Porcentaje"));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    fireEvent.change(parts(d).getByRole("combobox", { name: "Nombre" }), { target: { value: "jav" } });
    fireEvent.click(await screen.findByRole("option", { name: "Javiera Prueba" }));
    await waitFor(() =>
      expect(person(d, "Javiera Prueba").getByRole("textbox", { name: /^Porcentaje de / })).toHaveFocus(),
    );
  });

  it("F22 an Ingreso refused with notAnExpense shows its message under Tipo", async () => {
    api.tx.create.mockRejectedValue(splitInvalid("notAnExpense"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("radio", { name: "Ingreso" }));
    fill(d, "Categoría", "c9");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const message = await d.findByText("Solo los gastos se comparten; apaga Compartir para guardar.");
    expect(d.getByRole("group", { name: "Tipo" })).toHaveAccessibleDescription(message.textContent!);
  });

  it("F23 AC10 asks the split again for each new installment total, and an installment error asks to fix the cuotas", async () => {
    api.installment.preview
      .mockResolvedValueOnce(installmentPreview("$627.000"))
      .mockResolvedValueOnce(installmentPreview("$700.000"))
      .mockRejectedValueOnce(new ApiError("VALIDATION", "x", { installments: "errors.field.invalid" }));
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    fill(d, "Tarjeta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "6");
    fill(d, "Valor cuota", "104.500");
    fill(d, "Fecha de compra", "2026-12-20");
    fireEvent.click(await d.findByRole("switch", { name: "Compartir" }));
    await waitFor(() => expect(lastPreview()?.amount.amount).toBe("$627.000"));
    fill(d, "Cuotas", "12");
    await waitFor(() => expect(lastPreview()?.amount.amount).toBe("$700.000"));
    fill(d, "Cuotas", "0");
    await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Corrige las cuotas para repartirlas."));
  });

  it("F23 AC11 members pending blocks Guardar on En cuotas and on an edit", async () => {
    api.app.bootstrap.mockReturnValue(new Promise(() => {}));
    api.tx.get.mockResolvedValue(sharedDetail);
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-disabled", "true");
    fireEvent.keyDown(d.getByRole("button", { name: "Guardar" }), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(await screen.findByRole("row", { name: /Movimiento e1/ }));
    const e = within(await screen.findByRole("dialog", { name: "Editar transacción" }));
    await waitFor(() => expect(control(e, "Monto")).toHaveValue("$30.000"));
    expect(e.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-disabled", "true");
  });

  it("F23 AC19 a shared delete that succeeds closes the dialog and shows the undo toast", async () => {
    const d = await openShared();
    await d.findByRole("switch", { name: "Compartir" });
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog", { name: "Editar transacción" })).toBeNull());
    expect(await screen.findByText("Transacción eliminada")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Deshacer" })).toBeInTheDocument();
  });

  it("F25 the remainder line's separator and the percent suffix come from the catalogues", async () => {
    i18n.addResource("es-CL", "translation", "tx.split.totalSeparator", "|");
    i18n.addResource("es-CL", "translation", "tx.split.percentSign", "pct");
    try {
      renderPage();
      const d = await sharedExpense();
      await waitFor(() => expect(remainderLine(d)).toHaveTextContent("Total $30.000 |"));
      fireEvent.click(mode(d, "Porcentaje"));
      expect(person(d, "Ana Prueba").getByText("pct")).toBeInTheDocument();
    } finally {
      i18n.addResource("es-CL", "translation", "tx.split.totalSeparator", "·");
      i18n.addResource("es-CL", "translation", "tx.split.percentSign", "%");
    }
  });

  it("F26 reopening a stored split's mode after another brings back its stored values", async () => {
    const d = await openShared();
    const pedro = () => person(d, "Pedro Prueba").getByRole("textbox", { name: /^Monto de / });
    await waitFor(() => expect(pedro()).not.toHaveValue(""));
    const stored = (pedro() as HTMLInputElement).value;
    fireEvent.click(mode(d, "Porcentaje"));
    fireEvent.click(mode(d, "Montos fijos"));
    expect(pedro()).toHaveValue(stored);
  });

  it("F30 while a shared entry's tx_delete runs, Eliminar keeps focus and is aria-busy and aria-disabled, not disabled", async () => {
    api.tx.delete.mockReturnValueOnce(new Promise(() => {}));
    const d = await openShared();
    await d.findByRole("switch", { name: "Compartir" });
    const remove = d.getByRole("button", { name: "Eliminar" });
    remove.focus();
    fireEvent.click(remove);
    await waitFor(() => expect(remove).toHaveAttribute("aria-busy", "true"));
    expect(remove).toHaveAttribute("aria-disabled", "true");
    expect(remove).toBeEnabled();
    expect(remove).toHaveFocus();
    fireEvent.click(remove);
    expect(api.tx.delete).toHaveBeenCalledTimes(1);
  });

  // ---------- tyr-verdict round 2: remediation slices ----------

  it("F42 a part refusal that arrives once the split isn't the one sent shows the form-level split message", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    const share = d.getByRole("switch", { name: "Compartir" });
    act(() => share.focus());
    expectLockedTo(d, () => fireEvent.click(share));
    await pedroJoins(qc, d);
    await act(async () => answer.reject(partInvalid(1, "externalZero")));
    expect(await within(await d.findByRole("alert")).findByText(zero)).toBeInTheDocument();
    expect(share).toHaveFocus();
  });

  it("F54 a refusal of a split no longer on screen shows form-level, not under the row it names", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    const takesPart = person(d, "Ana Prueba").getByRole("checkbox", { name: /^Participa: / });
    act(() => takesPart.focus());
    expectLockedTo(d, () => fireEvent.click(takesPart));
    await pedroJoins(qc, d);
    await act(async () => answer.reject(partInvalid(0, "invalidAmount")));
    expect(await within(await d.findByRole("alert")).findByText("Revisa los datos ingresados.")).toBeInTheDocument();
    expect(d.queryByText("Monto no válido")).toBeNull();
    expect(takesPart).toHaveFocus();
  });

  it("F54 a refusal naming two parts of a split no longer on screen shows both messages", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expectLockedTo(d, () => fireEvent.click(person(d, "Tomás Prueba").getByRole("button", { name: "Quitar a Tomás Prueba" })));
    await pedroJoins(qc, d);
    await act(async () =>
      answer.reject(
        new ApiError("VALIDATION", "x", { "split.parts.0": "errors.field.invalidAmount", "split.parts.1": "errors.field.externalZero" }),
      ),
    );
    const alert = within(await d.findByRole("alert"));
    expect(alert.getByText("Revisa los datos ingresados.")).toBeInTheDocument();
    expect(alert.getByText(zero)).toBeInTheDocument();
  });

  it("F43 while a save is in flight, clicking Eliminar does not delete", async () => {
    api.tx.update.mockReturnValueOnce(new Promise(() => {}));
    const d = await openShared();
    await d.findByRole("switch", { name: "Compartir" });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await pause(50);
    expect(api.tx.delete).not.toHaveBeenCalled();
  });

  it("F47 members failed: Guardar on a Gasto from a personal card sends nothing", async () => {
    api.app.bootstrap.mockRejectedValue(new ApiError("INTERNAL", "x"));
    renderPage();
    const d = await openNew();
    fill(d, "Cuenta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Monto", "30.000");
    fill(d, "Fecha", "2026-12-20");
    await d.findByText("No se pudieron cargar los miembros.");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await pause(50);
    expect(api.tx.create).not.toHaveBeenCalled();
  });

  it("F47 members pending: Guardar on a filled En cuotas sends nothing", async () => {
    api.app.bootstrap.mockReturnValue(new Promise(() => {}));
    renderPage();
    const d = await openNew();
    fireEvent.click(d.getByRole("radio", { name: "En cuotas" }));
    fill(d, "Tarjeta", "pa");
    fill(d, "Categoría", "c1");
    fill(d, "Precio", "600.000");
    fill(d, "Cuotas", "6");
    fill(d, "Valor cuota", "104.500");
    fill(d, "Fecha de compra", "2026-12-20");
    await waitFor(() => expect(api.installment.preview).toHaveBeenCalled());
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await pause(50);
    expect(api.tx.create).not.toHaveBeenCalled();
  });

  it.each([
    ["outOfRange", "Está fuera del rango permitido"],
    ["invalid", "Valor no válido"],
    ["percentNotHundred", "Revisa los datos ingresados."],
  ])("F57 a whole-split refusal (%s) shows its field copy, or the generic VALIDATION copy without one", async (reason, text) => {
    api.tx.create.mockRejectedValue(splitInvalid(reason));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await within(await d.findByRole("alert")).findByText(text)).toBeInTheDocument();
  });

  it("F59 picking a friend in Montos fijos moves focus to that row's Monto", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Montos fijos"));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    fireEvent.change(parts(d).getByRole("combobox", { name: "Nombre" }), { target: { value: "jav" } });
    fireEvent.click(await screen.findByRole("option", { name: "Javiera Prueba" }));
    await waitFor(() => expect(person(d, "Javiera Prueba").getByRole("textbox", { name: /^Monto de / })).toHaveFocus());
  });

  // ---------- tyr-verdict round 3 and Q-ui-split-editor-5: remediation slices ----------

  it("F64 a refusal naming a friend's part of a split no longer on screen shows in the form alert", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expectLockedTo(d, () => {
      fireEvent.click(person(d, "Tomás Prueba").getByRole("button", { name: "Quitar a Tomás Prueba" }));
      fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    });
    await pedroJoins(qc, d);
    await act(async () => answer.reject(partInvalid(1, "externalZero")));
    expect(await within(await d.findByRole("alert")).findByText(zero)).toBeInTheDocument();
  });

  it("F73 a part reason without copy shows the generic VALIDATION copy in the form alert", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expectLockedTo(d, () => fireEvent.click(d.getByRole("switch", { name: "Compartir" })));
    await pedroJoins(qc, d);
    await act(async () => answer.reject(partInvalid(1, "someNewReason")));
    const alert = within(await d.findByRole("alert"));
    expect(alert.getByText("Revisa los datos ingresados.")).toBeInTheDocument();
    expect(alert.queryByText("Revisa este campo")).toBeNull();
  });

  it("F65 the form alert shows each distinct message once", async () => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expectLockedTo(d, () => fireEvent.click(d.getByRole("switch", { name: "Compartir" })));
    await pedroJoins(qc, d);
    await act(async () =>
      answer.reject(
        new ApiError("VALIDATION", "x", { "split.parts.0": "errors.field.someNewReason", "split.parts.1": "errors.field.otherNewReason" }),
      ),
    );
    const alert = within(await d.findByRole("alert"));
    expect(alert.getAllByText("Revisa los datos ingresados.")).toHaveLength(1);
  });

  it("F67 Guardar on Transferencia clears an earlier split alert", async () => {
    api.tx.create.mockRejectedValueOnce(splitInvalid("percentNotHundred"));
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await within(await d.findByRole("alert")).findByText("Revisa los datos ingresados.");
    fireEvent.click(d.getByRole("radio", { name: "Transferencia" }));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await pause(50);
    expect(d.queryByText("Revisa los datos ingresados.")).toBeNull();
  });

  it("F44 while a save is in flight, Eliminar is aria-disabled with the R4 locked look", async () => {
    api.tx.update.mockReturnValueOnce(new Promise(() => {}));
    const d = await openShared();
    await d.findByRole("switch", { name: "Compartir" });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.update).toHaveBeenCalledTimes(1));
    const remove = d.getByRole("button", { name: "Eliminar" });
    expect(remove).toHaveAttribute("aria-disabled", "true");
    expect(remove).toHaveClass("aria-disabled:opacity-50");
    // A mouse press lands on it, keeps focus and does nothing (DEC-1005, N-1015).
    remove.focus();
    expect(remove).not.toHaveClass("aria-disabled:pointer-events-none");
    expect(fireEvent.mouseDown(remove)).toBe(false);
    fireEvent.click(remove);
    expect(remove).toHaveFocus();
    expect(api.tx.delete).not.toHaveBeenCalled();
  });

  it("AC12 marks: a shared row shows its payer's dot and initial hidden from AT; an attributed row shows its member's dot", async () => {
    api.tx.list.mockResolvedValue({
      items: [
        row("s1", { description: "Cena Prueba", isShared: true, payerMemberId: "m-2", amount: money("−$30.000") }),
        row("t1", { description: "Farmacia Prueba", attributedMemberId: "m-2" }),
        row("u1", { description: "Luz Prueba" }),
      ],
      nextCursor: null,
    });
    renderPage();
    const dotOf = (el: HTMLElement) => el.querySelector("span[aria-hidden].rounded-full");
    const shared = await screen.findByRole("row", { name: /Cena Prueba/ });
    expect(dotOf(shared)).toHaveClass("bg-member-b");
    expect(within(shared).getByText("P")).toHaveAttribute("aria-hidden", "true");
    // Pedro is member_b: a missing or wrong colour would draw member_a, the default.
    const attributed = screen.getByRole("row", { name: /Farmacia Prueba/ });
    expect(dotOf(attributed)).toHaveClass("bg-member-b");
    expect(dotOf(screen.getByRole("row", { name: /Luz Prueba/ }))).toBeNull();
    // The page renders here without the app shell's landmarks: axe checks the list itself.
    await expectNoAxeViolations(shared.closest("[role=table], [role=grid], table") as HTMLElement);
  });

  it.each(["Partes iguales", "Porcentaje", "Montos fijos"])("AC20 axe: the dialog with Compartir on in %s", async (name) => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, name));
    await expectNoAxeViolations(screen.getByRole("dialog"));
  });

  it("AC20 axe: the dialog with a friend row and a VALIDATION shown", async () => {
    api.tx.create.mockRejectedValueOnce(partInvalid(2, "externalZero"));
    renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await d.findByText(zero);
    await expectNoAxeViolations(screen.getByRole("dialog"));
  });

  // ---------- post-cap findings V1, V2 (nexus: fix test-first, verdict waits for the owner) ----------

  it("V1 with one member, a shared row has no payer mark: no dot, no initial, no Pagó", async () => {
    api.app.bootstrap.mockResolvedValue(oneMember);
    api.tx.list.mockResolvedValue({
      items: [row("s1", { description: "Cena Prueba", isShared: true, payerMemberId: "m-1", amount: money("−$30.000") })],
      nextCursor: null,
    });
    renderPage();
    const shared = await screen.findByRole("row", { name: /Cena Prueba/ });
    expect(within(shared).getByText("Compartido")).toBeInTheDocument();
    expect(shared.querySelector("span[aria-hidden].rounded-full")).toBeNull();
    expect(within(shared).queryByText("A")).toBeNull();
    expect(within(shared).queryByText("Pagó Ana Prueba")).toBeNull();
  });

  it.each([
    ["required", "Este campo es obligatorio"],
    ["unknown", "Revisa este campo"],
  ])("V2 a part reason (%s) whose copy needs its field reads as the VALIDATION copy in the form alert", async (reason, fieldCopy) => {
    const answer = deferred<TxDetailDto>();
    api.tx.create.mockReturnValueOnce(answer.promise);
    api.app.bootstrap.mockResolvedValue(oneMember);
    const qc = renderPage();
    const d = await fixedWithFriend();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.create).toHaveBeenCalledTimes(1));
    expectLockedTo(d, () => fireEvent.click(d.getByRole("switch", { name: "Compartir" })));
    await pedroJoins(qc, d);
    await act(async () => answer.reject(partInvalid(1, reason)));
    const alert = within(await d.findByRole("alert"));
    expect(alert.getByText("Revisa los datos ingresados.")).toBeInTheDocument();
    expect(alert.queryByText(fieldCopy)).toBeNull();
  });

  // ---------- AC21 real-browser findings (DEC-248: fix test-first in the DEC-230 pass) ----------

  it("AC21-1 a long description truncates with its full text as a tooltip; the shared and attributed marks never truncate", async () => {
    const long = "Cena de cumpleaños Prueba con un nombre largo que no cabe en la columna";
    const other = "Farmacia Prueba con otro nombre largo que tampoco cabe en la columna";
    api.tx.list.mockResolvedValue({
      items: [
        row("s1", { description: long, isShared: true, payerMemberId: "m-2", amount: money("−$30.000") }),
        row("t1", { description: other, attributedMemberId: "m-2" }),
      ],
      nextCursor: null,
    });
    renderPage();
    const shared = await screen.findByRole("row", { name: new RegExp(long) });
    // jsdom measures no layout: the contract is that only the description gives way (DEC-247).
    const text = within(shared).getByText(long);
    expect(text).toHaveClass("truncate");
    // The full text is the DEC-247 tooltip, not a native title (X-213): shown when the text is cut.
    expect(text).not.toHaveAttribute("title");
    Object.defineProperty(text, "scrollWidth", { configurable: true, value: 400 });
    Object.defineProperty(text, "clientWidth", { configurable: true, value: 80 });
    fireEvent.mouseOver(text);
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
    const sharedMark = within(shared).getByText("Compartido");
    expect(sharedMark).toHaveClass("shrink-0");
    expect(sharedMark).not.toHaveClass("truncate");
    expect(within(sharedMark).getByText("P")).toBeInTheDocument();
    const attributed = screen.getByRole("row", { name: new RegExp(other) });
    expect(within(attributed).getByText(other)).toHaveClass("truncate");
    expect(within(attributed).getByText(other)).not.toHaveAttribute("title");
    const name = within(attributed).getByText("Pedro Prueba");
    expect(name).toHaveClass("shrink-0");
    expect(name.querySelector("span[aria-hidden].rounded-full")).toHaveClass("bg-member-b");
  });

  it("AC21-2 Pagó and each member's split row show the member's dot; a friend's row has none", async () => {
    renderPage();
    const d = await sharedExpense();
    const dotOf = (el: HTMLElement | null) => el?.querySelector("span[aria-hidden].rounded-full") ?? null;
    expect(dotOf(d.getByText("Pagó Ana Prueba"))).toHaveClass("bg-member-a");
    expect(dotOf(parts(d).getByRole("group", { name: /Ana Prueba/ }))).toHaveClass("bg-member-a");
    expect(dotOf(parts(d).getByRole("group", { name: /Pedro Prueba/ }))).toHaveClass("bg-member-b");
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    const name = parts(d).getByRole("combobox", { name: "Nombre" });
    fireEvent.change(name, { target: { value: "Tomás Prueba" } });
    fireEvent.keyDown(name, { key: "Enter" });
    expect(dotOf(await parts(d).findByRole("group", { name: /Tomás Prueba/ }))).toBeNull();
  });
});

describe("X-214: a cut member name in a split row shows a tooltip; the payer mark never cuts (DEC-247, DEC-248, DEC-273)", () => {
  const cut = stubCut();
  const long = "Ana María Prueba de los Ángeles Fernández";

  it("AC5: on row hover; keyboard focus on the row's checkbox opens none (DEC-275); (pagó) sits outside the cut name", async () => {
    api.app.bootstrap.mockResolvedValue(boot([{ ...ana, displayName: long }, pedro]));
    cut.add(long);
    renderPage();
    const d = await sharedExpense();
    const row = parts(d).getByRole("group", { name: long });
    const name = leafWith(long, row);
    expect(within(row).getByText("(pagó)")).toBeInTheDocument();
    expect(name).not.toHaveTextContent("(pagó)");
    fireEvent.mouseOver(name);
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
    fireEvent.mouseLeave(row);
    await pause(20);
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
    fireEvent.keyDown(document, { key: "Tab" });
    act(() => within(row).getByRole("checkbox", { name: `Participa: ${long}` }).focus());
    await pause(20);
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });

  it("AC5 (DEC-276, N-210): the row's checkbox and value field name the member in full", async () => {
    api.app.bootstrap.mockResolvedValue(boot([{ ...ana, displayName: long }, pedro]));
    cut.add(long);
    renderPage();
    const d = await sharedExpense();
    const row = parts(d).getByRole("group", { name: long });
    expect(within(row).getByRole("checkbox")).toHaveAccessibleName(`Participa: ${long}`);
    fireEvent.click(mode(d, "Porcentaje"));
    expect(await within(parts(d).getByRole("group", { name: long })).findByRole("textbox")).toHaveAccessibleName(
      `Porcentaje de ${long}`,
    );
    fireEvent.click(mode(d, "Montos fijos"));
    expect(await within(parts(d).getByRole("group", { name: long })).findByRole("textbox")).toHaveAccessibleName(
      `Monto de ${long}`,
    );
  });

  it("AC5 (DEC-276): a participant row's value field names the person in full; it has no Participa checkbox", async () => {
    const friend = "Ana Beatriz Fuentes del Campo";
    renderPage();
    const d = await sharedExpense();
    fireEvent.click(mode(d, "Porcentaje"));
    fireEvent.click(parts(d).getByRole("button", { name: "Agregar a alguien" }));
    fireEvent.change(parts(d).getByRole("combobox", { name: "Nombre" }), { target: { value: friend } });
    const row = await waitFor(() => parts(d).getByRole("group", { name: friend }));
    expect(within(row).getByRole("textbox", { name: /^Porcentaje de / })).toHaveAccessibleName(`Porcentaje de ${friend}`);
    expect(within(row).queryByRole("checkbox")).toBeNull();
    fireEvent.click(mode(d, "Montos fijos"));
    const again = await waitFor(() => parts(d).getByRole("group", { name: friend }));
    expect(within(again).getByRole("textbox", { name: /^Monto de / })).toHaveAccessibleName(`Monto de ${friend}`);
  });

  it("AC5 edge: a member name that fits shows none", async () => {
    renderPage();
    const d = await sharedExpense();
    fireEvent.mouseOver(person(d, "Pedro Prueba").getByText("Pedro Prueba"));
    await pause(20);
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  });
});
