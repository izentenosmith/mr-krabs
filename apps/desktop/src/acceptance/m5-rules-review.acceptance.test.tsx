// REQ-517: what the adversarial review found (`.workflow/ledger.md`, iteration 1), one test each.
import { createMemoryHistory } from "@tanstack/react-router";
import { QueryClientProvider } from "@tanstack/react-query";
import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { StrictMode } from "react";
import { ApiError, type RuleInput } from "@mr-krabs/api-client";

import App from "@/App";
import { rulesQuery } from "@/features/rules/queries";
import i18n from "@/i18n";

import { afterTurns, renderApp, testQueryClient } from "./harness";
import { api, applyRow, db, deferred, mapping, money, preview, resetApi, rule, stored, txDetail } from "./m5-rules-fixtures";
import { choose, condition, dialogGone, menuItem, names, newRule, openRules, pick, pickCategory, rowOf, ruleName, save, type } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);

const settle = () => act(() => new Promise((r) => setTimeout(r, 50)));
const editing = async () => within(await screen.findByRole("dialog", { name: "Editar regla" }));
const sent = () => api.rule.save.mock.lastCall![0] as RuleInput;
const invalid = (fields: Record<string, string>) => new ApiError("VALIDATION", "x", fields);

function at(...entries: string[]) {
  const history = createMemoryHistory({ initialEntries: entries });
  renderApp("/", testQueryClient(), history);
  return history;
}
const back = (history: ReturnType<typeof at>) => act(async () => history.back());

describe("links and Back", () => {
  it("F1: a second link opens its own rule, never the first one's values", async () => {
    const history = at("/rules?rule=r-1");
    expect((await editing()).getByLabelText("Nombre")).toHaveValue("Supermercados");
    await act(async () => history.push("/rules?rule=r-2"));
    await waitFor(async () => expect((await editing()).getByLabelText("Nombre")).toHaveValue("Arriendo"));
    save(await editing());
    await dialogGone();
    expect(sent()).toMatchObject({ id: "r-2", name: "Arriendo", scope: "device" });
  });

  it("F2: a save that answers after Back changes nothing but the list", async () => {
    const history = at("/categories", "/rules?rule=r-2");
    const late = deferred<unknown>();
    api.rule.save.mockReturnValueOnce(late.promise);
    save(await editing());
    await waitFor(() => expect(api.rule.save).toHaveBeenCalled());
    await back(history);
    await screen.findByRole("heading", { level: 1, name: "Categorías" });
    await act(async () => late.resolve({ rule: db.rules[1], reviewRowsChanged: null }));
    await settle();
    expect(history.location.pathname).toBe("/categories");
  });

  it("F4: a late answer leaves the dialog open now alone, and a late refusal is a toast", async () => {
    const history = at("/rules", "/rules?rule=r-2");
    const late = deferred<unknown>();
    api.rule.save.mockReturnValueOnce(late.promise);
    save(await editing());
    await waitFor(() => expect(api.rule.save).toHaveBeenCalled());
    await back(history);
    await dialogGone();
    const d = await newRule();
    type(d.getByLabelText("Nombre"), "Mía");
    await act(async () => late.reject(invalid({ name: "errors.field.tooLong" })));
    expect(await screen.findByText(/demasiado largo/i)).toBeInTheDocument();
    expect(d.getByLabelText("Nombre")).toHaveValue("Mía");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();

    const saved = deferred<unknown>();
    api.rule.save.mockReturnValueOnce(saved.promise);
    await act(async () => history.push("/rules?rule=r-2"));
    save(await editing());
    await waitFor(() => expect(api.rule.save).toHaveBeenCalledTimes(2));
    await back(history);
    await dialogGone();
    type((await newRule()).getByLabelText("Nombre"), "Otra");
    await act(async () => saved.resolve({ rule: db.rules[1], reviewRowsChanged: null }));
    await settle();
    expect(within(screen.getByRole("dialog", { name: "Nueva regla" })).getByLabelText("Nombre")).toHaveValue("Otra");
  });

  it.each([
    [{ conditions: "errors.field.required" }, "Agrega al menos una condición."],
    [{ actions: "errors.field.required" }, "Elige al menos una cosa que cambiar."],
    [{ conditions: "errors.field.tooMany" }, "Una regla admite hasta 20 condiciones."],
    [{ "conditions.0.text": "errors.field.invalid" }, "La expresión no es válida."],
  ])("F29: a late refusal of %o reads as in the dialog", async (fields, message) => {
    const history = at("/categories", "/rules");
    const late = deferred<never>();
    api.rule.save.mockReturnValueOnce(late.promise);
    save(await newRule());
    await waitFor(() => expect(api.rule.save).toHaveBeenCalled());
    await back(history);
    await act(async () => late.reject(invalid(fields)));
    expect(await screen.findByText(message)).toBeInTheDocument();
  });

  it("F25: an apply refused as gone after leaving says so once", async () => {
    const history = at("/categories", "/rules");
    await choose("Supermercados", "Aplicar a movimientos…");
    const late = deferred<never>();
    api.rule.apply.mockReturnValueOnce(late.promise);
    fireEvent.click(await screen.findByRole("button", { name: /^Aplicar a 2/ }));
    await waitFor(() => expect(api.rule.apply).toHaveBeenCalled());
    await back(history);
    await act(async () => late.reject(new ApiError("NOT_FOUND", "gone")));
    expect(await screen.findByText("Esa regla ya no existe.")).toBeInTheDocument();
    await settle();
    expect(screen.queryByText(/No encontramos lo que buscabas/)).not.toBeInTheDocument();
  });

  it("F7: a link still opens its rule when only the refetch fails", async () => {
    const history = at("/rules");
    await ruleName("Arriendo");
    await act(async () => history.push("/categories"));
    await screen.findByRole("heading", { level: 1, name: "Categorías" });
    api.rule.list.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    await act(async () => history.push("/rules?rule=r-2"));
    expect((await editing()).getByLabelText("Nombre")).toHaveValue("Arriendo");
  });

  it("F2: under StrictMode, saving from a link over a cached list closes the dialog", async () => {
    const qc = testQueryClient();
    qc.setQueryDefaults(["rule"], { staleTime: Infinity });
    qc.setQueryData(rulesQuery.queryKey, db.rules);
    const history = createMemoryHistory({ initialEntries: ["/rules?rule=r-2"] });
    render(
      <StrictMode>
        <QueryClientProvider client={qc}>
          <App history={history} />
        </QueryClientProvider>
      </StrictMode>,
    );
    save(await editing());
    await dialogGone();
    expect(history.location.href).not.toContain("rule=");
  });

  it("F13: closing a link that also names a section stays on the rules, on that rule", async () => {
    at("/rules?section=mappings&rule=r-2");
    fireEvent.click((await editing()).getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.getByRole("button", { name: "Arriendo" })).toHaveFocus());
    expect(screen.getByRole("radio", { name: "Reglas" })).toBeChecked();
  });

  it("F14: a dialog goes with its section on Back", async () => {
    const history = at("/rules?section=mappings", "/rules");
    await newRule();
    await back(history);
    await dialogGone();
    expect(screen.getByRole("radio", { name: "Categorías recordadas" })).toBeChecked();
    expect(document.body).not.toHaveFocus();
  });

  it("F4: a remembered name refused after its section is gone says so", async () => {
    db.mappings = [mapping("m-3", "Tiendas")];
    const late = deferred<never>();
    api.importMapping.update.mockReturnValueOnce(late.promise);
    const history = at("/rules", "/rules?section=mappings");
    fireEvent.click(await screen.findByRole("button", { name: "Cambiar la categoría de Tiendas" }));
    const d = within(await screen.findByRole("dialog"));
    await pickCategory(d, "Salud"); // unchanged, it would send nothing
    save(d);
    await back(history);
    await dialogGone();
    await act(async () => late.reject(invalid({ "target.categoryId": "errors.field.archived" })));
    expect(await screen.findByText("Está archivada; elige otra opción")).toBeInTheDocument();
  });
});

describe("F3: a rule is sent whole, so nothing goes back to an older one", () => {
  it("an edit keeps what a pending Desactivar set", async () => {
    await openRules();
    const late = deferred<void>();
    api.rule.save.mockImplementationOnce(async (input: RuleInput) => {
      await late.promise;
      db.rules = db.rules.map((r) => (r.id === input.id ? stored(input, r.id, r) : r));
      return { rule: db.rules[0], reviewRowsChanged: null };
    });
    await choose("Supermercados", "Desactivar");
    await waitFor(() => expect(api.rule.save).toHaveBeenCalledTimes(1));
    fireEvent.click(await ruleName("Supermercados"));
    const d = await editing();
    type(d.getByLabelText("Nota"), "x");
    save(d);
    await settle();
    expect(api.rule.save).toHaveBeenCalledTimes(1);
    await act(async () => late.resolve());
    await dialogGone();
    expect(sent()).toMatchObject({ id: "r-1", isEnabled: false });
  });

  it("Desactivar keeps an edit this list hasn't seen, and one press is one write", async () => {
    await openRules();
    await ruleName("Supermercados");
    db.rules = [rule("r-1", "Editada en otra ventana"), ...db.rules.slice(1)];
    const read = deferred<unknown>();
    api.rule.list.mockReturnValueOnce(read.promise);
    await choose("Supermercados", "Desactivar");
    await choose("Supermercados", "Desactivar");
    await act(async () => read.resolve([...db.rules]));
    expect(await rowOf("Editada en otra ventana")).toHaveTextContent("Desactivada");
    await settle();
    expect(api.rule.save).toHaveBeenCalledTimes(1);
    expect(sent()).toMatchObject({ name: "Editada en otra ventana", isEnabled: false });
  });
});

describe("F5, F18: the focused row over 50 rules", () => {
  it("F5: a moved rule is brought into view", async () => {
    const into = vi.spyOn(Element.prototype, "scrollIntoView");
    await openRules();
    const farmacia = await ruleName("Farmacia");
    act(() => farmacia.focus());
    fireEvent.keyDown(farmacia, { key: "ArrowUp", altKey: true });
    await waitFor(() => expect(names()).toEqual(["Supermercados", "Farmacia", "Arriendo"]));
    expect(into.mock.contexts.at(-1)).toBe(await rowOf("Farmacia"));
    expect(into).toHaveBeenLastCalledWith({ block: "nearest" });
    into.mockRestore();
  });

  it("F18: the list growing past 50 keeps focus on its row", async () => {
    db.rules = Array.from({ length: 50 }, (_, i) => rule(`r-${i}`, `Regla ${i + 1}`));
    const qc = testQueryClient();
    renderApp("/rules", qc);
    const third = await ruleName("Regla 3");
    act(() => third.focus());
    db.rules = [...db.rules, rule("r-50", "Regla 51")];
    await act(() => qc.invalidateQueries({ queryKey: ["rule"] }));
    await settle();
    expect(screen.getByRole("button", { name: "Regla 3" })).toHaveFocus();
  });
});

describe("the offer in Transacciones", () => {
  // sonner keeps a dismissed toast 200 ms, and a stalled worker loses the 1 s of `waitFor` with the
  // app right (X-577). A turn takes 1 ms or more, so these are enough for any timer of the app.
  const inTurns = <T,>(query: () => T) => afterTurns(query, 300);
  const closed = () => inTurns(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  const change = async (categoryId: string) => {
    fireEvent.click(await inTurns(() => screen.getByRole("row", { name: /COMPRA 1234 LIDER/ })));
    const d = within(await inTurns(() => screen.getByRole("dialog")));
    type(d.getByLabelText("Categoría"), categoryId);
    save(d);
  };
  const offer = () => screen.queryByRole("button", { name: "Crear regla" });
  beforeEach(() => {
    api.tx.get.mockResolvedValue(txDetail);
    api.tx.update.mockImplementation((_id: string, input: { categoryId: string }) => Promise.resolve({ ...txDetail, categoryId: input.categoryId }));
  });

  it("F9: a save or an answer that comes after leaving offers nothing", async () => {
    const history = at("/categories", "/transactions");
    const update = deferred<unknown>();
    api.tx.update.mockReturnValueOnce(update.promise);
    await change("c-food");
    await waitFor(() => expect(api.tx.update).toHaveBeenCalled());
    await back(history);
    await screen.findByRole("heading", { level: 1, name: "Categorías" });
    await act(async () => update.resolve({ ...txDetail, categoryId: "c-food" }));
    await settle();
    expect(offer()).not.toBeInTheDocument();

    await act(async () => history.push("/transactions"));
    const proposal = deferred<unknown>();
    api.rule.propose.mockReturnValueOnce(proposal.promise);
    await change("c-food");
    await waitFor(() => expect(api.rule.propose).toHaveBeenCalled());
    await back(history);
    await screen.findByRole("heading", { level: 1, name: "Categorías" });
    await act(async () => proposal.resolve({ texts: ["LIDER"], categoryId: "c-food", scope: "household", isCovered: false }));
    await settle();
    expect(offer()).not.toBeInTheDocument();
  });

  it("F10: the next change takes the earlier offer away", async () => {
    renderApp("/transactions");
    await change("c-food");
    await inTurns(() => screen.getByRole("button", { name: "Crear regla" }));
    await closed();
    api.rule.propose.mockResolvedValueOnce({ texts: ["LIDER"], categoryId: "c-pharma", scope: "household", isCovered: true });
    await change("c-pharma");
    await inTurns(() => expect(offer()).not.toBeInTheDocument());
  });

  // sonner drops a dismissed toast some frames later, and with it one shown meanwhile under its id.
  it.each([25, 60, 150])("F24: a second change gets its own offer, answered %i ms after the first is taken away", async (ms) => {
    renderApp("/transactions");
    await change("c-food");
    await screen.findByText("Categoría cambiada a Supermercado");
    await dialogGone();
    api.tx.update.mockResolvedValueOnce({ ...txDetail, categoryId: "c-pharma" });
    api.rule.propose.mockImplementationOnce(async () => {
      await new Promise((r) => setTimeout(r, ms));
      return { texts: ["LIDER"], categoryId: "c-pharma", scope: "household", isCovered: false };
    });
    await change("c-pharma");
    await new Promise((r) => setTimeout(r, ms + 500));
    expect(screen.getByText("Categoría cambiada a Farmacia")).toBeInTheDocument();
    expect(offer()).toBeInTheDocument();
    expect(screen.queryByText("Categoría cambiada a Supermercado")).not.toBeInTheDocument();
  });

  it.each(["Guardar", "Eliminar"])("F10: %s without another category takes it away too", async (button) => {
    api.tx.delete.mockResolvedValue(null);
    renderApp("/transactions");
    await change("c-food");
    await inTurns(() => screen.getByRole("button", { name: "Crear regla" }));
    await closed();
    api.tx.get.mockResolvedValue({ ...txDetail, categoryId: "c-food" });
    fireEvent.click(await inTurns(() => screen.getByRole("row", { name: /COMPRA 1234 LIDER/ })));
    fireEvent.click(within(await inTurns(() => screen.getByRole("dialog"))).getByRole("button", { name: button }));
    await inTurns(() => expect(offer()).not.toBeInTheDocument());
    expect(api.rule.propose).toHaveBeenCalledTimes(1);
  });

  it("F16: opening something else drops a rule dialog still loading", async () => {
    const accounts = deferred<unknown>();
    renderApp("/transactions");
    await change("c-food");
    const create = await screen.findByRole("button", { name: "Crear regla" });
    await dialogGone();
    const usual = api.account.list.getMockImplementation()!;
    api.account.list.mockImplementation((q: { includeArchived?: boolean }) => (q.includeArchived ? accounts.promise : usual(q)));
    fireEvent.click(create);
    fireEvent.click(screen.getByRole("button", { name: "Nuevo" }));
    await screen.findByRole("dialog");
    await act(async () => accounts.resolve(await usual({ includeArchived: true })));
    await settle();
    expect(screen.queryByRole("dialog", { name: "Nueva regla" })).not.toBeInTheDocument();
  });

  it("C17: closing the rule dialog returns focus to the control that had it", async () => {
    renderApp("/transactions");
    await change("c-food");
    const create = await screen.findByRole("button", { name: "Crear regla" });
    await dialogGone();
    const filter = document.getElementById("tx-filter")!;
    act(() => filter.focus());
    act(() => create.focus());
    fireEvent.click(create);
    const d = within(await screen.findByRole("dialog", { name: "Nueva regla" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(filter).toHaveFocus());
  });
});

describe("F12: what was deleted elsewhere leaves the list", () => {
  it("a suggestion already restored counts as done", async () => {
    db.ignored = [{ id: "s-1", text: "KIOSKO", categoryId: "c-food" }];
    api.suggestion.restore.mockImplementationOnce(() => {
      db.ignored = [];
      return Promise.reject(new ApiError("NOT_FOUND", "gone"));
    });
    await openRules("/rules?section=ignored");
    fireEvent.click(await screen.findByRole("button", { name: "Volver a permitir Supermercado para KIOSKO" }));
    expect(await screen.findByText("No has ignorado ninguna sugerencia.")).toBeInTheDocument();
  });

  it("a rule or a name refused as gone, or a place that isn't there, refetches", async () => {
    await openRules();
    fireEvent.click(await ruleName("Arriendo"));
    const d = await editing();
    db.rules = db.rules.filter((r) => r.id !== "r-2");
    save(d);
    expect(await d.findByRole("alert")).toHaveTextContent("Esa regla ya no existe.");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await waitFor(() => expect(names()).toEqual(["Supermercados", "Farmacia"]));

    api.rule.move.mockRejectedValueOnce(invalid({ index: "errors.field.outOfRange" }));
    db.rules = db.rules.slice(0, 1);
    await choose("Supermercados", "Bajar");
    await waitFor(() => expect(names()).toEqual(["Supermercados"]));
  });

  it("a remembered name", async () => {
    db.mappings = [mapping("m-3", "Tiendas")];
    api.importMapping.update.mockImplementationOnce(() => {
      db.mappings = [];
      return Promise.reject(new ApiError("NOT_FOUND", "gone"));
    });
    await openRules("/rules?section=mappings");
    fireEvent.click(await screen.findByRole("button", { name: "Cambiar la categoría de Tiendas" }));
    const d = within(await screen.findByRole("dialog"));
    await pickCategory(d, "Salud"); // unchanged, it would send nothing
    save(d);
    expect(await screen.findByText("Aquí quedan las categorías que asocies al importar.")).toBeInTheDocument();
  });

  it("C7: a rule already deleted counts as deleted; a failure stays in the dialog", async () => {
    await openRules();
    await choose("Arriendo", "Eliminar…");
    const ask = within(await screen.findByRole("dialog"));
    api.rule.delete.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    fireEvent.click(ask.getByRole("button", { name: "Eliminar" }));
    expect(await ask.findByRole("alert")).toBeInTheDocument();
    api.rule.delete.mockImplementationOnce(() => {
      db.rules = db.rules.filter((r) => r.id !== "r-2");
      return Promise.reject(new ApiError("NOT_FOUND", "gone"));
    });
    fireEvent.click(ask.getByRole("button", { name: "Eliminar" }));
    await dialogGone();
    await waitFor(() => expect(names()).toEqual(["Supermercados", "Farmacia"]));
  });
});

describe("the rule dialog", () => {
  it("F11: a new rule refused as gone isn't told the rule is", async () => {
    await openRules();
    const d = await newRule();
    api.rule.save.mockRejectedValueOnce(new ApiError("NOT_FOUND", "no open review"));
    save(d);
    expect(await d.findByRole("alert")).not.toHaveTextContent("Esa regla ya no existe.");
  });

  it("F15: a value typed but not added is sent, once", async () => {
    await openRules();
    const d = await newRule();
    pick(condition(d, 1).getByLabelText("Operador"), "es una de");
    const value = condition(d, 1).getByLabelText("Descripción");
    for (const text of ["LIDER", "JUMBO"]) {
      type(value, text);
      fireEvent.keyDown(value, { key: "Enter" });
    }
    type(value, "LIDER");
    type(d.getByLabelText("Nota"), "x");
    api.rule.save.mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    save(d);
    await d.findByRole("alert");
    expect(sent().conditions).toEqual([{ type: "description_one_of", texts: ["LIDER", "JUMBO"] }]);
    type(value, "TOTTUS");
    save(d);
    await dialogGone();
    expect(sent().conditions).toEqual([{ type: "description_one_of", texts: ["LIDER", "JUMBO", "TOTTUS"] }]);
    expect(await screen.findByText("Regla creada.")).toBeInTheDocument();
  });

  it("F17: the warning is said by a region already there", async () => {
    await openRules();
    const d = await newRule();
    const region = d.getByText("Hogar: tu pareja también la usa y ve su texto.").closest('[role="status"]');
    expect(region).not.toBeNull();
    pick(condition(d, 1).getByLabelText("Campo"), "Cuenta");
    pick(condition(d, 1).getByLabelText("Cuenta"), "Cuenta reservada");
    fireEvent.click(d.getByRole("radio", { name: "Hogar" }));
    expect(region).toHaveTextContent(/nombra una cuenta privada/);
  });

  it("C13: nothing to set alone sends focus to Categoría, described", async () => {
    api.rule.save.mockRejectedValueOnce(invalid({ actions: "errors.field.required" }));
    await openRules();
    const d = await newRule();
    save(d);
    await d.findByText("Elige al menos una cosa que cambiar.");
    const category = d.getByRole("combobox", { name: "Categoría" });
    await waitFor(() => expect(category).toHaveFocus());
    expect(category).toHaveAccessibleDescription("Elige al menos una cosa que cambiar.");
  });

  it("C14: while it saves, nothing in the form changes", async () => {
    await openRules();
    const d = await newRule();
    type(d.getByLabelText("Nombre"), "Fija");
    const late = deferred<never>();
    api.rule.save.mockReturnValueOnce(late.promise);
    save(d);
    await waitFor(() => expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-busy", "true"));
    type(d.getByLabelText("Nombre"), "Otra");
    type(condition(d, 1).getByLabelText("Descripción"), "NO");
    pick(d.getByLabelText("Estado"), "Pendiente");
    fireEvent.click(d.getByRole("button", { name: "Agregar condición" }));
    fireEvent.click(d.getByRole("button", { name: "Quitar condición 1" }));
    expect(d.getByLabelText("Nombre")).toHaveValue("Fija");
    expect(condition(d, 1).getByLabelText("Descripción")).toHaveValue("");
    expect(d.getByLabelText("Estado")).toHaveValue("");
    expect(d.queryByRole("group", { name: "Condición 2" })).not.toBeInTheDocument();
    await act(async () => late.reject(new ApiError("INTERNAL", "boom")));
  });

  it("C4: a suspended rule given a live category is saved", async () => {
    db.rules = [rule("r-1", "Suspendida", { isSuspended: true, payeeName: "Tienda Prueba", actions: [{ type: "category", categoryId: "c-old" }] })];
    await openRules();
    fireEvent.click(await ruleName("Suspendida"));
    const d = await editing();
    await pickCategory(d, "Salud");
    save(d);
    await dialogGone();
    expect(sent()).toMatchObject({ id: "r-1", actions: [{ type: "category", categoryId: "c-health" }] });
  });
});

it("C5: ⌥↑, Bajar, both ends, and the menu button's own arrows", async () => {
  await openRules();
  await choose("Supermercados", "Bajar");
  await waitFor(() => expect(names()).toEqual(["Arriendo", "Supermercados", "Farmacia"]));
  const menu = screen.getByRole("button", { name: "Más acciones para Supermercados" });
  act(() => menu.focus());
  fireEvent.keyDown(menu, { key: "ArrowUp", altKey: true });
  await waitFor(() => expect(names()).toEqual(["Supermercados", "Arriendo", "Farmacia"]));
  expect(api.rule.move).toHaveBeenLastCalledWith({ id: "r-1", index: 0 });
  expect(within(screen.getByRole("list", { name: "Reglas" })).getAllByRole("listitem").map((li) => li.textContent![0])).toEqual(["1", "2", "3"]);
  expect(await menuItem("Farmacia", "Bajar")).toHaveAttribute("aria-disabled", "true");
});

it("C21: after the rule changed, the title takes focus, everything is ticked again, and a deleted one closes", async () => {
  api.rule.applyPreview.mockResolvedValue(preview([applyRow("t-1", "UNO"), applyRow("t-2", "DOS")]));
  await openRules();
  await choose("Supermercados", "Aplicar a movimientos…");
  const d = within(await screen.findByRole("dialog"));
  fireEvent.click(await d.findByRole("checkbox", { name: /UNO/ }));
  for (let i = 0; i < 2; i++) {
    api.rule.apply.mockResolvedValueOnce({ type: "rule_changed" });
    const submit = await d.findByRole("button", { name: i ? /^Aplicar a 2/ : /^Aplicar a 1/ });
    const before = d.queryByRole("alert");
    act(() => submit.focus());
    fireEvent.click(submit);
    await waitFor(() => expect(d.getByRole("heading")).toHaveFocus());
    expect(await d.findByRole("alert")).not.toBe(before); // said again (F17)
    expect(await d.findByRole("checkbox", { name: /UNO/ })).toBeChecked();
  }
  api.rule.apply.mockRejectedValueOnce(new ApiError("NOT_FOUND", "gone"));
  fireEvent.click(await d.findByRole("button", { name: /^Aplicar a 2/ }));
  await dialogGone();
});

describe("F6, F20: rows of different heights over 50", () => {
  /** A row says its own height, as a browser would; a short one is as tall as the page's guess. */
  const SHORT = 53;
  const tall = (el: HTMLElement) => (el.textContent?.includes("alta") ? 200 : SHORT);
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.tagName === "LI" ? tall(this) : 0;
    });
  });
  afterEach(async () => {
    vi.restoreAllMocks();
    Object.defineProperty(window, "scrollY", { value: 0, configurable: true });
  });
  const list = () => screen.getByRole("list", { name: "Reglas" });
  /** What the list occupies: its rows, the gaps before them and the space after. */
  const length = () =>
    within(list())
      .getAllByRole("listitem")
      .reduce((sum, li) => sum + tall(li) + parseFloat(li.style.marginTop || "0"), parseFloat(list().style.paddingBottom || "0"));

  it("each takes its height, and keeps it when the one before it is deleted", async () => {
    db.rules = Array.from({ length: 80 }, (_, i) => rule(`r-${i}`, i < 3 ? `Regla alta ${i + 1}` : `Regla ${i + 1}`));
    await openRules();
    await ruleName("Regla alta 1");
    await waitFor(() => expect(length()).toBe(3 * 200 + 77 * SHORT));
    await choose("Regla alta 1", "Eliminar…");
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
    await dialogGone();
    await waitFor(() => expect(screen.queryByRole("button", { name: "Regla alta 1" })).not.toBeInTheDocument());
    // Scrolled away from them, the gap is made of the heights kept for the rows above.
    Object.defineProperty(window, "scrollY", { value: 5_000, configurable: true });
    await act(async () => window.dispatchEvent(new Event("scroll")));
    expect(screen.queryByRole("button", { name: "Regla 4" })).not.toBeInTheDocument();
    await waitFor(() => expect(length()).toBe(2 * 200 + 77 * SHORT));
  });
});

describe("F20: what the first tests let through", () => {
  it("C2: every operator, amount, date and status reads in both languages", async () => {
    const actions = [{ type: "status", status: "cleared" }] as const;
    db.rules = [
      rule("r-1", "Uno", {
        conditions: [
          { type: "description", op: "is", text: "LUZ" },
          { type: "amount", from: money("$9.990"), to: money("$9.990") },
          { type: "date", from: "2026-11-05", to: "2026-11-05" },
        ],
        actions: [...actions],
      }),
      rule("r-2", "Dos", { conditions: [{ type: "description", op: "matches", text: "^A" }] }),
      rule("r-3", "Tres", { conditions: [{ type: "description", op: "starts_with", text: "PAGO" }] }),
    ];
    await openRules();
    expect(await rowOf("Uno")).toHaveTextContent("Descripción es «LUZ», monto $9.990 y fecha 5 nov 2026 → estado Liquidado");
    expect(await rowOf("Dos")).toHaveTextContent("Descripción coincide con (expresión regular) «^A» → Supermercado");
    await act(() => i18n.changeLanguage("en"));
    try {
      expect(await rowOf("Uno")).toHaveTextContent("Description is “LUZ”, amount $9.990 and date Nov 5, 2026 → status Cleared");
      expect(await rowOf("Dos")).toHaveTextContent("Description matches (regular expression) “^A” → Supermercado");
      expect(await rowOf("Tres")).toHaveTextContent("Description starts with “PAGO” → Supermercado");
    } finally {
      await act(() => i18n.changeLanguage("es-CL"));
    }
  });

  it.each([["es", "is"], ["empieza con", "starts_with"], ["coincide con (expresión regular)", "matches"]])(
    "C9: %s is sent as %s",
    async (label, op) => {
      await openRules();
      const d = await newRule();
      pick(condition(d, 1).getByLabelText("Operador"), label);
      type(condition(d, 1).getByLabelText("Descripción"), "LUZ");
      type(d.getByLabelText("Nota"), "x");
      save(d);
      await dialogGone();
      expect(sent().conditions).toEqual([{ type: "description", op, text: "LUZ" }]);
    },
  );

  it("C2: the full sentence opens below it, so the focused name stays in sight", async () => {
    vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function (this: Element) {
      return this.hasAttribute("data-cut-lines") ? 60 : 0;
    });
    await openRules();
    const name = await ruleName("Arriendo");
    fireEvent.keyDown(document.body, { key: "Tab" });
    act(() => name.focus());
    const tip = await screen.findByRole("tooltip");
    expect(tip).toHaveTextContent("Descripción contiene «ARRIENDO» → Supermercado");
    expect(tip.closest("[data-side]")).toHaveAttribute("data-side", "bottom");
    vi.restoreAllMocks();
  });

  it("C15: saving a rule opened by a link leaves the link and focuses its name", async () => {
    const history = at("/rules?rule=r-2");
    const d = await editing();
    type(d.getByLabelText("Nombre"), "Arriendo casa");
    save(d);
    await dialogGone();
    await waitFor(() => expect(screen.getByRole("button", { name: "Arriendo casa" })).toHaveFocus());
    expect(history.location.href).not.toContain("rule=");
  });

  it("C25: a refusal focuses the picker, and only a device format offers a personal account", async () => {
    const target = { type: "account", accountId: "a-save" } as const;
    db.mappings = [mapping("m-1", "Vacaciones", { part: "savings", target })];
    api.importMapping.update.mockRejectedValueOnce(invalid({ "target.accountId": "errors.field.archived" }));
    await openRules("/rules?section=mappings");
    fireEvent.click(await screen.findByRole("button", { name: "Cambiar la categoría de Vacaciones (Ahorro)" }));
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(d.getByRole("combobox"));
    fireEvent.click(await screen.findByRole("option", { name: "Fondo casa" })); // unchanged, it would send nothing
    save(d);
    expect(await d.findByText("Está archivada; elige otra opción")).toBeInTheDocument();
    expect(d.getByRole("combobox")).toHaveFocus();
    fireEvent.click(d.getByRole("combobox"));
    expect((await screen.findAllByRole("option")).map((o) => o.textContent)).toEqual(["Ahorro casa", "Ahorro propio", "Fondo casa"]);
  });
});
