// U1 acceptance tests — one per criterion in .workflow/brief.md, through the App boundary
// (router + query client) against a mocked `api`. Tests act only through what a user sees.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type CategoryNodeDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { afterTurns, renderApp, testQueryClient, withHousehold } from "./harness";

const api = vi.hoisted(() => ({
  app: { health: vi.fn(), bootstrap: vi.fn() },
  household: { create: vi.fn() },
  settings: { get: vi.fn() },
  money: { parse: vi.fn() },
  account: { list: vi.fn(), get: vi.fn(), create: vi.fn(), update: vi.fn(), archive: vi.fn() },
  tx: { create: vi.fn(), get: vi.fn(), list: vi.fn(), update: vi.fn(), delete: vi.fn(), restore: vi.fn() },
  category: {
    tree: vi.fn(),
    create: vi.fn(),
    update: vi.fn(),
    move: vi.fn(),
    archive: vi.fn(),
    delete: vi.fn(),
  },
}));

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  transport: "http",
  api,
}));

const notImplemented = (cmd: string) => new ApiError("NOT_IMPLEMENTED", `${cmd} not implemented`);

function node(
  id: string,
  name: string,
  children: CategoryNodeDto[] = [],
  extra: Partial<CategoryNodeDto> = {},
): CategoryNodeDto {
  return {
    id,
    parentId: null,
    kind: "expense",
    name,
    icon: null,
    isArchived: false,
    sortOrder: 0,
    ...extra,
    children: children.map((c) => ({ ...c, parentId: id, kind: extra.kind ?? c.kind })),
  };
}

/**
 * Expense roots in Rust's order: Comida (Supermercado, Delivery), Ocio (archived, with Cine
 * archived in effect), Transporte. Income: Sueldo.
 */
function fixture(over: { ocio?: boolean; cine?: boolean; transporte?: boolean } = {}) {
  const ocio = over.ocio ?? true;
  return [
    node("c", "Comida", [node("c1", "Supermercado"), node("c2", "Delivery", [], { sortOrder: 1 })]),
    node("o", "Ocio", [node("o1", "Cine", [], { isArchived: ocio || (over.cine ?? false) })], {
      isArchived: ocio,
      sortOrder: 1,
    }),
    node("t", "Transporte", [], { sortOrder: 2, isArchived: over.transporte ?? false }),
    node("s", "Sueldo", [], { kind: "income" }),
  ];
}

beforeEach(() => {
  vi.resetAllMocks();
  toast.dismiss();
  api.app.health.mockResolvedValue({
    status: "ok",
    version: "0.1.0",
    schemaVersion: 3,
    latestSchemaVersion: 3,
    dbPath: null,
  });
  api.app.bootstrap.mockResolvedValue(withHousehold);
  api.account.list.mockResolvedValue([]);
  api.category.tree.mockResolvedValue(fixture());
});

async function grid() {
  return within(await screen.findByRole("treegrid"));
}

/** The row whose name cell starts with `name` (an archived row's cell also says "Archivada"). */
function rowOf(name: string) {
  const header = screen.getByRole("rowheader", { name: new RegExp(`^${name}`) });
  return header.closest('[role="row"]') as HTMLElement;
}

function focusIsIn(name: string) {
  return rowOf(name).contains(document.activeElement);
}

async function openMenu(name: string) {
  const trigger = within(rowOf(name)).getByRole("button", { name: `Más acciones para ${name}` });
  fireEvent.keyDown(trigger, { key: "Enter" });
  return screen.findByRole("menu");
}

async function menuItem(rowName: string, item: string | RegExp) {
  const menu = await openMenu(rowName);
  fireEvent.click(within(menu).getByRole("menuitem", { name: item }));
}

/** Opens the searchable select labelled `label` in `scope` and picks the option `option`. */
async function pick(scope: ReturnType<typeof within>, label: string, option: string | RegExp) {
  fireEvent.click(scope.getByRole("combobox", { name: label }));
  fireEvent.click(await screen.findByRole("option", { name: option }));
}

/** The page's own toggle (the accounts sidebar has one with the same name). */
const page = () => within(screen.getByRole("main"));

async function showArchived() {
  fireEvent.click(await page().findByRole("button", { name: "Mostrar archivadas" }));
}

/** The not-available toast is a default toast, never `toast.error` (MASTER §7.2). */
async function notAvailableToast() {
  const text = await screen.findByText("Aún no disponible", { selector: "[data-sonner-toast] *" });
  expect(text.closest("[data-sonner-toast]")).not.toHaveAttribute("data-type", "error");
}

const names = (g: ReturnType<typeof within>) => g.getAllByRole("rowheader").map((h: HTMLElement) => h.textContent);

describe("U1 Categories page", () => {
  it("tracer: the sidebar opens Categorías, which shows the expense tree as a treegrid; Ingresos shows income", async () => {
    renderApp("/");
    const nav = await screen.findByRole("navigation");
    fireEvent.click(within(nav).getByRole("link", { name: "Categorías" }));

    const g = await grid();
    expect(screen.getByRole("heading", { name: "Categorías" })).toBeInTheDocument();
    expect(api.category.tree).toHaveBeenCalled();
    expect(api.category.tree.mock.calls[0]![0]?.kind ?? null).toBeNull();
    expect(names(g)).toEqual(["Comida", "Supermercado", "Delivery", "Transporte"]);
    expect(rowOf("Comida")).toHaveAttribute("aria-level", "1");
    expect(rowOf("Comida")).toHaveAttribute("aria-expanded", "true");
    expect(rowOf("Supermercado")).toHaveAttribute("aria-level", "2");
    expect(rowOf("Delivery")).toHaveAttribute("aria-posinset", "2");
    expect(rowOf("Delivery")).toHaveAttribute("aria-setsize", "2");

    fireEvent.click(screen.getByRole("radio", { name: "Ingresos" }));
    await waitFor(() => expect(names(within(screen.getByRole("treegrid")))).toEqual(["Sueldo"]));
  });

  it("create: Nueva categoría sends category_create, closes, refetches and focuses the new row; a row's Plus presets Dentro de", async () => {
    api.category.create.mockResolvedValue({
      id: "n",
      parentId: "c",
      kind: "expense",
      name: "Mascotas",
      icon: null,
      isArchived: false,
      sortOrder: 2,
    });
    renderApp("/categories");
    await grid();

    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    let d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    expect(d.getByText("Tipo: Gasto")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveTextContent("Nivel superior (grupo)");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    fireEvent.click(within(rowOf("Comida")).getByRole("button", { name: "Nueva subcategoría en Comida" }));
    d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveTextContent("Comida");
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Mascotas" } });
    const calls = api.category.tree.mock.calls.length;
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado"), node("c2", "Delivery"), node("n", "Mascotas")]),
      ...fixture().slice(1),
    ]);
    fireEvent.click(d.getByRole("button", { name: "Crear" }));

    await waitFor(() =>
      expect(api.category.create).toHaveBeenCalledWith(
        expect.objectContaining({ kind: "expense", parentId: "c", name: "Mascotas" }),
      ),
    );
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(api.category.tree.mock.calls.length).toBeGreaterThan(calls);
    await waitFor(() => expect(focusIsIn("Mascotas")).toBe(true));
  });

  it("rename: Pencil or Enter on the name cell edits inline; Enter saves, unchanged text sends nothing, Esc cancels", async () => {
    api.category.update.mockResolvedValue({});
    renderApp("/categories");
    await grid();

    fireEvent.click(within(rowOf("Supermercado")).getByRole("button", { name: "Renombrar Supermercado" }));
    let input = screen.getByRole("textbox", { name: "Renombrar Supermercado" }) as HTMLInputElement;
    expect(input.value).toBe("Supermercado");
    expect([input.selectionStart, input.selectionEnd]).toEqual([0, "Supermercado".length]);
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();

    const cell = screen.getByRole("rowheader", { name: "Supermercado" });
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "Enter" });
    input = screen.getByRole("textbox", { name: "Renombrar Supermercado" }) as HTMLInputElement;
    fireEvent.keyDown(input, { key: "Enter" });
    expect(api.category.update).not.toHaveBeenCalled();

    fireEvent.click(within(rowOf("Supermercado")).getByRole("button", { name: "Renombrar Supermercado" }));
    input = screen.getByRole("textbox", { name: "Renombrar Supermercado" }) as HTMLInputElement;
    fireEvent.change(input, { target: { value: "Súper" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledWith({ id: "c1", name: "Súper" }));
    await waitFor(() => expect(screen.queryByRole("textbox")).not.toBeInTheDocument());
  });

  it("keyboard reorder: ⌥↓/⌥↑ move past the next/previous visible sibling with the unfiltered index and announce the position", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();

    // First visible root: nothing above it.
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowUp", altKey: true });
    expect(api.category.move).not.toHaveBeenCalled();

    // Comida passes Transporte (Ocio, archived, is counted but not visible): index 2.
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    await waitFor(() => expect(api.category.move).toHaveBeenCalledWith({ id: "c", parentId: null, index: 2 }));
    const heard = await screen.findByText("Comida: posición 2 de 2");
    await act(() => i18n.changeLanguage("en")); // F8: it follows the language
    expect(heard).toHaveTextContent("Comida: position 2 of 2");
    await act(() => i18n.changeLanguage("es-CL"));

    // Transporte passes Comida upwards: index 0.
    const transporte = rowOf("Transporte");
    act(() => transporte.focus());
    fireEvent.keyDown(transporte, { key: "ArrowUp", altKey: true });
    await waitFor(() => expect(api.category.move).toHaveBeenLastCalledWith({ id: "t", parentId: null, index: 0 }));

    // A child: Delivery passes Supermercado upwards.
    const delivery = rowOf("Delivery");
    act(() => delivery.focus());
    fireEvent.keyDown(delivery, { key: "ArrowUp", altKey: true });
    await waitFor(() => expect(api.category.move).toHaveBeenLastCalledWith({ id: "c2", parentId: "c", index: 0 }));
  });

  it("Mover…: Dentro de leaves out the category and its descendants; Posición sends the matching index", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();

    await menuItem("Comida", "Mover…");
    let d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    fireEvent.click(d.getByRole("combobox", { name: "Dentro de" }));
    const options = (await screen.findAllByRole("option")).map((o) => o.textContent);
    expect(options.some((o) => /Comida|Supermercado|Delivery/.test(o ?? ""))).toBe(false);
    expect(options.some((o) => /Transporte/.test(o ?? ""))).toBe(true);
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());

    await menuItem("Transporte", "Mover…");
    d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    await pick(d, "Dentro de", /^Comida$/);
    const position = d.getByRole("combobox", { name: "Posición" }) as HTMLSelectElement;
    expect(position.selectedOptions[0]!.textContent).toBe("Al final");
    expect([...position.options].map((o) => o.textContent)).toEqual([
      "Al principio",
      "Después de Supermercado",
      "Después de Delivery",
      "Al final",
    ]);
    fireEvent.change(position, {
      target: { value: [...position.options].find((o) => o.textContent === "Después de Supermercado")!.value },
    });
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(api.category.move).toHaveBeenCalledWith({ id: "t", parentId: "c", index: 1 }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
  });

  it("archive: Archivar sends archived:true, shows the undo toast (parent wording for a parent), Deshacer unarchives, focus moves on", async () => {
    api.category.archive.mockResolvedValue({});
    renderApp("/categories");
    await grid();

    api.category.tree.mockResolvedValue(fixture({ transporte: true }));
    await menuItem("Transporte", "Archivar");
    await waitFor(() => expect(api.category.archive).toHaveBeenCalledWith({ id: "t", archived: true }));
    expect(await screen.findByText("Categoría archivada")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("rowheader", { name: "Transporte" })).not.toBeInTheDocument());
    // No next visible row: the previous one takes focus.
    await waitFor(() => expect(focusIsIn("Delivery")).toBe(true));
    fireEvent.click(screen.getByRole("button", { name: "Deshacer" }));
    await waitFor(() => expect(api.category.archive).toHaveBeenLastCalledWith({ id: "t", archived: false }));

    await menuItem("Comida", "Archivar");
    expect(await screen.findByText("Categoría y subcategorías archivadas")).toBeInTheDocument();
  });

  it("archived rows: hidden until Mostrar archivadas; muted with Archivada; own vs ancestor Desarchivar, including the two-step case", async () => {
    api.category.archive.mockResolvedValue({});
    renderApp("/categories");
    const g = await grid();
    expect(g.queryByRole("rowheader", { name: /^Ocio/ })).not.toBeInTheDocument();

    await showArchived();
    expect(page().getByRole("button", { name: "Ocultar archivadas" })).not.toHaveAttribute("aria-pressed");
    expect(screen.getByRole("rowheader", { name: "Ocio Archivada" })).toBeInTheDocument();
    expect(screen.getByRole("rowheader", { name: "Cine Archivada" })).toBeInTheDocument();
    // No Plus or Pencil on archived rows; Enter on the name does nothing.
    expect(within(rowOf("Ocio")).queryByRole("button", { name: /Renombrar|Nueva subcategoría/ })).toBeNull();
    const cell = screen.getByRole("rowheader", { name: "Ocio Archivada" });
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "Enter" });
    expect(screen.queryByRole("textbox")).not.toBeInTheDocument();

    let menu = await openMenu("Ocio");
    expect(within(menu).getByRole("menuitem", { name: "Desarchivar" })).toBeInTheDocument();
    expect(within(menu).queryByRole("menuitem", { name: "Archivar" })).toBeNull();
    expect(within(menu).queryByRole("menuitem", { name: "Mover…" })).toBeNull();
    fireEvent.keyDown(menu, { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());

    // Cine is archived through Ocio (and on its own: the DTO can't tell). Step 1 unarchives Ocio.
    api.category.tree.mockResolvedValue(fixture({ ocio: false, cine: true }));
    await menuItem("Cine", "Desarchivar «Ocio»");
    await waitFor(() => expect(api.category.archive).toHaveBeenCalledWith({ id: "o", archived: false }));
    // Step 2: Cine is still archived on its own and now offers its own Desarchivar.
    await waitFor(() => expect(screen.getByRole("rowheader", { name: "Ocio" })).toBeInTheDocument());
    // Unarchiving (settled: the tree refetched) shows no toast.
    expect(document.querySelector("[data-sonner-toast]")).toBeNull();
    menu = await openMenu("Cine");
    fireEvent.click(within(menu).getByRole("menuitem", { name: "Desarchivar" }));
    await waitFor(() => expect(api.category.archive).toHaveBeenLastCalledWith({ id: "o1", archived: false }));
  });

  it("delete: Eliminar… explains deleted transactions count, Mover a leaves out the category, sends the merge, toasts, focuses the previous row", async () => {
    api.category.delete.mockResolvedValue(null);
    renderApp("/categories");
    await grid();

    await menuItem("Delivery", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Delivery»" }));
    expect(d.getByText(/también los eliminados que aún se pueden restaurar, presupuestos, reglas, categorías recordadas y otras referencias/)).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Cancelar" })).toHaveFocus();
    fireEvent.click(d.getByRole("combobox", { name: "Mover a" }));
    const options = (await screen.findAllByRole("option")).map((o) => o.textContent ?? "");
    expect(options.some((o) => o.includes("Delivery"))).toBe(false);
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado")]),
      ...fixture().slice(1),
    ]);
    fireEvent.click(screen.getByRole("option", { name: /Supermercado/ }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));

    await waitFor(() => expect(api.category.delete).toHaveBeenCalledWith({ id: "c2", mergeIntoId: "c1" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).not.toBeInTheDocument());
    expect(await screen.findByText("Categoría eliminada")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Deshacer" })).toBeNull();
    await waitFor(() => expect(focusIsIn("Supermercado")).toBe(true));
  });

  it("delete of an unused category sends no merge target", async () => {
    api.category.delete.mockResolvedValue(null);
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.category.delete).toHaveBeenCalled());
    const input = api.category.delete.mock.calls[0]![0];
    expect(input.id).toBe("t");
    expect(input.mergeIntoId ?? null).toBeNull();
  });

  it("edge: a used category's delete (VALIDATION on mergeIntoId, or with no field) explains it under Mover a", async () => {
    const message = "Esta categoría está en uso (puede ser por movimientos eliminados): elige dónde mover lo que la usa.";
    for (const error of [
      new ApiError("VALIDATION", "x", { mergeIntoId: "errors.field.mergeRequired" }),
      new ApiError("VALIDATION", "x"),
    ]) {
      api.category.delete.mockRejectedValueOnce(error);
      const view = renderApp("/categories");
      await grid();
      await menuItem("Transporte", "Eliminar…");
      const d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
      fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
      expect(await d.findByText(message)).toBeInTheDocument();
      expect(d.getByRole("combobox", { name: "Mover a" })).toHaveAttribute("aria-invalid", "true");
      expect(screen.getByRole("dialog")).toBeInTheDocument();
      view.unmount();
    }
  });

  it("edge: create errors — name and parentId under their fields, others form-level, NOT_IMPLEMENTED keeps the values", async () => {
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Mascotas" } });

    api.category.create.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { name: "errors.field.tooLong" }));
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    expect(await d.findByText("Es demasiado largo")).toBeInTheDocument();
    expect(d.getByLabelText("Nombre")).toHaveAttribute("aria-invalid", "true");

    api.category.create.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { parentId: "errors.field.archived" }));
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    expect(await d.findByText("Está archivada; elige otra opción")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveAttribute("aria-invalid", "true");

    api.category.create.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    expect(await d.findByRole("alert")).toHaveTextContent("Esto entra en conflicto con datos existentes.");

    api.category.create.mockRejectedValueOnce(notImplemented("category_create"));
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    expect(await d.findByText("Aún no disponible")).toBeInTheDocument();
    expect(d.getByLabelText("Nombre")).toHaveValue("Mascotas");
  });

  it("edge: rename — VALIDATION keeps the input with a cell error popover; NOT_IMPLEMENTED closes with the not-available toast; others toast.error", async () => {
    renderApp("/categories");
    await grid();
    const rename = (value: string) => {
      fireEvent.click(within(rowOf("Transporte")).getByRole("button", { name: "Renombrar Transporte" }));
      const input = screen.getByRole("textbox", { name: "Renombrar Transporte" });
      fireEvent.change(input, { target: { value } });
      fireEvent.keyDown(input, { key: "Enter" });
      return input;
    };

    api.category.update.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { name: "errors.field.tooLong" }));
    const input = rename("Muy largo");
    const popover = await screen.findByText("Es demasiado largo");
    expect(input).toBeInTheDocument();
    expect(input).toHaveAttribute("aria-invalid", "true");
    expect(input.getAttribute("aria-describedby")).toBeTruthy();
    expect(document.getElementById(input.getAttribute("aria-describedby")!)).toContainElement(popover);
    fireEvent.keyDown(input, { key: "Escape" });

    api.category.update.mockRejectedValueOnce(notImplemented("category_update"));
    rename("Otra");
    await notAvailableToast();
    await waitFor(() => expect(screen.queryByRole("textbox")).not.toBeInTheDocument());

    api.category.update.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    rename("Tercera");
    expect(await screen.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    await waitFor(() => expect(screen.queryByRole("textbox")).not.toBeInTheDocument());
  });

  it("edge: archive and keyboard move failures — NOT_IMPLEMENTED is the not-available toast, others toast.error, nothing announced", async () => {
    renderApp("/categories");
    await grid();

    api.category.archive.mockRejectedValueOnce(notImplemented("category_archive"));
    await menuItem("Transporte", "Archivar");
    await notAvailableToast();
    expect(screen.queryByText("Categoría archivada")).toBeNull();
    act(() => void toast.dismiss());
    await waitFor(() => expect(screen.queryByText("Aún no disponible")).toBeNull());

    api.category.move.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    expect(await screen.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
    expect(screen.queryByText(/posición/)).toBeNull();

    api.category.move.mockRejectedValueOnce(notImplemented("category_move"));
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    await notAvailableToast();
    expect(screen.queryByText(/posición/)).toBeNull();
  });

  it("edge: page states — NOT_IMPLEMENTED read, loading, empty kind", async () => {
    api.category.tree.mockRejectedValueOnce(notImplemented("category_tree"));
    let view = renderApp("/categories");
    expect(await screen.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Nueva categoría" })).toBeDisabled();
    view.unmount();

    api.category.tree.mockReturnValueOnce(new Promise(() => {}));
    view = renderApp("/categories");
    // The page's own card, not the bootstrap screen's "Cargando…".
    await waitFor(() => expect(api.category.tree).toHaveBeenCalledTimes(2));
    const loading = await screen.findByText("Cargando…", { selector: "main [aria-busy] *, main [aria-busy]" });
    expect(loading).toBeInTheDocument();
    view.unmount();

    api.category.tree.mockResolvedValue([node("c", "Comida")]);
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("radio", { name: "Ingresos" }));
    expect(
      await screen.findByText("Aún no hay categorías de ingresos. Crea la primera con «Nueva categoría»."),
    ).toBeInTheDocument();
  });

  it("edge: orphan and cycle rows returned as roots show as roots; setsize counts visible siblings only", async () => {
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado"), node("x", "Oculta", [], { isArchived: true })]),
      // An orphan: its stored parent is gone; Rust returns it as a root with the tree parent,
      // `parentId: null` (X-16; ledger F16).
      node("h", "Huérfana", [], { sortOrder: 1 }),
    ]);
    renderApp("/categories");
    const g = await grid();
    expect(names(g)).toEqual(["Comida", "Supermercado", "Huérfana"]);
    expect(rowOf("Huérfana")).toHaveAttribute("aria-level", "1");
    expect(rowOf("Huérfana")).toHaveAttribute("aria-posinset", "2");
    expect(rowOf("Huérfana")).toHaveAttribute("aria-setsize", "2");
    expect(rowOf("Supermercado")).toHaveAttribute("aria-setsize", "1");
  });

  it("keyboard: one tab stop; ↑↓ rows, → ← expand/collapse/parent and cells, Home/End, ⌘↑/⌘↓; rename input keys stay in the input", async () => {
    renderApp("/categories");
    await grid();
    // One tab stop: every focusable element but one is out of the tab order.
    const inTabOrder = () =>
      [...screen.getByRole("treegrid").querySelectorAll<HTMLElement>("button, [tabindex], input, a[href]")].filter(
        (el) => el.tabIndex >= 0,
      );
    expect(inTabOrder()).toHaveLength(1);

    const comida = rowOf("Comida");
    act(() => comida.focus());
    const key = (k: string, mods: Partial<KeyboardEventInit> = {}) =>
      fireEvent.keyDown(document.activeElement!, { key: k, ...mods });

    key("ArrowDown");
    expect(rowOf("Supermercado")).toHaveFocus();
    key("ArrowLeft"); // child row → parent row
    expect(comida).toHaveFocus();
    key("ArrowLeft"); // expanded → collapse
    expect(comida).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByRole("rowheader", { name: "Supermercado" })).toBeNull();
    key("ArrowDown");
    expect(rowOf("Transporte")).toHaveFocus();
    key("ArrowUp");
    key("ArrowRight"); // collapsed → expand
    expect(comida).toHaveAttribute("aria-expanded", "true");
    key("ArrowRight"); // expanded → first cell
    expect(screen.getByRole("rowheader", { name: "Comida" })).toHaveFocus();
    key("ArrowRight");
    expect(within(comida).getByRole("button", { name: "Nueva subcategoría en Comida" })).toHaveFocus();
    key("End");
    expect(within(comida).getByRole("button", { name: "Más acciones para Comida" })).toHaveFocus();
    key("Home");
    expect(screen.getByRole("rowheader", { name: "Comida" })).toHaveFocus();
    key("ArrowLeft"); // first cell → row
    expect(comida).toHaveFocus();
    key("ArrowDown", { metaKey: true });
    expect(rowOf("Transporte")).toHaveFocus();
    key("ArrowUp", { metaKey: true });
    expect(comida).toHaveFocus();
    expect(inTabOrder()).toHaveLength(1);

    // Keys typed in the rename input are the input's own.
    fireEvent.click(within(rowOf("Transporte")).getByRole("button", { name: "Renombrar Transporte" }));
    const input = screen.getByRole("textbox", { name: "Renombrar Transporte" });
    fireEvent.keyDown(input, { key: "ArrowUp", altKey: true });
    fireEvent.keyDown(input, { key: "ArrowLeft" });
    expect(input).toBeInTheDocument();
    expect(api.category.move).not.toHaveBeenCalled();
  });

  it("journey: create, rename, archive and delete a category in one session", async () => {
    let tree = fixture();
    api.category.tree.mockImplementation(async () => tree);
    api.category.create.mockImplementation(async (input: { name: string }) => {
      tree = [...tree, node("j", input.name, [], { sortOrder: 3 })];
      return { id: "j", parentId: null, kind: "expense", name: input.name, icon: null, isArchived: false, sortOrder: 3 };
    });
    api.category.update.mockImplementation(async ({ name }: { name: string }) => {
      tree = tree.map((n) => (n.id === "j" ? { ...n, name } : n));
      return {};
    });
    api.category.archive.mockImplementation(async ({ archived }: { archived: boolean }) => {
      tree = tree.map((n) => (n.id === "j" ? { ...n, isArchived: archived } : n));
      return {};
    });
    api.category.delete.mockImplementation(async () => {
      tree = tree.filter((n) => n.id !== "j");
      return null;
    });
    renderApp("/categories");
    await grid();

    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Viajes" } });
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await screen.findByRole("rowheader", { name: "Viajes" });

    fireEvent.click(within(rowOf("Viajes")).getByRole("button", { name: "Renombrar Viajes" }));
    const input = screen.getByRole("textbox", { name: "Renombrar Viajes" });
    fireEvent.change(input, { target: { value: "Vacaciones" } });
    fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByRole("rowheader", { name: "Vacaciones" });

    await menuItem("Vacaciones", "Archivar");
    await waitFor(() => expect(screen.queryByRole("rowheader", { name: "Vacaciones" })).toBeNull());
    await showArchived();
    await menuItem("Vacaciones", "Eliminar…");
    const del = within(await screen.findByRole("dialog", { name: "Eliminar «Vacaciones»" }));
    fireEvent.click(del.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("rowheader", { name: /^Vacaciones/ })).toBeNull());
    expect(api.category.delete).toHaveBeenCalledWith(expect.objectContaining({ id: "j" }));
  });
});

// Hardening from the pre-swap devils-advocate pass (brief Revisions, 2026-11-29): each test
// pins a branch a mutation could previously remove without a failing test.
describe("U1 Categories page — branches the first teardown found unpinned", () => {
  it("reorder refetches; after the refetch reorders the rows, focus stays on the moved row (F4, F5)", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    const calls = api.category.tree.mock.calls.length;
    const [comida, ocio, transporte, sueldo] = fixture();
    api.category.tree.mockResolvedValue([ocio!, transporte!, comida!, sueldo!]);
    const row = rowOf("Comida");
    act(() => row.focus());
    fireEvent.keyDown(row, { key: "ArrowDown", altKey: true });
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(calls));
    await waitFor(() => expect(names(within(screen.getByRole("treegrid")))[0]).toBe("Transporte"));
    expect(rowOf("Comida")).toHaveFocus();
  });

  it("Mover… refetches after the move (F5)", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Mover…");
    const d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    const calls = api.category.tree.mock.calls.length;
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(calls));
  });

  it("archive focus: the next visible row first; with no row left, Nueva categoría (F7)", async () => {
    api.category.archive.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado"), node("c2", "Delivery")], { isArchived: true }),
      ...fixture().slice(1),
    ]);
    await menuItem("Comida", "Archivar");
    await waitFor(() => expect(focusIsIn("Transporte")).toBe(true));
  });

  it("archive focus falls back to Nueva categoría when nothing is left", async () => {
    api.category.archive.mockResolvedValue({});
    api.category.tree.mockResolvedValue([node("t", "Transporte")]);
    renderApp("/categories");
    await grid();
    api.category.tree.mockResolvedValue([node("t", "Transporte", [], { isArchived: true })]);
    await menuItem("Transporte", "Archivar");
    await waitFor(() => expect(page().getByRole("button", { name: "Nueva categoría" })).toHaveFocus());
  });

  it("rename saves on blur, and a blur after an Enter save sends nothing more (F9)", async () => {
    api.category.update.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    fireEvent.click(within(rowOf("Transporte")).getByRole("button", { name: "Renombrar Transporte" }));
    let input = screen.getByRole("textbox", { name: "Renombrar Transporte" });
    fireEvent.change(input, { target: { value: "Movilidad" } });
    fireEvent.blur(input);
    await waitFor(() => expect(api.category.update).toHaveBeenCalledWith({ id: "t", name: "Movilidad" }));
    await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());

    let resolve!: (v: unknown) => void;
    api.category.update.mockReset().mockReturnValue(new Promise((r) => (resolve = r)));
    fireEvent.click(within(rowOf("Transporte")).getByRole("button", { name: "Renombrar Transporte" }));
    input = screen.getByRole("textbox", { name: "Renombrar Transporte" });
    fireEvent.change(input, { target: { value: "Viajes" } });
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.blur(input);
    await act(async () => resolve({}));
    expect(api.category.update).toHaveBeenCalledTimes(1);
  });

  it("create: Dentro de offers only this kind's live categories; a top-level create sends no parent (F11)", async () => {
    api.category.create.mockResolvedValue({ id: "n", parentId: null, kind: "expense", name: "Ropa", icon: null, isArchived: false, sortOrder: 3 });
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    fireEvent.click(d.getByRole("combobox", { name: "Dentro de" }));
    const options = (await screen.findAllByRole("option")).map((o) => o.textContent);
    expect(options).toEqual(["Nivel superior (grupo)", "Comida", "Comida › Supermercado", "Comida › Delivery", "Transporte"]);
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Ropa" } });
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(api.category.create).toHaveBeenCalled());
    expect(api.category.create.mock.calls[0]![0].parentId ?? null).toBeNull();
  });

  it("delete: Mover a leaves out the category's descendants, archived categories and the other kind (F12)", async () => {
    renderApp("/categories");
    await grid();
    await menuItem("Comida", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Comida»" }));
    fireEvent.click(d.getByRole("combobox", { name: "Mover a" }));
    const options = (await screen.findAllByRole("option")).map((o) => o.textContent);
    expect(options).toEqual(["Ninguna", "Transporte"]);
  });

  it("dialog errors: a rejected move and a failed delete are form-level; NOT_IMPLEMENTED in a dialog keeps it open (F14)", async () => {
    renderApp("/categories");
    await grid();
    api.category.move.mockRejectedValueOnce(new ApiError("VALIDATION", "x"));
    await menuItem("Transporte", "Mover…");
    let d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    expect(await d.findByRole("alert")).toHaveTextContent("Revisa los datos ingresados.");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    api.category.delete.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    await menuItem("Transporte", "Eliminar…");
    d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await d.findByRole("alert")).toHaveTextContent("Esto entra en conflicto con datos existentes.");
    api.category.delete.mockRejectedValueOnce(notImplemented("category_delete"));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await d.findByText("Aún no disponible")).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("keyboard: ⌘→/⌘← jump within a row; ↓ in a column skips rows whose cell is empty; ← on a level-1 row stays (F15)", async () => {
    renderApp("/categories");
    await grid();
    await showArchived();
    const key = (k: string, mods: Partial<KeyboardEventInit> = {}) =>
      fireEvent.keyDown(document.activeElement!, { key: k, ...mods });
    const comida = rowOf("Comida");
    act(() => comida.focus());
    key("ArrowLeft"); // expanded: collapses
    key("ArrowLeft"); // level 1, collapsed: stays
    expect(comida).toHaveFocus();
    key("ArrowRight"); // expand again
    key("ArrowRight", { metaKey: true });
    expect(within(comida).getByRole("button", { name: "Más acciones para Comida" })).toHaveFocus();
    key("ArrowLeft", { metaKey: true });
    expect(screen.getByRole("rowheader", { name: "Comida" })).toHaveFocus();
    // The Pencil column: Delivery → (Ocio and Cine are archived, no Pencil) → Transporte.
    const pencil = (n: string) => within(rowOf(n)).getByRole("button", { name: `Renombrar ${n}` });
    act(() => pencil("Delivery").focus());
    key("ArrowDown");
    expect(pencil("Transporte")).toHaveFocus();
  });

  it("keys on an action button are the button's: the menu opens and the row neither toggles nor moves", async () => {
    renderApp("/categories");
    await grid();
    const comida = rowOf("Comida");
    const more = within(comida).getByRole("button", { name: "Más acciones para Comida" });
    act(() => more.focus());
    fireEvent.keyDown(more, { key: "ArrowDown" });
    expect(await screen.findByRole("menu")).toBeInTheDocument();
    expect(comida).toHaveAttribute("aria-expanded", "true");
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu")).toBeNull());
    const pencil = within(comida).getByRole("button", { name: "Renombrar Comida" });
    act(() => pencil.focus());
    fireEvent.keyDown(pencil, { key: "Enter" });
    fireEvent.click(pencil); // the native activation Enter triggers in a browser
    expect(comida).toHaveAttribute("aria-expanded", "true");
    expect(screen.getByRole("textbox", { name: "Renombrar Comida" })).toBeInTheDocument();
  });

  it("rows keep the DTO's order, not sortOrder; Categorías follows MASTER §5's sidebar order (F16)", async () => {
    api.category.tree.mockResolvedValue([node("b", "Beta", [], { sortOrder: 9 }), node("a", "Alfa", [], { sortOrder: 0 })]);
    renderApp("/categories");
    const g = await grid();
    expect(names(g)).toEqual(["Beta", "Alfa"]);
    const links = within(screen.getByRole("navigation")).getAllByRole("link").map((l) => l.textContent);
    // MASTER §5: Resumen · Transacciones · Presupuesto · Calendario · Categorías (those present).
    expect(links.filter((l) => ["Transacciones", "Presupuesto", "Categorías"].includes(l ?? ""))).toEqual([
      "Transacciones",
      "Presupuesto",
      "Categorías",
    ]);
  });
});

// Remediation slices from tyr-verdict iteration 1 (.workflow/ledger.md), one test each.
describe("U1 Categories page — iteration 1 remediation", () => {
  const rename = (row: string, value: string) => {
    fireEvent.click(within(rowOf(row)).getByRole("button", { name: `Renombrar ${row}` }));
    const input = screen.getByRole("textbox", { name: `Renombrar ${row}` });
    fireEvent.change(input, { target: { value } });
    return input;
  };
  const DUPLICATE = "Ya existe una categoría con ese nombre en este nivel.";

  it("F2: a rename left open by a failed commit ends when the kind changes, and the grid's keys work again", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    fireEvent.blur(rename("Transporte", "Comida"));
    await screen.findByText(DUPLICATE);
    fireEvent.click(screen.getByRole("radio", { name: "Ingresos" }));
    fireEvent.click(screen.getByRole("radio", { name: "Gastos" }));
    await waitFor(() => expect(names(within(screen.getByRole("treegrid")))).toContain("Transporte"));
    expect(screen.queryByRole("textbox")).toBeNull();
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowDown" });
    expect(rowOf("Supermercado")).toHaveFocus();
  });

  it("F2: a failed blur-commit keeps the input focused (MASTER §7.2: VALIDATION keeps focus)", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Repetida");
    act(() => input.focus());
    act(() => rowOf("Comida").focus()); // focus leaves: the blur commits
    await screen.findByText(DUPLICATE);
    await waitFor(() => expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toHaveFocus());
  });

  it("F3: after an edit, a second failed rename with the same message shows the popover again", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Comida");
    fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText(DUPLICATE);
    fireEvent.change(input, { target: { value: "Comida." } });
    expect(screen.queryByText(DUPLICATE)).toBeNull();
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledTimes(2));
    expect(await screen.findByText(DUPLICATE)).toBeInTheDocument();
    expect(input).toHaveAttribute("aria-invalid", "true");
  });

  it("F4: while a keyboard move is in flight, further ⌥↑/⌥↓ send nothing", async () => {
    let release!: () => void;
    api.category.move.mockReturnValue(new Promise((r) => (release = () => r({}))));
    renderApp("/categories");
    await grid();
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    fireEvent.keyDown(rowOf("Transporte"), { key: "ArrowUp", altKey: true });
    await act(async () => release());
    expect(api.category.move).toHaveBeenCalledTimes(1);
    fireEvent.keyDown(rowOf("Transporte"), { key: "ArrowUp", altKey: true });
    await waitFor(() => expect(api.category.move).toHaveBeenCalledTimes(2));
  });

  it("F5, F13: a category write invalidates cached views of categories (transactions), not accounts or the app bootstrap", async () => {
    api.category.update.mockResolvedValue({});
    const qc = testQueryClient();
    qc.setQueryData(["tx", "list", {}], { pages: [], pageParams: [] });
    renderApp("/categories", qc);
    await grid();
    await waitFor(() => expect(api.account.list).toHaveBeenCalled());
    const [bootstraps, accountLists, trees] = [api.app.bootstrap, api.account.list, api.category.tree].map((f) => f.mock.calls.length);
    fireEvent.keyDown(rename("Transporte", "Movilidad"), { key: "Enter" });
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(trees!));
    expect(qc.getQueryState(["tx", "list", {}])?.isInvalidated).toBe(true);
    // Active queries refetch when invalidated: no new call means they were left alone.
    expect(api.app.bootstrap.mock.calls.length).toBe(bootstraps);
    expect(api.account.list.mock.calls.length).toBe(accountLists);
  });

  it("F7: on Ingresos, Nueva categoría shows Tipo: Ingreso and sends kind income", async () => {
    api.category.create.mockResolvedValue({ id: "n", parentId: null, kind: "income", name: "Bonos", icon: null, isArchived: false, sortOrder: 1 });
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("radio", { name: "Ingresos" }));
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    expect(d.getByText("Tipo: Ingreso")).toBeInTheDocument();
    fireEvent.click(d.getByRole("combobox", { name: "Dentro de" }));
    expect((await screen.findAllByRole("option")).map((o) => o.textContent)).toEqual(["Nivel superior (grupo)", "Sueldo"]);
    fireEvent.keyDown(document.activeElement ?? document.body, { key: "Escape" });
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Bonos" } });
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(api.category.create).toHaveBeenCalledWith(expect.objectContaining({ kind: "income", name: "Bonos" })));
  });

  it("F6: failures outside a form are error toasts", async () => {
    api.category.archive.mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Archivar");
    const text = await screen.findByText("Esto entra en conflicto con datos existentes.", { selector: "[data-sonner-toast] *" });
    expect(text.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
  });

  it("F9: create into a collapsed branch expands every ancestor and focuses the new row", async () => {
    api.category.create.mockResolvedValue({ id: "n", parentId: "c1", kind: "expense", name: "Frutas", icon: null, isArchived: false, sortOrder: 0 });
    renderApp("/categories");
    await grid();
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowLeft" }); // collapse Comida
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    await pick(d, "Dentro de", "Comida › Supermercado");
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Frutas" } });
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado", [node("n", "Frutas")]), node("c2", "Delivery")]),
      ...fixture().slice(1),
    ]);
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(focusIsIn("Frutas")).toBe(true));
  });

  it("F10: ⌥↑/⌥↓ on an archived row send nothing", async () => {
    renderApp("/categories");
    await grid();
    await showArchived();
    const ocio = rowOf("Ocio");
    act(() => ocio.focus());
    fireEvent.keyDown(ocio, { key: "ArrowDown", altKey: true });
    fireEvent.keyDown(ocio, { key: "ArrowUp", altKey: true });
    expect(api.category.move).not.toHaveBeenCalled();
  });

  it("F12: Mover sends the position the user picked even if the tree refetches meanwhile", async () => {
    api.category.move.mockResolvedValue({});
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    await menuItem("Transporte", "Mover…");
    const d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    await pick(d, "Dentro de", /^Comida$/);
    const position = d.getByRole("combobox", { name: "Posición" }) as HTMLSelectElement;
    fireEvent.change(position, {
      target: { value: [...position.options].find((o) => o.textContent === "Después de Supermercado")!.value },
    });
    // Another device adds a sibling before Supermercado while the dialog is open.
    await act(async () =>
      qc.setQueryData(["categories", "tree", "all"], [
        node("c", "Comida", [node("c0", "Almacén"), node("c1", "Supermercado"), node("c2", "Delivery")]),
        ...fixture().slice(1),
      ]),
    );
    await waitFor(() => expect([...position.options].map((o) => o.textContent)).toContain("Después de Almacén"));
    expect(position.selectedOptions[0]!.textContent).toBe("Después de Supermercado");
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(api.category.move).toHaveBeenCalledWith({ id: "t", parentId: "c", index: 2 }));
  });

  it("F14: a failed refetch keeps showing the cached tree", async () => {
    api.category.archive.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    api.category.tree.mockRejectedValue(new ApiError("TRANSPORT", "x"));
    await menuItem("Transporte", "Archivar");
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(1));
    await act(async () => {});
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
  });

  it("F15: a delete answering NOT_FOUND closes the dialog, refetches and shows the error toast", async () => {
    api.category.delete.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    renderApp("/categories");
    await grid();
    const calls = api.category.tree.mock.calls.length;
    await menuItem("Transporte", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(api.category.tree.mock.calls.length).toBeGreaterThan(calls);
    const text = await screen.findByText(/No encontramos lo que buscabas/, { selector: "[data-sonner-toast] *" });
    expect(text.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
  });

  it("F18: during a rename the grid has one tab stop, the input", async () => {
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Transporte");
    const inTabOrder = [...screen.getByRole("treegrid").querySelectorAll<HTMLElement>("button, [tabindex], input, a[href]")].filter(
      (el) => el.tabIndex >= 0,
    );
    expect(inTabOrder).toEqual([input]);
  });

  it("F20: a failed Deshacer shows an error toast", async () => {
    api.category.archive.mockResolvedValueOnce({}).mockRejectedValueOnce(new ApiError("CONFLICT", "x"));
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Archivar");
    fireEvent.click(await screen.findByRole("button", { name: "Deshacer" }));
    const text = await screen.findByText("Esto entra en conflicto con datos existentes.", { selector: "[data-sonner-toast] *" });
    expect(text.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
  });

  it("F20: the archive undo toast stays 8 s", async () => {
    api.category.archive.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      await menuItem("Transporte", "Archivar");
      await screen.findByText("Categoría archivada");
      // Sonner unmounts 200 ms after the duration, so the text is present at 8 s + 150 ms only for
      // a duration over 7.95 s and gone at 8 s + 250 ms only for one up to 8.05 s (ledger F51, F64).
      await act(async () => vi.advanceTimersByTime(8150));
      expect(screen.getByText("Categoría archivada")).toBeInTheDocument();
      await act(async () => vi.advanceTimersByTime(100));
      expect(screen.queryByText("Categoría archivada")).toBeNull();
    } finally {
      vi.useRealTimers();
    }
  });

  it("F21: delete focus goes to the next row when there is no previous one, else to Nueva categoría", async () => {
    api.category.delete.mockResolvedValue(null);
    api.category.tree.mockResolvedValue([node("a", "Alfa"), node("b", "Beta", [], { sortOrder: 1 })]);
    renderApp("/categories");
    await grid();
    api.category.tree.mockResolvedValue([node("b", "Beta", [], { sortOrder: 1 })]);
    await menuItem("Alfa", "Eliminar…");
    let d = within(await screen.findByRole("dialog", { name: "Eliminar «Alfa»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(focusIsIn("Beta")).toBe(true));
    api.category.tree.mockResolvedValue([]);
    await menuItem("Beta", "Eliminar…");
    d = within(await screen.findByRole("dialog", { name: "Eliminar «Beta»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(page().getByRole("button", { name: "Nueva categoría" })).toHaveFocus());
  });

  it("F22: → from an archived row's name cell reaches Más acciones, skipping the empty cells", async () => {
    renderApp("/categories");
    await grid();
    await showArchived();
    const cell = screen.getByRole("rowheader", { name: "Ocio Archivada" });
    act(() => cell.focus());
    fireEvent.keyDown(cell, { key: "ArrowRight" });
    expect(within(rowOf("Ocio")).getByRole("button", { name: "Más acciones para Ocio" })).toHaveFocus();
  });

  it("F23: the not-available block is inside the card and archived rows show the Archive icon", async () => {
    api.category.tree.mockRejectedValueOnce(notImplemented("category_tree"));
    const view = renderApp("/categories");
    const status = await screen.findByText("Aún no disponible");
    expect(status.closest('[data-slot="card"]')).not.toBeNull();
    view.unmount();
    renderApp("/categories");
    await grid();
    await showArchived();
    expect(screen.getByRole("rowheader", { name: "Ocio Archivada" }).querySelector("svg.lucide-archive")).not.toBeNull();
  });

  it("F24: create field errors are each described by their own control", async () => {
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "X" } });
    api.category.create.mockRejectedValueOnce(
      new ApiError("VALIDATION", "x", { name: "errors.field.duplicate", parentId: "errors.field.archived" }),
    );
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await d.findByText(DUPLICATE);
    expect(d.getByLabelText("Nombre")).toHaveAccessibleDescription(DUPLICATE);
    expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveAccessibleDescription("Está archivada; elige otra opción");
  });

  it("F26: switching kind does not ask category_tree for one kind", async () => {
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("radio", { name: "Ingresos" }));
    fireEvent.click(screen.getByRole("radio", { name: "Gastos" }));
    await grid();
    expect(api.category.tree.mock.calls.every(([q]) => (q?.kind ?? null) === null)).toBe(true);
  });
});

describe("U1 Categories page — virtualized above 50 rows (MASTER §7, ledger F31)", () => {
  // jsdom lays nothing out: give the tree's scroll region a 1024×700 window's height, and
  // make scrollTo move scrollTop and fire scroll as a browser does (the kit's ReportGrid tests do the same).
  beforeEach(() => {
    vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.hasAttribute("data-treegrid-scroll") ? 576 : 0;
    });
    vi.spyOn(HTMLElement.prototype, "scrollHeight", "get").mockImplementation(function (this: HTMLElement) {
      return this.hasAttribute("data-treegrid-scroll") ? 80 * 36 : 0;
    });
    HTMLElement.prototype.scrollTo = function (this: HTMLElement, opts?: ScrollToOptions | number) {
      const top = typeof opts === "object" ? (opts.top ?? this.scrollTop) : this.scrollTop;
      Object.defineProperty(this, "scrollTop", { value: top, configurable: true, writable: true });
      this.dispatchEvent(new Event("scroll"));
    } as HTMLElement["scrollTo"];
  });
  afterEach(() => {
    vi.restoreAllMocks();
    delete (HTMLElement.prototype as Partial<HTMLElement>).scrollTo;
  });

  const many = (n: number) => Array.from({ length: n }, (_, i) => node(`k${i}`, `Cat ${i}`, [], { sortOrder: i }));

  it("renders every row up to 50, and only a window above that, with the full row count announced", async () => {
    api.category.tree.mockResolvedValue(many(50));
    const view = renderApp("/categories");
    expect((await grid()).getAllByRole("rowheader")).toHaveLength(50);
    view.unmount();
    api.category.tree.mockResolvedValue(many(80));
    renderApp("/categories");
    const g = await grid();
    expect(g.getAllByRole("rowheader").length).toBeLessThan(80);
    expect(screen.getByRole("treegrid")).toHaveAttribute("aria-rowcount", "80");
    expect(rowOf("Cat 0")).toHaveAttribute("aria-rowindex", "1");
  });

  it("⌘↓ and ⌘↑ reach the last and first rows even outside the rendered window", async () => {
    api.category.tree.mockResolvedValue(many(80));
    renderApp("/categories");
    await grid();
    expect(screen.queryByRole("rowheader", { name: "Cat 79" })).toBeNull();
    const first = rowOf("Cat 0");
    act(() => first.focus());
    fireEvent.keyDown(first, { key: "ArrowDown", metaKey: true });
    await screen.findByRole("rowheader", { name: "Cat 79" });
    await waitFor(() => expect(rowOf("Cat 79")).toHaveFocus());
    expect(rowOf("Cat 79")).toHaveAttribute("aria-rowindex", "80");
    fireEvent.keyDown(rowOf("Cat 79"), { key: "ArrowUp", metaKey: true });
    await waitFor(() => expect(rowOf("Cat 0")).toHaveFocus());
  });

  // The kit's ReportGrid found these in the same virtualizer pattern (kit F1, F3, F42).
  const stops = () => screen.getByRole("treegrid").querySelectorAll('[tabindex="0"]').length;
  const frames = (ms = 50) => act(() => new Promise((r) => setTimeout(r, ms)));
  const scroller = () => document.querySelector<HTMLElement>("[data-treegrid-scroll]")!;

  it("a scrolled tree keeps exactly one tab stop", async () => {
    api.category.tree.mockResolvedValue(many(80));
    renderApp("/categories");
    await grid();
    act(() => scroller().scrollTo({ top: 2000 }));
    await frames();
    expect(screen.queryByRole("rowheader", { name: "Cat 5" })).toBeNull(); // the window moved
    expect(stops()).toBe(1);
  });

  it("scrolling keeps the focused row mounted and focused", async () => {
    api.category.tree.mockResolvedValue(many(80));
    renderApp("/categories");
    await grid();
    const row = rowOf("Cat 0");
    act(() => row.focus());
    act(() => scroller().scrollTo({ top: 2000 }));
    await frames();
    expect(row.isConnected).toBe(true);
    expect(row).toHaveFocus();
  });

  // X-28 / DEC-48: jsdom lays nothing out, so this pins the wiring that bounds the tree's region;
  // the sizes are measured in a browser (session log).
  it("Categorías is a grid page: the tree scrolls in a GridRegion bounded by every wrapper up to main", async () => {
    api.category.tree.mockResolvedValue(many(80));
    renderApp("/categories");
    await grid();
    const main = screen.getByRole("main");
    expect(main).toHaveAttribute("data-layout", "grid-page");
    const region = screen.getByRole("treegrid").closest("[data-treegrid-scroll]") as HTMLElement;
    expect(region).toHaveClass("min-h-0", "flex-1", "overflow-auto");
    // Every element between the region and main can shrink, so the region gets a height.
    for (let el = region.parentElement!; el !== main; el = el.parentElement!) {
      expect(el).toHaveClass("flex", "flex-col", "min-h-0");
    }
  });

  it("F36: the card fits its rows and does not fill the page (DEC-54)", async () => {
    renderApp("/categories");
    await grid();
    const card = screen.getByRole("treegrid").closest('[data-slot="card"]') as HTMLElement;
    expect(card).toHaveClass("flex", "flex-col", "min-h-0");
    expect(card).not.toHaveClass("flex-1");
  });

  it("F47: a rename whose row scrolls out of the window keeps one tab stop and its typed text", async () => {
    api.category.tree.mockResolvedValue(many(80));
    let reject!: (e: unknown) => void;
    api.category.update.mockImplementationOnce(() => new Promise((_, rej) => (reject = rej)));
    renderApp("/categories");
    await grid();
    fireEvent.click(within(rowOf("Cat 0")).getByRole("button", { name: "Renombrar Cat 0" }));
    fireEvent.change(screen.getByRole("textbox", { name: "Renombrar Cat 0" }), { target: { value: "Cat 0 x" } });
    act(() => within(rowOf("Cat 5")).getByRole("button", { name: "Más acciones para Cat 5" }).focus()); // the blur commits
    await waitFor(() => expect(api.category.update).toHaveBeenCalledTimes(1));
    act(() => scroller().scrollTo({ top: 2000 }));
    await frames();
    await act(async () => reject(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" })));
    await frames();
    const input = screen.getByRole("textbox", { name: "Renombrar Cat 0" }) as HTMLInputElement;
    expect(input.value).toBe("Cat 0 x");
    expect([...screen.getByRole("treegrid").querySelectorAll<HTMLElement>("button, [tabindex], input")].filter((e) => e.tabIndex >= 0)).toEqual([input]);
  });

  it("F48: a created row outside the rendered window is scrolled in and focused", async () => {
    api.category.tree.mockResolvedValue(many(80));
    api.category.create.mockResolvedValue({ id: "k80", parentId: null, kind: "expense", name: "Cat 80", icon: null, isArchived: false, sortOrder: 80 });
    renderApp("/categories");
    await afterTurns(() => screen.getByRole("treegrid"));
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await afterTurns(() => screen.getByRole("dialog", { name: "Nueva categoría" })));
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Cat 80" } });
    api.category.tree.mockResolvedValue([...many(80), node("k80", "Cat 80", [], { sortOrder: 80 })]);
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    // Focus lands a frame after the row renders: a stalled worker loses that gap to a 1 s clock.
    await afterTurns(() => expect(document.activeElement).toHaveAttribute("aria-rowindex", "81"));
    expect(rowOf("Cat 80")).toHaveFocus();
    // The focused row is rendered wherever the window is; the row above it only if the tree scrolled.
    expect(rowOf("Cat 79")).toBeInTheDocument();
  });

  it("crossing 50 rows on a refetch keeps the focused row mounted and focused", async () => {
    api.category.tree.mockResolvedValue(many(45));
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    const row = rowOf("Cat 7");
    act(() => row.focus());
    api.category.tree.mockResolvedValue(many(60));
    await act(() => qc.invalidateQueries({ queryKey: ["categories"] }));
    await waitFor(() => expect(screen.getByRole("treegrid")).toHaveAttribute("aria-rowcount", "60"));
    expect(rowOf("Cat 7")).toBe(row);
    expect(row).toHaveFocus();
  });
});

describe("U1 Categories page — iteration 2 remediation", () => {
  const rename = (row: string, value: string) => {
    fireEvent.click(within(rowOf(row)).getByRole("button", { name: `Renombrar ${row}` }));
    const input = screen.getByRole("textbox", { name: `Renombrar ${row}` });
    fireEvent.change(input, { target: { value } });
    return input;
  };
  const DUPLICATE = "Ya existe una categoría con ese nombre en este nivel.";
  const deferred = () => {
    let resolve!: (v: unknown) => void;
    let reject!: (e: unknown) => void;
    const promise = new Promise((res, rej) => ((resolve = res), (reject = rej)));
    return { promise, resolve, reject };
  };

  it("F34: a delete whose merge target is gone keeps the dialog open with the field message", async () => {
    api.category.delete.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { mergeIntoId: "errors.field.notFound" }));
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await d.findByText("Ya no existe; elige otra opción")).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it("F37: after a failed rename, a click on Nueva categoría commits no more and focus stays in the dialog", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    fireEvent.keyDown(rename("Transporte", "Comida"), { key: "Enter" });
    await screen.findByText(DUPLICATE);
    const nb = screen.getByRole("button", { name: "Nueva categoría" });
    act(() => nb.focus());
    fireEvent.click(nb);
    const dialog = await screen.findByRole("dialog", { name: "Nueva categoría" });
    await act(() => new Promise((r) => setTimeout(r, 200)));
    expect(api.category.update).toHaveBeenCalledTimes(1);
    expect(dialog.contains(document.activeElement)).toBe(true);
  });

  it("F38: a parent that leaves the list while Nueva categoría is open is shown as reset and not sent", async () => {
    api.category.create.mockResolvedValue({ id: "n", parentId: null, kind: "expense", name: "Frutas", icon: null, isArchived: false, sortOrder: 9 });
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    fireEvent.click(within(rowOf("Comida")).getByRole("button", { name: "Nueva subcategoría en Comida" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveTextContent("Comida");
    await act(async () => qc.setQueryData(["categories", "tree", "all"], fixture().map((n) => (n.id === "c" ? { ...n, isArchived: true } : n))));
    await waitFor(() => expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveTextContent("Nivel superior (grupo)"));
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Frutas" } });
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(api.category.create).toHaveBeenCalledWith(expect.objectContaining({ parentId: null })));
  });

  it("F39: a dialog cannot be cancelled while its submit is in flight", async () => {
    const c = deferred();
    api.category.create.mockImplementationOnce(() => c.promise);
    renderApp("/categories");
    await grid();
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const dialog = await screen.findByRole("dialog", { name: "Nueva categoría" });
    const d = within(dialog);
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Frutas" } });
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(api.category.create).toHaveBeenCalled());
    const cancel = d.getByRole("button", { name: "Cancelar" });
    expect(cancel).toHaveAttribute("aria-disabled", "true"); // R4, DEC-1005: it keeps focus, so never native `disabled`
    act(() => cancel.focus());
    fireEvent.click(cancel);
    expect(cancel).toHaveFocus();
    fireEvent.keyDown(dialog, { key: "Escape" });
    expect(screen.getByRole("dialog", { name: "Nueva categoría" })).toBeInTheDocument();
    await act(async () => c.reject(new ApiError("CONFLICT", "x")));
    expect(await d.findByText("Esto entra en conflicto con datos existentes.")).toBeInTheDocument();
  });

  it("F40: an action answering NOT_FOUND refetches the tree", async () => {
    api.category.archive.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    renderApp("/categories");
    await grid();
    const calls = api.category.tree.mock.calls.length;
    await menuItem("Transporte", "Archivar");
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(calls));
  });

  it("F41: an archive that resolves after a kind switch does not move focus", async () => {
    const a = deferred();
    api.category.archive.mockImplementationOnce(() => a.promise);
    api.category.tree.mockResolvedValue([node("a", "Alfa"), node("s", "Sueldo", [], { kind: "income" })]);
    renderApp("/categories");
    await grid();
    await menuItem("Alfa", "Archivar");
    const ingresos = screen.getByRole("radio", { name: "Ingresos" });
    fireEvent.click(ingresos);
    act(() => ingresos.focus());
    api.category.tree.mockResolvedValue([node("a", "Alfa", [], { isArchived: true }), node("s", "Sueldo", [], { kind: "income" })]);
    await act(async () => a.resolve({}));
    await act(() => new Promise((r) => setTimeout(r, 50)));
    expect(ingresos).toHaveFocus();
  });

  it("F42: while a rename is being saved its text cannot change", async () => {
    const x = deferred();
    api.category.update.mockImplementationOnce(() => x.promise);
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "A");
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(input).toHaveAttribute("readonly"));
    await act(async () => x.reject(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" })));
    await waitFor(() => expect(input).not.toHaveAttribute("readonly"));
  });

  it("F43: a refetch answering NOT_IMPLEMENTED keeps the cached tree and Nueva categoría", async () => {
    api.category.archive.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    api.category.tree.mockRejectedValue(notImplemented("category_tree"));
    await menuItem("Transporte", "Archivar");
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(1));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Nueva categoría" })).toBeEnabled();
  });

  it("F44: after a keyboard move whose refetch fails, the next ⌥↓ sends nothing", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    api.category.tree.mockRejectedValue(new ApiError("TRANSPORT", "x"));
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(1));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    fireEvent.keyDown(rowOf("Comida"), { key: "ArrowDown", altKey: true });
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(api.category.move).toHaveBeenCalledTimes(1);
  });

  it("F45: when the picked position's sibling leaves the list, Mover says so and sends nothing", async () => {
    api.category.move.mockResolvedValue({});
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    await menuItem("Transporte", "Mover…");
    const d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    await pick(d, "Dentro de", /^Comida$/);
    const position = d.getByRole("combobox", { name: "Posición" }) as HTMLSelectElement;
    fireEvent.change(position, {
      target: { value: [...position.options].find((o) => o.textContent === "Después de Supermercado")!.value },
    });
    await act(async () =>
      qc.setQueryData(["categories", "tree", "all"], [node("c", "Comida", [node("c2", "Delivery")]), ...fixture().slice(1)]),
    );
    expect(await d.findByText("Ya no existe; elige otra opción")).toBeInTheDocument();
    expect(position).toHaveAttribute("aria-invalid", "true");
    expect(position.selectedOptions[0]?.textContent).toBe(""); // no position shown (F66)
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await act(async () => {});
    expect(api.category.move).not.toHaveBeenCalled();
  });

  it("F46: picking a Mover a target clears the in-use message", async () => {
    api.category.delete.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { mergeIntoId: "errors.field.mergeRequired" }));
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    const combo = d.getByRole("combobox", { name: "Mover a" });
    await waitFor(() => expect(combo).toHaveAttribute("aria-invalid", "true"));
    await pick(d, "Mover a", /^Comida$/);
    expect(combo).not.toHaveAttribute("aria-invalid");
  });

  it("F48: create inside a collapsed parent expands that parent itself and focuses the new row", async () => {
    api.category.create.mockResolvedValue({ id: "n", parentId: "c", kind: "expense", name: "Frutas", icon: null, isArchived: false, sortOrder: 2 });
    renderApp("/categories");
    await grid();
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowLeft" }); // collapse Comida
    fireEvent.click(screen.getByRole("button", { name: "Nueva categoría" }));
    const d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    await pick(d, "Dentro de", /^Comida$/);
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Frutas" } });
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado"), node("c2", "Delivery", [], { sortOrder: 1 }), node("n", "Frutas", [], { sortOrder: 2 })]),
      ...fixture().slice(1),
    ]);
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await waitFor(() => expect(focusIsIn("Frutas")).toBe(true));
  });

  it("F48: Mover into a collapsed parent expands it and focuses the moved row", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowLeft" });
    await menuItem("Transporte", "Mover…");
    const d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    await pick(d, "Dentro de", /^Comida$/);
    api.category.tree.mockResolvedValue([
      node("c", "Comida", [node("c1", "Supermercado"), node("c2", "Delivery", [], { sortOrder: 1 }), node("t", "Transporte", [], { sortOrder: 2 })]),
      ...fixture().slice(1, 2),
      node("s", "Sueldo", [], { kind: "income" }),
    ]);
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(focusIsIn("Transporte")).toBe(true));
    expect(rowOf("Comida")).toHaveAttribute("aria-expanded", "true");
  });
});

describe("U1 Categories page — rename results and pickers (DEC-57, DEC-58, X-29)", () => {
  const rename = (row: string, value: string) => {
    fireEvent.click(within(rowOf(row)).getByRole("button", { name: `Renombrar ${row}` }));
    const input = screen.getByRole("textbox", { name: `Renombrar ${row}` });
    fireEvent.change(input, { target: { value } });
    return input;
  };
  const DUPLICATE = "Ya existe una categoría con ese nombre en este nivel.";
  const deferred = () => {
    let resolve!: (v: unknown) => void;
    let reject!: (e: unknown) => void;
    const promise = new Promise((res, rej) => ((resolve = res), (reject = rej)));
    return { promise, resolve, reject };
  };
  const archivedIn = (id: string) => fixture().map((n) => (n.id === id ? { ...n, isArchived: true } : n));

  it("rename while saving: Esc, typing and another row's Pencil do nothing until Rust answers", async () => {
    const x = deferred();
    api.category.update.mockImplementationOnce(() => x.promise).mockResolvedValue({});
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Viajes");
    fireEvent.keyDown(input, { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledTimes(1));
    expect(input).toHaveAttribute("readonly");
    expect(input).toHaveAttribute("aria-busy", "true");
    fireEvent.keyDown(input, { key: "Escape" });
    expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);
    fireEvent.keyDown(input, { key: "Enter" });
    fireEvent.click(within(rowOf("Comida")).getByRole("button", { name: "Renombrar Comida" }));
    fireEvent.keyDown(screen.getByRole("rowheader", { name: "Comida" }), { key: "Enter" });
    expect(screen.queryByRole("textbox", { name: "Renombrar Comida" })).toBeNull();
    expect(api.category.update).toHaveBeenCalledTimes(1);
    await act(async () => x.resolve({}));
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Renombrar Transporte" })).toBeNull());
    // Once Rust has answered, a rename can start again.
    fireEvent.click(within(rowOf("Comida")).getByRole("button", { name: "Renombrar Comida" }));
    expect(screen.getByRole("textbox", { name: "Renombrar Comida" })).toBeInTheDocument();
    expect(api.category.update).toHaveBeenCalledTimes(1);
  });

  it("rename result focus: after Enter the name cell; after a blur commit, saved or unchanged, wherever the user put it", async () => {
    api.category.update.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    fireEvent.keyDown(rename("Transporte", "Viajes"), { key: "Enter" });
    await waitFor(() => expect(screen.getByRole("rowheader", { name: /^Transporte/ })).toHaveFocus());

    const toggle = page().getByRole("button", { name: "Mostrar archivadas" });
    const saved = rename("Comida", "Comidas");
    act(() => saved.focus());
    act(() => toggle.focus());
    await waitFor(() => expect(api.category.update).toHaveBeenCalledWith({ id: "c", name: "Comidas" }));
    await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
    await act(async () => {});
    expect(toggle).toHaveFocus();

    const unchanged = rename("Comida", "Comida");
    act(() => unchanged.focus());
    act(() => toggle.focus());
    await waitFor(() => expect(screen.queryByRole("textbox")).toBeNull());
    await act(async () => {});
    expect(toggle).toHaveFocus();
    expect(api.category.update).toHaveBeenCalledTimes(2);
  });

  it("rename result for a row no longer shown: VALIDATION is a toast.error, nothing reopens and focus stays", async () => {
    const x = deferred();
    api.category.update.mockImplementationOnce(() => x.promise);
    renderApp("/categories");
    await grid();
    fireEvent.keyDown(rename("Transporte", "Comida"), { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledTimes(1));
    const ingresos = screen.getByRole("radio", { name: "Ingresos" });
    act(() => ingresos.focus());
    fireEvent.click(ingresos);
    await act(async () => x.reject(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" })));
    const text = await screen.findByText(DUPLICATE, { selector: "[data-sonner-toast] *" });
    expect(text.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
    expect(ingresos).toHaveFocus();
    fireEvent.click(screen.getByRole("radio", { name: "Gastos" }));
    await grid();
    expect(screen.queryByRole("textbox")).toBeNull();
  });

  it("leaving a failed rename: Enter with the same text sends nothing; leaving it closes it like Esc and the grid keys work (DEC-58)", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    const comida = rowOf("Comida");
    const input = rename("Transporte", "Comida");
    fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText(DUPLICATE);
    fireEvent.keyDown(input, { key: "Enter" });
    await act(async () => {});
    expect(api.category.update).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);
    expect(screen.getByText(DUPLICATE)).toBeInTheDocument();
    // Edited and reverted to the failed text: Enter sends nothing and shows the error again.
    fireEvent.change(input, { target: { value: "Comidas" } });
    expect(screen.queryByText(DUPLICATE)).toBeNull();
    fireEvent.change(input, { target: { value: "Comida" } });
    fireEvent.keyDown(input, { key: "Enter" });
    expect(screen.getByText(DUPLICATE)).toBeInTheDocument();
    expect(input).toHaveAttribute("aria-invalid", "true");
    // Switching apps blurs the input without leaving it: the rename stays open.
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(false);
    fireEvent.blur(input, { relatedTarget: null });
    await act(() => new Promise((r) => setTimeout(r, 0)));
    hasFocus.mockRestore();
    expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);

    act(() => comida.focus());
    await act(async () => {});
    expect(screen.queryByRole("textbox", { name: "Renombrar Transporte" })).toBeNull();
    expect(screen.getByRole("rowheader", { name: /^Transporte/ })).toBeInTheDocument();
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowDown" });
    expect(comida).not.toHaveFocus();
    expect(api.category.update).toHaveBeenCalledTimes(1);
  });

  it("leaving a failed rename by a click on the page's blank area closes it like Esc (DEC-58)", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Comida");
    fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText(DUPLICATE);
    // The click moves focus to the page body while the window keeps it.
    const hasFocus = vi.spyOn(document, "hasFocus").mockReturnValue(true);
    act(() => input.blur());
    await act(() => new Promise((r) => setTimeout(r, 0)));
    hasFocus.mockRestore();
    expect(screen.queryByRole("textbox", { name: "Renombrar Transporte" })).toBeNull();
    expect(screen.getByRole("rowheader", { name: /^Transporte/ })).toBeInTheDocument();
    expect(api.category.update).toHaveBeenCalledTimes(1);
  });

  it("pickers whose choice leaves the list read as empty and send that, in Mover… and Eliminar…", async () => {
    api.category.move.mockResolvedValue({});
    api.category.delete.mockResolvedValue(undefined);
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();

    await menuItem("Transporte", "Mover…");
    let d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    await pick(d, "Dentro de", /^Comida$/);
    await act(async () => qc.setQueryData(["categories", "tree", "all"], archivedIn("c")));
    await waitFor(() => expect(d.getByRole("combobox", { name: "Dentro de" })).toHaveTextContent("Nivel superior (grupo)"));
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(api.category.move).toHaveBeenCalledWith({ id: "t", parentId: null, index: 2 }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    await act(async () => qc.setQueryData(["categories", "tree", "all"], fixture()));
    await menuItem("Transporte", "Eliminar…");
    d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    await pick(d, "Mover a", /^Comida$/);
    await act(async () => qc.setQueryData(["categories", "tree", "all"], archivedIn("c")));
    await waitFor(() => expect(d.getByRole("combobox", { name: "Mover a" })).not.toHaveTextContent("Comida"));
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(api.category.delete).toHaveBeenCalledWith({ id: "t", mergeIntoId: null }));
  });

  it("X-29: a merge target archived meanwhile shows «Está archivada; elige otra opción» under Mover a and keeps the dialog", async () => {
    api.category.delete.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { mergeIntoId: "errors.field.archived" }));
    renderApp("/categories");
    await grid();
    await menuItem("Transporte", "Eliminar…");
    const d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    await pick(d, "Mover a", /^Comida$/);
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    expect(await d.findByText("Está archivada; elige otra opción")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Mover a" })).toHaveAttribute("aria-invalid", "true");
    expect(screen.getByRole("dialog")).toBeInTheDocument();
  });

  it.each([
    ["Mover…", /Mover/, "Mover", "move"],
    ["Eliminar…", /Eliminar/, "Eliminar", "delete"],
    ["Nueva categoría", /Nueva categoría/, "Crear", "create"],
  ] as const)("no dialog closes while its submit is in flight: %s", async (open, title, submit, command) => {
    const x = deferred();
    api.category[command].mockImplementationOnce(() => x.promise as never);
    renderApp("/categories");
    await grid();
    if (open === "Nueva categoría") fireEvent.click(page().getByRole("button", { name: open }));
    else await menuItem("Transporte", open);
    const dialog = await screen.findByRole("dialog", { name: title });
    const d = within(dialog);
    if (command === "create") fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Frutas" } });
    fireEvent.click(d.getByRole("button", { name: submit }));
    await waitFor(() => expect(api.category[command]).toHaveBeenCalled());
    const cancel = d.getByRole("button", { name: "Cancelar" });
    expect(cancel).toHaveAttribute("aria-disabled", "true"); // R4, DEC-1005: it keeps focus, so never native `disabled`
    act(() => cancel.focus());
    fireEvent.click(cancel);
    expect(cancel).toHaveFocus();
    fireEvent.keyDown(dialog, { key: "Escape" });
    fireEvent.pointerDown(document.body);
    expect(screen.getByRole("dialog", { name: title })).toBe(dialog);
    await act(async () => x.reject(new ApiError("CONFLICT", "x")));
  });

  it("any write answering NOT_FOUND refetches the tree; a fieldless delete NOT_FOUND closes, toasts and puts focus as on success", async () => {
    renderApp("/categories");
    await grid();
    const calls = () => api.category.tree.mock.calls.length;

    api.category.create.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { parentId: "errors.field.notFound" }));
    fireEvent.click(page().getByRole("button", { name: "Nueva categoría" }));
    let d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    fireEvent.change(d.getByLabelText("Nombre"), { target: { value: "Frutas" } });
    let before = calls();
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    expect(await d.findByText("Ya no existe; elige otra opción")).toBeInTheDocument();
    await waitFor(() => expect(calls()).toBeGreaterThan(before));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    api.category.move.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    await menuItem("Transporte", "Mover…");
    d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    before = calls();
    fireEvent.click(d.getByRole("button", { name: "Mover" }));
    await waitFor(() => expect(calls()).toBeGreaterThan(before));
    expect(screen.getByRole("dialog", { name: /Mover/ })).toBeInTheDocument();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());

    api.category.delete.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    api.category.tree.mockResolvedValue(fixture().filter((n) => n.id !== "t"));
    await menuItem("Transporte", "Eliminar…");
    d = within(await screen.findByRole("dialog", { name: "Eliminar «Transporte»" }));
    before = calls();
    fireEvent.click(d.getByRole("button", { name: "Eliminar" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    await waitFor(() => expect(calls()).toBeGreaterThan(before));
    const text = await screen.findByText("No encontramos lo que buscabas. Recarga e intenta de nuevo.", { selector: "[data-sonner-toast] *" });
    expect(text.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
    await waitFor(() => expect(rowOf("Delivery")).toHaveFocus()); // the previous row, as on success
  });

  it("a keyboard move whose refetch fails says so, and focus never falls to the body after archive, move or delete", async () => {
    api.category.move.mockResolvedValue({});
    renderApp("/categories");
    await grid();
    api.category.tree.mockRejectedValueOnce(new ApiError("TRANSPORT", "x"));
    const comida = rowOf("Comida");
    act(() => comida.focus());
    fireEvent.keyDown(comida, { key: "ArrowDown", altKey: true });
    await waitFor(() => expect(api.category.move).toHaveBeenCalledTimes(1));
    const failed = await screen.findByText("No pudimos conectar con el núcleo. Intenta de nuevo.", { selector: "[data-sonner-toast] *" });
    expect(failed.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
    fireEvent.keyDown(rowOf("Comida"), { key: "ArrowDown", altKey: true });
    await act(async () => {});
    expect(api.category.move).toHaveBeenCalledTimes(1);
    expect(document.activeElement).not.toBe(document.body);

    // Two archives in flight, answered in reverse order.
    const a = deferred();
    const b = deferred();
    api.category.archive.mockImplementationOnce(() => a.promise).mockImplementationOnce(() => b.promise);
    api.category.tree.mockResolvedValue(fixture({ transporte: true }));
    await menuItem("Comida", "Archivar");
    await menuItem("Transporte", "Archivar");
    api.category.tree.mockResolvedValue(fixture({ transporte: true }).map((n) => (n.id === "c" ? { ...n, isArchived: true } : n)));
    await act(async () => b.resolve({}));
    await act(async () => a.resolve({}));
    await act(async () => {});
    // No expense row is left: focus settles on "Nueva categoría".
    await waitFor(() => expect(page().getByRole("button", { name: "Nueva categoría" })).toHaveFocus());
  });

  it("F1: a failed blur rename whose click opened a dialog says its error as a toast and closes", async () => {
    const x = deferred();
    api.category.update.mockImplementationOnce(() => x.promise);
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Comida");
    act(() => input.focus());
    const nb = page().getByRole("button", { name: "Nueva categoría" });
    act(() => nb.focus());
    fireEvent.click(nb);
    const dialog = await screen.findByRole("dialog", { name: "Nueva categoría" });
    await act(async () => x.reject(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" })));
    const text = await screen.findByText(DUPLICATE, { selector: "[data-sonner-toast] *" });
    expect(text.closest("[data-sonner-toast]")).toHaveAttribute("data-type", "error");
    expect(screen.queryByRole("textbox", { name: "Renombrar Transporte" })).toBeNull();
    expect(dialog).toContainElement(document.activeElement as HTMLElement);
  });

  it("F3: a rename result for a row a refetch hid moves no focus", async () => {
    const x = deferred();
    api.category.update.mockImplementationOnce(() => x.promise);
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    fireEvent.keyDown(rename("Transporte", "Viajes"), { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledTimes(1));
    await act(async () => qc.setQueryData(["categories", "tree", "all"], fixture({ transporte: true })));
    await waitFor(() => expect(screen.queryByRole("rowheader", { name: /^Transporte/ })).toBeNull());
    const before = document.activeElement;
    const fetches = api.category.tree.mock.calls.length;
    await act(async () => x.resolve({}));
    // The success's refetch has answered and rendered before focus is read (X-31).
    await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(fetches));
    await waitFor(() => expect(qc.isFetching()).toBe(0));
    await act(async () => {});
    expect(page().getByRole("button", { name: "Nueva categoría" })).not.toHaveFocus();
    expect(document.activeElement).toBe(before);
  });

  it("X-114: a rename result landing as a refetch hides the row moves no focus when the row returns", async () => {
    const x = deferred();
    api.category.update.mockImplementationOnce(() => x.promise);
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    const row = rowOf("Transporte");
    fireEvent.keyDown(rename("Transporte", "Viajes"), { key: "Enter" });
    await waitFor(() => expect(api.category.update).toHaveBeenCalledTimes(1));
    const fetches = api.category.tree.mock.calls.length;
    // Rust answers in the commit that takes the row away, before the page's effects have run.
    const removed = new MutationObserver(() => {
      if (!row.isConnected) x.resolve({});
    });
    removed.observe(document.body, { childList: true, subtree: true });
    try {
      act(() => void qc.setQueryData(["categories", "tree", "all"], fixture({ transporte: true })));
      await waitFor(() => expect(api.category.tree.mock.calls.length).toBeGreaterThan(fetches));
      await waitFor(() => expect(rowOf("Transporte")).toBeInTheDocument());
      await waitFor(() => expect(qc.isFetching()).toBe(0));
      await act(async () => {});
      expect(document.body).toHaveFocus();
    } finally {
      removed.disconnect();
    }
  });

  it("F19: switching apps keeps a failed rename open whichever order the engine reports the window's focus loss and the blur", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    renderApp("/categories");
    await grid();
    const input = rename("Transporte", "Comida");
    fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText(DUPLICATE);
    expect(input).toHaveFocus();
    const tick = () => act(() => new Promise((r) => setTimeout(r, 0)));
    const hasFocus = vi.spyOn(document, "hasFocus");
    try {
      // The input stays the active element: a window blur, whatever the document's focus says.
      hasFocus.mockReturnValue(true);
      fireEvent.blur(input, { relatedTarget: null });
      await tick();
      expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);
      // The window still has focus when the blur fires and loses it right after; the input
      // stays the active element.
      hasFocus.mockReturnValue(true);
      fireEvent.blur(input, { relatedTarget: null });
      hasFocus.mockReturnValue(false);
      await tick();
      expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);
      // The engine moves the active element to the body at the blur and reports the window's
      // focus loss only after it: deciding at the blur would close it; the deferred check sees
      // the window without focus (F19).
      act(() => input.focus());
      hasFocus.mockReturnValue(true);
      act(() => input.blur());
      for (let i = 0; i < 5; i++) await Promise.resolve(); // microtasks only, before the window's focus loss (a later task)
      hasFocus.mockReturnValue(false);
      await tick();
      expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);
      // The engine drops the active element as well: the window's lost focus still says so.
      act(() => input.focus());
      act(() => input.blur());
      await tick();
      expect(screen.getByRole("textbox", { name: "Renombrar Transporte" })).toBe(input);
      // Back in the app, a click on the page's blank area leaves it (DEC-58).
      act(() => input.focus());
      hasFocus.mockReturnValue(true);
      act(() => input.blur());
      await tick();
      expect(screen.queryByRole("textbox", { name: "Renombrar Transporte" })).toBeNull();
    } finally {
      hasFocus.mockRestore();
    }
    expect(api.category.update).toHaveBeenCalledTimes(1);
  });

  it("F21: cancelling a dialog gives focus back to the row it opened from, else Nueva categoría, never the page body", async () => {
    api.category.update.mockRejectedValue(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" }));
    const qc = testQueryClient();
    renderApp("/categories", qc);
    await grid();
    const newButton = () => page().getByRole("button", { name: "Nueva categoría" });
    const closed = async () => {
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
      await act(() => new Promise((r) => setTimeout(r, 0)));
    };
    // A failed rename, then a click on Nueva categoría that doesn't focus the button (WebKit):
    // the dialog takes focus from the input, which closes the rename. Esc.
    const input = rename("Transporte", "Comida");
    fireEvent.keyDown(input, { key: "Enter" });
    await screen.findByText(DUPLICATE);
    fireEvent.click(newButton());
    await screen.findByRole("dialog", { name: "Nueva categoría" });
    await waitFor(() => expect(screen.queryByRole("textbox", { name: "Renombrar Transporte" })).toBeNull());
    fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    await closed();
    expect(newButton()).toHaveFocus();

    // From a row's Plus: Cancelar puts focus on that row.
    fireEvent.click(within(rowOf("Comida")).getByRole("button", { name: "Nueva subcategoría en Comida" }));
    let d = within(await screen.findByRole("dialog", { name: "Nueva categoría" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await closed();
    expect(rowOf("Comida")).toHaveFocus();

    // Eliminar…: Esc.
    await menuItem("Transporte", "Eliminar…");
    await screen.findByRole("dialog", { name: "Eliminar «Transporte»" });
    fireEvent.keyDown(document.activeElement as Element, { key: "Escape" });
    await closed();
    expect(rowOf("Transporte")).toHaveFocus();

    // Mover…: a click outside. The press's mousedown moving focus to the body (a real engine's
    // default action) comes after the dismissal and before the focus lands (F15).
    await menuItem("Transporte", "Mover…");
    await screen.findByRole("dialog", { name: /Mover/ });
    await act(() => new Promise((r) => setTimeout(r, 0))); // Radix listens for outside presses a tick after opening
    const overlay = document.querySelector('[data-slot="dialog-overlay"]') as HTMLElement;
    fireEvent.pointerDown(overlay, { pointerType: "mouse" });
    for (let i = 0; i < 5; i++) await Promise.resolve(); // microtasks only, before the press's mousedown
    act(() => (document.activeElement as HTMLElement | null)?.blur());
    await closed();
    expect(rowOf("Transporte")).toHaveFocus();

    // The row left the list while the dialog was open: Nueva categoría.
    await menuItem("Transporte", "Mover…");
    d = within(await screen.findByRole("dialog", { name: /Mover/ }));
    await act(async () => qc.setQueryData(["categories", "tree", "all"], fixture({ transporte: true })));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await closed();
    await waitFor(() => expect(newButton()).toHaveFocus());
  });
});
