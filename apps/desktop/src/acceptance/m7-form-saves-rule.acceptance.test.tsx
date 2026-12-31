// REQ-720 (DEC-760, DEC-781), the rule form: it saves next to its values the rule as it was when it
// opened. Through the whole App against a mocked `api`. Synthetic data.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { renderApp, testQueryClient } from "./harness";
import { arrives } from "./m7-form-saves-arrives";
import { api, db, resetApi, rule } from "./m5-rules-fixtures";
import { condition, ruleName, save, type } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);

/** Opens the form, lets the partner's change arrive, and saves only a new name. */
async function renameWhileItChanges() {
  const qc = testQueryClient();
  renderApp("/rules", qc);
  fireEvent.click(await ruleName("Supermercados"));
  const d = within(await screen.findByRole("dialog"));
  db.rules = [rule("r-1", "Supermercados", { scope: "device", conditions: [{ type: "description", op: "contains", text: "OTRO TEXTO" }] })];
  await arrives(qc);
  expect(condition(d, 1).getByLabelText("Descripción")).toHaveValue("SUPERMERCADOS");
  type(d.getByLabelText("Nombre"), "Compras");
  act(() => d.getByRole("button", { name: "Guardar" }).focus());
  save(d);
  await waitFor(() => expect(api.rule.save).toHaveBeenCalledTimes(1));
  return d;
}
function expectSavedAsOpened() {
  const [input, opened] = api.rule.save.mock.lastCall!;
  expect(input).toMatchObject({
    id: "r-1",
    name: "Compras",
    scope: "household",
    conditions: [{ type: "description", op: "contains", text: "SUPERMERCADOS" }],
  });
  expect(opened).toEqual({ ...input, name: "Supermercados" });
}

it("criterion 13: left open while the partner's change arrives, it goes with the values it had when opened", async () => {
  await renameWhileItChanges();
  expectSavedAsOpened();
});

it("criterion 20: a rule deleted meanwhile is said in the form, which keeps what was typed", async () => {
  api.rule.save.mockRejectedValue(new ApiError("NOT_FOUND", "x"));
  const d = await renameWhileItChanges();
  expect(await d.findByText("Esa regla ya no existe.")).toBeInTheDocument();
  expect(d.getByLabelText("Nombre")).toHaveValue("Compras");
  expectSavedAsOpened();
});

it("criterion 21: a condition the person didn't touch, refused, shows its message, takes focus and keeps the text it opened with", async () => {
  api.rule.save.mockRejectedValue(new ApiError("VALIDATION", "x", { memo: "errors.field.unknown", "conditions.0.text": "errors.field.unknown" }));
  const d = await renameWhileItChanges();
  const text = condition(d, 1).getByLabelText("Descripción");
  await waitFor(() => expect(text).toHaveFocus());
  expect(text).toBeInvalid();
  expect(text).toHaveValue("SUPERMERCADOS");
  expect(d.getByLabelText("Nombre")).toHaveValue("Compras");
  expectSavedAsOpened();
});

it("criterion 22: a refused condition the form isn't showing is said by the general message and focus stays", async () => {
  // Rust judges the rule as it is now, which has a second condition.
  api.rule.save.mockRejectedValue(new ApiError("VALIDATION", "x", { "conditions.1.text": "errors.field.unknown" }));
  const d = await renameWhileItChanges();
  expect(await d.findByRole("alert")).toHaveTextContent("Revisa los datos ingresados.");
  expect(d.getByRole("button", { name: "Guardar" })).toHaveFocus();
  expect(d.getByLabelText("Nombre")).toHaveValue("Compras");
  expectSavedAsOpened();
});

it("saved again after its fields were locked and the save refused, it goes whole and with what it opened with", async () => {
  let refuse!: (error: ApiError) => void;
  api.rule.save.mockReturnValueOnce(new Promise((_, reject) => (refuse = reject)));
  const d = await renameWhileItChanges();
  expect(d.getByLabelText("Nombre")).toHaveAttribute("readonly");
  expectSavedAsOpened();
  await act(async () => refuse(new ApiError("INTERNAL", "x")));
  await waitFor(() => expect(d.getByLabelText("Nombre")).not.toHaveAttribute("readonly"));
  api.rule.save.mockRejectedValue(new ApiError("INTERNAL", "x"));
  save(d);
  await waitFor(() => expect(api.rule.save).toHaveBeenCalledTimes(2));
  expect(api.rule.save.mock.calls[1]).toEqual(api.rule.save.mock.calls[0]);
});
