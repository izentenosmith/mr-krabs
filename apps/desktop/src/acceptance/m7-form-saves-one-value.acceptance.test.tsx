// REQ-720 (DEC-760, DEC-781), the forms of one value, a rate and a category's name: left as it was,
// nothing is sent, so a newer value stays. Through the whole App against a mocked `api`. Synthetic data.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import type { CategoryNodeDto, FxRateDto } from "@mr-krabs/api-client";

import { renderApp, testQueryClient, withHousehold } from "./harness";
import { arrives } from "./m7-form-saves-arrives";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  settings: { get: vi.fn() },
  account: { list: vi.fn() },
  category: { tree: vi.fn(), update: vi.fn() },
  fx: { list: vi.fn(), upsert: vi.fn() },
  recurring: { sinceLastRun: vi.fn() },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api,
  transport: "http",
}));

const rate = (text: string): FxRateDto => ({ id: "x1", base: "USD", quote: "CLP", date: "2026-11-10", rate: text, source: "manual" });
const node = (name: string): CategoryNodeDto => ({
  id: "c1", parentId: null, kind: "expense", name, icon: null, isArchived: false, sortOrder: 0, children: [],
});

beforeEach(() => {
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.settings.get.mockResolvedValue(withHousehold.settings);
  api.account.list.mockResolvedValue([]);
  api.recurring.sinceLastRun.mockResolvedValue([]);
  api.category.tree.mockResolvedValue([node("Comida")]);
  api.category.update.mockResolvedValue(node("Comida"));
  api.fx.list.mockResolvedValue([rate("947")]);
  api.fx.upsert.mockResolvedValue(rate("947"));
});
afterEach(() => vi.resetAllMocks());

describe("criterion 14: Editar tasa", () => {
  async function open() {
    fireEvent.keyDown(await screen.findByRole("button", { name: "Más acciones para la tasa del 10 nov 2026" }), { key: "Enter" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Editar…" }));
    return within(await screen.findByRole("dialog", { name: "Editar tasa del 10 nov 2026" }));
  }
  /** Opens the form and lets the partner's change arrive. */
  async function openWhile(now: FxRateDto[]) {
    const qc = testQueryClient();
    renderApp("/rates", qc);
    const d = await open();
    api.fx.list.mockResolvedValue(now);
    await arrives(qc);
    expect(d.getByLabelText("Valor")).toHaveValue("947");
    return d;
  }
  const save = (d: Awaited<ReturnType<typeof openWhile>>) => fireEvent.click(d.getByRole("button", { name: "Guardar" }));

  it.each([
    ["changed", [rate("950")], "1 USD = 950"],
    ["deleted", [], null],
  ])("saved as it was, a rate %s meanwhile stays so: nothing is sent and the form closes", async (_, now, shown) => {
    const d = await openWhile(now);
    save(d);
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.fx.upsert).not.toHaveBeenCalled();
    if (!shown) return expect(screen.queryByText(/1 USD = /)).toBeNull();
    expect(await screen.findByText(shown)).toBeInTheDocument();
    // Contrast: an edited value is sent.
    const again = await open();
    fireEvent.change(again.getByLabelText("Valor"), { target: { value: "949" } });
    save(again);
    await waitFor(() => expect(api.fx.upsert).toHaveBeenCalledWith({ base: "USD", quote: "CLP", date: "2026-11-10", rate: "949" }));
  });
});

describe("criterion 15: a category's rename left open while its name changes", () => {
  async function renameWhileItChanges() {
    const qc = testQueryClient();
    renderApp("/categories", qc);
    fireEvent.click(await screen.findByRole("button", { name: "Renombrar Comida" }));
    const input = await screen.findByRole("textbox", { name: "Renombrar Comida" });
    api.category.tree.mockResolvedValue([node("Alimentos")]);
    await arrives(qc);
    expect(input).toHaveAccessibleName("Renombrar Alimentos");
    expect(input).toHaveValue("Comida");
    return input;
  }

  it.each([
    ["Enter", (input: HTMLElement) => fireEvent.keyDown(input, { key: "Enter" })],
    ["leaving it", (input: HTMLElement) => fireEvent.blur(input)],
  ])("untouched, %s sends nothing and the new name shows", async (_, leave) => {
    const input = await renameWhileItChanges();
    leave(input);
    await waitFor(() => expect(input).not.toBeInTheDocument());
    expect(api.category.update).not.toHaveBeenCalled();
    expect(await screen.findByText("Alimentos")).toBeInTheDocument();
    // Contrast: a name the person typed is sent.
    fireEvent.click(screen.getByRole("button", { name: "Renombrar Alimentos" }));
    const again = await screen.findByRole("textbox", { name: "Renombrar Alimentos" });
    fireEvent.change(again, { target: { value: "Mercado" } });
    fireEvent.keyDown(again, { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledWith({ id: "c1", name: "Mercado" }));
  });
});
