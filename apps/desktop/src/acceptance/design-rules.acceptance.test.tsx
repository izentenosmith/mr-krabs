// REQ-1007 (Design P4): Reglas follows pages/reglas.md and MASTER — scope colours, one border when
// empty, dialogs that keep their buttons in view, and focus that never ends on the page's body.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { rulesQuery } from "@/features/rules/queries";

import { afterTurns, renderApp, testQueryClient } from "./harness";
import { api, applyRow, db, mapping, money, preview, resetApi, rule } from "./m5-rules-fixtures";
import { choose, newRule, openRules, rowOf, save } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);

const inBody = (el: HTMLElement) => !!el.closest("[data-slot=dialog-body]");

it("SC-16: Hogar is scope-household with House, in the list and in the dialog; this Mac's stays muted", async () => {
  await openRules();
  const labelIn = (el: HTMLElement, text: string) => within(el).getByText(text).parentElement!;
  const household = labelIn(await rowOf("Supermercados"), "Hogar");
  expect(household).toHaveClass("text-scope-household");
  expect(household.querySelector(".lucide-house")).toBeInTheDocument();
  expect(labelIn(await rowOf("Arriendo"), "Solo en este Mac")).toHaveClass("text-muted-foreground");
  await newRule();
  const dialog = screen.getByRole("dialog");
  expect(within(dialog).getByRole("radio", { name: "Hogar" })).toBeChecked();
  expect(labelIn(dialog, "Hogar")).toHaveClass("text-scope-household", "text-sm");
  expect(labelIn(dialog, "Hogar").querySelector(".lucide-house")).toBeInTheDocument();
});

it("SC-5: the dialogs' radios and checkboxes have no colour of their own", async () => {
  await openRules();
  await choose("Supermercados", "Aplicar a movimientos…");
  const boxes = await within(await screen.findByRole("dialog")).findAllByRole("checkbox");
  for (const box of boxes) expect(box.className).not.toMatch(/accent|ring/);
  fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  for (const radio of (await newRule()).getAllByRole("radio")) expect(radio.className).not.toMatch(/accent|ring/);
});

it("X-1002: money in without a category is neutral, with the '+' Rust sends", async () => {
  const row = applyRow("t-1", "ABONO");
  api.rule.applyPreview.mockResolvedValue(preview([{ ...row, amount: money("+$20.200"), category: { beforeId: null, afterId: "c-food" } }]));
  await openRules();
  await choose("Supermercados", "Aplicar a movimientos…");
  const amount = await within(await screen.findByRole("dialog")).findByText("+$20.200");
  expect(amount.className).not.toMatch(/success|destructive|warning/);
});

it("SC-17: with no rules the block has no border inside the card's", async () => {
  db.rules = [];
  await openRules();
  const text = await screen.findByText(/^Aún no hay reglas/);
  const card = text.closest("[data-slot=card]")!;
  for (let el = text.parentElement!; el !== card; el = el.parentElement!) expect(el).not.toHaveClass("border");
  expect(card.querySelector(".lucide-inbox")).toBeInTheDocument();
});

it("DS-13: in the three dialogs only the fields scroll; the buttons and a refusal stay out of it", async () => {
  db.mappings = [mapping("m-1", "Varios")];
  await openRules();
  const d = await newRule();
  expect(inBody(d.getByLabelText("Nombre"))).toBe(true);
  api.rule.save.mockRejectedValue(new ApiError("CONFLICT", "x"));
  save(d);
  expect(inBody(await d.findByRole("alert"))).toBe(false);
  expect(inBody(d.getByRole("button", { name: "Guardar" }))).toBe(false);
  fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

  await choose("Supermercados", "Aplicar a movimientos…");
  const apply = within(await screen.findByRole("dialog"));
  expect(inBody((await apply.findAllByRole("checkbox"))[0]!)).toBe(true);
  expect(inBody(apply.getByRole("button", { name: "Cancelar" }))).toBe(false);
  fireEvent.click(apply.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

  fireEvent.click(screen.getByRole("radio", { name: "Categorías recordadas" }));
  fireEvent.click(await screen.findByRole("button", { name: /^Cambiar/ }));
  const change = within(await screen.findByRole("dialog"));
  expect(inBody(change.getByRole("combobox"))).toBe(true);
  expect(inBody(change.getByRole("button", { name: "Guardar" }))).toBe(false);
});

describe("X-1007: a refetch takes the row that is being scrolled in", () => {
  const ruleAt = (i: number) => rule(`r-${i}`, `Regla ${i + 1}`);
  const setScroll = (y: number) => {
    Object.defineProperty(window, "scrollY", { value: y, configurable: true });
    Object.defineProperty(window, "pageYOffset", { value: y, configurable: true });
    window.dispatchEvent(new Event("scroll"));
  };
  beforeEach(() => Object.defineProperty(document.documentElement, "scrollHeight", { value: 100_000, configurable: true }));
  afterEach(() => {
    act(() => setScroll(0));
    Object.defineProperty(document.documentElement, "scrollHeight", { value: 0, configurable: true });
    vi.restoreAllMocks();
  });

  /** Opens the last of 80 rules by its link and cancels; `left` is the list once its row scrolls in. */
  async function cancelWhile(left: number[], meanwhile?: () => void) {
    db.rules = Array.from({ length: 80 }, (_, i) => ruleAt(i));
    const qc = testQueryClient();
    renderApp("/rules?rule=r-79", qc);
    const dialog = within(await afterTurns(() => screen.getByRole("dialog", { name: "Editar regla" })));
    vi.spyOn(window, "scrollTo").mockImplementation(((o: ScrollToOptions) => {
      if (!o.top) return;
      db.rules = left.map(ruleAt);
      void act(async () => {
        qc.setQueryData(rulesQuery.queryKey, db.rules);
        setScroll(o.top!);
      }).then(() => meanwhile?.());
    }) as never);
    fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
  }

  it("focus the user moved meanwhile stays where they put it (R10)", async () => {
    const newButton = () => screen.getByRole("button", { name: "Nueva regla" });
    const moved = vi.fn(() => newButton().focus());
    await cancelWhile(Array.from({ length: 79 }, (_, i) => i), moved);
    await afterTurns(() => expect(moved).toHaveBeenCalled());
    await act(() => new Promise((r) => setTimeout(r, 300)));
    expect(newButton()).toHaveFocus();
  });

  it("focus lands on the row in its place", async () => {
    await cancelWhile(Array.from({ length: 79 }, (_, i) => i));
    await afterTurns(() => expect(screen.getByRole("button", { name: "Regla 79" })).toHaveFocus());
  });

  it("with no row left, on 'Nueva regla'", async () => {
    await cancelWhile([]);
    await afterTurns(() => expect(screen.getByRole("button", { name: "Nueva regla" })).toHaveFocus());
  });
});
