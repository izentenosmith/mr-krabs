// M3 U1 acceptance — Presupuesto per lens (REQ-212, DEC-202 Q7, D0 pages/budget.md "Per lens (M3)").
// One test per criterion of `.workflow/brief.md`; through the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type View } from "@mr-krabs/api-client";

import { setShownMonth } from "@/features/period/usePeriod";
import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";

import { renderApp } from "./harness";
import { deferred, matrixFor, oneMember } from "./m3-fixtures";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  money: { parse: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn() },
  tx: { list: vi.fn() },
  budget: { matrix: vi.fn(), set: vi.fn(), copyMonth: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const LENS_ITEM: Record<View, string> = { personal: "Mío", household: "Hogar", combined: "Todo" };
const switcher = async () => within(await screen.findByRole("complementary")).findByRole("radiogroup", { name: "Vista" });
const lensItem = async (view: View) => within(await switcher()).getByRole("radio", { name: new RegExp(LENS_ITEM[view]) });
const grid = () => screen.findByRole("treegrid");
const plannedButton = (category: string) =>
  screen.getByRole("button", { name: new RegExp(`editar (planificado|monto propio) de ${category}, `) });
const rowOf = (name: string) => screen.getByRole("rowheader", { name: new RegExp(name) }).closest('[role="row"]') as HTMLElement;

/** Opens Presupuesto in `view` and waits for that view's matrix to render. */
async function openIn(view: View) {
  renderApp("/budget");
  await grid();
  if (view !== "combined") fireEvent.click(await lensItem(view));
  await screen.findAllByText(new RegExp(`-${view}$`));
}

beforeEach(() => {
  vi.useFakeTimers({ toFake: ["Date"] });
  vi.setSystemTime(new Date(2026, 10, 15, 12)); // 15 Nov 2026
  toast.dismiss();
  localStorage.clear();
  void i18n.changeLanguage("es-CL");
  setShownMonth("2026-11");
  api.app.bootstrap.mockResolvedValue(oneMember);
  api.recurring.sinceLastRun.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "stub"));
  api.account.list.mockResolvedValue([]);
  api.category.tree.mockResolvedValue([]);
  api.tx.list.mockResolvedValue({ items: [], nextCursor: null });
  api.budget.matrix.mockImplementation(({ view }: { view: View }) => Promise.resolve(matrixFor(view)));
  api.budget.set.mockResolvedValue(null);
  api.budget.copyMonth.mockResolvedValue(2);
});
afterEach(() => {
  vi.useRealTimers();
  vi.resetAllMocks();
});

describe("M3 U1 — Presupuesto per lens (REQ-212)", () => {
  it.each(["personal", "household"] as const)("B1 in %s a planned cell edits that lens's own line: budget_set scope follows the lens", async (view) => {
    await openIn(view);
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    fireEvent.change(input, { target: { value: "500.000" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(api.budget.set).toHaveBeenCalledWith({
      period: "2026-11",
      categoryId: "e1",
      scope: view,
      amount: "500.000",
    });
  });

  it("B2 in Todo planned cells and group roll-ups are read-only gridcells, reachable, never editable; the notice shows", async () => {
    await openIn("combined");
    expect(screen.queryAllByRole("button", { name: /editar (planificado|monto propio) de/ })).toHaveLength(0);
    const cell = within(rowOf("Supermercado")).getAllByRole("gridcell")[0]!;
    expect(cell).toHaveAccessibleName("$90-combined, planificado de Supermercado, noviembre 2026, solo lectura en Todo");
    const group = within(rowOf("Comida")).getAllByRole("gridcell")[0]!;
    expect(group).toHaveAccessibleName(/solo lectura en Todo$/);
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "Enter" });
    fireEvent.click(cell);
    fireEvent.doubleClick(cell);
    fireEvent.keyDown(cell, { key: "5" });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(api.budget.set).not.toHaveBeenCalled();
    // Arrow keys still move through it (the grid's roving focus).
    fireEvent.keyDown(cell, { key: "ArrowDown" });
    expect(within(rowOf("Transporte")).getAllByRole("gridcell")[0]).toHaveFocus();
    expect(
      screen.getByText(
        "En Todo, Planificado suma tus montos personales y los del hogar. Para editarlo, cambia a Mío (⌘1) u Hogar (⌘2).",
      ),
    ).toBeInTheDocument();
  });

  it("B2 contrast: in Hogar the same cell is an editable button and there is no Todo notice", async () => {
    await openIn("household");
    expect(plannedButton("Supermercado")).toHaveAccessibleName("$90-household, editar planificado de Supermercado, noviembre 2026");
    expect(screen.queryByText(/^En Todo, Planificado suma/)).not.toBeInTheDocument();
  });

  it.each(["personal", "household"] as const)("B3 Copiar mes anterior in %s sends budget_copy_month with the lens's view, tells the count and refetches", async (view) => {
    await openIn(view);
    const before = api.budget.matrix.mock.calls.length;
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    expect(api.budget.copyMonth).toHaveBeenCalledWith({ from: "2026-10", to: "2026-11", overwrite: false, view });
    expect(await screen.findByText("Se copiaron 2 montos de octubre 2026")).toBeInTheDocument();
    await waitFor(() => expect(api.budget.matrix.mock.calls.length).toBeGreaterThan(before));
    expect(api.budget.matrix.mock.calls.at(-1)?.[0]).toMatchObject({ view });
  });

  it("B3 in Todo Copiar mes anterior is aria-disabled with its reason line and sends nothing", async () => {
    await openIn("combined");
    const copy = screen.getByRole("button", { name: "Copiar mes anterior" });
    expect(copy).toHaveAttribute("aria-disabled", "true");
    expect(copy).not.toBeDisabled(); // R4: never native disabled
    // F20: it looks disabled as a locked button does (Button's disabled styles, on aria-disabled).
    expect(copy).toHaveClass("aria-disabled:opacity-50");
    // A mouse press lands on it, keeps focus and does nothing (DEC-1005, N-1015).
    act(() => copy.focus());
    expect(copy).not.toHaveClass("aria-disabled:pointer-events-none");
    expect(fireEvent.mouseDown(copy)).toBe(false);
    fireEvent.click(copy);
    expect(copy).toHaveFocus();
    expect(api.budget.copyMonth).not.toHaveBeenCalled();
    const reason = screen.getByText("Cambia a Mío u Hogar para copiar.");
    // pages/budget.md (DEC-223): its own row under the header, end-aligned, on one line.
    expect(reason.closest("header")).toBeNull();
    expect(reason).toHaveClass("self-end", "whitespace-nowrap");
    // DEC-216: the reason line is the control's description.
    expect(copy).toHaveAccessibleDescription("Cambia a Mío u Hogar para copiar.");
    fireEvent.click(copy);
    expect(api.budget.copyMonth).not.toHaveBeenCalled();
  });

  it.each([
    ["personal", "Aún no tienes presupuesto personal para noviembre 2026. Escribe un monto en Planificado o copia el mes anterior."],
    ["household", "Aún no hay presupuesto para noviembre 2026. Escribe un monto en Planificado o copia el mes anterior."],
    ["combined", "Aún no hay presupuesto para noviembre 2026. Cambia a Mío u Hogar para escribir montos o copiar el mes anterior."],
  ] as const)("B4 the no-plan line in %s speaks of that lens's lines", async (view, line) => {
    api.budget.matrix.mockImplementation(({ view: v }: { view: View }) => Promise.resolve(matrixFor(v, false)));
    renderApp("/budget");
    await grid();
    if (view !== "combined") fireEvent.click(await lensItem(view));
    expect(await screen.findByText(line)).toBeInTheDocument();
  });

  it("B3 edge (F19): Copiar's busy state belongs to the lens that started it, and its toast shows only in that lens", async () => {
    await openIn("personal");
    const answer = deferred<number>();
    api.budget.copyMonth.mockReturnValueOnce(answer.promise);
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    expect(screen.getByRole("button", { name: "Copiar mes anterior" })).toHaveAttribute("aria-busy", "true");
    fireEvent.click(await lensItem("household"));
    await screen.findAllByText(/-household$/);
    const copy = screen.getByRole("button", { name: "Copiar mes anterior" });
    expect(copy).not.toHaveAttribute("aria-busy");
    expect(copy).toBeEnabled();
    await act(async () => answer.resolve(3));
    // sonner draws a toast on a timer: give it the time it would need before saying none came.
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(screen.queryByText(/^Se copiaron 3 montos/)).not.toBeInTheDocument();
  });

  it("B3 edge (F47): with copies in flight in two lenses each Copiar stays busy until its own answer; a failure toasts only in its lens", async () => {
    await openIn("personal");
    const mine = deferred<number>();
    const ours = deferred<number>();
    api.budget.copyMonth.mockReturnValueOnce(mine.promise).mockReturnValueOnce(ours.promise);
    const errorSpy = vi.spyOn(toast, "error");
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    fireEvent.click(await lensItem("household"));
    await screen.findAllByText(/-household$/);
    fireEvent.click(screen.getByRole("button", { name: "Copiar mes anterior" }));
    expect(screen.getByRole("button", { name: "Copiar mes anterior" })).toHaveAttribute("aria-busy", "true");
    // Mío's copy fails while Hogar is shown: no toast here, and Hogar's Copiar stays busy.
    await act(async () => mine.reject(new ApiError("INTERNAL", "x")));
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(errorSpy).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name: "Copiar mes anterior" })).toHaveAttribute("aria-busy", "true");
    fireEvent.click(await lensItem("personal"));
    await screen.findAllByText(/-personal$/);
    expect(screen.getByRole("button", { name: "Copiar mes anterior" })).not.toHaveAttribute("aria-busy");
    fireEvent.click(await lensItem("household"));
    await screen.findAllByText(/-household$/);
    await act(async () => ours.resolve(2));
    await waitFor(() => expect(screen.getByRole("button", { name: "Copiar mes anterior" })).not.toHaveAttribute("aria-busy"));
    expect(api.budget.copyMonth).toHaveBeenCalledTimes(2);
  });

  it("B5 edge: ⌘1–3 inside an open planned-cell input do nothing; the input keeps the keys", async () => {
    await openIn("household");
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    // Contrast: outside the input ⌘1 switches (checked below after the input closes).
    const delivered = fireEvent.keyDown(input, { key: "1", metaKey: true });
    expect(delivered).toBe(true);
    expect(await lensItem("household")).toBeChecked();
    expect(input).toBeInTheDocument();
    fireEvent.keyDown(input, { key: "Escape" });
    fireEvent.keyDown(document.body, { key: "1", metaKey: true });
    expect(await lensItem("personal")).toBeChecked();
  });

  it("B7 Presupuesto has one group named Vista (the sidebar lens) and its Mes | Año group is named Periodo", async () => {
    await openIn("household");
    const vista = screen.getAllByRole("radiogroup", { name: "Vista" });
    expect(vista).toHaveLength(1);
    expect(screen.getByRole("complementary")).toContainElement(vista[0]!);
    const period = screen.getByRole("radiogroup", { name: "Periodo" });
    expect(within(period).getAllByRole("radio").map((r) => r.textContent)).toEqual(["Mes", "Año"]);
  });

  it("B6 edge: a budget_set in flight when the lens switches finishes in its own lens; VALIDATION is a toast; no new edit until it answers", async () => {
    await openIn("personal");
    const errorSpy = vi.spyOn(toast, "error");
    const answer = deferred<null>();
    api.budget.set.mockReturnValueOnce(answer.promise);
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    fireEvent.change(input, { target: { value: "abc" } });
    fireEvent.blur(input); // the click on the switcher blurs the input first: blur commits
    fireEvent.click(await lensItem("household"));
    expect(api.budget.set).toHaveBeenCalledWith({ period: "2026-11", categoryId: "e1", scope: "personal", amount: "abc" });
    await screen.findAllByText(/-household$/);
    // One write at a time across lenses: no cell of the new matrix starts an edit.
    fireEvent.keyDown(plannedButton("Transporte"), { key: "Enter" });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    await act(async () => answer.reject(new ApiError("VALIDATION", "x", { amount: "errors.field.invalidAmount" })));
    await waitFor(() => expect(errorSpy).toHaveBeenCalled());
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
    expect(await lensItem("household")).toBeChecked();
    // The Hogar matrix shows Hogar's amounts, never the personal write's text.
    expect(plannedButton("Supermercado")).toHaveAccessibleName(/^\$90-household, /);
  });

  it("B6 edge (F1): a rejected edit is dropped on a switch, so a cached lens edits and the edit can start after the answer", async () => {
    await openIn("personal");
    fireEvent.click(await lensItem("household"));
    await screen.findAllByText(/-household$/);
    fireEvent.click(await lensItem("personal"));
    await screen.findAllByText(/-personal$/);
    api.budget.set.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { amount: "errors.field.invalidAmount" }));
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    fireEvent.change(input, { target: { value: "abc" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(screen.getByRole("textbox", { name: /Planificado de Supermercado/ })).toHaveAccessibleDescription(/./));
    fireEvent.blur(screen.getByRole("textbox"));
    const hogar = await lensItem("household");
    fireEvent.click(hogar);
    await screen.findAllByText(/-household$/); // cached: no "Cargando…" in between
    // The rejected Mío edit is gone: a Hogar cell starts its own edit.
    fireEvent.keyDown(plannedButton("Transporte"), { key: "Enter" });
    expect(screen.getByRole("textbox", { name: /Planificado de Transporte/ })).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("textbox"), { key: "Escape" });
    // Back in Mío the dropped edit does not reopen.
    fireEvent.click(await lensItem("personal"));
    await screen.findAllByText(/-personal$/);
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();
  });

  it("B6 edge (F24): after an in-flight write answers, a cell of the new lens can start an edit", async () => {
    await openIn("personal");
    const answer = deferred<null>();
    api.budget.set.mockReturnValueOnce(answer.promise);
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    fireEvent.change(input, { target: { value: "50" } });
    fireEvent.blur(input);
    fireEvent.click(await lensItem("household"));
    await screen.findAllByText(/-household$/);
    await act(async () => answer.resolve(null));
    fireEvent.keyDown(plannedButton("Transporte"), { key: "Enter" });
    expect(screen.getByRole("textbox", { name: /Planificado de Transporte/ })).toBeInTheDocument();
  });

  it("B6 edge (F52): with the destination lens cached, no edit starts there while the write is in flight; one starts once it answers", async () => {
    await openIn("household");
    fireEvent.click(await lensItem("personal"));
    await screen.findAllByText(/-personal$/);
    const answer = deferred<null>();
    api.budget.set.mockReturnValueOnce(answer.promise);
    fireEvent.keyDown(plannedButton("Supermercado"), { key: "Enter" });
    const input = screen.getByRole("textbox", { name: /Planificado de Supermercado/ });
    fireEvent.change(input, { target: { value: "50" } });
    fireEvent.blur(input);
    fireEvent.click(await lensItem("household"));
    // Cached: Hogar's grid is drawn at once, with no "Cargando…" in between.
    expect(screen.getAllByText(/-household$/).length).toBeGreaterThan(0);
    fireEvent.keyDown(plannedButton("Transporte"), { key: "Enter" });
    expect(screen.queryByRole("textbox", { name: /Planificado de Transporte/ })).not.toBeInTheDocument();
    await act(async () => answer.resolve(null));
    fireEvent.keyDown(plannedButton("Transporte"), { key: "Enter" });
    expect(screen.getByRole("textbox", { name: /Planificado de Transporte/ })).toBeInTheDocument();
  });
});

describe("M3 U1 — axe (M9/DEC-903 Q8)", () => {
  it.each(["personal", "combined"] as const)("A2 Presupuesto in %s has no axe violations", async (view) => {
    await openIn(view);
    await expectNoAxeViolations();
  });
});

describe("M3 F9 — ⌘1–3 from the page's content", () => {
  it("⌘1 with focus on a planned cell moves focus to the page title (the content swaps, MASTER §5.1)", async () => {
    await openIn("household");
    const cell = plannedButton("Supermercado");
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "1", metaKey: true });
    await waitFor(() => expect(screen.getByRole("heading", { level: 1, name: "Presupuesto" })).toHaveFocus());
  });
});
