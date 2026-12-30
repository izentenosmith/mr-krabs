// REQ-517, criteria 1–7, 27 and 28 of `.workflow/brief.md` (U3): the Reglas list
// (design-system/mr-krabs/pages/reglas.md), through the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type RuleConditionDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { afterTurns, renderApp } from "./harness";
import { api, db, deferred, mapping, money, resetApi, rule } from "./m5-rules-fixtures";
import { choose, dialogGone, menuItem, names, openRules, rowOf, ruleName } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

beforeEach(resetApi);
afterEach(async () => void (await i18n.changeLanguage("es-CL")));

it("C1: /rules lists the rules in Rust's order with position, name, scope and sentence", async () => {
  await openRules();
  await ruleName("Supermercados");
  expect(names()).toEqual(["Supermercados", "Arriendo", "Farmacia"]);
  expect(screen.getByText("La primera regla que calza gana.")).toBeInTheDocument();
  const first = await rowOf("Supermercados");
  expect(within(first).getByText("1")).toBeInTheDocument();
  expect(within(first).getByText("Hogar")).toBeInTheDocument();
  expect(first).toHaveTextContent("Descripción contiene «SUPERMERCADOS» → Supermercado");
  expect(within(await rowOf("Arriendo")).getByText("Solo en este Mac")).toBeInTheDocument();
});

it("C2: the sentence covers every condition and result, in both languages", async () => {
  const conditions: RuleConditionDto[] = [
    { type: "description_one_of", texts: ["LUZ", "GAS"] },
    { type: "account", accountId: "a-home" },
    { type: "account_one_of", accountIds: ["a-home", "a-mine"] },
    { type: "date", from: "2026-11-01", to: "2026-11-30" },
    { type: "amount", from: money("$5.000"), to: money("$20.000") },
  ];
  db.rules = [
    rule("r-1", "Todo", {
      conditions,
      actions: [
        { type: "category", categoryId: "c-health" },
        { type: "memo", text: "Y" },
        { type: "status", status: "pending" },
      ],
    }),
    rule("r-2", "Exacta", {
      conditions: [
        { type: "amount", from: money("$9.990"), to: money("$9.990") },
        { type: "date", from: "2026-11-05", to: "2026-11-05" },
        { type: "description", op: "starts_with", text: "PAGO" },
      ],
    }),
  ];
  await openRules();
  expect(await rowOf("Todo")).toHaveTextContent(
    "Descripción es una de «LUZ», «GAS», cuenta Visa Hogar, cuenta es una de Visa Hogar, Cuenta propia, fecha del 1 nov 2026 al 30 nov 2026 y monto de $5.000 a $20.000 → Salud, nota «Y», estado Pendiente",
  );
  expect(await rowOf("Exacta")).toHaveTextContent("Monto $9.990, fecha 5 nov 2026 y descripción empieza con «PAGO» → Supermercado");
  await act(() => i18n.changeLanguage("en"));
  expect(await rowOf("Todo")).toHaveTextContent(
    "Description is one of “LUZ”, “GAS”, account Visa Hogar, account is one of Visa Hogar, Cuenta propia, date from Nov 1, 2026 to Nov 30, 2026 and amount from $5.000 to $20.000 → Salud, note “Y”, status Pending",
  );
});

it("C3: Categorías opens it with focus on the title, and the sidebar has no item for it", async () => {
  renderApp("/categories");
  await screen.findByRole("heading", { level: 1, name: "Categorías" });
  const link = screen.getByRole("link", { name: "Reglas" });
  link.focus();
  fireEvent.click(link);
  const title = await screen.findByRole("heading", { level: 1, name: "Reglas de movimientos" });
  await waitFor(() => expect(title).toHaveFocus());
  expect(screen.queryByRole("link", { name: "Reglas" })).not.toBeInTheDocument();
  expect(document.querySelector('nav [aria-current="page"]')).toBeNull();
});

it("C4: a rule that is off, suspended or has an old payee says so, and still opens", async () => {
  db.rules = [
    rule("r-1", "Apagada", { isEnabled: false }),
    rule("r-2", "Suspendida", { isSuspended: true, actions: [{ type: "category", categoryId: "c-old" }] }),
    rule("r-3", "Heredada", { payeeName: "Tienda Prueba", actions: [] }),
    rule("r-4", "Cuenta vieja", { isSuspended: true, conditions: [{ type: "account", accountId: "a-old" }] }),
  ];
  await openRules();
  expect(await rowOf("Apagada")).toHaveTextContent("Desactivada");
  expect(await rowOf("Suspendida")).toHaveTextContent(/→ Mascotas\s*Archivada/);
  expect(await rowOf("Suspendida")).toHaveTextContent("No se aplica hasta que la edites.");
  expect(await rowOf("Cuenta vieja")).toHaveTextContent(/cuenta antigua\s*archivada/i);
  expect(await rowOf("Heredada")).toHaveTextContent("Beneficiario: Tienda Prueba (no se usa)");
  for (const name of ["Apagada", "Suspendida", "Heredada", "Cuenta vieja"]) {
    fireEvent.click(await ruleName(name));
    const dialog = await screen.findByRole("dialog", { name: "Editar regla" });
    expect(within(dialog).getByLabelText("Nombre")).toHaveValue(name);
    fireEvent.click(within(dialog).getByRole("button", { name: "Cancelar" }));
    await dialogGone();
  }
});

it("C5: a rule moves one place by menu and ⌥ arrows, is announced and keeps focus; one move at a time", async () => {
  await openRules();
  await choose("Arriendo", "Subir");
  expect(api.rule.move).toHaveBeenLastCalledWith({ id: "r-2", index: 0 });
  await waitFor(() => expect(names()).toEqual(["Arriendo", "Supermercados", "Farmacia"]));
  expect(screen.getByText("Arriendo: posición 1 de 3")).toHaveAttribute("aria-live", "polite");
  await waitFor(async () => expect((await rowOf("Arriendo")).contains(document.activeElement)).toBe(true));
  expect(await menuItem("Arriendo", "Subir")).toHaveAttribute("aria-disabled", "true");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });

  const late = deferred<unknown>();
  api.rule.move.mockReturnValueOnce(late.promise);
  const button = await ruleName("Arriendo");
  act(() => button.focus());
  fireEvent.keyDown(button, { key: "ArrowDown", altKey: true });
  expect(api.rule.move).toHaveBeenLastCalledWith({ id: "r-2", index: 1 });
  fireEvent.keyDown(button, { key: "ArrowDown", altKey: true });
  expect(api.rule.move).toHaveBeenCalledTimes(2);
  db.rules = [db.rules[1]!, db.rules[0]!, db.rules[2]!];
  await act(async () => late.resolve([...db.rules]));
  await waitFor(() => expect(names()).toEqual(["Supermercados", "Arriendo", "Farmacia"]));
  expect(await ruleName("Arriendo")).toHaveFocus();
});

it("C6: turning a rule on or off resends it whole, with nothing else changed", async () => {
  const amount = { type: "amount", from: money("$5.000"), to: money("US$20", "CLP") } as const;
  db.rules = [
    rule("r-1", "Heredada", { payeeName: "Tienda Prueba", conditions: [amount], scope: "device" }),
    rule("r-2", "Suspendida", { isEnabled: false, isSuspended: true, actions: [{ type: "category", categoryId: "c-old" }, { type: "memo", text: "N" }] }),
    rule("r-3", "Contiene «LUZ»", { conditions: [{ type: "description", op: "contains", text: "LUZ" }] }),
  ];
  const before = structuredClone(db.rules);
  await openRules();
  await choose("Heredada", "Desactivar");
  await waitFor(() =>
    expect(api.rule.save).toHaveBeenLastCalledWith({
      id: "r-1",
      name: "Heredada",
      isEnabled: false,
      scope: "device",
      conditions: [{ type: "amount", from: { amount: "$5.000", currency: "CLP" }, to: { amount: "US$20", currency: "CLP" } }],
      actions: before[0]!.actions,
    }),
  );
  await waitFor(async () => expect(await rowOf("Heredada")).toHaveTextContent("Desactivada"));
  await choose("Suspendida", "Activar");
  await waitFor(() =>
    expect(api.rule.save).toHaveBeenLastCalledWith({ id: "r-2", name: "Suspendida", isEnabled: true, scope: "household", conditions: before[1]!.conditions, actions: before[1]!.actions }),
  );
  await waitFor(async () => expect(await rowOf("Suspendida")).not.toHaveTextContent("Desactivada"));
  // Its name goes too: an empty one would be named again, in today's language.
  await choose("Contiene «LUZ»", "Desactivar");
  await waitFor(() => expect(api.rule.save).toHaveBeenLastCalledWith(expect.objectContaining({ id: "r-3", name: "Contiene «LUZ»", isEnabled: false })));
});

it("C7: Eliminar asks, sends only rule_delete, and focus goes to the next, the previous, then Nueva regla", async () => {
  await openRules();
  await choose("Arriendo", "Eliminar…");
  const ask = within(await screen.findByRole("dialog", { name: "¿Eliminar «Arriendo»?" }));
  expect(ask.getByText("Deja de usarse en las próximas importaciones. Tus movimientos no cambian.")).toBeInTheDocument();
  fireEvent.click(ask.getByRole("button", { name: "Cancelar" }));
  await waitFor(() => expect(screen.getByRole("button", { name: "Más acciones para Arriendo" })).toHaveFocus());
  expect(api.rule.delete).not.toHaveBeenCalled();
  const remove = async (name: string) => {
    await choose(name, "Eliminar…");
    fireEvent.click(within(await screen.findByRole("dialog")).getByRole("button", { name: "Eliminar" }));
    await dialogGone();
  };
  await remove("Arriendo");
  expect(api.rule.delete).toHaveBeenCalledWith("r-2");
  await waitFor(() => expect(screen.getByRole("button", { name: "Farmacia" })).toHaveFocus());
  await remove("Farmacia");
  await waitFor(() => expect(screen.getByRole("button", { name: "Supermercados" })).toHaveFocus());
  await remove("Supermercados");
  await waitFor(() => expect(screen.getByRole("button", { name: "Nueva regla" })).toHaveFocus());
  expect(api.tx.update).not.toHaveBeenCalled();
  expect(api.rule.apply).not.toHaveBeenCalled();
});

describe("C27: states", () => {
  const cases = [
    { path: "/rules", list: () => api.rule.list, empty: "Aún no hay reglas. Crea una con «Nueva regla» o al revisar una importación." },
    { path: "/rules?section=mappings", list: () => api.importMapping.list, empty: "Aquí quedan las categorías que asocies al importar." },
    { path: "/rules?section=ignored", list: () => api.suggestion.ignoredList, empty: "No has ignorado ninguna sugerencia." },
  ];
  it.each(cases)("$path loads, is empty, isn't available, fails and retries", async ({ path, list, empty }) => {
    db.rules = [];
    const late = deferred<unknown[]>();
    list().mockReturnValueOnce(late.promise);
    const first = await openRules(path);
    expect((await screen.findAllByText("Cargando…")).some((el) => el.closest("[aria-busy]"))).toBe(true);
    await act(async () => late.resolve([]));
    expect(await screen.findByText(empty)).toBeInTheDocument();
    first.unmount();

    list().mockRejectedValueOnce(new ApiError("NOT_IMPLEMENTED", "stub"));
    const second = await openRules(path);
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    if (path === "/rules") expect(screen.getByRole("button", { name: "Nueva regla" })).toBeDisabled();
    second.unmount();

    list().mockRejectedValueOnce(new ApiError("INTERNAL", "boom"));
    await openRules(path);
    expect(await screen.findByRole("alert")).toHaveTextContent("Algo salió mal");
    fireEvent.click(screen.getByRole("button", { name: "Reintentar" }));
    expect(await screen.findByText(empty)).toBeInTheDocument();
  });

  it("an answer for a section already left is dropped, and the toggle keeps focus", async () => {
    const late = deferred<unknown[]>();
    api.importMapping.list.mockReturnValueOnce(late.promise);
    await openRules();
    const go = async (name: string) => {
      const item = screen.getByRole("radio", { name });
      act(() => item.focus());
      fireEvent.click(item);
      await waitFor(() => expect(screen.getByRole("radio", { name })).toBeChecked());
      expect(screen.getByRole("radio", { name })).toHaveFocus();
    };
    await go("Categorías recordadas");
    expect(screen.queryByRole("button", { name: "Nueva regla" })).not.toBeInTheDocument();
    await go("Sugerencias ignoradas");
    await act(async () => late.resolve([mapping("m-1", "Varios")]));
    expect(screen.getByText("No has ignorado ninguna sugerencia.")).toBeInTheDocument();
    expect(screen.queryByText(/«Varios»/)).not.toBeInTheDocument();
  });
});

describe("C28: over 50 rows", () => {
  const scrollTo = async (y: number) => {
    Object.defineProperty(window, "scrollY", { value: y, configurable: true });
    Object.defineProperty(window, "pageYOffset", { value: y, configurable: true });
    await act(async () => window.dispatchEvent(new Event("scroll")));
  };
  beforeEach(() => {
    Object.defineProperty(document.documentElement, "scrollHeight", { value: 100_000, configurable: true });
    vi.spyOn(window, "scrollTo").mockImplementation(((o: ScrollToOptions) => void scrollTo(o.top ?? 0)) as never);
  });
  afterEach(async () => {
    await scrollTo(0);
    Object.defineProperty(document.documentElement, "scrollHeight", { value: 0, configurable: true });
    vi.restoreAllMocks();
  });

  it("renders those near the window, keeps the focused one, and says each one's place", async () => {
    db.rules = Array.from({ length: 80 }, (_, i) => rule(`r-${i}`, `Regla ${i + 1}`));
    await openRules();
    const first = await ruleName("Regla 1");
    expect(screen.queryByRole("button", { name: "Regla 80" })).not.toBeInTheDocument();
    act(() => first.focus());
    await scrollTo(20_000);
    const last = await ruleName("Regla 80");
    expect(last.closest("li")).toHaveAttribute("aria-posinset", "80");
    expect(last.closest("li")).toHaveAttribute("aria-setsize", "80");
    expect(first).toHaveFocus();
  });

  it("closing a rule opened by a link focuses its name though its row wasn't rendered", async () => {
    db.rules = Array.from({ length: 80 }, (_, i) => rule(`r-${i}`, `Regla ${i + 1}`));
    renderApp("/rules?rule=r-79");
    const dialog = within(await afterTurns(() => screen.getByRole("dialog", { name: "Editar regla" })));
    fireEvent.click(dialog.getByRole("button", { name: "Cancelar" }));
    // Focus lands a frame after the row renders: a stalled worker loses that gap to a 1 s clock.
    await afterTurns(() => expect(document.activeElement).toHaveAccessibleName("Regla 80"));
    expect(screen.getByRole("button", { name: "Regla 80" })).toHaveFocus();
    expect(window.scrollY).toBeGreaterThan(0); // the navigation that closes it scrolls to the top
  });
});
