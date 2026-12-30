// M3 U3 acceptance — Liquidar cuentas (REQ-215; pages/settle-up.md, DEC-219/DEC-225; MASTER §7.3).
// One test per criterion of the worktree's `.workflow/brief.md` (approved, M1/DEC-6), through the
// whole App against a mocked `api` (C0's settle-up DTOs; K2 builds the commands). Synthetic data.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory } from "@tanstack/react-router";
import { toast } from "sonner";
import {
  ApiError,
  type AccountDto,
  type AccountSummaryDto,
  type BootstrapDto,
  type MoneyDto,
  type ReceivableDto,
  type SettleBalanceDto,
  type SettleUpDto,
  type SettleUpEntryDto,
  type TxDetailDto,
} from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";
import { leafWith, stubCut } from "@/test/cutText";

import { account, renderApp, testQueryClient } from "./harness";
import { deferred, never, oneMember, twoMembers } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
  settleUp: { summary: vi.fn() },
  settlement: { create: vi.fn() },
  reimbursement: { create: vi.fn() },
  member: { add: vi.fn(), update: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

// ---------- fixtures (synthetic) ----------

const ME = "m-1"; // Persona Prueba, member_a
const PARTNER = "m-2"; // Pareja Prueba, member_b

// `minor` deliberately disagrees with `display`: the page must show `display` verbatim.
const money = (display: string, currency = "CLP"): MoneyDto => ({ minor: "7", currency, display });

const personal = (id: string, name: string, owner: string, currency = "CLP", extra: Partial<AccountDto> = {}) =>
  account(id, name, "checking", "$1", { scope: "personal", ownerMemberId: owner, visibility: "shared_summary", currency, ...extra });

const accounts: AccountSummaryDto[] = [
  personal("a-me", "Corriente Persona", ME),
  personal("a-me-2", "Ahorro Persona", ME),
  personal("a-pa", "Corriente Pareja", PARTNER),
  personal("u-me", "Dólares Persona", ME, "USD"),
  personal("u-pa", "Dólares Pareja", PARTNER, "USD"),
  account("h-clp", "Cuenta Hogar", "checking", "$1"),
  account("h-eur", "Euros Hogar", "checking", "€1", { currency: "EUR" }),
  personal("r-me", "Por cobrar", ME, "CLP", { kind: "other_asset", systemRole: "receivable" }),
];

const balance = (currency: string, debtor: string | null, creditor: string | null, display: string): SettleBalanceDto => ({
  currency,
  debtorMemberId: debtor,
  creditorMemberId: creditor,
  amount: money(display, currency),
});
const even = (currency: string) => balance(currency, null, null, currency === "USD" ? "US$0,00" : "$0");

const entry = (id: string, extra: Partial<SettleUpEntryDto>): SettleUpEntryDto => ({
  entryId: id,
  date: "2026-12-20",
  description: `Movimiento ${id}`,
  currency: "CLP",
  kind: "shared",
  payerMemberId: ME,
  amount: money("$1.000"),
  ...extra,
});

const share = (id: string, date: string, description: string, display: string, currency = "CLP") => ({
  shareId: id,
  entryId: `x-${id}`,
  date,
  description,
  amount: money(display, currency),
});

const receivable = (participant: string, name: string, currency: string, owner: string, display: string, shares: ReceivableDto["shares"]): ReceivableDto => ({
  ownerMemberId: owner,
  participantId: participant,
  participantName: name,
  currency,
  amount: money(display, currency),
  shares,
});

const amigaClp = receivable("p-1", "Amiga Prueba", "CLP", ME, "$18.000", [
  share("s1", "2026-12-20", "Supermercado Líder", "$10.000"),
  share("s2", "2026-12-02", "Cena", "$8.000"),
]);

const summary: SettleUpDto = {
  balances: [balance("CLP", PARTNER, ME, "$45.000"), even("USD")],
  entries: [
    entry("e1", { description: "Supermercado Líder", payerMemberId: ME, amount: money("$30.000") }),
    entry("e2", { date: "2026-12-18", description: "Pago entre miembros", kind: "settlement", payerMemberId: PARTNER, amount: money("$15.000") }),
  ],
  receivables: [amigaClp],
};

const settled: SettleUpDto = { balances: [even("CLP"), even("USD")], entries: [], receivables: [] };

const detail: TxDetailDto = {
  id: "new-1",
  kind: "transfer",
  date: "2026-12-23",
  description: "Pago entre miembros",
  memo: "",
  accountId: "a-pa",
  categoryId: null,
  toAccountId: "a-me",
  amount: money("$45.000"),
  status: "cleared",
  deleted: false,
  recurringRuleId: null,
  installment: null,
  toAmount: null,
  payerMemberId: null,
  attributedMemberId: null,
  split: null,
  isSettlement: true,
};

// ---------- helpers ----------

/** What `settle_up_summary` answers now; a refetch after a write shows what Rust saved. */
let state: SettleUpDto;
let boot: BootstrapDto;

const title = () => screen.findByRole("heading", { level: 1, name: "Liquidar cuentas" });
const card = async (name: string) => screen.findByRole("region", { name });
const between = () => card("Entre ustedes");
const since = () => card("Movimientos desde que quedaron a mano");
const owed = () => card("Lo que te deben");
const primary = () => screen.getByRole("button", { name: "Registrar pago" });
const settle = (currency: string) => screen.getByRole("button", { name: `Saldar ${currency}` });
const reimburseButton = (name: RegExp | string) => screen.getByRole("button", { name });
const dialog = async (name: string | RegExp) => within(await screen.findByRole("dialog", { name }));
const select = (d: ReturnType<typeof within>, label: string) => d.getByLabelText(label) as HTMLSelectElement;
const optionLabels = (el: HTMLSelectElement) => Array.from(el.options).map((o) => o.textContent);
const groupLabels = (el: HTMLSelectElement) => Array.from(el.querySelectorAll("optgroup")).map((g) => g.label);

async function openPage(path = "/settle-up", qc = testQueryClient()) {
  const view = renderApp(path, qc);
  await title();
  return { ...view, qc };
}

/** The page with its data shown. */
async function shown(qc = testQueryClient()) {
  const r = await openPage("/settle-up", qc);
  await within(await between()).findByText("$45.000");
  return r;
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 11, 23, 12)); // 23 Dec 2026
  toast.dismiss();
  localStorage.clear();
  void i18n.changeLanguage("es-CL");
  state = summary;
  boot = twoMembers;
  api.app.bootstrap.mockImplementation(() => Promise.resolve(boot));
  api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
  api.account.list.mockResolvedValue(accounts);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.settleUp.summary.mockImplementation(() => Promise.resolve(state));
  api.settlement.create.mockResolvedValue(detail);
  api.reimbursement.create.mockResolvedValue({ ...detail, isSettlement: false, accountId: "r-me" });
});
afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

describe("M3 U3 — Liquidar cuentas (REQ-215)", () => {
  // ---------- happy path ----------

  it("AC1 tracer: nav row after Patrimonio; title + Registrar pago; one balance row per currency in Rust's order, debtor owes creditor, Saldar {moneda}; zero reads Están a mano", async () => {
    await openPage();
    const nav = within(screen.getByRole("navigation"));
    const labels = nav.getAllByRole("link").map((l) => l.textContent?.trim());
    expect(labels.indexOf("Liquidar cuentas")).toBe(labels.indexOf("Patrimonio") + 1);
    expect(labels.indexOf("Tasas de cambio")).toBe(labels.indexOf("Liquidar cuentas") + 1);
    expect(nav.getByRole("link", { name: "Liquidar cuentas" })).toHaveAttribute("aria-current", "page");

    const b = within(await between());
    await b.findByText("$45.000");
    expect(primary()).toBeInTheDocument();
    const rows = b.getAllByRole("listitem");
    expect(rows).toHaveLength(2);
    expect(within(rows[0]!).getByText("CLP")).toBeInTheDocument();
    expect(rows[0]).toHaveTextContent("Pareja Prueba le debe a Persona Prueba");
    expect(rows[0]!.querySelectorAll("span[aria-hidden].rounded-full")).toHaveLength(2); // both dots, names in text
    expect(within(rows[0]!).getByText("$45.000")).toHaveClass("tabular-nums");
    expect(within(rows[0]!).getByRole("button", { name: "Saldar CLP" })).toBeInTheDocument();
    expect(within(rows[1]!).getByText("USD")).toBeInTheDocument();
    expect(rows[1]).toHaveTextContent("Están a mano");
    expect(within(rows[1]!).queryByRole("button")).toBeNull();
    expect(within(rows[1]!).queryByText("US$0,00")).toBeNull();
  });

  it("AC1 edge: balances [] shows one Están a mano row without a currency", async () => {
    state = { balances: [], entries: [], receivables: [] };
    await openPage();
    const b = within(await between());
    const rows = await b.findAllByRole("listitem");
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent(/^Están a mano$/);
    expect(b.queryByRole("button")).toBeNull();
  });

  it("AC1 en: the page reads in English", async () => {
    // The UI language follows the household's locale unless this device chose one (DEC-16).
    boot = { ...twoMembers, household: { ...twoMembers.household!, locale: "en" }, settings: { ...twoMembers.settings!, locale: "en" } };
    renderApp("/settle-up");
    await screen.findByRole("heading", { level: 1, name: "Settle up" });
    const b = within(await card("Between you"));
    await b.findByText("$45.000");
    expect(b.getAllByRole("listitem")[0]).toHaveTextContent("Pareja Prueba owes Persona Prueba");
    expect(b.getByText("You're even")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Settle CLP" })).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Record payment" })).toBeInTheDocument();
  });

  it("AC2 Movimientos: a caption per non-zero currency, Rust's order, short day, description links to /transactions?entryId=, shared and settlement markers, display amounts", async () => {
    await shown();
    const s = within(await since());
    expect(s.getByText("CLP")).toBeInTheDocument();
    expect(s.queryByText("USD")).toBeNull(); // USD is even: no caption
    const rows = s.getAllByRole("listitem");
    expect(rows.map((r) => within(r).getByRole("link").textContent)).toEqual(["Supermercado Líder", "Pago entre miembros"]);
    expect(within(rows[0]!).getByText("20 dic")).toBeInTheDocument();
    expect(within(rows[0]!).getByRole("link")).toHaveAttribute("href", expect.stringContaining("/transactions?entryId=e1"));
    expect(rows[0]).toHaveTextContent("Compartido · Pagó Persona Prueba");
    expect(within(rows[0]!).getByText("$30.000")).toBeInTheDocument();
    expect(within(rows[1]!).getByText("18 dic")).toBeInTheDocument();
    expect(rows[1]).toHaveTextContent("Pareja Prueba → Persona Prueba");
    expect(rows[1]!.querySelectorAll("span[aria-hidden].rounded-full")).toHaveLength(2);
    expect(within(rows[1]!).getByText("$15.000")).toBeInTheDocument();
  });

  it("AC2 edge: every currency at zero → only 'No hay gastos compartidos pendientes.'", async () => {
    state = settled;
    await openPage();
    const s = within(await since());
    expect(await s.findByText("No hay gastos compartidos pendientes.")).toBeInTheDocument();
    expect(s.queryAllByRole("link")).toHaveLength(0);
  });

  it("AC3 Lo que te deben: participant · currency, owner dot and name, group amount, Registrar reembolso named with owner, the open shares under it", async () => {
    await shown();
    const o = within(await owed());
    const group = o.getByRole("group", { name: /Amiga Prueba · CLP/ });
    const g = within(group);
    expect(group).toHaveTextContent("Persona Prueba");
    expect(group.querySelector("span[aria-hidden].rounded-full")).not.toBeNull();
    expect(g.getByText("$18.000")).toBeInTheDocument();
    expect(g.getByRole("button", { name: "Registrar reembolso de Amiga Prueba en CLP para Persona Prueba" })).toBeInTheDocument();
    const shares = g.getAllByRole("listitem");
    expect(shares).toHaveLength(2);
    expect(shares[0]).toHaveTextContent(/20 dic.*Supermercado Líder.*\$10\.000/);
    expect(shares[1]).toHaveTextContent(/2 dic/);
    expect(shares[1]).toHaveTextContent(/Cena.*\$8\.000/);
  });

  it("AC3 edge: no receivables → 'Nadie te debe nada.'", async () => {
    state = { ...summary, receivables: [] };
    await shown();
    expect(within(await owed()).getByText("Nadie te debe nada.")).toBeInTheDocument();
  });

  it("AC4 Registrar pago from the primary: personal accounts of both members grouped by member, no Por cobrar/household; hint; today; sends settlement_create as typed; closes and refetches", async () => {
    await shown();
    fireEvent.click(primary());
    const d = await dialog("Registrar pago");
    for (const label of ["Desde", "Hacia"]) {
      const el = select(d, label);
      expect(groupLabels(el)).toEqual(["Persona Prueba", "Pareja Prueba"]);
      const names = optionLabels(el);
      expect(names).toEqual(expect.arrayContaining(["Corriente Persona", "Ahorro Persona", "Dólares Persona", "Corriente Pareja", "Dólares Pareja"]));
      expect(names).not.toContain("Por cobrar");
      expect(names).not.toContain("Cuenta Hogar");
      expect(names).not.toContain("Euros Hogar");
    }
    expect(d.getByText("Puedes pagar una parte. Si pagas más de lo que se debe, el saldo se invierte.")).toBeInTheDocument();
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-12-23");
    expect(d.getByLabelText("Descripción")).toHaveAttribute("placeholder", "Pago entre miembros");

    fireEvent.change(select(d, "Desde"), { target: { value: "a-pa" } });
    fireEvent.change(select(d, "Hacia"), { target: { value: "a-me" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "20.000" } });
    const calls = api.settleUp.summary.mock.calls.length;
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.settlement.create).toHaveBeenCalledWith({
        fromAccountId: "a-pa",
        toAccountId: "a-me",
        amount: { amount: "20.000", currency: "CLP" },
        date: "2026-12-23",
        description: null,
      }),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(api.settleUp.summary.mock.calls.length).toBeGreaterThan(calls));
  });

  it("AC4: Monto's currency follows Desde (USD account → USD)", async () => {
    await shown();
    fireEvent.click(primary());
    const d = await dialog("Registrar pago");
    fireEvent.change(select(d, "Desde"), { target: { value: "u-pa" } });
    fireEvent.change(select(d, "Hacia"), { target: { value: "u-me" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "10" } });
    fireEvent.change(d.getByLabelText("Descripción"), { target: { value: "Vuelto viaje" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.settlement.create).toHaveBeenCalledWith(
        expect.objectContaining({ amount: { amount: "10", currency: "USD" }, description: "Vuelto viaje" }),
      ),
    );
  });

  it("AC5 Saldar presets Desde = the debtor's first personal account, Hacia = the creditor's, Monto = the balance's display text", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    expect(select(d, "Desde")).toHaveValue("a-pa");
    expect(select(d, "Hacia")).toHaveValue("a-me");
    expect(d.getByLabelText("Monto")).toHaveValue("$45.000");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.settlement.create).toHaveBeenCalledWith(
        expect.objectContaining({ fromAccountId: "a-pa", toAccountId: "a-me", amount: { amount: "$45.000", currency: "CLP" } }),
      ),
    );
  });

  it("AC5 contrast: from the primary nothing but Fecha is preset", async () => {
    await shown();
    fireEvent.click(primary());
    const d = await dialog("Registrar pago");
    expect(d.getByLabelText("Monto")).toHaveValue("");
    expect(d.getByLabelText("Descripción")).toHaveValue("");
  });

  it("AC6 after a payment, focus rests on the opener while the summary refetches (cards keep content, aria-busy), then moves to that currency's Saldar", async () => {
    await shown();
    const opener = settle("CLP");
    fireEvent.click(opener);
    const d = await dialog("Registrar pago");
    const refetch = deferred<SettleUpDto>();
    api.settleUp.summary.mockImplementationOnce(() => refetch.promise);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(opener).toHaveFocus());
    expect(screen.queryByText("Cargando…")).toBeNull(); // R9 a: never flashes
    expect(await between()).toHaveAttribute("aria-busy", "true");
    expect(within(await between()).getByText("$45.000")).toBeInTheDocument();
    await act(async () => refetch.resolve({ ...summary, balances: [balance("CLP", PARTNER, ME, "$25.000"), even("USD")] }));
    await within(await between()).findByText("$25.000");
    await waitFor(() => expect(settle("CLP")).toHaveFocus());
    expect(await between()).not.toHaveAttribute("aria-busy", "true");
  });

  it("AC6 R6 (F3): a second save in one mount keeps focus on its opener until its own refetch lands", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    let d = await dialog("Registrar pago");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(settle("CLP")).toHaveFocus());
    fireEvent.click(primary());
    d = await dialog("Registrar pago");
    const refetch = deferred<SettleUpDto>();
    api.settleUp.summary.mockImplementationOnce(() => refetch.promise);
    fireEvent.change(select(d, "Desde"), { target: { value: "a-pa" } });
    fireEvent.change(select(d, "Hacia"), { target: { value: "a-me" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1000" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await new Promise((r) => setTimeout(r, 50));
    expect(primary()).toHaveFocus();
    await act(async () => refetch.resolve(summary));
  });

  it("AC9 (F9): a cancel after an earlier save's refetch landed returns focus to the cancelled dialog's opener", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    let d = await dialog("Registrar pago");
    const refetch = deferred<SettleUpDto>();
    api.settleUp.summary.mockImplementationOnce(() => refetch.promise);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    fireEvent.click(primary());
    d = await dialog("Registrar pago");
    await act(async () => refetch.resolve(summary));
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await new Promise((r) => setTimeout(r, 50));
    expect(primary()).toHaveFocus();
  });

  it("Edge R10 (F10): focus that had left Saldar for the body is not moved when an uncaused refetch removes it", async () => {
    const { qc } = await shown();
    act(() => settle("CLP").focus());
    act(() => (document.activeElement as HTMLElement).blur());
    state = settled;
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(screen.queryByRole("button", { name: "Saldar CLP" })).toBeNull());
    await new Promise((r) => setTimeout(r, 30));
    expect(document.body).toHaveFocus();
  });

  it("AC9 R11 (F11): Cancel after a refetch removed the opener focuses Registrar pago", async () => {
    const { qc } = await shown();
    fireEvent.click(settle("CLP"));
    await dialog("Registrar pago");
    state = { ...summary, balances: [even("CLP"), even("USD")] };
    await act(() => qc.invalidateQueries({ queryKey: ["settleUp"] }));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Saldar CLP" })).toBeNull());
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await new Promise((r) => setTimeout(r, 30));
    expect(primary()).toHaveFocus();
  });

  it("Edge R11 (F12): an uncaused refetch that removes a focused Movimientos link moves focus by the page's order", async () => {
    const { qc } = await shown();
    const link = within(await since()).getAllByRole("link")[0]!;
    act(() => link.focus());
    state = settled;
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(link).not.toBeInTheDocument());
    await waitFor(() => expect(primary()).toHaveFocus());
  });

  it("Edge (F15): checking a share after Elige al menos una parte removes the message", async () => {
    await shown();
    fireEvent.click(reimburseButton("Registrar reembolso de Amiga Prueba en CLP para Persona Prueba"));
    const d = await dialog("Registrar reembolso de Amiga Prueba para Persona Prueba");
    const boxes = within(d.getByRole("group", { name: "Partes" })).getAllByRole("checkbox");
    boxes.forEach((b) => fireEvent.click(b));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await d.findByText("Elige al menos una parte.");
    fireEvent.click(boxes[0]!);
    await new Promise((r) => setTimeout(r, 30));
    expect(d.queryByText("Elige al menos una parte.")).toBeNull();
  });

  it("Edge (F31): when Desde's account leaves the list under an open dialog, Guardar sends nothing for it", async () => {
    const { qc } = await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    api.account.list.mockResolvedValue(accounts.filter((a) => a.account.id !== "a-pa"));
    await act(() => qc.invalidateQueries({ queryKey: ["accounts"] }));
    await waitFor(() => expect(within(select(d, "Desde")).queryByRole("option", { name: "Corriente Pareja" })).toBeNull());
    expect(select(d, "Desde")).toHaveValue("");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByRole("combobox", { name: "Desde" })).toHaveAttribute("aria-invalid", "true");
    expect(api.settlement.create).not.toHaveBeenCalled();
  });

  it("AC6: when the currency is now even, focus moves to Registrar pago", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    state = settled;
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await within(await between()).findAllByText("Están a mano");
    await waitFor(() => expect(primary()).toHaveFocus());
  });

  it("AC6 R10: if the user moves focus before the refetch lands, nothing moves", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    const refetch = deferred<SettleUpDto>();
    api.settleUp.summary.mockImplementationOnce(() => refetch.promise);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    const elsewhere = within(await owed()).getByRole("button", { name: /Registrar reembolso/ });
    act(() => elsewhere.focus());
    await act(async () => refetch.resolve({ ...summary, balances: [balance("CLP", PARTNER, ME, "$25.000"), even("USD")] }));
    await within(await between()).findByText("$25.000");
    expect(elsewhere).toHaveFocus();
  });

  it("AC7 Registrar reembolso: title with owner, all shares checked, Total from the group, subset count, note, Hacia = owner's CLP accounts preset first; sends reimbursement_create", async () => {
    await shown();
    fireEvent.click(reimburseButton("Registrar reembolso de Amiga Prueba en CLP para Persona Prueba"));
    const d = await dialog("Registrar reembolso de Amiga Prueba para Persona Prueba");
    const partes = within(d.getByRole("group", { name: "Partes" }));
    const boxes = partes.getAllByRole("checkbox");
    expect(boxes).toHaveLength(2);
    boxes.forEach((b) => expect(b).toBeChecked());
    expect(boxes[0]).toHaveAccessibleName(/Supermercado Líder/);
    expect(d.getByText("Total $18.000")).toBeInTheDocument();
    expect(d.getByText("Solo partes completas; los reembolsos parciales no están disponibles.")).toBeInTheDocument();
    const hacia = select(d, "Hacia");
    expect(optionLabels(hacia)).toEqual(["Corriente Persona", "Ahorro Persona"]);
    expect(hacia).toHaveValue("a-me");
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-12-23");
    expect(d.getByLabelText("Descripción")).toHaveAttribute("placeholder", "Reembolso de Amiga Prueba");

    fireEvent.click(boxes[1]!);
    expect(d.getByText("1 parte seleccionada")).toBeInTheDocument();
    expect(d.queryByText(/^Total /)).toBeNull();
    fireEvent.click(boxes[1]!);
    fireEvent.click(boxes[0]!);
    fireEvent.click(boxes[0]!);
    expect(d.getByText("Total $18.000")).toBeInTheDocument();
    fireEvent.click(boxes[1]!);
    fireEvent.change(hacia, { target: { value: "a-me-2" } });
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.reimbursement.create).toHaveBeenCalledWith({
        participantId: "p-1",
        shareIds: ["s1"],
        toAccountId: "a-me-2",
        date: "2026-12-23",
        description: null,
      }),
    );
  });

  it("AC7: two or more selected of a larger group read '{n} partes seleccionadas'", async () => {
    state = {
      ...summary,
      receivables: [
        receivable("p-1", "Amiga Prueba", "CLP", ME, "$21.000", [
          share("s1", "2026-12-20", "Uno", "$10.000"),
          share("s2", "2026-12-10", "Dos", "$8.000"),
          share("s3", "2026-12-05", "Tres", "$3.000"),
        ]),
      ],
    };
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    fireEvent.click(d.getAllByRole("checkbox")[2]!);
    expect(d.getByText("2 partes seleccionadas")).toBeInTheDocument();
  });

  // Receivables before the save: Amiga CLP (me), Amiga USD (me), Otra CLP (me).
  const amigaUsd = receivable("p-1", "Amiga Prueba", "USD", ME, "US$20,00", [share("s9", "2026-12-12", "Taxi", "US$20,00", "USD")]);
  const otraClp = receivable("p-2", "Otra Prueba", "CLP", ME, "$5.000", [share("s7", "2026-12-11", "Café", "$5.000")]);
  const before = { ...summary, receivables: [amigaClp, amigaUsd, otraClp] };
  const smaller = { ...amigaClp, amount: money("$10.000"), shares: [amigaClp.shares[0]!] };
  it.each([
    ["the same group when it remains (a subset)", "Amiga Prueba", "CLP", [smaller, amigaUsd, otraClp], /Amiga Prueba en CLP/],
    ["the same participant's next group", "Amiga Prueba", "CLP", [amigaUsd, otraClp], /Amiga Prueba en USD/],
    ["the next participant's group", "Amiga Prueba", "USD", [amigaClp, otraClp], /Otra Prueba en CLP/],
    ["the previous participant's group", "Otra Prueba", "CLP", [amigaClp, amigaUsd], /Amiga Prueba en USD/],
    ["Registrar pago when no group is left", "Otra Prueba", "CLP", [], "Registrar pago"],
  ] as const)("AC8 after a reimbursement, focus moves to %s", async (_case, who, currency, after, target) => {
    state = before;
    await shown();
    fireEvent.click(reimburseButton(new RegExp(`Registrar reembolso de ${who} en ${currency}`)));
    const d = await dialog(new RegExp(`Registrar reembolso de ${who}`));
    state = { ...before, receivables: [...after] };
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: target })).toHaveFocus());
  });

  it("AC8: with one member and no group left (no primary), focus goes to the page title", async () => {
    boot = oneMember;
    state = { balances: [], entries: [], receivables: [otraClp] };
    await openPage();
    fireEvent.click(await screen.findByRole("button", { name: "Registrar reembolso de Otra Prueba en CLP" }));
    const d = await dialog("Registrar reembolso de Otra Prueba");
    state = { balances: [], entries: [], receivables: [] };
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await screen.findByText("Nadie te debe nada.");
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Liquidar cuentas" })).toHaveFocus());
  });

  it.each([
    ["Registrar pago", () => primary(), "Registrar pago", "Cancelar"],
    ["Saldar CLP", () => settle("CLP"), "Registrar pago", "Escape"],
    ["Registrar reembolso", () => reimburseButton(/Registrar reembolso de Amiga Prueba/), /Registrar reembolso de Amiga Prueba/, "Cancelar"],
  ] as const)("AC9 cancelling the dialog opened from %s returns focus to it and sends nothing", async (_n, opener, name, how) => {
    await shown();
    const el = opener();
    act(() => el.focus());
    fireEvent.click(el);
    const d = await dialog(name);
    if (how === "Escape") fireEvent.keyDown(d.getByLabelText("Desde"), { key: "Escape" });
    else fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(opener()).toHaveFocus());
    expect(api.settlement.create).not.toHaveBeenCalled();
    expect(api.reimbursement.create).not.toHaveBeenCalled();
  });

  it("AC10 one member: the invite and Ir a Ajustes (→ /settings?section=hogar, focus on its title); no Movimientos card, no primary; Lo que te deben works without owner names", async () => {
    boot = oneMember;
    state = { balances: [], entries: [], receivables: [otraClp] };
    const history = createMemoryHistory({ initialEntries: ["/settle-up"] });
    renderApp("/settle-up", testQueryClient(), history);
    await title();
    const b = within(await between());
    expect(await b.findByText("Agrega a tu pareja en Ajustes para dividir gastos entre los dos.")).toBeInTheDocument();
    expect(screen.queryByRole("region", { name: "Movimientos desde que quedaron a mano" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Registrar pago" })).toBeNull();
    const group = within(await owed()).getByRole("group", { name: /Otra Prueba · CLP/ });
    expect(group).not.toHaveTextContent("Persona Prueba");
    expect(within(group).getByRole("button", { name: "Registrar reembolso de Otra Prueba en CLP" })).toBeInTheDocument();

    const go = b.getByRole("link", { name: "Ir a Ajustes" });
    // Ajustes drops `section` once it has scrolled to Hogar (settings.md, R12), so the target is
    // read from the link itself.
    expect(go).toHaveAttribute("href", "/settings?section=hogar");
    act(() => go.focus());
    fireEvent.click(go);
    await waitFor(() => expect(history.location.pathname).toBe("/settings"));
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Ajustes" })).toHaveFocus());
  });

  // ---------- edge cases ----------

  it.each([
    ["the partner (debtor) lacks one", [personal("e-me", "Euros Persona", ME, "EUR")], "Pareja Prueba no tiene una cuenta personal activa en EUR; crea una para registrar el pago."],
    ["I lack one", [personal("e-pa", "Euros Pareja", PARTNER, "EUR")], "No tienes una cuenta personal activa en EUR; crea una para registrar el pago."],
    ["both lack one (a household account doesn't count)", [], "Ninguno de los dos tiene una cuenta personal activa en EUR; crea una para registrar el pago."],
  ] as const)("Edge: Saldar is aria-disabled with its reason as description when %s", async (_n, extra, reason) => {
    api.account.list.mockResolvedValue([...accounts, ...extra]);
    state = { ...summary, balances: [...summary.balances, balance("EUR", PARTNER, ME, "€5,00")] };
    await shown();
    const button = settle("EUR");
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).not.toBeDisabled();
    expect(button).toHaveAccessibleDescription(reason);
    expect(screen.getByText(reason)).toHaveClass("text-xs", "text-muted-foreground");
    fireEvent.click(button);
    expect(screen.queryByRole("dialog")).toBeNull();
    // Contrast: CLP, where both hold one, is enabled.
    expect(settle("CLP")).not.toHaveAttribute("aria-disabled");
  });

  it.each([
    ["the partner owns the group", PARTNER, "Pareja Prueba no tiene una cuenta personal activa en EUR; crea una para registrar el reembolso."],
    ["I own the group", ME, "No tienes una cuenta personal activa en EUR; crea una para registrar el reembolso."],
  ] as const)("Edge: Registrar reembolso is aria-disabled with its reason when %s and has no personal account in the currency", async (_n, owner, reason) => {
    state = { ...summary, receivables: [amigaClp, receivable("p-1", "Amiga Prueba", "EUR", owner, "€4,00", [share("s5", "2026-12-01", "Museo", "€4,00", "EUR")])] };
    await shown();
    const button = reimburseButton(/Registrar reembolso de Amiga Prueba en EUR/);
    expect(button).toHaveAttribute("aria-disabled", "true");
    expect(button).toHaveAccessibleDescription(reason);
    fireEvent.click(button);
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/)).not.toHaveAttribute("aria-disabled");
  });

  it("Edge: loading shows Cargando… with aria-busy in each card", async () => {
    api.settleUp.summary.mockImplementation(() => never());
    await openPage();
    for (const name of ["Entre ustedes", "Movimientos desde que quedaron a mano", "Lo que te deben"]) {
      const region = await card(name);
      expect(within(region).getByText("Cargando…")).toBeInTheDocument();
      expect(region.querySelector('[aria-busy="true"]') ?? region).toHaveAttribute("aria-busy", "true");
    }
  });

  it("Edge: NOT_IMPLEMENTED shows the Hourglass block in each card; no primary and no row buttons", async () => {
    api.settleUp.summary.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
    await openPage();
    for (const name of ["Entre ustedes", "Movimientos desde que quedaron a mano", "Lo que te deben"]) {
      expect(await within(await card(name)).findByText("Aún no disponible")).toBeInTheDocument();
    }
    expect(screen.queryByRole("button", { name: "Registrar pago" })).toBeNull();
    expect(screen.queryByRole("button", { name: /^Saldar|Registrar reembolso/ })).toBeNull();
    expect(screen.queryByRole("alert")).toBeNull(); // never styled as an error
  });

  it("Edge: another load error shows one ErrorAlert + Reintentar for the page; Reintentar refetches and shows the data", async () => {
    api.settleUp.summary.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    await openPage();
    const retry = await screen.findByRole("button", { name: "Reintentar" });
    expect(screen.getAllByRole("button", { name: "Reintentar" })).toHaveLength(1);
    expect(screen.getAllByRole("alert")).toHaveLength(1);
    fireEvent.click(retry);
    expect(await within(await between()).findByText("$45.000")).toBeInTheDocument();
  });

  it("Edge R4/R5: while a payment saves, Guardar is aria-disabled + aria-busy, a second Guardar sends nothing, Esc/Cancelar don't close", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    const write = deferred<TxDetailDto>();
    api.settlement.create.mockImplementationOnce(() => write.promise);
    const save = d.getByRole("button", { name: "Guardar" });
    fireEvent.click(save);
    await waitFor(() => expect(save).toHaveAttribute("aria-busy", "true"));
    expect(save).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(save);
    fireEvent.keyDown(d.getByLabelText("Monto"), { key: "Escape" });
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.settlement.create).toHaveBeenCalledTimes(1);
    await act(async () => write.resolve(detail));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("Edge R4: the reimbursement dialog locks the same way", async () => {
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    api.reimbursement.create.mockImplementationOnce(() => never());
    const save = d.getByRole("button", { name: "Guardar" });
    fireEvent.click(save);
    await waitFor(() => expect(save).toHaveAttribute("aria-busy", "true"));
    fireEvent.click(save);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.reimbursement.create).toHaveBeenCalledTimes(1);
  });

  it("Edge: VALIDATION shows each message under its field with aria-invalid; focus goes to the first named field; values stay", async () => {
    await shown();
    fireEvent.click(primary());
    const d = await dialog("Registrar pago");
    fireEvent.change(select(d, "Desde"), { target: { value: "a-me" } });
    fireEvent.change(select(d, "Hacia"), { target: { value: "a-me-2" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "0" } });
    api.settlement.create.mockRejectedValueOnce(
      new ApiError("VALIDATION", "bad", { toAccountId: "errors.field.sameMember", amount: "errors.field.mustBePositive" }),
    );
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(select(d, "Hacia")).toHaveAttribute("aria-invalid", "true"));
    expect(d.getByLabelText("Monto")).toHaveAttribute("aria-invalid", "true");
    expect(select(d, "Desde")).not.toHaveAttribute("aria-invalid");
    expect(select(d, "Hacia")).toHaveAccessibleDescription(/.+/);
    await waitFor(() => expect(select(d, "Hacia")).toHaveFocus());
    expect(d.getByLabelText("Monto")).toHaveValue("0");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("Edge: CONFLICT shows the form-level alert with CircleAlert; focus stays on Guardar", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    api.settlement.create.mockRejectedValueOnce(new ApiError("CONFLICT", "changed"));
    const save = d.getByRole("button", { name: "Guardar" });
    act(() => save.focus());
    fireEvent.click(save);
    const alert = await d.findByRole("alert");
    expect(alert.querySelector("svg")).not.toBeNull();
    expect(alert).not.toHaveTextContent("CONFLICT");
    expect(save).toHaveFocus();
    expect(d.getByLabelText("Monto")).toHaveValue("$45.000");
  });

  it("Edge: NOT_IMPLEMENTED on save shows the form-level 'Aún no disponible'; the dialog stays", async () => {
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    api.reimbursement.create.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "stub"));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("Edge: VALIDATION on the reimbursement's Hacia shows under Hacia", async () => {
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    api.reimbursement.create.mockRejectedValueOnce(new ApiError("VALIDATION", "bad", { toAccountId: "errors.field.notOwnerAccount" }));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(select(d, "Hacia")).toHaveAttribute("aria-invalid", "true"));
    await waitFor(() => expect(select(d, "Hacia")).toHaveFocus());
  });

  it("Edge: Registrar reembolso with no share checked → 'Elige al menos una parte.' and no request", async () => {
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    d.getAllByRole("checkbox").forEach((b) => fireEvent.click(b));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Elige al menos una parte.")).toBeInTheDocument();
    expect(api.reimbursement.create).not.toHaveBeenCalled();
  });

  it("Edge: a refetch that changes the balance while a Saldar dialog is open changes no field and announces the new balance", async () => {
    const { qc } = await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    state = { ...summary, balances: [balance("CLP", PARTNER, ME, "$50.000"), even("USD")] };
    await act(() => qc.invalidateQueries());
    const status = await d.findByRole("status");
    expect(status).toHaveTextContent("El saldo cambió. Ahora: Pareja Prueba le debe a Persona Prueba $50.000.");
    expect(status).not.toHaveTextContent("Revisa Desde y Hacia.");
    expect(d.getByLabelText("Monto")).toHaveValue("$45.000");
    expect(select(d, "Desde")).toHaveValue("a-pa");

    state = { ...summary, balances: [balance("CLP", ME, PARTNER, "$5.000"), even("USD")] };
    await act(() => qc.invalidateQueries());
    await waitFor(() =>
      expect(d.getByRole("status")).toHaveTextContent("El saldo cambió. Ahora: Persona Prueba le debe a Pareja Prueba $5.000. Revisa Desde y Hacia."),
    );
    state = { ...summary, balances: [even("CLP"), even("USD")] };
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(d.getByRole("status")).toHaveTextContent("El saldo cambió. Ahora: están a mano."));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() =>
      expect(api.settlement.create).toHaveBeenCalledWith(expect.objectContaining({ fromAccountId: "a-pa", amount: { amount: "$45.000", currency: "CLP" } })),
    );
  });

  it("Edge contrast: a refetch that leaves the balance unchanged shows no status line", async () => {
    const { qc } = await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(api.settleUp.summary.mock.calls.length).toBeGreaterThan(1));
    expect(d.queryByRole("status")).toBeNull();
  });

  it("Edge: a save that answers after a refetch removed its row still closes the dialog and focuses Registrar pago", async () => {
    const { qc } = await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    const write = deferred<TxDetailDto>();
    api.settlement.create.mockImplementationOnce(() => write.promise);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    state = settled;
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(screen.queryByRole("button", { name: "Saldar CLP" })).toBeNull());
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await act(async () => write.resolve(detail));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(primary()).toHaveFocus());
  });

  it("Edge: a late VALIDATION after the refetch removed the row stays in the dialog", async () => {
    const { qc } = await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    const write = deferred<TxDetailDto>();
    api.settlement.create.mockImplementationOnce(() => write.promise);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    state = settled;
    await act(() => qc.invalidateQueries());
    await act(async () => write.reject(new ApiError("VALIDATION", "bad", { amount: "errors.field.mustBePositive" })));
    await waitFor(() => expect(d.getByLabelText("Monto")).toHaveAttribute("aria-invalid", "true"));
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("Edge R11: a refetch the user didn't cause removes the focused Saldar → focus to Registrar pago; focus elsewhere stays", async () => {
    const { qc } = await shown();
    act(() => settle("CLP").focus());
    state = settled;
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(screen.queryByRole("button", { name: "Saldar CLP" })).toBeNull());
    await waitFor(() => expect(primary()).toHaveFocus());
  });

  it("Edge R11: a refetch the user didn't cause removes the focused group's button → the next group's", async () => {
    state = before;
    const { qc } = await shown();
    act(() => reimburseButton(/Amiga Prueba en CLP/).focus());
    state = { ...before, receivables: [amigaUsd, otraClp] };
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(reimburseButton(/Amiga Prueba en USD/)).toHaveFocus());
  });

  it("Edge R10 contrast: focus on another control is not moved by an uncaused refetch", async () => {
    state = before;
    const { qc } = await shown();
    const other = reimburseButton(/Otra Prueba en CLP/);
    act(() => other.focus());
    state = { ...before, balances: [even("CLP"), even("USD")], receivables: [amigaUsd, otraClp] };
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(screen.queryByRole("button", { name: "Saldar CLP" })).toBeNull());
    expect(other).toHaveFocus();
  });

  it("Edge: a lens switch on this page refetches nothing and changes nothing", async () => {
    await shown();
    const calls = api.settleUp.summary.mock.calls.length;
    const accountCalls = api.account.list.mock.calls.filter(([q]) => q?.view === "combined").length;
    const lens = within(screen.getByRole("radiogroup", { name: "Vista" }));
    fireEvent.click(lens.getByRole("radio", { name: /Hogar/ }));
    fireEvent.keyDown(window, { key: "1", metaKey: true });
    await act(async () => {});
    expect(api.settleUp.summary.mock.calls.length).toBe(calls);
    expect(api.account.list.mock.calls.filter(([q]) => q?.view === "combined").length).toBe(accountCalls);
    expect(within(await between()).getByText("$45.000")).toBeInTheDocument();
    expect(screen.queryByText("Cargando…")).toBeNull();
  });

  it("Edge scrolling: dialogs are bounded to the window; beyond 8 shares the dialog's body is the one scroll (Design/DEC-1019)", async () => {
    const many = Array.from({ length: 9 }, (_, i) => share(`m${i}`, "2026-12-01", `Parte ${i + 1}`, "$1.000"));
    state = { ...summary, receivables: [receivable("p-1", "Amiga Prueba", "CLP", ME, "$9.000", many)] };
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    const d = await screen.findByRole("dialog", { name: /Registrar reembolso de Amiga Prueba/ });
    expect(d.className).toContain("max-h-[calc(100vh-4rem)]");
    const partes = within(d).getByRole("group", { name: "Partes" });
    const scrollers = [d, ...d.querySelectorAll("*")].filter((el) => /(^|\s)overflow(-y)?-(auto|scroll)/.test(el.className.toString()));
    expect(scrollers).toEqual([partes.closest("[data-slot=dialog-body]")]);
  });

  it("Edge scrolling: the page has no inner scroll region (window scroll, R1)", async () => {
    await shown();
    const main = screen.getByRole("main");
    expect(main.querySelector(".overflow-auto, .overflow-y-auto")).toBeNull();
  });

  it("Edge R3: Movimientos over 50 rows virtualizes with the window (not every row is rendered); 50 render whole", async () => {
    const make = (n: number) => Array.from({ length: n }, (_, i) => entry(`v${i}`, { description: `Fila ${i}` }));
    state = { ...summary, entries: make(50) };
    const first = await shown();
    expect(within(await since()).getAllByRole("link")).toHaveLength(50);
    first.unmount();
    state = { ...summary, entries: make(60) };
    await shown();
    const links = within(await since()).getAllByRole("link");
    expect(links.length).toBeLessThan(60);
    expect(links[0]).toHaveTextContent("Fila 0");
  });

  it("Edge axe: no violations with balances in two currencies, one member, nobody owes, and each dialog open", async () => {
    state = { ...summary, balances: [balance("CLP", PARTNER, ME, "$45.000"), balance("USD", ME, PARTNER, "US$12,00")] };
    const twoCurrencies = await shown();
    await expectNoAxeViolations();
    fireEvent.click(settle("CLP"));
    await dialog("Registrar pago");
    await expectNoAxeViolations();
    fireEvent.keyDown(screen.getByLabelText("Desde"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    await dialog(/Registrar reembolso de Amiga Prueba/);
    await expectNoAxeViolations();
    twoCurrencies.unmount();

    state = { ...summary, receivables: [] };
    const nobody = await shown();
    await screen.findByText("Nadie te debe nada.");
    await expectNoAxeViolations();
    nobody.unmount();

    boot = oneMember;
    state = { balances: [], entries: [], receivables: [otraClp] };
    await openPage();
    await screen.findByText("Agrega a tu pareja en Ajustes para dividir gastos entre los dos.");
    await expectNoAxeViolations();
  });
});

describe("M3 U3 — Liquidar cuentas, remediation of iteration 1 (REQ-215)", () => {
  afterEach(() => Object.defineProperty(window, "scrollY", { value: 0, configurable: true }));

  it("F4: an archived personal account is not offered in Desde, Hacia or the reimbursement's Hacia, and doesn't count for Saldar", async () => {
    api.account.list.mockResolvedValue([
      ...accounts,
      personal("x-pa", "Euros Pareja archivada", PARTNER, "EUR", { isArchived: true }),
      personal("e-me", "Euros Persona", ME, "EUR"),
      personal("x-me", "Corriente vieja", ME, "CLP", { isArchived: true }),
    ]);
    state = { ...summary, balances: [...summary.balances, balance("EUR", PARTNER, ME, "€5,00")] };
    await shown();
    const eur = settle("EUR");
    expect(eur).toHaveAttribute("aria-disabled", "true");
    expect(eur).toHaveAccessibleDescription(/Pareja Prueba no tiene una cuenta personal activa en EUR/);
    fireEvent.click(primary());
    const d = await dialog("Registrar pago");
    expect(optionLabels(select(d, "Desde"))).not.toContain("Euros Pareja archivada");
    expect(optionLabels(select(d, "Hacia"))).not.toContain("Corriente vieja");
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/));
    const r = await dialog(/Registrar reembolso de Amiga Prueba/);
    expect(optionLabels(select(r, "Hacia"))).toEqual(["Corriente Persona", "Ahorro Persona"]);
  });

  it("F5: a payment or a reimbursement refetches the account list and the transactions and report reads, not only the summary", async () => {
    const { qc } = await shown();
    const invalidate = vi.spyOn(qc, "invalidateQueries");
    const accountCalls = () => api.account.list.mock.calls.length;
    const before = accountCalls();
    fireEvent.click(settle("CLP"));
    fireEvent.click((await dialog("Registrar pago")).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(accountCalls()).toBeGreaterThan(before));
    const keys = () => invalidate.mock.calls.map(([f]) => JSON.stringify(f?.queryKey));
    expect(keys()).toEqual(expect.arrayContaining(['["tx"]', '["report"]']));
    invalidate.mockClear();
    const mid = accountCalls();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/));
    fireEvent.click((await dialog(/Registrar reembolso de Amiga Prueba/)).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(accountCalls()).toBeGreaterThan(mid));
    expect(keys()).toEqual(expect.arrayContaining(['["tx"]', '["report"]']));
  });

  it("F6: a VALIDATION naming Desde, Fecha or Descripción shows its message under that field and focuses the first", async () => {
    await shown();
    fireEvent.click(settle("CLP"));
    const d = await dialog("Registrar pago");
    api.settlement.create.mockRejectedValueOnce(
      new ApiError("VALIDATION", "bad", { description: "errors.field.required", date: "errors.field.required", fromAccountId: "errors.field.required" }),
    );
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(select(d, "Desde")).toHaveAttribute("aria-invalid", "true"));
    for (const field of [select(d, "Desde"), d.getByLabelText("Fecha"), d.getByLabelText("Descripción")]) {
      expect(field).toHaveAttribute("aria-invalid", "true");
      expect(field).toHaveAccessibleDescription(/Este campo es obligatorio/);
    }
    expect(select(d, "Hacia")).not.toHaveAttribute("aria-invalid");
    await waitFor(() => expect(select(d, "Desde")).toHaveFocus());
  });

  it("F6/F14: a VALIDATION naming the shares shows under Partes, marks the checkboxes aria-invalid and focuses the first", async () => {
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    api.reimbursement.create.mockRejectedValueOnce(new ApiError("VALIDATION", "bad", { shareIds: "errors.field.required" }));
    // From outside the group: focus comes in and reads the message, so it isn't announced as well.
    act(() => d.getByRole("button", { name: "Guardar" }).focus());
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const partes = d.getByRole("group", { name: "Partes" });
    await waitFor(() => expect(partes).toHaveAccessibleDescription(/Este campo es obligatorio/));
    const boxes = within(partes).getAllByRole("checkbox");
    boxes.forEach((b) => expect(b).toHaveAttribute("aria-invalid", "true"));
    await waitFor(() => expect(boxes[0]).toHaveFocus());
    expect(d.queryByRole("alert")).toBeNull();
  });

  it("F7 R3: a focused Movimientos link far from the window stays rendered and focused while the window scrolls", async () => {
    const ROW = 36;
    state = { ...summary, entries: Array.from({ length: 120 }, (_, i) => entry(`v${i}`, { description: `Fila ${i}` })) };
    await shown();
    const list = await since();
    const pinned = within(list).getByRole("link", { name: "Fila 5" });
    act(() => pinned.focus());
    Object.defineProperty(window, "scrollY", { value: 90 * ROW, configurable: true });
    act(() => void fireEvent.scroll(window));
    await waitFor(() => expect(within(list).queryByRole("link", { name: "Fila 2" })).toBeNull());
    expect(pinned).toBeInTheDocument();
    expect(pinned).toHaveFocus();
  });

  it("F8: with two currencies owed, each currency's Movimientos list shows only its own entries", async () => {
    state = {
      ...summary,
      balances: [balance("CLP", PARTNER, ME, "$45.000"), balance("USD", ME, PARTNER, "US$12,00")],
      entries: [...summary.entries, entry("u1", { currency: "USD", description: "Taxi aeropuerto", amount: money("US$12,00", "USD") })],
    };
    await shown();
    const lists = within(await since()).getAllByRole("list");
    expect(lists).toHaveLength(2);
    expect(within(lists[0]!).getAllByRole("link").map((l) => l.textContent)).toEqual(["Supermercado Líder", "Pago entre miembros"]);
    expect(within(lists[1]!).getAllByRole("link").map((l) => l.textContent)).toEqual(["Taxi aeropuerto"]);
  });

  it("F16: balances, entries and receivables keep Rust's order when it is not sorted order", async () => {
    const otra = receivable("p-2", "Otra Prueba", "CLP", ME, "$1.000", [share("o1", "2026-12-01", "Café", "$1.000")]);
    state = {
      balances: [balance("USD", ME, PARTNER, "US$12,00"), balance("CLP", PARTNER, ME, "$45.000")],
      entries: [
        entry("u1", { currency: "USD", date: "2026-12-01", description: "Zeta antigua", amount: money("US$12,00", "USD") }),
        entry("u2", { currency: "USD", date: "2026-12-20", description: "Alfa reciente", amount: money("US$1,00", "USD") }),
      ],
      receivables: [otra, amigaClp],
    };
    await openPage();
    const rows = within(await between()).getAllByRole("listitem");
    await waitFor(() => expect(rows[0]).toHaveTextContent("USD"));
    expect(rows[1]).toHaveTextContent("CLP");
    expect(within(await since()).getAllByRole("link").map((l) => l.textContent)).toEqual(["Zeta antigua", "Alfa reciente"]);
    expect(within(await owed()).getAllByRole("group").map((g) => g.getAttribute("aria-label") ?? g.textContent?.slice(0, 20))).toEqual([
      expect.stringContaining("Otra Prueba"),
      expect.stringContaining("Amiga Prueba"),
    ]);
  });

  it("F19: an overlay click closes either dialog to its opener and sends nothing; while saving it does nothing", async () => {
    await shown();
    const overlay = () => document.querySelector('[data-slot="dialog-overlay"]') as HTMLElement;
    fireEvent.click(primary());
    await dialog("Registrar pago");
    await act(() => new Promise((r) => setTimeout(r, 0)));
    fireEvent.pointerDown(overlay(), { pointerType: "mouse" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(primary()).toHaveFocus());
    const opener = reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/);
    fireEvent.click(opener);
    const r = await dialog(/Registrar reembolso de Amiga Prueba/);
    await act(() => new Promise((res) => setTimeout(res, 0)));
    fireEvent.keyDown(screen.getByRole("dialog"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    await waitFor(() => expect(opener).toHaveFocus());
    fireEvent.click(opener);
    const again = await dialog(/Registrar reembolso de Amiga Prueba/);
    const pending = deferred<TxDetailDto>();
    api.reimbursement.create.mockImplementationOnce(() => pending.promise);
    fireEvent.click(again.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.reimbursement.create).toHaveBeenCalled());
    await act(() => new Promise((res) => setTimeout(res, 0)));
    fireEvent.pointerDown(overlay(), { pointerType: "mouse" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    expect(api.settlement.create).not.toHaveBeenCalled();
    void r;
    await act(async () => pending.resolve(detail));
  });

  it("F20: every card is aria-busy during a refetch, the shared marker shows the payer's dot, NOT_IMPLEMENTED on a payment shows the Hourglass message, CONFLICT shows CircleAlert", async () => {
    const { qc } = await shown();
    const sharedRow = within(await since()).getByRole("link", { name: "Supermercado Líder" }).closest("li")!;
    expect(sharedRow.querySelectorAll('[data-slot="member-dot"], [aria-hidden="true"].rounded-full').length).toBeGreaterThanOrEqual(1);
    const refetch = deferred<SettleUpDto>();
    api.settleUp.summary.mockImplementationOnce(() => refetch.promise);
    let refetched!: Promise<void>;
    act(() => void (refetched = qc.invalidateQueries({ queryKey: ["settleUp"] })));
    for (const c of [await between(), await since(), await owed()]) await waitFor(() => expect(c).toHaveAttribute("aria-busy", "true"));
    await act(async () => {
      refetch.resolve(summary);
      await refetched;
    });
    fireEvent.click(primary());
    const d = await dialog("Registrar pago");
    fireEvent.change(select(d, "Desde"), { target: { value: "a-pa" } });
    fireEvent.change(select(d, "Hacia"), { target: { value: "a-me" } });
    fireEvent.change(d.getByLabelText("Monto"), { target: { value: "1" } });
    api.settlement.create.mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "stub"));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const notYet = await d.findByText("Aún no disponible");
    expect(notYet.closest('[role="status"]')?.querySelector("svg.lucide-hourglass")).not.toBeNull();
    api.settlement.create.mockRejectedValueOnce(new ApiError("CONFLICT", "changed"));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(d.getByRole("alert").querySelector("svg.lucide-circle-alert")).not.toBeNull());
  });

  it("F23: a reimbursement of several shares sends shareIds in list order, whatever order they were checked in", async () => {
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    const [first] = within(d.getByRole("group", { name: "Partes" })).getAllByRole("checkbox");
    fireEvent.click(first!);
    fireEvent.click(first!);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.reimbursement.create).toHaveBeenCalledWith(expect.objectContaining({ shareIds: ["s1", "s2"] })));
  });

  it("F32: a member name containing {{…}} renders as plain text with no extra dot", async () => {
    const braces = { ...twoMembers.members[0]!, displayName: "Persona {{dot}}" };
    boot = { ...twoMembers, members: [braces, twoMembers.members[1]!], me: braces };
    await shown();
    const sharedRow = within(await since()).getByRole("link", { name: "Supermercado Líder" }).closest("li")!;
    expect(sharedRow).toHaveTextContent("Pagó Persona {{dot}}");
  });
});

describe("M3 U3 — Liquidar cuentas: a settlement without a description (Q-4, K2 A-1)", () => {
  it("AC2 an entry Rust sent with no description links as UI copy: a settlement 'Pago entre miembros', a shared entry 'Gasto compartido' (DEC-261); en 'Payment between members' / 'Shared expense'; never an empty link", async () => {
    state = {
      ...summary,
      entries: [
        entry("e1", { date: "2026-12-20", description: "", kind: "shared", payerMemberId: ME, amount: money("$30.000") }),
        entry("e2", { date: "2026-12-18", description: "", kind: "settlement", payerMemberId: PARTNER, amount: money("$15.000") }),
      ],
    };
    await shown();
    const links = within(await since()).getAllByRole("link");
    expect(links.map((l) => l.textContent)).toEqual(["Gasto compartido", "Pago entre miembros"]);
    expect(within(await since()).getByRole("link", { name: "Gasto compartido" })).toHaveAttribute("href", expect.stringContaining("/transactions?entryId=e1"));
    expect(links[1]).toHaveAttribute("href", expect.stringContaining("/transactions?entryId=e2"));

    await act(async () => i18n.changeLanguage("en"));
    await waitFor(() => expect(within(links[1]!).getByText("Payment between members")).toBeInTheDocument());
    expect(within(links[0]!).getByText("Shared expense")).toBeInTheDocument();
  });
});

describe("DEC-273 — Liquidar cuentas: a blank shared expense reads 'Gasto compartido' everywhere (U3 F49)", () => {
  const blank = receivable("p-1", "Amiga Prueba", "CLP", ME, "$12.000", [share("s9", "2026-12-21", "", "$12.000")]);

  it("AC2 'Lo que te deben': a share Rust sent with no description reads 'Gasto compartido' (en 'Shared expense')", async () => {
    state = { ...summary, receivables: [blank] };
    await shown();
    const row = within(await owed()).getByText("$12.000", { selector: "li *" }).closest("li")!;
    expect(row).toHaveTextContent("Gasto compartido");

    await act(async () => i18n.changeLanguage("en"));
    await waitFor(() => expect(row).toHaveTextContent("Shared expense"));
  });

  it("AC3 Registrar reembolso: that share's checkbox reads 'Gasto compartido'", async () => {
    state = { ...summary, receivables: [blank] };
    await shown();
    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/));
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    expect(d.getByRole("checkbox", { name: /Gasto compartido/ })).toBeChecked();

    await act(async () => i18n.changeLanguage("en"));
    await waitFor(() => expect(d.getByRole("checkbox", { name: /Shared expense/ })).toBeChecked());
  });
});

describe("DEC-273 — Liquidar cuentas: a cut description shows its full text in a tooltip (U3 F45, DEC-247)", () => {
  const cut = stubCut();
  const long = "Supermercado Líder de fin de mes con la familia";
  const tip = (name: string) => screen.findByRole("tooltip", { name });
  const noTip = async () => {
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.queryByRole("tooltip")).not.toBeInTheDocument();
  };
  /** Focus as the keyboard gives it: a key press first, so CutText reads it as keyboard focus (DEC-256). */
  const keyboardFocus = (el: HTMLElement) => {
    act(() => (document.activeElement as HTMLElement | null)?.blur());
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => el.focus());
  };
  beforeEach(() => {
    state = {
      ...summary,
      entries: [entry("e1", { description: long, payerMemberId: ME, amount: money("$30.000") })],
      receivables: [receivable("p-1", "Amiga Prueba", "CLP", ME, "$18.000", [share("s1", "2026-12-20", long, "$10.000"), share("s2", "2026-12-02", "Cena", "$8.000")])],
    };
  });

  it("AC4 Movimientos: a cut description link shows its tooltip on hover and on keyboard focus; the link keeps its name", async () => {
    cut.add(long);
    await shown();
    const link = within(await since()).getByRole("link", { name: long });
    fireEvent.mouseOver(leafWith(long, link.closest("li")!));
    expect(await tip(long)).toBeInTheDocument();
    fireEvent.mouseLeave(link.closest("li")!);
    await noTip();
    keyboardFocus(link);
    expect(await tip(long)).toBeInTheDocument();
  });

  it("AC4 edge: a description that fits shows no tooltip", async () => {
    await shown();
    const link = within(await since()).getByRole("link", { name: long });
    fireEvent.mouseOver(leafWith(long, link.closest("li")!));
    await noTip();
  });

  it("AC5 'Lo que te deben': a cut share description shows its tooltip on hover; one that fits shows none", async () => {
    cut.add(long);
    await shown();
    const list = await owed();
    fireEvent.mouseOver(leafWith(long, list));
    expect(await tip(long)).toBeInTheDocument();
    fireEvent.mouseLeave(leafWith(long, list).closest("li")!);
    await noTip();
    fireEvent.mouseOver(leafWith("Cena", list));
    await noTip();
  });

  it("AC6 Registrar reembolso: a cut share description shows its tooltip on hover; keyboard focus on its checkbox shows none, and the checkbox keeps the full name (DEC-275, N-210)", async () => {
    cut.add(long);
    await shown();
    // Opened with the pointer: focus the dialog puts on its first checkbox is then not keyboard focus (DEC-256).
    const open = reimburseButton(/Registrar reembolso de Amiga Prueba en CLP/);
    fireEvent.pointerDown(open);
    fireEvent.click(open);
    const d = await dialog(/Registrar reembolso de Amiga Prueba/);
    const box = d.getByRole("checkbox", { name: new RegExp(long) });
    fireEvent.mouseOver(leafWith(long, box.closest("label")!));
    expect(await tip(long)).toBeInTheDocument();
    fireEvent.mouseLeave(box.closest("label")!);
    await noTip();
    // A checkbox is a form field: its focus opens no tooltip (DEC-275, N-210); its name is the full text.
    keyboardFocus(box);
    await noTip();
    expect(box).toHaveAccessibleName(new RegExp(long));
  });
});

// ---------- Design alignment (REQ-1007) ----------

describe("Design P4 — Liquidar cuentas", () => {
  const cut = stubCut();
  const inBody = (el: HTMLElement) => !!el.closest("[data-slot=dialog-body]");

  it("SC-6, SC-7: an entry's link has the focus ring; its description gives way, never who paid", async () => {
    await shown();
    const link = within(await since()).getByRole("link", { name: "Supermercado Líder" });
    expect(link).toHaveClass("focus-visible:ring-[3px]", "outline-none", "min-w-0");
    const marker = within(link.closest("li")!).getByText(/^Compartido/);
    expect(marker).toHaveClass("shrink-0", "whitespace-nowrap");
    expect(marker).not.toHaveClass("truncate");
    expect(marker).toHaveTextContent("Compartido · Pagó Persona Prueba");
  });

  it("SC-8: in a group's header a long friend's name is cut, the currency kept, and the button's focus shows it whole", async () => {
    const long = "Amiga Prueba de la Universidad con un nombre muy largo";
    cut.add(long);
    state = { ...summary, receivables: [{ ...amigaClp, participantName: long }] };
    await shown();
    const group = within(await owed()).getByRole("group", { name: `${long} · CLP` });
    expect(leafWith(long, group)).toHaveClass("truncate");
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => within(group).getByRole("button").focus());
    expect(await screen.findByRole("tooltip", { name: long })).toBeInTheDocument();
  });

  it("SC-13, SC-21: card titles are 16/24, 600; names in a sentence align to its baseline", async () => {
    await shown();
    for (const name of ["Entre ustedes", "Movimientos desde que quedaron a mano", "Lo que te deben"])
      expect(screen.getByRole("heading", { level: 2, name })).toHaveClass("text-base", "font-semibold");
    const row = within(await between()).getAllByRole("listitem")[0]!;
    expect(row.querySelector(".rounded-full")!.parentElement).toHaveClass("inline-flex", "items-baseline");
  });

  it("SC-15, DS-13: in both dialogs only the fields scroll; messages and buttons stay in view, Cancelar locks with the save", async () => {
    await shown();
    fireEvent.click(primary());
    let d = await dialog("Registrar pago");
    expect(inBody(select(d, "Desde"))).toBe(true);
    expect(inBody(d.getByRole("button", { name: "Guardar" }))).toBe(false);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    fireEvent.click(reimburseButton(/Registrar reembolso de Amiga Prueba/));
    d = await dialog(/Registrar reembolso de Amiga Prueba/);
    for (const box of d.getAllByRole("checkbox")) fireEvent.click(box);
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(inBody(await d.findByRole("alert"))).toBe(false);
    for (const box of d.getAllByRole("checkbox")) fireEvent.click(box);
    api.reimbursement.create.mockReturnValue(never());
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    const cancel = d.getByRole("button", { name: "Cancelar" });
    await waitFor(() => expect(cancel).toHaveAttribute("aria-disabled", "true"));
    expect(cancel).not.toBeDisabled();
    // The press stays on the button: it moves no focus to what is behind it.
    expect(fireEvent.mouseDown(cancel)).toBe(false);
  });
});
