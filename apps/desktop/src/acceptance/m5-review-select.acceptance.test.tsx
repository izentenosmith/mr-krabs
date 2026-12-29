// REQ-516, criteria 10–13 of `.workflow/brief.md` (U2): the names the file brings and choosing several rows.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { profile } from "./m5-import-fixtures";
import { answer, api, bare, db, deferred, doubtful, ID, load, resetReview, review, row, unknown } from "./m5-review-fixtures";
import { button, check, checkAll, dialog, dialogGone, filter, focused, grid, layOut, openRow, openTable, pickCategory, pickIn, press, primary, rowOf, save } from "./m5-review-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-review-fixtures")).api,
  transport: "http",
}));

const settle = () => act(() => new Promise<void>((r) => setTimeout(r, 60)));

beforeEach(() => {
  resetReview((code, fields) => new ApiError(code as "NOT_FOUND", "x", fields));
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const heading = (n: number) => `Categorías del archivo que no reconocemos (${n})`;
const picker = (name: string) => screen.findByRole("combobox", { name: `Categoría para ${name}` });
const names = [unknown("Super", 14), unknown("Varios", 14, 2), unknown("Taxi", 1)];

describe("C10: names the app doesn't know", () => {
  it("lists each with its rows, and closes", async () => {
    load([bare(9, "KIOSCO")], {}, names);
    await openTable();
    const head = await button(heading(3));
    expect(head).toHaveAttribute("aria-expanded", "true");
    for (const text of ["14 filas", "14 cargos y 2 abonos", "1 fila"]) expect(screen.getByText(text)).toBeInTheDocument();
    fireEvent.click(head);
    expect(head).toHaveAttribute("aria-expanded", "false");
    expect(screen.queryByText("14 filas")).not.toBeInTheDocument();
  });

  it("draws only the ones in view when they are many", async () => {
    const many = Array.from({ length: 2_000 }, (_, i) => unknown(`Rubro ${i}`, 1));
    load([bare(9, "KIOSCO")], {}, many);
    await openTable();
    await button(heading(2_000).replace("2000", "2.000"));
    const first = await picker("Rubro 0");
    expect(screen.getAllByRole("combobox", { name: /^Categoría para Rubro/ }).length).toBeLessThan(60);
    expect(first.closest("li")).toHaveAttribute("aria-setsize", "2000");
    expect(first.closest("li")).toHaveAttribute("aria-posinset", "1");
    await pickIn(first, "Supermercado");
    await focused(() => screen.getByRole("combobox", { name: "Categoría para Rubro 1" }));
  });

  it("sends the choice for the sides it still has, and moves on to the next name", async () => {
    load([bare(9, "KIOSCO")], {}, names);
    await openTable();
    await pickIn(await picker("Super"), "Supermercado");
    await waitFor(() =>
      expect(api.import.resolveCategory).toHaveBeenCalledWith({ batchId: ID, name: "Super", appliesTo: "charges", target: { type: "category", categoryId: "c-food" } }),
    );
    await button(heading(2));
    await focused(() => screen.getByRole("combobox", { name: "Categoría para Varios" }));
    await pickIn(await picker("Varios"), "Ropa");
    await waitFor(() => expect(api.import.resolveCategory).toHaveBeenLastCalledWith(expect.objectContaining({ name: "Varios", appliesTo: "both" })));
    await focused(() => screen.getByRole("combobox", { name: "Categoría para Taxi" }));
    await pickIn(await picker("Taxi"), "Salud");
    await waitFor(() => expect(screen.getAllByRole("status").some((s) => s.textContent?.includes("Todas las categorías están asociadas."))).toBe(true));
    expect(screen.queryByText(/que no reconocemos/)).not.toBeInTheDocument();
    await focused(() => within(screen.getByRole("main")).getByRole("radio", { checked: true }));
  });

  it("keeps a name with the side that is left, as Rust answers", async () => {
    load([bare(9, "KIOSCO")], {}, [unknown("Varios", 14, 2)]);
    api.import.resolveCategory.mockImplementationOnce(() => {
      api.import.unknownCategories.mockResolvedValue([unknown("Varios", 14)]);
      return Promise.resolve(answer(2));
    });
    await openTable();
    await pickIn(await picker("Varios"), "Sueldo");
    expect(await screen.findByText("14 filas")).toBeInTheDocument();
    expect(await button(heading(1))).toBeInTheDocument();
  });

  it("says that they serve only this import when Rust doesn't remember them, and only then", async () => {
    const text = "Sirven solo para esta importación: el formato es del hogar y la cuenta no se comparte completa.";
    db.profiles = [profile("p-1", "Banco Prueba")]; // with its format gone, the text is another (F106)
    load([bare(9, "KIOSCO")], {}, [unknown("Super", 14, 0, { isRemembered: false })]);
    const first = await openTable();
    expect(await screen.findByText(text)).toBeInTheDocument();
    first.unmount();
    load([bare(9, "KIOSCO")], {}, names);
    await openTable();
    await button(heading(3));
    expect(screen.queryByText(text)).not.toBeInTheDocument();
  });

  it("isn't there with every name known", async () => {
    load([row(9, "CINE")], {}, [unknown("Super", 1)]);
    const first = await openTable();
    await button(heading(1));
    first.unmount();
    load([row(9, "CINE")]);
    await openTable();
    expect(screen.queryByText(/que no reconocemos/)).not.toBeInTheDocument();
  });
});

describe("C11: creating one from here", () => {
  it("opens with the name and Rust's kind, which can change, and uses it at once", async () => {
    load([bare(9, "KIOSCO")], {}, [unknown("Intereses", 0, 3, { suggestedKind: "income" }), unknown("Taxi", 1)]);
    api.category.create.mockImplementation((input: { name: string; kind: string }) =>
      Promise.resolve({ id: "c-made", parentId: null, kind: input.kind, name: input.name, icon: null, isArchived: false, sortOrder: 9 }),
    );
    await openTable();
    await press("Crear categoría para Intereses");
    const d = await dialog("Nueva categoría");
    expect(d.getByLabelText("Nombre")).toHaveValue("Intereses");
    expect(d.getByRole("radio", { name: "Ingreso" })).toBeChecked();
    fireEvent.click(d.getByRole("radio", { name: "Gasto" }));
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await dialogGone();
    expect(api.category.create).toHaveBeenCalledWith({ name: "Intereses", kind: "expense", parentId: null });
    await waitFor(() =>
      expect(api.import.resolveCategory).toHaveBeenCalledWith({ batchId: ID, name: "Intereses", appliesTo: "credits", target: { type: "category", categoryId: "c-made" } }),
    );
    await focused(() => screen.getByRole("combobox", { name: "Categoría para Taxi" }));
  });

  it("a name with charges only takes an expense category, chosen or created; the others, both kinds", async () => {
    load([bare(9, "KIOSCO")], {}, names);
    await openTable();
    const offers = async (name: string) => {
      fireEvent.click(await picker(name));
      const list = within(await screen.findByRole("listbox"));
      const has = [list.queryByRole("option", { name: "Ropa" }) !== null, list.queryByRole("option", { name: "Sueldo" }) !== null];
      fireEvent.click(await picker(name));
      await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
      return has;
    };
    expect(await offers("Taxi")).toEqual([true, false]);
    expect(await offers("Varios")).toEqual([true, true]);
    await press("Crear categoría para Taxi");
    const d = await dialog("Nueva categoría");
    expect(d.queryByRole("radio")).not.toBeInTheDocument();
    expect(d.getByText(/Gasto/)).toBeInTheDocument();
    api.category.create.mockResolvedValue({ id: "c-made" });
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await dialogGone();
    expect(api.category.create).toHaveBeenCalledWith({ name: "Taxi", kind: "expense", parentId: null });
  });

  it("cancelled, changes nothing and returns to its button", async () => {
    load([bare(9, "KIOSCO")], {}, names);
    await openTable();
    await press("Crear categoría para Super");
    fireEvent.click((await dialog("Nueva categoría")).getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.category.create).not.toHaveBeenCalled();
    await focused(() => screen.getByRole("button", { name: "Crear categoría para Super" }));
  });
});

const three = [row(9, "CINE"), row(10, "FERIA"), row(11, "BAZAR")];
const omitted = { choice: { type: "skip" } };

describe("C12: selecting", () => {
  it("puts the bar in the filters' place, with its count, and gives them back", async () => {
    load(three);
    await openTable();
    await check("CINE");
    expect(await screen.findByText("1 seleccionada")).toBeInTheDocument();
    expect(screen.queryByRole("radio", { name: /^Todas/ })).not.toBeInTheDocument();
    await check("BAZAR");
    expect(await screen.findByText("2 seleccionadas")).toBeInTheDocument();
    await press("Quitar selección");
    expect(await filter("Todas")).toHaveFocus();
    expect(screen.queryByText(/seleccionada/)).not.toBeInTheDocument();
  });

  it("selects the whole filter without loading it, less the ones unticked", async () => {
    load(Array.from({ length: 1200 }, (_, i) => row(i + 1, `COMPRA ${i + 1}`)));
    await openTable();
    await rowOf("COMPRA 2");
    const reads = api.import.rows.mock.calls.length;
    await checkAll();
    expect(await screen.findByText("1.200 seleccionadas")).toBeInTheDocument();
    await check("COMPRA 2");
    expect(await screen.findByText("1.199 seleccionadas")).toBeInTheDocument();
    expect(api.import.rows.mock.calls.length).toBe(reads);
    await press("Omitir");
    await waitFor(() =>
      expect(api.import.updateRows).toHaveBeenCalledWith({ batchId: ID, rows: { type: "filter", filter: "all", exceptIds: ["r-2"] }, patch: omitted }),
    );
  });

  it("⌘A selects the filter and Space one row, from the table", async () => {
    load([...three, bare(12, "KIOSCO")]);
    await openTable("?filter=unresolved");
    const kiosk = await rowOf("KIOSCO");
    act(() => kiosk.focus());
    fireEvent.keyDown(kiosk, { key: " " });
    expect(await screen.findByText("1 seleccionada")).toBeInTheDocument();
    fireEvent.keyDown(kiosk, { key: " " });
    fireEvent.click(await filter("Todas"));
    const cinema = await rowOf("CINE");
    act(() => cinema.focus());
    fireEvent.keyDown(cinema, { key: "a", metaKey: true });
    expect(await screen.findByText("4 seleccionadas")).toBeInTheDocument();
  });
});

describe("C12: a selection is always within one filter", () => {
  const some = [...["AHORRO", "FONDO"].map((text, i) => row(9 + i, text, { decision: "transfer", transferAccountId: "a-save" })), row(11, "CINE"), bare(12, "KIOSCO")];
  const none = () => waitFor(() => expect(screen.queryByText(/seleccionada/)).not.toBeInTheDocument());
  const unticked = async (...texts: string[]) => {
    for (const text of texts) expect(await screen.findByRole("checkbox", { name: `Seleccionar ${text}` })).not.toBeChecked();
  };

  it("a press on the primary that shows another filter leaves nothing ticked, there or back", async () => {
    load(some);
    await openTable("?filter=transfers");
    await checkAll();
    await screen.findByText("2 seleccionadas");
    fireEvent.click(await primary());
    await focused(() => within(screen.getByRole("treegrid")).getByText("KIOSCO").closest<HTMLElement>('[role="row"]')!);
    await none();
    await unticked("AHORRO", "CINE", "KIOSCO");
    fireEvent.click(await filter("Transferencias"));
    await waitFor(() => expect(screen.queryByText("CINE")).not.toBeInTheDocument());
    await unticked("AHORRO", "FONDO");
    await none();
  });

  it("with every row unticked nothing is selected, and the next filter has nothing ticked", async () => {
    load(some);
    await openTable("?filter=transfers");
    await checkAll();
    await check("AHORRO");
    await check("FONDO");
    fireEvent.click(await filter("Todas"));
    await unticked("AHORRO", "CINE");
    await none();
  });

  it("an unticked row that its filter lets go doesn't count twice", async () => {
    load([bare(9, "CINE"), bare(10, "FERIA"), bare(11, "BAZAR")]);
    await openTable();
    await checkAll();
    await check("CINE");
    const d = await openRow("CINE");
    await pickCategory(d, "Ropa");
    save(d);
    await dialogGone();
    await waitFor(() => expect(within(screen.getByRole("treegrid")).queryByText("CINE")).not.toBeInTheDocument());
    expect(await screen.findByText("2 seleccionadas")).toBeInTheDocument();
    await press("Omitir");
    await waitFor(() => expect(api.import.updateRows).toHaveBeenLastCalledWith({ batchId: ID, rows: { type: "filter", filter: "unresolved", exceptIds: ["r-9"] }, patch: omitted }));
    expect(await screen.findByText("Omitidas 2 filas.")).toBeInTheDocument();
  });
});

describe("C13: acting on several", () => {
  it("«Omitir» omits them, clears the selection and returns to the row", async () => {
    load(three);
    await openTable();
    await check("CINE");
    await check("BAZAR");
    const last = await rowOf("BAZAR");
    act(() => last.focus());
    await press("Omitir");
    await waitFor(() => expect(api.import.updateRows).toHaveBeenCalledWith({ batchId: ID, rows: { type: "ids", ids: ["r-9", "r-11"] }, patch: omitted }));
    await filter("Todas");
    await waitFor(async () => expect(await rowOf("CINE")).toHaveTextContent("Omitir"));
    await focused(() => within(screen.getByRole("treegrid")).getByText("BAZAR").closest<HTMLElement>('[role="row"]')!);
  });

  it.each([
    [2, 0, "Omitidas 2 filas."],
    [1, 1, "Omitida 1 fila. 1 quedó igual."],
    [1, 2, "Omitida 1 fila. 2 quedaron igual."],
  ])("«Omitir» tells that %i changed and %i stayed", async (changed, skipped, text) => {
    load(three);
    await openTable();
    api.import.updateRows.mockResolvedValueOnce({ batch: (await api.import.get(ID)) as unknown, changed, skipped, askedAgain: [] });
    await check("CINE");
    await press("Omitir");
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it.each([
    [2, 0, "Categoría puesta en 2 filas."],
    [1, 1, "Categoría puesta en 1 fila. 1 quedó igual."],
    [0, 2, "Ninguna fila puede llevar esa categoría."],
  ])("«Poner categoría…» tells that %i changed and %i stayed", async (changed, skipped, text) => {
    load([bare(9, "CINE"), doubtful(10, "FERIA")]);
    api.import.updateRows.mockResolvedValueOnce({ batch: (await api.import.get(ID)) as unknown, changed, skipped, askedAgain: [] });
    await openTable();
    await checkAll();
    await press("Poner categoría…");
    const d = await dialog("Poner categoría a 2 filas");
    await pickCategory(d, "Ropa");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await dialogGone();
    expect(api.import.updateRows).toHaveBeenCalledWith({ batchId: ID, rows: { type: "filter", filter: "unresolved", exceptIds: [] }, patch: { categoryId: "c-clothes" } });
    expect(await screen.findByText(text)).toBeInTheDocument();
    expect(screen.queryByText(/seleccionada/)).not.toBeInTheDocument();
  });

  it("«Omitir» tells it in English too", async () => {
    load(three);
    await openTable();
    await check("CINE");
    await act(async () => void (await i18n.changeLanguage("en")));
    api.import.updateRows.mockResolvedValueOnce({ batch: (await api.import.get(ID)) as unknown, changed: 2, skipped: 1, askedAgain: [] });
    await press("Skip");
    expect(await screen.findByText("2 rows skipped. 1 left as it was.")).toBeInTheDocument();
  });

  it("«Poner categoría…» returns to the row that had focus", async () => {
    load(three);
    await openTable("?filter=all");
    await check("CINE");
    const last = await rowOf("BAZAR");
    act(() => last.focus());
    await press("Poner categoría…");
    const d = await dialog("Poner categoría a 1 fila");
    await pickCategory(d, "Ropa");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await dialogGone();
    await focused(() => within(screen.getByRole("treegrid")).getByText("BAZAR").closest<HTMLElement>('[role="row"]')!);
  });

  it("offers both kinds, asks for one, and cancelled returns to its button", async () => {
    load(three);
    await openTable();
    await check("CINE");
    await press("Poner categoría…");
    const d = await dialog("Poner categoría a 1 fila");
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    expect(await d.findByText("Elige una categoría.")).toBeInTheDocument();
    const field = d.getByRole("combobox", { name: "Categoría" });
    fireEvent.click(field);
    const list = within(await screen.findByRole("listbox"));
    for (const name of ["Supermercado", "Sueldo"]) expect(list.getByRole("option", { name })).toBeInTheDocument();
    fireEvent.click(field);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.import.updateRows).not.toHaveBeenCalled();
    await focused(() => screen.getByRole("button", { name: "Poner categoría…" }));
  });

  it("a ticked row that its filter lets go is no longer picked", async () => {
    load([bare(9, "CINE"), bare(10, "FERIA"), bare(11, "BAZAR")]);
    await openTable();
    await check("CINE");
    await check("BAZAR");
    const d = await openRow("CINE");
    await pickCategory(d, "Ropa");
    save(d);
    await dialogGone();
    expect(await screen.findByText("1 seleccionada")).toBeInTheDocument();
    await press("Omitir");
    await waitFor(() => expect(api.import.updateRows).toHaveBeenLastCalledWith({ batchId: ID, rows: { type: "ids", ids: ["r-11"] }, patch: omitted }));
  });

  it("a refused action says so, and the selection stays", async () => {
    load(three);
    await openTable();
    await check("CINE");
    api.import.updateRows.mockRejectedValueOnce(new ApiError("INTERNAL", "developer message"));
    await press("Omitir");
    expect(await screen.findByText(/^(?!.*developer).*(error|intenta|inténtalo).*$/i)).toBeInTheDocument();
    expect(screen.getByText("1 seleccionada")).toBeInTheDocument();
    expect(await grid()).toBeInTheDocument();
  });
});

it("C13: a row ticked while the bar saves stays ticked, with focus where it is", async () => {
  load([row(9, "CINE"), row(10, "FERIA")]);
  await openTable();
  await check("CINE");
  const late = deferred<unknown>();
  api.import.updateRows.mockReturnValueOnce(late.promise);
  await press("Omitir");
  const feria = await screen.findByRole("checkbox", { name: "Seleccionar FERIA" });
  act(() => feria.focus());
  fireEvent.click(feria);
  await act(async () => late.resolve(answer(1)));
  await waitFor(() => expect(screen.getByRole("checkbox", { name: "Seleccionar CINE" })).not.toBeChecked());
  expect(screen.getByRole("checkbox", { name: "Seleccionar FERIA" })).toBeChecked();
  expect(screen.getByRole("checkbox", { name: "Seleccionar FERIA" })).toHaveFocus();
});

it("C12: ⌘A again keeps everything selected", async () => {
  load([row(9, "CINE"), row(10, "FERIA")]);
  await openTable();
  const el = await rowOf("CINE");
  act(() => el.focus());
  for (let i = 0; i < 2; i++) {
    fireEvent.keyDown(el, { key: "a", metaKey: true });
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "Seleccionar CINE" })).toBeChecked());
  }
  await checkAll();
  await waitFor(() => expect(screen.getByRole("checkbox", { name: "Seleccionar CINE" })).not.toBeChecked());
});

describe("C10: many names, and the panel scrolled", () => {
  let undo: () => void;
  beforeEach(() => void (undo = layOut(1)));
  afterEach(() => undo());
  const panel = () => document.querySelector("[data-choose]")!.closest("ul")!.parentElement!;
  const scrollTo = (top: number) => act(async () => panel().scrollTo({ top }));
  const open = async () => {
    load([bare(9, "KIOSCO")], {}, Array.from({ length: 80 }, (_, i) => unknown(`Rubro ${i}`, 1)));
    await openTable();
    await picker("Rubro 0");
    Object.defineProperties(panel(), { clientHeight: { value: 176 }, scrollHeight: { value: 80 * 40 } });
  };

  it("an open list stays while its panel scrolls away", async () => {
    await open();
    fireEvent.click(await picker("Rubro 0"));
    await screen.findByRole("listbox");
    await scrollTo(2_400);
    await screen.findByRole("combobox", { name: "Categoría para Rubro 62", hidden: true });
    expect(screen.getByRole("listbox")).toBeInTheDocument();
  });

  it("the last name answered while scrolled away gives focus to the one before", async () => {
    await open();
    await scrollTo(3_100);
    const late = deferred<unknown>();
    const real = api.import.resolveCategory.getMockImplementation()!;
    api.import.resolveCategory.mockImplementationOnce((q: unknown) => late.promise.then(() => real(q) as unknown));
    await pickIn(await picker("Rubro 79"), "Ropa");
    act(() => (document.activeElement as HTMLElement).blur());
    await scrollTo(0);
    await act(async () => late.resolve(null));
    await focused(() => screen.getByRole("combobox", { name: "Categoría para Rubro 78" }));
  });

  it("an open list stays when an earlier name goes while it is scrolled away", async () => {
    await open();
    const late = deferred<unknown>();
    const real = api.import.unknownCategories.getMockImplementation()!;
    api.import.unknownCategories.mockImplementationOnce(() => late.promise.then(() => real() as unknown));
    await pickIn(await picker("Rubro 3"), "Ropa");
    await waitFor(() => expect(review.unknown).toHaveLength(79));
    await scrollTo(1_200);
    fireEvent.click(await picker("Rubro 30"));
    await screen.findByRole("listbox");
    await scrollTo(2_800);
    await screen.findByRole("combobox", { name: "Categoría para Rubro 70", hidden: true });
    await act(async () => late.resolve(null));
    await settle();
    expect(screen.getByRole("listbox")).toBeInTheDocument();
    expect(screen.getByRole("combobox", { name: "Categoría para Rubro 30", hidden: true })).toBeInTheDocument();
  });

  it("the name with focus stays drawn, with its place, however far the panel scrolls", async () => {
    await open();
    const first = await picker("Rubro 0");
    act(() => first.focus());
    await scrollTo(2_400);
    const near = await picker("Rubro 62");
    expect(first).toHaveFocus();
    const items = [...panel().querySelectorAll("li")];
    const before = items.slice(0, items.indexOf(near.closest("li")!)).reduce((sum, li) => sum + 40 + parseFloat(li.style.marginTop || "0"), 0);
    expect(before + parseFloat(near.closest("li")!.style.marginTop || "0")).toBe(62 * 40);
  });
});

it("C13: with the whole filter selected, «Omitir» ends the selection", async () => {
  load([row(9, "CINE"), row(10, "FERIA")]);
  await openTable();
  await checkAll();
  await press("Omitir");
  await waitFor(() => expect(screen.queryByText(/seleccionada/)).not.toBeInTheDocument());
  expect(await filter("Todas")).toBeInTheDocument();
});

it("C13: all selected while the bar saves one row keeps the others", async () => {
  load([row(9, "CINE"), row(10, "FERIA"), row(11, "BAZAR")]);
  await openTable();
  await check("CINE");
  const late = deferred<unknown>();
  api.import.updateRows.mockReturnValueOnce(late.promise);
  await press("Omitir");
  await checkAll();
  expect(await screen.findByText("3 seleccionadas")).toBeInTheDocument();
  await act(async () => late.resolve(answer(1)));
  expect(await screen.findByText("2 seleccionadas")).toBeInTheDocument();
  expect(screen.getByRole("checkbox", { name: "Seleccionar CINE" })).not.toBeChecked();
});
