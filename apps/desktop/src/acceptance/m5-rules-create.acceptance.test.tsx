// REQ-517, criteria 16–18 of `.workflow/brief.md` (U3): "Crear regla" after a category change.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type RuleInput, type TxDetailDto } from "@mr-krabs/api-client";

import { renderApp } from "./harness";
import { api, resetApi, txDetail } from "./m5-rules-fixtures";
import { condition, dialogGone, save, type } from "./m5-rules-screen";
import { setField } from "@/test/setField";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);

async function edit(change: { categoryId?: string; memo?: string }, detail: TxDetailDto = txDetail) {
  api.tx.get.mockResolvedValue(detail);
  api.tx.update.mockImplementation((_id: string, input: { categoryId: string }) => Promise.resolve({ ...detail, categoryId: input.categoryId }));
  fireEvent.click(await screen.findByRole("row", { name: /COMPRA 1234 LIDER/ }));
  const d = within(await screen.findByRole("dialog"));
  if (change.categoryId) setField(d.getByLabelText("Categoría"), change.categoryId);
  if (change.memo) type(d.getByLabelText("Nota"), change.memo);
  save(d);
  await dialogGone();
  await waitFor(() => expect(api.tx.update).toHaveBeenCalled());
}
const settle = () => act(() => new Promise((r) => setTimeout(r, 50)));
const offer = () => screen.queryByRole("button", { name: "Crear regla" });

it.each([
  ["expense", "c-food", "Supermercado"],
  ["refund", "c-food", "Supermercado"],
  ["income", "c-other", "Otros ingresos"],
] as const)("C16: %s — another category offers Crear regla, and the offer leaves with the page", async (kind, categoryId, name) => {
  renderApp("/transactions");
  await edit({ categoryId }, { ...txDetail, kind, categoryId: kind === "income" ? "c-salary" : "c-health" });
  expect(await screen.findByText(`Categoría cambiada a ${name}`)).toBeInTheDocument();
  expect(api.rule.propose).toHaveBeenCalledWith({ type: "entry", entryId: "t-1" });
  expect(offer()).toBeInTheDocument();
  fireEvent.click(screen.getByRole("link", { name: "Categorías" }));
  await screen.findByRole("heading", { level: 1, name: "Categorías" });
  await waitFor(() => expect(offer()).not.toBeInTheDocument());
});

it("C17: it opens the dialog with one condition per text, the category and the scope; Guardar saves it", async () => {
  api.rule.propose.mockResolvedValue({ texts: ["COMPRA", "LIDER"], categoryId: "c-food", scope: "device", isCovered: false });
  renderApp("/transactions");
  await edit({ categoryId: "c-food" });
  fireEvent.click(await screen.findByRole("button", { name: "Crear regla" }));
  const d = within(await screen.findByRole("dialog", { name: "Nueva regla" }));
  expect(condition(d, 1).getByLabelText("Descripción")).toHaveValue("COMPRA");
  expect(condition(d, 2).getByLabelText("Descripción")).toHaveValue("LIDER");
  expect(d.getByRole("combobox", { name: "Categoría" })).toHaveTextContent("Supermercado");
  expect(d.getByRole("radio", { name: "Solo en este Mac" })).toBeChecked();
  expect(api.rule.save).not.toHaveBeenCalled();
  save(d);
  await dialogGone();
  expect(api.rule.save.mock.lastCall![0] as RuleInput).toEqual({
    language: "es-CL",
    isEnabled: true,
    scope: "device",
    conditions: [
      { type: "description", op: "contains", text: "COMPRA" },
      { type: "description", op: "contains", text: "LIDER" },
    ],
    actions: [{ type: "category", categoryId: "c-food" }],
  });
  expect(await screen.findByText("Regla creada.")).toBeInTheDocument();
  expect(document.body).not.toHaveFocus();
});

describe("C18: no offer", () => {
  it("only when the category changed and no rule covers it", async () => {
    renderApp("/transactions");
    await edit({ memo: "otra nota" });
    await settle();
    expect(api.rule.propose).not.toHaveBeenCalled();

    api.rule.propose.mockResolvedValueOnce({ texts: ["LIDER"], categoryId: "c-food", scope: "household", isCovered: true });
    await edit({ categoryId: "c-food" });
    await waitFor(() => expect(api.rule.propose).toHaveBeenCalledTimes(1));
    await settle();
    expect(offer()).not.toBeInTheDocument();

    api.rule.propose.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    await edit({ categoryId: "c-pharma" });
    await waitFor(() => expect(api.rule.propose).toHaveBeenCalledTimes(2));
    await settle();
    expect(offer()).not.toBeInTheDocument();
    expect(screen.queryByText(/Algo salió mal/)).not.toBeInTheDocument();

    // The same steps, uncovered: the offer is there.
    await edit({ categoryId: "c-food" });
    expect(await screen.findByRole("button", { name: "Crear regla" })).toBeInTheDocument();
  });

  it("not on a new transaction", async () => {
    renderApp("/transactions");
    await screen.findByRole("row", { name: /COMPRA 1234 LIDER/ });
    fireEvent.click(screen.getByRole("button", { name: "Nuevo" }));
    const d = within(await screen.findByRole("dialog"));
    type(d.getByLabelText("Cuenta"), "a-home");
    setField(d.getByLabelText("Categoría"), "c-food");
    type(d.getByLabelText("Monto"), "1.000");
    save(d);
    await waitFor(() => expect(api.tx.create).toHaveBeenCalled());
    await dialogGone();
    await settle();
    expect(api.rule.propose).not.toHaveBeenCalled();
    await edit({ categoryId: "c-food" });
    expect(await screen.findByRole("button", { name: "Crear regla" })).toBeInTheDocument();
  });
});
