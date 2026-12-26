// REQ-517, criteria 24–26 of `.workflow/brief.md` (U3): remembered categories and ignored suggestions.
import { fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError } from "@mr-krabs/api-client";

import { api, db, mapping, resetApi } from "./m5-rules-fixtures";
import { choose, dialogGone, openRules } from "./m5-rules-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-rules-fixtures")).api,
  transport: "http",
}));

const cat = (categoryId: string) => ({ type: "category", categoryId }) as const;
beforeEach(() => {
  resetApi();
  db.mappings = [
    mapping("m-1", "Varios", { appliesTo: "charges" }),
    mapping("m-2", "Varios", { appliesTo: "credits", target: cat("c-other") }),
    mapping("m-3", "Tiendas"),
    mapping("m-4", "Otros", { profileId: "p-book", part: "income", target: cat("c-other") }),
    mapping("m-5", "Otros", { profileId: "p-book", part: "expense", target: cat("c-clothes") }),
    mapping("m-6", "Vacaciones", { profileId: "p-book", part: "savings", target: { type: "account", accountId: "a-save" } }),
  ];
  db.ignored = [
    { id: "s-1", text: "TIENDA NORTE", categoryId: "c-clothes" },
    { id: "s-2", text: "KIOSKO", categoryId: "c-food" },
  ];
});
const open = () => openRules("/rules?section=mappings");

it("C24: remembered names are grouped by format, with its scope, their side or part and what they mean", async () => {
  await open();
  const bank = within(await screen.findByRole("list", { name: /Cartola Banco Prueba/ }));
  expect(screen.getByText("Cartola Banco Prueba").parentElement).toHaveTextContent("Solo en este Mac");
  expect(bank.getAllByRole("listitem")).toHaveLength(3);
  expect(bank.getByText("«Varios» (cargos) → Ropa")).toBeInTheDocument();
  expect(bank.getByText("«Varios» (abonos) → Otros ingresos")).toBeInTheDocument();
  expect(bank.getByText("«Tiendas» → Ropa")).toBeInTheDocument();
  const book = within(screen.getByRole("list", { name: /Planilla del hogar/ }));
  expect(book.getByText("«Otros» (Ingresos) → Otros ingresos")).toBeInTheDocument();
  expect(book.getByText("«Otros» (Gastos) → Ropa")).toBeInTheDocument();
  expect(book.getByText(/^«Vacaciones».* → Ahorro casa$/)).toBeInTheDocument();
});

describe("C25: Cambiar and Olvidar", () => {
  const change = async (name: string) => {
    const button = await screen.findByRole("button", { name: `Cambiar la categoría de ${name}` });
    button.focus();
    fireEvent.click(button);
    const d = within(await screen.findByRole("dialog", { name: `Cambiar «${name}»` }));
    fireEvent.click(d.getByRole("combobox"));
    return { d, button, options: (await screen.findAllByRole("option")).map((o) => o.textContent) };
  };
  const close = async (d: ReturnType<typeof within>) => {
    fireEvent.click(d.getByRole("button", { name: "Cancelar", hidden: true }));
    await dialogGone();
  };

  it("offers only what the name can mean", async () => {
    await open();
    const expenses = ["Supermercado", "Salud", "Farmacia", "Ropa"];
    const incomes = ["Sueldo", "Otros ingresos"];
    for (const [name, expected] of [
      ["Varios (cargos)", expenses],
      ["Varios (abonos)", [...expenses, ...incomes]],
      ["Tiendas", expenses],
      ["Otros (Ingresos)", incomes],
      ["Otros (Gastos)", expenses],
    ] as const) {
      const { d, options } = await change(name);
      expect(options).toEqual(expected);
      await close(d);
    }
    const saving = await change("Vacaciones (Ahorro)");
    expect(saving.options).toEqual(["Ahorro casa", "Fondo casa"]);
  });

  it("saves the new target and focuses its button; a refusal shows in the dialog", async () => {
    api.importMapping.update.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { "target.categoryId": "errors.field.archived" }));
    await open();
    const { d } = await change("Tiendas");
    fireEvent.click(screen.getByRole("option", { name: "Salud" }));
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Está archivada; elige otra opción")).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await dialogGone();
    expect(api.importMapping.update).toHaveBeenLastCalledWith({ id: "m-3", target: cat("c-health") });
    expect(await screen.findByText("«Tiendas» → Salud")).toBeInTheDocument();
    await waitFor(() => expect(screen.getByRole("button", { name: "Cambiar la categoría de Tiendas" })).toHaveFocus());
  });

  it("Olvidar deletes without asking; focus goes to the next, the previous, then the title", async () => {
    db.mappings = db.mappings.slice(1, 3);
    await open();
    await choose("Varios (abonos)", "Olvidar");
    expect(api.importMapping.delete).toHaveBeenCalledWith("m-2");
    await waitFor(() => expect(screen.queryByText(/«Varios»/)).not.toBeInTheDocument());
    await waitFor(() => expect(screen.getByRole("button", { name: "Cambiar la categoría de Tiendas" })).toHaveFocus());
    await choose("Tiendas", "Olvidar");
    await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Reglas de movimientos" })).toHaveFocus());
  });
});

it("C26: Volver a permitir restores a suggestion and focus follows the list", async () => {
  await openRules("/rules?section=ignored");
  expect(await screen.findByText("No sugerir Ropa para «TIENDA NORTE»")).toBeInTheDocument();
  expect(screen.getByText("Las sugerencias se calculan en este Mac con tus movimientos; solo se guarda lo que ignoras.")).toBeInTheDocument();
  const allow = (name: string) => screen.getByRole("button", { name });
  allow("Volver a permitir Ropa para TIENDA NORTE").focus();
  fireEvent.click(allow("Volver a permitir Ropa para TIENDA NORTE"));
  expect(api.suggestion.restore).toHaveBeenCalledWith("s-1");
  await waitFor(() => expect(allow("Volver a permitir Supermercado para KIOSKO")).toHaveFocus());
  fireEvent.click(allow("Volver a permitir Supermercado para KIOSKO"));
  await waitFor(() => expect(screen.getByRole("heading", { level: 2, name: "Reglas de movimientos" })).toHaveFocus());
  expect(screen.getByText("No has ignorado ninguna sugerencia.")).toBeInTheDocument();
});
