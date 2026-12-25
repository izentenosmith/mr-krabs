// REQ-517, criteria 8–15 of `.workflow/brief.md` (U3): the rule dialog (reglas.md).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { createMemoryHistory } from "@tanstack/react-router";
import { ApiError, type RuleInput } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { renderApp, testQueryClient } from "./harness";
import { api, db, deferred, money, resetApi, rule } from "./m5-rules-fixtures";
import { choose, condition, dialogGone, names, newRule, openRules, pick, pickCategory, ruleName, save, type } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);
afterEach(async () => void (await i18n.changeLanguage("es-CL")));

const sent = () => api.rule.save.mock.lastCall![0] as RuleInput;
const invalid = (fields: Record<string, string>) => new ApiError("VALIDATION", "refused", fields);
const HINT = "Hogar: tu pareja también la usa y ve su texto.";

it("C8: Nueva regla saves one condition and a category, in the app's language, and focuses it first in the list", async () => {
  await openRules();
  const d = await newRule();
  expect(condition(d, 1).getByLabelText("Descripción")).toHaveFocus();
  expect(d.getByText("Quedará primera en la lista: se usa antes que las demás.")).toBeInTheDocument();
  type(condition(d, 1).getByLabelText("Descripción"), "FARMACIA SUR");
  await pickCategory(d, "Salud");
  save(d);
  await dialogGone();
  expect(sent()).toEqual({
    language: "es-CL",
    isEnabled: true,
    scope: "household",
    conditions: [{ type: "description", op: "contains", text: "FARMACIA SUR" }],
    actions: [{ type: "category", categoryId: "c-health" }],
  });
  await waitFor(() => expect(names()[0]).toBe("Contiene «TEXTO»"));
  await waitFor(() => expect(screen.getByRole("button", { name: "Contiene «TEXTO»" })).toHaveFocus());
  await act(() => i18n.changeLanguage("en"));
  fireEvent.click(screen.getByRole("button", { name: "New rule" }));
  const en = within(await screen.findByRole("dialog", { name: "New rule" }));
  type(en.getByLabelText("Note"), "x");
  fireEvent.click(en.getByRole("button", { name: "Save" }));
  await waitFor(() => expect(sent().language).toBe("en"));
});

it("C9: every field and operator builds its condition, and note and status their results", async () => {
  await openRules();
  const d = await newRule();
  type(d.getByLabelText("Nombre"), "Mi regla");
  const c = (n: number) => condition(d, n);
  const add = () => fireEvent.click(d.getByRole("button", { name: "Agregar condición" }));
  const field = (n: number, f: string) => pick(c(n).getByLabelText("Campo"), f);
  const op = (n: number, o: string) => pick(c(n).getByLabelText("Operador"), o);

  op(1, "coincide con (expresión regular)");
  type(c(1).getByLabelText("Descripción"), "^PAGO");
  add();
  await waitFor(() => expect(c(2).getByLabelText("Campo")).toHaveFocus());
  op(2, "es una de");
  for (const text of ["LUZ", "GAS", "AGUA"]) {
    type(c(2).getByLabelText("Descripción"), text);
    fireEvent.keyDown(c(2).getByLabelText("Descripción"), { key: "Enter" });
  }
  expect(api.rule.save).not.toHaveBeenCalled();
  fireEvent.click(c(2).getByRole("button", { name: "Quitar GAS" }));
  add();
  field(3, "Monto");
  op(3, "entre");
  type(c(3).getByLabelText("Desde"), "5.000");
  type(c(3).getByLabelText("Hasta"), "20.000");
  expect(c(3).getByLabelText("Moneda del monto")).toHaveValue("CLP");
  add();
  field(4, "Monto");
  op(4, "es");
  type(c(4).getByLabelText("Monto"), "9,99");
  type(c(4).getByLabelText("Moneda del monto"), "USD");
  add();
  field(5, "Cuenta");
  expect(within(c(5).getByLabelText("Cuenta")).queryByRole("option", { name: "Por cobrar" })).toBeNull();
  expect(within(c(5).getByLabelText("Cuenta")).queryByRole("option", { name: "Cuenta antigua" })).toBeNull();
  pick(c(5).getByLabelText("Cuenta"), "Visa Hogar");
  add();
  field(6, "Cuenta");
  op(6, "es una de");
  pick(c(6).getByLabelText("Cuenta"), "Visa Hogar");
  pick(c(6).getByLabelText("Cuenta"), "Dólares");
  add();
  field(7, "Fecha");
  op(7, "es");
  type(c(7).getByLabelText("Fecha"), "2026-11-05");
  add();
  field(8, "Fecha");
  op(8, "entre");
  type(c(8).getByLabelText("Desde"), "2026-11-01");
  type(c(8).getByLabelText("Hasta"), "2026-11-30");
  type(d.getByLabelText("Nota"), "Revisar");
  pick(d.getByLabelText("Estado"), "Pendiente");
  save(d);
  await dialogGone();
  const clp = (amount: string) => ({ amount, currency: "CLP" });
  expect(sent()).toMatchObject({
    name: "Mi regla",
    conditions: [
      { type: "description", op: "matches", text: "^PAGO" },
      { type: "description_one_of", texts: ["LUZ", "AGUA"] },
      { type: "amount", from: clp("5.000"), to: clp("20.000") },
      { type: "amount", from: { amount: "9,99", currency: "USD" }, to: { amount: "9,99", currency: "USD" } },
      { type: "account", accountId: "a-home" },
      { type: "account_one_of", accountIds: ["a-home", "a-usd"] },
      { type: "date", from: "2026-11-05", to: "2026-11-05" },
      { type: "date", from: "2026-11-01", to: "2026-11-30" },
    ],
    actions: [
      { type: "memo", text: "Revisar" },
      { type: "status", status: "pending" },
    ],
  });
});

it("C9: an amount starts in the currency of the rule's account, and removing a condition moves focus on", async () => {
  await openRules();
  const d = await newRule();
  pick(condition(d, 1).getByLabelText("Campo"), "Cuenta");
  pick(condition(d, 1).getByLabelText("Cuenta"), "Dólares");
  for (let i = 0; i < 2; i++) fireEvent.click(d.getByRole("button", { name: "Agregar condición" }));
  pick(condition(d, 2).getByLabelText("Campo"), "Monto");
  expect(condition(d, 2).getByLabelText("Moneda del monto")).toHaveValue("USD");
  fireEvent.click(d.getByRole("button", { name: "Quitar condición 2" }));
  await waitFor(() => expect(condition(d, 2).getByLabelText("Campo")).toHaveFocus());
  fireEvent.click(d.getByRole("button", { name: "Quitar condición 2" }));
  await waitFor(() => expect(condition(d, 1).getByLabelText("Campo")).toHaveFocus());
  fireEvent.click(d.getByRole("button", { name: "Quitar condición 1" }));
  await waitFor(() => expect(d.getByRole("button", { name: "Agregar condición" })).toHaveFocus());
});

it("C10: Editar opens with the rule's values, keeps its place and says from when it is used", async () => {
  db.rules[1] = rule("r-2", "Arriendo", {
    scope: "device",
    isEnabled: false,
    conditions: [
      { type: "description_one_of", texts: ["ARRIENDO"] },
      { type: "amount", from: money("$400.000"), to: money("$600.000") },
    ],
    actions: [{ type: "category", categoryId: "c-food" }, { type: "memo", text: "Depto" }, { type: "status", status: "cleared" }],
  });
  await openRules();
  await choose("Arriendo", "Editar…");
  const d = within(await screen.findByRole("dialog", { name: "Editar regla" }));
  expect(d.queryByText(/Quedará primera/)).not.toBeInTheDocument();
  expect(condition(d, 2).getByLabelText("Desde")).toHaveValue("$400.000");
  expect(d.getByRole("combobox", { name: "Categoría" })).toHaveTextContent("Supermercado");
  expect(d.getByLabelText("Nota")).toHaveValue("Depto");
  expect(d.getByRole("radio", { name: "Solo en este Mac" })).toBeChecked();
  await pickCategory(d, "No cambiar");
  save(d);
  await dialogGone();
  expect(sent()).toEqual({
    id: "r-2",
    name: "Arriendo",
    language: "es-CL",
    isEnabled: false,
    scope: "device",
    conditions: [
      { type: "description_one_of", texts: ["ARRIENDO"] },
      { type: "amount", from: { amount: "$400.000", currency: "CLP" }, to: { amount: "$600.000", currency: "CLP" } },
    ],
    actions: [{ type: "memo", text: "Depto" }, { type: "status", status: "cleared" }],
  });
  expect(await screen.findByText("Regla guardada. Se usa desde la próxima importación.")).toBeInTheDocument();
  expect(names()).toEqual(["Supermercados", "Arriendo", "Farmacia"]);
  await waitFor(() => expect(screen.getByRole("button", { name: "Arriendo" })).toHaveFocus());
});

it("C11: the scope preset follows the accounts named until the user chooses", async () => {
  await openRules();
  const d = await newRule();
  const home = () => d.getByRole("radio", { name: "Hogar" });
  const mac = () => d.getByRole("radio", { name: "Solo en este Mac" });
  expect(home()).toBeChecked();
  pick(condition(d, 1).getByLabelText("Campo"), "Cuenta");
  const account = () => condition(d, 1).getByLabelText("Cuenta");
  pick(account(), "Cuenta propia");
  expect(mac()).toBeChecked();
  pick(account(), "Visa Hogar");
  expect(home()).toBeChecked();
  pick(condition(d, 1).getByLabelText("Operador"), "es una de");
  pick(account(), "Cuenta reservada");
  expect(mac()).toBeChecked();
  fireEvent.click(home());
  pick(account(), "Cuenta propia");
  expect(home()).toBeChecked();
});

it("C12: Hogar with private accounts warns, names them all and doesn't block", async () => {
  await openRules();
  const d = await newRule();
  expect(d.getByText(HINT)).toBeInTheDocument();
  pick(condition(d, 1).getByLabelText("Campo"), "Cuenta");
  pick(condition(d, 1).getByLabelText("Operador"), "es una de");
  const account = condition(d, 1).getByLabelText("Cuenta");
  for (const a of ["Cuenta reservada", "Cuenta propia", "Caja reservada"]) pick(account, a);
  expect(d.queryByText(/nombra una cuenta privada/)).not.toBeInTheDocument();
  fireEvent.click(d.getByRole("radio", { name: "Hogar" }));
  const warning = d.getByText(/Esta regla nombra una cuenta privada \(Cuenta reservada, Caja reservada\)\. Con «Hogar», tu pareja podrá ver esta regla y el nombre de la cuenta\.$/);
  expect(warning.closest('[role="status"]')).not.toBeNull();
  expect(d.queryByText(HINT)).not.toBeInTheDocument();
  type(d.getByLabelText("Nota"), "x");
  save(d);
  await dialogGone();
  expect(sent().scope).toBe("household");
});

describe("C13: what Rust refuses shows under its own field, which takes focus", () => {
  const text = (c: ReturnType<typeof within>) => c.getByLabelText("Descripción");
  it.each([
    ["conditions.0.text", "errors.field.required", "Escribe un texto.", undefined, text],
    ["conditions.0.text", "errors.field.invalid", "La expresión no es válida.", "coincide con (expresión regular)", text],
    ["conditions.0.texts", "errors.field.required", "Escribe un texto.", "es una de", text],
    ["conditions.0.texts", "errors.field.tooMany", "Se admiten hasta 50 valores.", "es una de", text],
    ["conditions.0.texts", "errors.field.tooLong", "Es demasiado largo", "es una de", text],
  ] as const)("%s %s", async (path, reason, message, operator, control) => {
    api.rule.save.mockRejectedValueOnce(invalid({ [path]: reason }));
    await openRules();
    const d = await newRule();
    if (operator) pick(condition(d, 1).getByLabelText("Operador"), operator);
    save(d);
    expect(await condition(d, 1).findByText(message)).toBeInTheDocument();
    const el = control(condition(d, 1));
    await waitFor(() => expect(el).toHaveFocus());
    expect(el).toHaveAccessibleDescription(message);
    expect(el).toBeInvalid();
  });

  it("too many conditions", async () => {
    api.rule.save.mockRejectedValueOnce(invalid({ conditions: "errors.field.tooMany" }));
    await openRules();
    const d = await newRule();
    save(d);
    expect(await d.findByText("Una regla admite hasta 20 condiciones.")).toBeInTheDocument();
    await waitFor(() => expect(d.getByRole("button", { name: "Agregar condición" })).toHaveFocus());
  });

  it("ranges, archived values, no condition and no result", async () => {
    db.rules[0] = rule("r-1", "Supermercados", {
      isSuspended: true,
      conditions: [
        { type: "amount", from: money("$9"), to: money("$5") },
        { type: "date", from: "2026-11-30", to: "2026-11-01" },
        { type: "account", accountId: "a-old" },
      ],
      actions: [{ type: "memo", text: "N" }, { type: "category", categoryId: "c-old" }],
    });
    api.rule.save.mockRejectedValueOnce(
      invalid({
        "actions.0.categoryId": "errors.field.archived",
        "conditions.2.accountId": "errors.field.archived",
        "conditions.1.from": "errors.field.invalidRange",
        "conditions.0.from": "errors.field.rangeOrder",
      }),
    );
    await openRules();
    fireEvent.click(await ruleName("Supermercados"));
    const d = within(await screen.findByRole("dialog", { name: "Editar regla" }));
    expect(condition(d, 3).getByLabelText("Cuenta")).toHaveDisplayValue(/Cuenta antigua.*Archivada/);
    expect(d.getByRole("combobox", { name: "Categoría" })).toHaveTextContent(/Mascotas.*Archivada/);
    save(d);
    expect(await condition(d, 1).findByText("El primer monto debe ser menor.")).toBeInTheDocument();
    expect(condition(d, 2).getByText("La primera fecha debe ser anterior.")).toBeInTheDocument();
    expect(condition(d, 3).getByText("Está archivada; elige otra opción")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Categoría" })).toHaveAccessibleDescription("Está archivada; elige otra opción");
    await waitFor(() => expect(condition(d, 1).getByLabelText("Desde")).toHaveFocus());

    api.rule.save.mockRejectedValueOnce(invalid({ conditions: "errors.field.required", actions: "errors.field.required" }));
    save(d);
    expect(await d.findByText("Agrega al menos una condición.")).toBeInTheDocument();
    expect(d.getByText("Elige al menos una cosa que cambiar.")).toBeInTheDocument();
    await waitFor(() => expect(d.getByRole("button", { name: "Agregar condición" })).toHaveFocus());
  });
});

it("C14: while saving it is locked; a rule deleted meanwhile says so and keeps the fields", async () => {
  const late = deferred<never>();
  api.rule.save.mockReturnValueOnce(late.promise);
  await openRules();
  fireEvent.click(await ruleName("Arriendo"));
  const d = within(await screen.findByRole("dialog", { name: "Editar regla" }));
  type(d.getByLabelText("Nota"), "Depto");
  save(d);
  await waitFor(() => expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-busy", "true"));
  save(d);
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
  expect(screen.getByRole("dialog")).toBeInTheDocument();
  expect(api.rule.save).toHaveBeenCalledTimes(1);
  await act(async () => late.reject(new ApiError("NOT_FOUND", "gone")));
  expect(await d.findByRole("alert")).toHaveTextContent("Esa regla ya no existe.");
  expect(d.getByLabelText("Nota")).toHaveValue("Depto");
});

describe("C15: /rules?rule=", () => {
  it("opens that rule; closing it removes the parameter and focuses its name", async () => {
    const history = createMemoryHistory({ initialEntries: ["/rules?rule=r-2"] });
    renderApp("/rules", testQueryClient(), history);
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    await waitFor(() => expect(within(dialog).getByRole("heading", { name: "Editar regla" })).toHaveFocus());
    expect(within(dialog).getByLabelText("Nombre")).toHaveValue("Arriendo");
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Arriendo" })).toHaveFocus());
    expect(history.location.href).not.toContain("rule=");
    expect(history.length).toBe(1);
  });

  it("an unknown rule shows the page and says it no longer exists", async () => {
    const history = createMemoryHistory({ initialEntries: ["/rules?rule=r-nope"] });
    renderApp("/rules", testQueryClient(), history);
    expect(await screen.findByText("Esa regla ya no existe.")).toBeInTheDocument();
    expect(await ruleName("Arriendo")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await waitFor(() => expect(history.location.href).not.toContain("rule="));
  });
});
