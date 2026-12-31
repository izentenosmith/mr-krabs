// REQ-518 (U4), PR 2 of `.workflow/brief.md`: small faults of Importar and of "Categorías recordadas" (X-585, X-589,
// X-595, N-571), through the whole App. What only a browser shows (C40, C43, C46) isn't here.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { renderApp, testQueryClient } from "./harness";
import { batch, committed, detected, detectedPdf, PATH, PDF_PATH, profile, remembered } from "./m5-import-fixtures";
import { button, choose, dialogGone, focused, menuItem, openColumns, openImport, press, radio, rowOf } from "./m5-import-screen";
import { couple, doubtful, load, unknown, unread } from "./m5-review-fixtures";
import { check, dialog, openRow, openTable, option, primary } from "./m5-review-screen";
import { api, db, loadBook, report, resetBook, row, step } from "./m5-workbook-fixtures";
import { accountIn, action, choose as chooseIn, chooseFile, click, openBook, STEP } from "./m5-workbook-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-workbook-fixtures")).api,
  transport: "http",
}));

const reject = (code: string, fields?: Record<string, string>) => new ApiError(code as "NOT_FOUND", "x", fields);
beforeEach(() => {
  resetBook(reject);
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const EDIT = "Cambiar nombre o alcance…";
const settle30 = () => act(() => new Promise<void>((r) => setTimeout(r, 30)));

describe("C31: the row with focus disappears in a refresh", () => {
  const without = (id: string) => (db.batches = db.batches.filter((b) => b.id !== id));

  it("goes to the next one, and to Elegir archivo when none is left", async () => {
    db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv")];
    const { qc } = await openImport();
    const one = await button("Continuar con uno.csv");
    act(() => one.focus());
    without("b-1");
    await act(() => qc.invalidateQueries());
    await focused(() => screen.getByRole("button", { name: "Continuar con dos.csv" }));
    without("b-2");
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(screen.queryByText("dos.csv")).not.toBeInTheDocument());
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
  });

  it("goes to the one before when it was the last, also with its menu open", async () => {
    db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv")];
    const { qc } = await openImport();
    const more = await button("Más acciones para dos.csv");
    act(() => more.focus());
    fireEvent.keyDown(more, { key: "Enter" });
    await screen.findByRole("menu");
    without("b-2");
    await act(() => qc.invalidateQueries());
    await focused(() => screen.getByRole("button", { name: "Continuar con uno.csv" }));
  });

  it("in Importaciones and in Formatos guardados too", async () => {
    db.batches = [committed("b-1", "uno.csv"), committed("b-2", "dos.csv")];
    db.profiles = [profile("p-1", "Banco Prueba"), profile("p-2", "Banco Segundo")];
    const { qc } = await openImport();
    const one = await button("Deshacer la importación de uno.csv");
    act(() => one.focus());
    without("b-1");
    await act(() => qc.invalidateQueries());
    await focused(() => screen.getByRole("button", { name: "Deshacer la importación de dos.csv" }));
    const format = await button("Más acciones para Banco Prueba");
    act(() => format.focus());
    db.profiles = db.profiles.filter((p) => p.id !== "p-1");
    await act(() => qc.invalidateQueries());
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco Segundo" }));
  });

  it("stays where the user is, when that isn't in the list", async () => {
    db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv")];
    const { qc } = await openImport();
    const one = await button("Continuar con uno.csv");
    act(() => one.focus());
    const link = screen.getByRole("link", { name: "Categorías" });
    act(() => link.focus());
    without("b-1");
    await act(() => qc.invalidateQueries());
    await waitFor(() => expect(screen.queryByText("uno.csv")).not.toBeInTheDocument());
    expect(link).toHaveFocus();
  });
});

describe("C32: a remembered category", () => {
  it("saved without a change sends nothing, closes, and what is stored now stays", async () => {
    db.profiles = [profile("p-1", "Banco Prueba")];
    db.mappings = [remembered("m-1", "Tiendas", "p-1")];
    const qc = testQueryClient();
    renderApp("/rules?section=mappings", qc);
    const opener = await screen.findByRole("button", { name: "Cambiar la categoría de Tiendas" });
    act(() => opener.focus());
    fireEvent.click(opener);
    const d = within(await screen.findByRole("dialog", { name: "Cambiar «Tiendas»" }));
    db.mappings = [{ ...db.mappings[0]!, target: { type: "category", categoryId: "c-health" } }]; // changed elsewhere meanwhile
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await dialogGone();
    expect(api.importMapping.update).not.toHaveBeenCalled();
    await act(() => qc.invalidateQueries());
    expect(await screen.findByText("«Tiendas» → Salud")).toBeInTheDocument();
    await focused(() => screen.getByRole("button", { name: "Cambiar la categoría de Tiendas" }));
  });
});

describe("C33: a saved format", () => {
  it("saved without a change sends nothing, closes, and what is stored now stays", async () => {
    db.profiles = [profile("p-1", "Banco Prueba")];
    const { qc } = await openImport();
    await choose("Banco Prueba", EDIT);
    const d = await dialog("Cambiar formato");
    db.profiles = [profile("p-1", "Banco de la casa")]; // renamed elsewhere meanwhile
    click(d, "Guardar");
    await dialogGone();
    expect(api.importProfile.save).not.toHaveBeenCalled();
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco Prueba" }));
    await act(() => qc.invalidateQueries());
    await rowOf("Banco de la casa");
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco de la casa" }));
  });
});

describe("C64: closing a dialog whose row is gone", () => {
  it.each(["Guardar", "Cancelar"])("%s, of a saved format, goes to the next one, else to Elegir archivo", async (name) => {
    db.profiles = [profile("p-1", "Banco Prueba"), profile("p-2", "Banco Segundo")];
    const { qc } = await openImport();
    for (const [format, next] of [["Banco Prueba", "Más acciones para Banco Segundo"], ["Banco Segundo", "Elegir archivo"]] as const) {
      await choose(format, EDIT);
      const d = await dialog("Cambiar formato");
      db.profiles = db.profiles.slice(1);
      await act(() => qc.invalidateQueries());
      click(d, name);
      await dialogGone();
      await focused(() => screen.getByRole("button", { name: next }));
    }
  });

  it("a row shown again meanwhile is its own, not its neighbour's", async () => {
    db.profiles = [profile("p-1", "Banco Prueba"), profile("p-2", "Banco Segundo")];
    await openImport();
    await choose("Banco Prueba", EDIT);
    const d = await dialog("Cambiar formato");
    await act(async () => report(step({ step: "reading" })));
    await waitFor(() => expect(screen.queryByText("Banco Prueba")).not.toBeInTheDocument());
    await act(async () => report(null));
    await rowOf("Banco Prueba");
    click(d, "Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco Prueba" }));
  });

  it("of a review recorded meanwhile, stays in its list", async () => {
    db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv")];
    const { qc } = await openImport();
    await choose("uno.csv", "Descartar…");
    const d = await dialog("¿Descartar esta revisión?");
    db.batches = [committed("b-1", "uno.csv"), db.batches[1]!];
    await act(() => qc.invalidateQueries());
    click(d, "Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Continuar con dos.csv" }));
  });

  it("saved or discarded too late, goes to the next one", async () => {
    db.profiles = [profile("p-1", "Banco Prueba"), profile("p-2", "Banco Segundo")];
    db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv")];
    const { qc } = await openImport();
    await choose("Banco Prueba", EDIT);
    let d = await dialog("Cambiar formato");
    db.profiles = db.profiles.slice(1);
    await act(() => qc.invalidateQueries());
    fireEvent.change(d.getByRole("textbox"), { target: { value: "Otro nombre" } });
    api.importProfile.save.mockRejectedValueOnce(reject("NOT_FOUND"));
    click(d, "Guardar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Más acciones para Banco Segundo" }));

    await choose("uno.csv", "Descartar…");
    d = await dialog("¿Descartar esta revisión?");
    db.batches = db.batches.slice(1);
    await act(() => qc.invalidateQueries());
    api.import.discard.mockRejectedValueOnce(reject("NOT_FOUND"));
    click(d, "Descartar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Continuar con dos.csv" }));
  });

  it("of a remembered category, goes to the one before", async () => {
    db.profiles = [profile("p-1", "Banco Prueba")];
    db.mappings = [remembered("m-1", "Farmacias", "p-1"), remembered("m-2", "Tiendas", "p-1")];
    const qc = testQueryClient();
    renderApp("/rules?section=mappings", qc);
    const opener = await screen.findByRole("button", { name: "Cambiar la categoría de Tiendas" });
    act(() => opener.focus());
    fireEvent.click(opener);
    const d = within(await screen.findByRole("dialog", { name: "Cambiar «Tiendas»" }));
    db.mappings = db.mappings.slice(0, 1);
    await act(() => qc.invalidateQueries());
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Cambiar la categoría de Farmacias" }));
  });
});

it("C65: a row whose list went away is forgotten once focus is somewhere else", async () => {
  db.batches = [batch("b-1", "uno.csv"), batch("b-2", "dos.csv")];
  const { qc } = await openImport();
  const one = await button("Continuar con uno.csv");
  act(() => one.focus());
  await act(async () => report(step({ step: "reading" })));
  await waitFor(() => expect(screen.queryByText("uno.csv")).not.toBeInTheDocument());
  const link = screen.getByRole("link", { name: "Categorías" });
  act(() => link.focus());
  await act(async () => report(null));
  await button("Continuar con uno.csv");
  act(() => link.blur());
  db.batches = db.batches.slice(1);
  await act(() => qc.invalidateQueries());
  await waitFor(() => expect(screen.queryByText("uno.csv")).not.toBeInTheDocument());
  await settle30();
  expect(document.body).toHaveFocus();
});

describe("C41: Enter on a refused group of radios says why at once", () => {
  const enter = (el: HTMLElement) => {
    act(() => el.focus());
    fireEvent.submit(el.closest("form")!); // jsdom submits a form only on a real key
  };

  it("in a row of the review", async () => {
    load([doubtful(9, "LINEA")]);
    await openTable("?filter=all");
    const d = await openRow("LINEA");
    enter(option(d, /^Crear/));
    const group = d.getByRole("radiogroup", { name: "Qué hacer" });
    await waitFor(() => expect(group).toHaveAttribute("aria-invalid", "true"));
    expect(d.getByRole("alert")).toHaveAttribute("id", group.getAttribute("aria-describedby"));
  });

  it("in Asociar columnas", async () => {
    api.dialog.openFile.mockResolvedValue(PATH);
    api.import.detect.mockResolvedValue(detected());
    await openColumns();
    enter(radio("Cargo y abono"));
    const group = radio("Cargo y abono").closest<HTMLElement>("[role=radiogroup]")!;
    await waitFor(() => expect(group).toHaveAttribute("aria-describedby"));
    expect(screen.getAllByRole("alert").map((a) => a.id)).toContain(group.getAttribute("aria-describedby"));
  });
});

it("C39: when the unknown-categories panel gets shorter, its control in use is scrolled back into sight", async () => {
  // jsdom lays nothing out: the test says the height, and tells the observers.
  const told: (() => void)[] = [];
  vi.stubGlobal("ResizeObserver", class {
    constructor(tell: () => void) { told.push(tell); }
    observe() {}
    unobserve() {}
    disconnect() {}
  });
  let height = 176;
  vi.spyOn(HTMLElement.prototype, "clientHeight", "get").mockImplementation(() => height);
  const scrolled = vi.spyOn(Element.prototype, "scrollIntoView");
  onTestFinished(() => {
    vi.unstubAllGlobals();
    vi.restoreAllMocks();
  });
  load([row(9, "CINE")], {}, [unknown("Super", 3), unknown("Ocio", 2)]);
  await openTable();
  const el = await button("Crear categoría para Ocio");
  act(() => el.focus());
  const resize = (to: number) => {
    height = to;
    scrolled.mockClear();
    act(() => told.forEach((tell) => tell()));
  };
  resize(200);
  expect(scrolled).not.toHaveBeenCalled();
  resize(110);
  expect(scrolled.mock.contexts).toEqual([el]);
  expect(scrolled).toHaveBeenCalledWith({ block: "nearest" });
  act(() => el.blur());
  resize(80);
  expect(scrolled).not.toHaveBeenCalled();
});

it("C42: the review's primary is called what it shows", async () => {
  load([row(9, "CINE"), row(10, "FERIA")]);
  await openTable();
  const el = await primary();
  expect(el).toHaveAccessibleName("Importar 2 en Visa Hogar");
  expect(el).toHaveTextContent("Importar 2 en Visa Hogar");
});

describe("C51: a dialog that saves can't be changed", () => {
  const never = () => new Promise<never>(() => {});
  const opensNothing = async (el: HTMLElement) => {
    expect(fireEvent.mouseDown(el)).toBe(false);
    fireEvent.click(el);
    await settle30();
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
  };

  it("Cambiar formato", async () => {
    db.profiles = [profile("p-1", "Banco Prueba")];
    api.importProfile.save.mockReturnValueOnce(never());
    await openImport();
    await choose("Banco Prueba", EDIT);
    const d = await dialog("Cambiar formato");
    fireEvent.change(d.getByRole("textbox", { name: "Nombre" }), { target: { value: "Otro" } });
    click(d, "Guardar");
    expect(fireEvent.mouseDown(d.getByRole("radio", { name: "Solo en este Mac" }))).toBe(false);
  });

  it("Cuenta por defecto", async () => {
    loadBook();
    await openBook();
    await action("Cambiar cuenta…");
    const d = await dialog("Cuenta por defecto");
    chooseIn(accountIn(d), "Cuenta propia");
    api.importWorkbook.update.mockReturnValueOnce(never());
    click(d, "Guardar");
    await opensNothing(accountIn(d));
  });

  it("Poner categoría", async () => {
    load([row(9, "CINE"), row(10, "FERIA")]);
    await openTable();
    await check("CINE");
    await press("Poner categoría…");
    const d = within(await screen.findByRole("dialog"));
    fireEvent.click(d.getByRole("combobox"));
    fireEvent.click(await within(await screen.findByRole("listbox")).findByRole("option", { name: "Salud" }));
    api.import.updateRows.mockReturnValueOnce(never());
    click(d, "Guardar");
    await opensNothing(d.getByRole("combobox"));
  });

  it("one row", async () => {
    load([row(9, "CINE")]);
    await openTable();
    const d = await openRow("CINE");
    fireEvent.change(d.getByLabelText("Nota"), { target: { value: "x" } });
    api.import.updateRows.mockReturnValueOnce(never());
    click(d, "Guardar");
    await waitFor(() => expect(d.getByLabelText("Nota")).toHaveAttribute("readonly"));
  });

  it("Compartir", async () => {
    couple();
    load([row(9, "CINE", { accountId: "a-mine", canShare: true })], { accountId: "a-mine" });
    await openTable("?filter=all");
    fireEvent.click(await menuItem("CINE", "Compartir…"));
    const d = await dialog("Compartir fila");
    api.import.shareRows.mockReturnValueOnce(never());
    click(d, "Guardar");
    await waitFor(() => expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-busy", "true"));
    for (const el of d.queryAllByRole("textbox")) expect(el).toHaveAttribute("readonly");
    expect(fireEvent.mouseDown(d.getAllByRole("radio")[0]!)).toBe(false);
  });

  it("the account of a PDF", async () => {
    api.dialog.openFile.mockResolvedValue(PDF_PATH);
    api.import.detect.mockResolvedValue(detectedPdf());
    api.import.stage.mockReturnValueOnce(never());
    await openImport();
    await chooseFile();
    const d = within(await screen.findByRole("dialog"));
    chooseIn(d.getByRole<HTMLSelectElement>("combobox"), "Visa Hogar");
    fireEvent.submit(d.getByRole("combobox").closest("form")!);
    await opensNothing(d.getByRole("combobox"));
  });

  it("the household's workbook, whose Cancelar still cancels the reading", async () => {
    await openImport();
    await chooseFile();
    const d = await dialog(STEP);
    chooseIn(accountIn(d), "Visa Hogar");
    api.importWorkbook.headings.mockReturnValueOnce(never());
    click(d, "Continuar");
    await opensNothing(accountIn(d));
    await act(async () => report(step({ step: "reading", cancellable: true })));
    await waitFor(() => expect(d.getByRole("button", { name: "Cancelar" })).not.toHaveAttribute("aria-disabled", "true"));
    click(d, "Cancelar");
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
  });
});

it("C52: an empty date is marked as such until it has one", async () => {
  load([unread(9, "FARMACIA")]);
  await openTable("?filter=all");
  const d = await openRow("FARMACIA");
  const date = d.getByLabelText("Fecha");
  expect(date).toHaveAttribute("data-empty");
  fireEvent.change(date, { target: { value: "2026-12-02" } });
  expect(date).not.toHaveAttribute("data-empty");
});
