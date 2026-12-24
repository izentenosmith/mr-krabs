// M3 U1 acceptance — the lens switcher (REQ-211, DEC-203 Q10, D0 MASTER §5.1 "Lens switcher") and
// the Mío list's "mi parte" (DEC-207). One test per criterion of `.workflow/brief.md`; through the
// whole App against a mocked `api`, acting only through what a user sees.
import { createMemoryHistory } from "@tanstack/react-router";
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type AccountSummaryDto, type View } from "@mr-krabs/api-client";

import { setShownMonth } from "@/features/period/usePeriod";
import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";

import { account, renderApp } from "./harness";
import { deferred, never, oneMember, txPage, txRow } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn(), get: vi.fn() },
  category: { tree: vi.fn() },
  tx: { list: vi.fn(), get: vi.fn(), update: vi.fn() },
  budget: { matrix: vi.fn(), set: vi.fn(), copyMonth: vi.fn() },
  report: { cashFlow: vi.fn(), spending: vi.fn(), upcoming: vi.fn(), netWorth: vi.fn(), monthCalendar: vi.fn() },
  recurring: { list: vi.fn(), sinceLastRun: vi.fn() },
  fx: { list: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const LENS_ITEM: Record<View, string> = { personal: "Mío", household: "Hogar", combined: "Todo" };

// The sidebar's group (Presupuesto's Mes | Año group is "Periodo", D0 X-205).
const switcher = async () => within(await screen.findByRole("complementary")).findByRole("radiogroup", { name: "Vista" });
const lensItem = async (view: View) => within(await switcher()).getByRole("radio", { name: new RegExp(LENS_ITEM[view]) });
const cmd = (key: "1" | "2" | "3", target: Element = document.activeElement ?? document.body) =>
  fireEvent.keyDown(target, { key, metaKey: true });
const lastView = (fn: { mock: { calls: unknown[][] } }) => (fn.mock.calls.at(-1)?.[0] as { view?: View } | undefined)?.view;
const pageTitle = (name: string) => screen.findByRole("heading", { level: 2, name });

/** Accounts per view, each named after its lens so a test can tell which answer rendered. */
const accountsFor = (view: View): AccountSummaryDto[] =>
  view === "personal"
    ? [account("p1", "Cuenta Mío", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" })]
    : view === "household"
      ? [account("h1", "Cuenta Hogar", "checking", "$2")]
      : [
          account("p1", "Cuenta Mío", "checking", "$1", { scope: "personal", ownerMemberId: "m-1" }),
          account("h1", "Cuenta Hogar", "checking", "$2"),
        ];

const upcomingItem = (name: string) => ({
  type: "occurrence" as const,
  ruleId: `r-${name}`,
  ruleName: name,
  kind: "bill" as const,
  date: "2026-11-25",
  windowEnd: "2026-11-25",
  currency: "CLP",
  expected: null,
  overdue: false,
  actionable: true,
  ruleNextDate: "2026-11-25",
});
const answer = (...names: string[]) => ({ items: names.map(upcomingItem), excluded: [], converted: [] });

beforeEach(() => {
  localStorage.clear();
  void i18n.changeLanguage("es-CL");
  setShownMonth("2026-11");
  api.app.bootstrap.mockResolvedValue(oneMember);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.account.list.mockImplementation(({ view }: { view: View }) => Promise.resolve(accountsFor(view)));
  api.tx.list.mockImplementation(({ view }: { view: View }) =>
    Promise.resolve(txPage(txRow(`t-${view}`, `Fila ${LENS_ITEM[view]}`))),
  );
  // The transaction dialog opens once the category trees answer.
  api.category.tree.mockResolvedValue([]);
  // Every other read stays on "Cargando…": these tests check what is asked, not what is drawn.
  for (const fn of [
    api.settings.get,
    api.budget.matrix,
    api.report.cashFlow,
    api.report.spending,
    api.report.upcoming,
    api.report.netWorth,
    api.report.monthCalendar,
    api.recurring.list,
    api.fx.list,
  ])
    fn.mockImplementation(never);
});
// Reset, not clear: a failed test's queued once-answers must not reach the next test.
afterEach(() => vi.resetAllMocks());

describe("M3 U1 — lens switcher (REQ-211)", () => {
  it("L1 tracer: the sidebar shows Vista on Todo; Mío refetches Transacciones with view personal and focus stays on Mío", async () => {
    renderApp("/transactions");
    const group = await switcher();
    expect(within(group).getByRole("radio", { name: /Todo/ })).toBeChecked();
    expect(within(group).getByRole("radio", { name: /Mío/ })).toHaveAttribute("aria-keyshortcuts", "Meta+1");
    expect(await screen.findByText("Fila Todo")).toBeInTheDocument();
    expect(lastView(api.tx.list)).toBe("combined");

    const mine = await lensItem("personal");
    act(() => mine.focus());
    fireEvent.click(mine);
    expect(mine).toBeChecked();
    await waitFor(() => expect(lastView(api.tx.list)).toBe("personal"));
    expect(await screen.findByText("Fila Mío")).toBeInTheDocument();
    expect(screen.queryByText("Fila Todo")).not.toBeInTheDocument();
    expect(mine).toHaveFocus();
    // Clicking the pressed item keeps it pressed: the group is never empty.
    fireEvent.click(mine);
    expect(mine).toBeChecked();
  });

  it("L2 ⌘1/⌘2/⌘3 choose Mío/Hogar/Todo from anywhere; under an open dialog they do nothing and are not stopped", async () => {
    renderApp("/transactions");
    await screen.findByText("Fila Todo");
    cmd("1", document.body);
    expect(await lensItem("personal")).toBeChecked();
    cmd("2", document.body);
    expect(await lensItem("household")).toBeChecked();
    cmd("3", document.body);
    expect(await lensItem("combined")).toBeChecked();

    // Taken before the dialog opens: a modal hides the rest of the page from the a11y tree.
    const all = await lensItem("combined");
    fireEvent.click(screen.getByRole("button", { name: "Nuevo" }));
    const dialog = await screen.findByRole("dialog");
    const delivered = cmd("1", within(dialog).getAllByRole("combobox")[0]!);
    expect(delivered).toBe(true); // not prevented
    expect(all).toBeChecked();
  });

  it("L3 the lens is kept on this Mac: a new window starts on the last choice; with none stored, on Todo", async () => {
    const first = renderApp("/transactions");
    expect(await lensItem("combined")).toBeChecked();
    fireEvent.click(await lensItem("household"));
    first.unmount();
    renderApp("/transactions");
    expect(await lensItem("household")).toBeChecked();
    await waitFor(() => expect(lastView(api.tx.list)).toBe("household"));
  });

  it.each([
    ["Presupuesto", "/budget", () => [api.budget.matrix]],
    ["Calendario", "/calendar", () => [api.report.monthCalendar]],
    ["Resumen", "/", () => [api.report.cashFlow, api.report.spending]],
    ["Patrimonio", "/net-worth", () => [api.report.netWorth]],
    ["la barra lateral", "/categories", () => [api.account.list]],
  ])("L4 %s asks for the lens's view on each switch", async (_name, path, reads) => {
    renderApp(path);
    await switcher();
    for (const fn of reads()) await waitFor(() => expect(lastView(fn)).toBe("combined"));
    // Each lens once: a lens already asked for this session answers from its own cache entry.
    for (const view of ["personal", "household"] as View[]) {
      fireEvent.click(await lensItem(view));
      for (const fn of reads()) await waitFor(() => expect(lastView(fn)).toBe(view));
    }
  });

  it("L4 (DEC-229) Próximos asks the lens's view on a switch", async () => {
    renderApp("/");
    await waitFor(() => expect(lastView(api.report.upcoming)).toBe("combined"));
    for (const view of ["personal", "household"] as const) {
      fireEvent.click(await lensItem(view));
      await waitFor(() => expect(lastView(api.report.upcoming)).toBe(view));
    }
  });

  it("L5 (DEC-229) Próximos never renders a previous lens's answer", async () => {
    const mine = deferred<ReturnType<typeof answer>>();
    api.report.upcoming.mockImplementation(({ view }: { view?: View }) =>
      view === "personal" ? mine.promise : Promise.resolve(answer(view === "household" ? "Regla Hogar" : "Regla Todo")),
    );
    renderApp("/");
    expect(await screen.findByText("Regla Todo")).toBeInTheDocument();
    fireEvent.click(await lensItem("personal"));
    await waitFor(() => expect(lastView(api.report.upcoming)).toBe("personal"));
    expect(screen.queryByText("Regla Todo")).not.toBeInTheDocument();
    const card = screen.getByRole("region", { name: "Próximos" });
    expect(within(card).getByText("Cargando…")).toBeInTheDocument();
    fireEvent.click(await lensItem("household"));
    expect(await screen.findByText("Regla Hogar")).toBeInTheDocument();
    await act(async () => mine.resolve(answer("Regla tardía Mío")));
    expect(screen.queryByText("Regla tardía Mío")).not.toBeInTheDocument();
    expect(screen.getByText("Regla Hogar")).toBeInTheDocument();
  });

  it("L4 the transaction dialog lists the lens's accounts", async () => {
    renderApp("/transactions");
    fireEvent.click(await lensItem("household"));
    await screen.findByText("Fila Hogar");
    fireEvent.click(screen.getByRole("button", { name: "Nuevo" }));
    const dialog = await screen.findByRole("dialog");
    const select = within(dialog).getByRole("combobox", { name: "Cuenta" });
    await waitFor(() => expect(within(select).getByRole("option", { name: /Cuenta Hogar/ })).toBeInTheDocument());
    expect(within(select).queryByRole("option", { name: /Cuenta Mío/ })).not.toBeInTheDocument();
  });

  it.each([
    ["from a household account", "h1", "p1"],
    ["to a household account", "p1", "h1"],
  ])("L4 (F13) in Mío a listed transfer %s opens with its stored accounts and Guardar sends them unchanged", async (_case, from, to) => {
    api.tx.get.mockResolvedValue({
      id: "t-personal",
      kind: "transfer",
      date: "2026-11-20",
      description: "Fila Mío",
      memo: "",
      accountId: from,
      categoryId: null,
      toAccountId: to,
      amount: { minor: "1000", currency: "CLP", display: "$1.000" },
      status: "cleared",
      deleted: false,
      recurringRuleId: null,
      installment: null,
      toAmount: null,
      payerMemberId: null,
      attributedMemberId: null,
      split: null,
      isSettlement: false,
    });
    api.tx.update.mockImplementation((id: string) => Promise.resolve({ id }));
    renderApp("/transactions");
    fireEvent.click(await lensItem("personal"));
    fireEvent.click(await screen.findByRole("row", { name: /Fila Mío/ }));
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(within(dialog).getByRole("combobox", { name: "Desde" })).toHaveValue(from));
    expect(within(dialog).getByRole("combobox", { name: "Hacia" })).toHaveValue(to);
    fireEvent.click(within(dialog).getByRole("button", { name: "Guardar" }));
    await waitFor(() => expect(api.tx.update).toHaveBeenCalled());
    expect(api.tx.update.mock.calls[0]![1]).toMatchObject({ fromAccountId: from, toAccountId: to, amount: { currency: "CLP" } });
  });

  it("L4 (F46) Recurrentes' rule dialog offers every account whatever the lens", async () => {
    api.recurring.list.mockResolvedValue([]);
    renderApp("/recurring");
    fireEvent.click(await lensItem("personal"));
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    fireEvent.click(await screen.findByRole("button", { name: "Nueva regla" }));
    const dialog = await screen.findByRole("dialog", { name: "Nueva regla" });
    await waitFor(() => expect(within(dialog).getAllByRole("option", { name: /Cuenta Hogar/ }).length).toBeGreaterThan(0));
    expect(within(dialog).getAllByRole("option", { name: /Cuenta Mío/ }).length).toBeGreaterThan(0);
  });

  it.each([
    ["Categorías", "/categories"],
    ["Recurrentes", "/recurring"],
    ["Tasas de cambio", "/rates"],
    ["Ajustes", "/settings"],
  ])("L4 %s is lens-independent: a switch makes no call but the sidebar's", async (_name, path) => {
    renderApp(path);
    await switcher();
    await new Promise((r) => setTimeout(r, 0));
    const counted = [
      api.settings.get,
      api.category.tree,
      api.recurring.list,
      api.fx.list,
      api.tx.list,
      api.budget.matrix,
      api.report.cashFlow,
      api.report.spending,
      api.report.netWorth,
      api.report.monthCalendar,
    ];
    const before = counted.map((fn) => fn.mock.calls.length);
    fireEvent.click(await lensItem("personal"));
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    expect(counted.map((fn) => fn.mock.calls.length)).toEqual(before);
  });

  it("L4 (F3) the account filter survives a lens switch: Mío keeps a household account's filter in the URL and the select", async () => {
    const history = createMemoryHistory({ initialEntries: ["/transactions?accountId=h1"] });
    renderApp("/transactions?accountId=h1", undefined, history);
    await screen.findByText("Fila Todo");
    fireEvent.click(await lensItem("personal"));
    await waitFor(() => expect(lastView(api.tx.list)).toBe("personal"));
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    await new Promise((r) => setTimeout(r, 0));
    expect(history.location.search).toContain("accountId=h1");
    expect(api.tx.list.mock.calls.at(-1)?.[0]).toMatchObject({ view: "personal", accountId: "h1" });
    expect(screen.getByRole("combobox", { name: "Filtrar por cuenta" })).toHaveValue("h1");
  });

  it("L2 edge (F10, F34): ⌘2 from a non-text input on a lens-independent page (Ajustes' budget-mode radio) switches the lens and leaves focus there", async () => {
    api.settings.get.mockResolvedValue({ baseCurrency: "CLP", locale: "es-CL", budgetMode: "at_purchase" });
    renderApp("/settings");
    const group = await screen.findByRole("radiogroup", { name: "Imputación de cuotas" });
    const radio = within(group).getAllByRole("radio")[0]!;
    act(() => radio.focus());
    cmd("2", radio);
    expect(await lensItem("household")).toBeChecked();
    expect(radio).toHaveFocus();
  });

  it("L7 edge (F14): ⌘ for the lens already chosen leaves focus on a transaction row and refetches nothing", async () => {
    renderApp("/transactions");
    const row = (await screen.findByText("Fila Todo")).closest('[role="row"]') as HTMLElement;
    act(() => row.focus());
    const calls = api.tx.list.mock.calls.length;
    cmd("3", row);
    await new Promise((r) => setTimeout(r, 0));
    expect(row).toHaveFocus();
    expect(api.tx.list.mock.calls.length).toBe(calls);
  });

  it("L7 (DEC-229): ⌘1 with focus on a Próximos row moves focus to the page title, and the new lens's rows never take it back", async () => {
    const mine = deferred<ReturnType<typeof answer>>();
    api.report.upcoming.mockImplementation(({ view }: { view?: View }) =>
      view === "personal" ? mine.promise : Promise.resolve(answer("Regla Uno", "Regla Dos")),
    );
    renderApp("/");
    await screen.findByText("Regla Dos");
    const row = screen.getByText("Regla Dos").closest<HTMLElement>("[data-upcoming]")!;
    act(() => row.focus());
    cmd("1", row);
    const title = screen.getByRole("heading", { level: 2, name: "Resumen" });
    await waitFor(() => expect(title).toHaveFocus());
    await act(async () => mine.resolve(answer("Regla Mía Uno", "Regla Mía Dos")));
    expect(await screen.findByText("Regla Mía Dos")).toBeInTheDocument();
    expect(title).toHaveFocus();
  });

  it("L7 (DEC-229): ⌘1 with focus in Próximos, now a region that swaps, moves focus to the page title", async () => {
    renderApp("/");
    const link = await screen.findByRole("link", { name: "Ver recurrentes" });
    act(() => link.focus());
    cmd("1", link);
    expect(await lensItem("personal")).toBeChecked();
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Resumen" })).toHaveFocus());
  });

  it("L7 edge (F35): ⌘1 with focus on a page-header control (Nuevo) leaves focus there", async () => {
    renderApp("/transactions");
    const nuevo = await screen.findByRole("button", { name: "Nuevo" });
    await waitFor(() => expect(nuevo).toBeEnabled());
    act(() => nuevo.focus());
    cmd("1", nuevo);
    await waitFor(() => expect(lastView(api.tx.list)).toBe("personal"));
    expect(nuevo).toHaveFocus();
  });

  it("L7 edge (F33): the move to the title from a row (⌘1) and from a dropped sidebar account never scrolls", async () => {
    const focus = vi.spyOn(HTMLElement.prototype, "focus");
    const titleCall = () => {
      const title = screen.getByRole("heading", { level: 2, name: "Transacciones" });
      const i = focus.mock.contexts.lastIndexOf(title);
      return i < 0 ? undefined : focus.mock.calls[i]?.[0];
    };
    renderApp("/transactions");
    const row = (await screen.findByText("Fila Todo")).closest('[role="row"]') as HTMLElement;
    act(() => row.focus());
    cmd("2", row);
    await waitFor(() => expect(titleCall()).toEqual({ preventScroll: true }));

    focus.mockClear();
    const edit = await screen.findByRole("button", { name: "Editar Cuenta Hogar" });
    act(() => edit.focus());
    cmd("1", edit);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Editar Cuenta Hogar" })).not.toBeInTheDocument());
    await waitFor(() => expect(titleCall()).toEqual({ preventScroll: true }));
    focus.mockRestore();
  });

  it("L5 late result: a previous lens's answer is never rendered, never clears the new Cargando…, never moves focus", async () => {
    renderApp("/transactions");
    await screen.findByText("Fila Todo");
    const mineAnswer = deferred<ReturnType<typeof txPage>>();
    const homeAnswer = deferred<ReturnType<typeof txPage>>();
    api.tx.list.mockReturnValueOnce(mineAnswer.promise).mockReturnValueOnce(homeAnswer.promise);

    const mine = await lensItem("personal");
    act(() => mine.focus());
    fireEvent.click(mine);
    const home = await lensItem("household");
    act(() => home.focus());
    fireEvent.click(home);
    await waitFor(() => expect(lastView(api.tx.list)).toBe("household"));

    await act(async () => mineAnswer.resolve(txPage(txRow("late", "Fila tardía Mío"))));
    expect(screen.queryByText("Fila tardía Mío")).not.toBeInTheDocument();
    expect(within(screen.getByRole("main")).getByText("Cargando…")).toBeInTheDocument();
    expect(home).toHaveFocus();

    await act(async () => homeAnswer.resolve(txPage(txRow("h", "Fila Hogar"))));
    expect(await screen.findByText("Fila Hogar")).toBeInTheDocument();
    expect(screen.queryByText("Fila tardía Mío")).not.toBeInTheDocument();
    expect(home).toHaveFocus();
  });

  it("L5 quick ⌘1 ⌘2 ⌘3: only Todo's answer renders", async () => {
    renderApp("/transactions");
    await screen.findByText("Fila Todo");
    const mineAnswer = deferred<ReturnType<typeof txPage>>();
    const homeAnswer = deferred<ReturnType<typeof txPage>>();
    api.tx.list.mockReturnValueOnce(mineAnswer.promise).mockReturnValueOnce(homeAnswer.promise);
    cmd("1", document.body);
    await waitFor(() => expect(lastView(api.tx.list)).toBe("personal"));
    cmd("2", document.body);
    await waitFor(() => expect(lastView(api.tx.list)).toBe("household"));
    cmd("3", document.body);
    expect(await lensItem("combined")).toBeChecked();
    await act(async () => {
      homeAnswer.resolve(txPage(txRow("h", "Fila rápida Hogar")));
      mineAnswer.resolve(txPage(txRow("p", "Fila rápida Mío")));
    });
    expect(await screen.findByText("Fila Todo")).toBeInTheDocument();
    expect(screen.queryByText("Fila rápida Hogar")).not.toBeInTheDocument();
    expect(screen.queryByText("Fila rápida Mío")).not.toBeInTheDocument();
  });

  it("L6 a switch swaps the page to Cargando…; the sidebar keeps its rows until the new lens answers, then shows only that lens", async () => {
    renderApp("/transactions");
    const sidebar = () => screen.getByRole("complementary");
    await waitFor(() => expect(within(sidebar()).getByText("Cuenta Hogar")).toBeInTheDocument());
    const mineAccounts = deferred<AccountSummaryDto[]>();
    const mineTx = deferred<ReturnType<typeof txPage>>();
    api.account.list.mockReturnValueOnce(mineAccounts.promise);
    api.tx.list.mockReturnValueOnce(mineTx.promise);
    fireEvent.click(await lensItem("personal"));
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    // The page region swaps…
    expect(screen.queryByText("Fila Todo")).not.toBeInTheDocument();
    expect(within(screen.getByRole("main")).getByText("Cargando…")).toBeInTheDocument();
    // …the sidebar does not (MASTER §5.1, an R9 exception).
    expect(within(sidebar()).getByText("Cuenta Hogar")).toBeInTheDocument();
    expect(within(sidebar()).queryByText("Cargando…")).not.toBeInTheDocument();
    await act(async () => mineAccounts.resolve(accountsFor("personal")));
    await waitFor(() => expect(within(sidebar()).queryByText("Cuenta Hogar")).not.toBeInTheDocument());
    expect(within(sidebar()).getByText("Cuenta Mío")).toBeInTheDocument();
  });

  it("L7 ⌘1 with focus on a transaction row (a swapping region) moves focus to the page title", async () => {
    renderApp("/transactions");
    const row = (await screen.findByText("Fila Todo")).closest('[role="row"]') as HTMLElement;
    act(() => row.focus());
    expect(row).toHaveFocus();
    api.tx.list.mockImplementationOnce(never);
    cmd("1", row);
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Transacciones" })).toHaveFocus());
  });

  it("L7 ⌘1 with focus on a sidebar account the new lens drops: focus stays until the answer, then moves to the page title", async () => {
    renderApp("/transactions");
    const edit = await screen.findByRole("button", { name: "Editar Cuenta Hogar" });
    act(() => edit.focus());
    const mineAccounts = deferred<AccountSummaryDto[]>();
    api.account.list.mockReturnValueOnce(mineAccounts.promise);
    cmd("1", edit);
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    expect(edit).toHaveFocus();
    await act(async () => mineAccounts.resolve(accountsFor("personal")));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Editar Cuenta Hogar" })).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Transacciones" })).toHaveFocus());
  });

  it("L7 edge (F15): when the new lens's account list fails with focus on a sidebar row, focus moves to the page title", async () => {
    renderApp("/transactions");
    const edit = await screen.findByRole("button", { name: "Editar Cuenta Hogar" });
    act(() => edit.focus());
    const mineAccounts = deferred<AccountSummaryDto[]>();
    api.account.list.mockReturnValueOnce(mineAccounts.promise);
    cmd("1", edit);
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    await act(async () => mineAccounts.reject(new ApiError("INTERNAL", "x")));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Editar Cuenta Hogar" })).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Transacciones" })).toHaveFocus());
  });

  it("L7 edge (F16): focus that left the sidebar before the answer is not moved to the title", async () => {
    renderApp("/transactions");
    const edit = await screen.findByRole("button", { name: "Editar Cuenta Hogar" });
    act(() => edit.focus());
    const mineAccounts = deferred<AccountSummaryDto[]>();
    api.account.list.mockReturnValueOnce(mineAccounts.promise);
    cmd("1", edit);
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    // The user clicks the page's background: focus leaves the sidebar for no element.
    act(() => edit.blur());
    await act(async () => mineAccounts.resolve(accountsFor("personal")));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Editar Cuenta Hogar" })).not.toBeInTheDocument());
    await new Promise((r) => setTimeout(r, 0));
    expect(screen.getByRole("heading", { level: 2, name: "Transacciones" })).not.toHaveFocus();
  });

  it("L7 ⌘1 with focus on a sidebar account the new lens keeps: focus stays on it", async () => {
    renderApp("/transactions");
    const edit = await screen.findByRole("button", { name: "Editar Cuenta Mío" });
    act(() => edit.focus());
    cmd("1", edit);
    await waitFor(() => expect(lastView(api.account.list)).toBe("personal"));
    await waitFor(() => expect(screen.queryByRole("button", { name: "Editar Cuenta Hogar" })).not.toBeInTheDocument());
    expect(screen.getByRole("button", { name: "Editar Cuenta Mío" })).toHaveFocus();
  });

  it("L7 ⌘2 on a lens-independent page with focus on a nav link leaves focus there", async () => {
    renderApp("/categories");
    await pageTitle("Categorías");
    const link = screen.getByRole("link", { name: "Transacciones" });
    act(() => link.focus());
    cmd("2", link);
    expect(await lensItem("household")).toBeChecked();
    await waitFor(() => expect(lastView(api.account.list)).toBe("household"));
    expect(link).toHaveFocus();
  });
});

describe("M3 U1 — Mío list: full amount plus mi parte (DEC-207)", () => {
  it("MP1 a shared row shows mi parte under its full amount; a row without myShare shows nothing extra", async () => {
    api.tx.list.mockImplementation(() =>
      Promise.resolve(
        txPage(
          txRow("s", "Compartida Prueba", {
            isShared: true,
            myShare: { minor: "3", currency: "CLP", display: "$22.995" },
          }),
          txRow("u", "Propia Prueba", { myShare: null }),
        ),
      ),
    );
    renderApp("/transactions");
    fireEvent.click(await lensItem("personal"));
    const shared = (await screen.findByText("Compartida Prueba")).closest('[role="row"]') as HTMLElement;
    expect(within(shared).getByText("−$45.990")).toBeInTheDocument();
    expect(within(shared).getByText("mi parte $22.995")).toBeInTheDocument();
    const own = screen.getByText("Propia Prueba").closest('[role="row"]') as HTMLElement;
    expect(within(own).queryByText(/mi parte/)).not.toBeInTheDocument();
  });

  it("MP1 contrast: in Todo and Hogar a shared row shows only its full amount, even with myShare", async () => {
    api.tx.list.mockImplementation(() =>
      Promise.resolve(
        txPage(txRow("s", "Compartida Prueba", { isShared: true, myShare: { minor: "3", currency: "CLP", display: "$22.995" } })),
      ),
    );
    renderApp("/transactions");
    const row = async () => (await screen.findByText("Compartida Prueba")).closest('[role="row"]') as HTMLElement;
    expect(within(await row()).getByText("−$45.990")).toBeInTheDocument();
    expect(within(await row()).queryByText(/mi parte/)).not.toBeInTheDocument();
    fireEvent.click(await lensItem("household"));
    await waitFor(() => expect(lastView(api.tx.list)).toBe("household"));
    expect(within(await row()).queryByText(/mi parte/)).not.toBeInTheDocument();
  });
});

describe("M3 U1 — axe (M9/DEC-903 Q8)", () => {
  it("A1 Transacciones with the lens switcher has no axe violations in each lens", async () => {
    renderApp("/transactions");
    await screen.findByText("Fila Todo");
    await expectNoAxeViolations();
    fireEvent.click(await lensItem("personal"));
    await screen.findByText("Fila Mío");
    await expectNoAxeViolations();
    fireEvent.click(await lensItem("household"));
    await screen.findByText("Fila Hogar");
    await expectNoAxeViolations();
  });
});
