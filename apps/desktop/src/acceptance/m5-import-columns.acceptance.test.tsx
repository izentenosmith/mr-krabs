// REQ-515, criteria 19–27 of `.workflow/brief.md` (U1): Asociar columnas
// (design-system/mr-krabs/pages/importar.md "Asociar columnas"), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportDetectDto, type ImportPreviewDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import {
  api, deferred, detected, draft, lines, mapping, PATH, previewOf, profile, resetImports, OWN_COPY,
} from "./m5-import-fixtures";
import {
  chosen, dateFormat, expectLocked, fillRequired, focused, nameFormat, openColumns, pick, prepare, preview, radio, savedFormat, select, showResult, staged, title, type,
} from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-import-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetImports((code) => new ApiError(code as "NOT_FOUND", "x"));
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});
const found = (over: Partial<ImportDetectDto>) => api.import.detect.mockResolvedValue(detected(over));
const headerRow = () => screen.getByRole("textbox", { name: "Fila de títulos" });
const asked = (n: number) => waitFor(() => expect(api.import.preview).toHaveBeenCalledTimes(n));
const optionsOf = (name: string) => within(select(name)).getAllByRole("option").map((o) => o.textContent);

describe("C19: the fields start with Rust's suggestion", () => {
  it("for a CSV: separator and text, no sheet, and the amounts and their sign empty", async () => {
    await openColumns();
    expect(headerRow()).toHaveValue("8");
    expect([chosen(select("Separador")), chosen(select("Texto"))]).toEqual(["Punto y coma", "UTF-8"]);
    expect(optionsOf("Separador")).toEqual(["Coma", "Punto y coma", "Tabulación", "Barra vertical"]);
    expect(screen.queryByRole("combobox", { name: "Hoja" })).not.toBeInTheDocument();
    expect([chosen(select("Fecha")), chosen(dateFormat()), chosen(select("Descripción"))]).toEqual(["Fecha", "día/mes/año", "Detalle"]);
    expect([chosen(select("Categoría")), chosen(select("Cuota")), chosen(select("Saldo"))]).toEqual(["No viene", "No viene", "Saldo"]);
    expect(radio("Cargo y abono")).not.toBeChecked();
    expect(radio("Una columna")).not.toBeChecked();
    fireEvent.click(radio("Una columna"));
    const signs = [radio("con signo −"), radio("sin signo")];
    signs.forEach((s) => expect(s).not.toBeChecked());
    expect(select("Cuenta")).toHaveValue("");
  });

  it("for an Excel with several sheets: the sheet, and an empty date format stays empty", async () => {
    const xlsx = { ...draft, format: "xlsx", sheet: "Dólares", encoding: null, delimiter: null, dateFormat: null } as const;
    found({ fileName: "tarjeta.xlsx", format: "xlsx", sheets: ["Pesos", "Dólares"], mapping: xlsx });
    await openColumns();
    expect(optionsOf("Hoja")).toEqual(["Pesos", "Dólares"]);
    expect(chosen(select("Hoja"))).toBe("Dólares");
    expect(screen.queryByRole("combobox", { name: "Separador" })).not.toBeInTheDocument();
    expect(screen.queryByRole("combobox", { name: "Texto" })).not.toBeInTheDocument();
    expect(dateFormat()).toHaveValue("");
  });

  it("names a column without a title by its letter", async () => {
    found({ preview: previewOf(draft, { columns: ["Fecha", null, "Cargo"] }) });
    await openColumns();
    expect(optionsOf("Descripción")).toContain("Columna B");
  });

  it("sends a single column with how its charges come", async () => {
    await openColumns();
    fireEvent.click(radio("Una columna"));
    pick(select("Monto"), "Cargo");
    fireEvent.click(radio("sin signo"));
    pick(select("Cuenta"), "Visa Hogar");
    nameFormat("Tarjeta Prueba");
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toMatchObject({ type: "new", mapping: { amount: { type: "single", column: 2, charges: "positive" } } });
  });
});

describe("C20: the preview follows the fields", () => {
  it("is asked 300 ms after the last change, with what is chosen so far", async () => {
    await openColumns();
    const before = api.import.preview.mock.calls.length;
    const times: number[] = [];
    api.import.preview.mockImplementation((input) => (times.push(performance.now()), Promise.resolve(previewOf(input.mapping))));
    type(headerRow(), "7");
    type(headerRow(), "9");
    const last = performance.now();
    pick(select("Cuenta"), "Dólares");
    await asked(before + 1);
    expect(times[0]! - last).toBeGreaterThanOrEqual(295);
    expect(api.import.preview).toHaveBeenLastCalledWith({ path: PATH, accountId: "a-usd", mapping: { ...draft, headerRow: 9 } });
  });

  it("shows only the answer for the current fields; the previous one stays, busy", async () => {
    await openColumns();
    const region = await preview();
    const before = api.import.preview.mock.calls.length;
    const [old, now] = [deferred<ImportPreviewDto>(), deferred<ImportPreviewDto>()];
    api.import.preview.mockReturnValueOnce(old.promise).mockReturnValueOnce(now.promise);
    type(headerRow(), "7");
    await asked(before + 1);
    expect(region).toHaveTextContent("SUPERMERCADO UNO");
    await waitFor(() => expect(region.matches('[aria-busy="true"]') || region.querySelector('[aria-busy="true"]')).toBeTruthy());
    type(headerRow(), "9");
    await asked(before + 2);
    const withLine = (text: string) => previewOf(draft, { lines: [{ line: 1, cells: [text] }] });
    await act(async () => old.resolve(withLine("RESPUESTA VIEJA")));
    expect(region).not.toHaveTextContent("RESPUESTA VIEJA");
    await act(async () => now.resolve(withLine("RESPUESTA NUEVA")));
    await waitFor(() => expect(region).toHaveTextContent("RESPUESTA NUEVA"));
    expect(region).not.toHaveTextContent("SUPERMERCADO UNO");
    expect(region.querySelector('[aria-busy="true"]')).toBeNull();
  });
});

describe("C21: the preview", () => {
  const NOT_YET = "Elige las columnas de fecha, descripción y monto, y el formato de la fecha.";
  it("Archivo shows the lines with their numbers, the title row and each chosen column's use", async () => {
    await openColumns();
    const region = await preview();
    for (const { line, cells } of lines) {
      const row = within(region).getByText(cells[line === 8 ? 1 : 0]!).closest("tr")!;
      expect(row.cells[0]).toHaveTextContent(new RegExp(`^${line}(?!\\d)`));
      if (line === 8) expect(row).toHaveTextContent(OWN_COPY.titles);
      else expect(row).not.toHaveTextContent(OWN_COPY.titles);
    }
    const under = (column: string) =>
      within(region).getAllByText(column).map((el) => el.closest("td, th")).find((cell) => cell?.closest("tr")?.textContent?.startsWith("8"))!;
    expect(under("Detalle")).toHaveTextContent("Descripción");
    expect(under("Saldo")).toHaveTextContent(/^Saldo\s*Saldo$/);
    expect(under("Cargo")).toHaveTextContent(/^Cargo$/);
    fillRequired();
    pick(select("Categoría"), "Rubro");
    await waitFor(() => expect(under("Cargo")).toHaveTextContent(/^Cargo\s*Cargo$/));
    expect(under("Rubro")).toHaveTextContent("Categoría");
  });

  it("Resultado asks for the fields it needs, then shows the lines as Rust read them", async () => {
    await openColumns();
    showResult();
    const region = await preview();
    expect(region).toHaveTextContent(NOT_YET);
    fillRequired();
    await waitFor(() => expect(region).not.toHaveTextContent(NOT_YET));
    const row = (text: string) => within(region).getByText(text).closest("tr")!;
    await waitFor(() => expect(row("SUPERMERCADO UNO")).toHaveTextContent("−$45.990"));
    expect(row("SUPERMERCADO UNO")).toHaveTextContent("Super");
    expect(row("SUPERMERCADO UNO")).toHaveTextContent("2 dic 2026");
    expect(row("DEVOLUCION TIENDA")).toHaveTextContent("$12.000");
    expect(row("FARMACIA SUR")).toHaveTextContent("la fecha no se entiende");
    expect(row("SALDO FINAL")).toHaveTextContent(OWN_COPY.skipped);
    expect(row("SUPERMERCADO UNO")).not.toHaveTextContent(OWN_COPY.skipped);
  });
});

describe("C22: a choice that no longer holds is asked again", () => {
  it("another date column or sheet empties the date format", async () => {
    const xlsx = { ...draft, format: "xlsx", sheet: "Pesos", encoding: null, delimiter: null } as const;
    found({ format: "xlsx", sheets: ["Pesos", "Dólares"], mapping: xlsx });
    await openColumns();
    expect(chosen(dateFormat())).toBe("día/mes/año");
    pick(select("Fecha"), "Rubro");
    expect(dateFormat()).toHaveValue("");
    pick(dateFormat(), "año-mes-día");
    pick(select("Hoja"), "Dólares");
    expect(dateFormat()).toHaveValue("");
    fillRequired();
    nameFormat("Tarjeta Prueba");
    await prepare();
    expect(dateFormat()).toHaveAccessibleDescription("Elige un formato.");
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("a column that no longer exists goes back to not chosen", async () => {
    await openColumns();
    fillRequired();
    api.import.preview.mockImplementation((input) => Promise.resolve(previewOf(input.mapping, { columns: ["Fecha", "Detalle", "Cargo"] })));
    pick(select("Separador"), "Coma");
    await waitFor(() => expect(select("Abono")).toHaveValue(""));
    expect([chosen(select("Cargo")), chosen(select("Saldo"))]).toEqual(["Cargo", "No viene"]);
  });
});

it("C23: Categoría, Cuota and Saldo offer No viene, and a category Rust didn't find is neither asked for nor sent", async () => {
  await openColumns();
  for (const name of ["Categoría", "Cuota", "Saldo"]) expect(optionsOf(name)[0]).toBe("No viene");
  pick(select("Saldo"), "No viene");
  fillRequired();
  nameFormat("Cartola Banco Prueba");
  await prepare();
  await title("Revisar importación");
  expect(staged().profile).toMatchObject({ mapping: { categoryColumn: null, installmentColumn: null, balanceColumn: null } });
});

describe("C24: Alcance", () => {
  it("follows Cuenta until the user touches it", async () => {
    await openColumns();
    pick(select("Cuenta"), "Cuenta propia");
    expect(radio("Solo en este Mac")).toBeChecked();
    pick(select("Cuenta"), "Visa Hogar");
    expect(radio("Hogar")).toBeChecked();
    fireEvent.click(radio("Solo en este Mac"));
    pick(select("Cuenta"), "Dólares");
    expect(radio("Solo en este Mac")).toBeChecked();
  });

  it("Hogar with a private account warns and doesn't block", async () => {
    await openColumns();
    fillRequired("Cuenta reservada");
    nameFormat("Cartola Banco Prueba");
    const text = "Este formato se usa con una cuenta privada (Cuenta reservada). Con «Hogar», tu pareja podrá ver su nombre y sus columnas.";
    expect(screen.queryByText(text)).not.toBeInTheDocument();
    fireEvent.click(radio("Hogar"));
    expect((await screen.findByText(text)).closest('[role="status"]')).not.toBeNull();
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toMatchObject({ scope: "household" });
  });
});

describe("C25: a saved format", () => {
  const two = [profile("p-1", "Banco Prueba"), profile("p-2", "Tarjeta Prueba")];
  const update = () => screen.queryByRole("radio", { name: "Actualizar «Banco Prueba»" });

  it("unchanged, sends only its id", async () => {
    found({ profiles: two });
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    expect(update()).not.toBeInTheDocument();
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toEqual({ type: "saved", id: "p-1" });
  });

  it("changed, updates it by its id with the new columns", async () => {
    found({ profiles: two });
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    pick(select("Categoría"), "Rubro");
    await waitFor(() => expect(update()).toBeChecked());
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toEqual({ type: "saved", id: "p-1", mapping: { ...mapping, categoryColumn: 4 } });
    expect(api.importProfile.save).not.toHaveBeenCalled();
  });

  it("changed, can be saved as another one", async () => {
    found({ profiles: two });
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    pick(select("Categoría"), "Rubro");
    fireEvent.click(await screen.findByRole("radio", { name: "Guardar como otro" }));
    nameFormat("Banco con rubro");
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toEqual({ type: "new", name: "Banco con rubro", scope: "household", mapping: { ...mapping, categoryColumn: 4 } });
  });

  it("Uno nuevo starts a format of its own", async () => {
    found({ profiles: two });
    await openColumns();
    pick(savedFormat(), "Uno nuevo");
    fillRequired();
    nameFormat("Otro banco");
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toMatchObject({ type: "new", name: "Otro banco" });
  });
});

describe("C26: something missing or refused", () => {
  it("sends nothing, shows each text and focuses the first one", async () => {
    found({ mapping: { ...draft, dateColumn: null, dateFormat: null, descriptionColumn: null } });
    await openColumns();
    fireEvent.click(radio("Cargo y abono"));
    await prepare();
    for (const name of ["Fecha", "Descripción", "Cargo", "Abono"]) expect(select(name)).toHaveAccessibleDescription("Elige una columna.");
    expect(dateFormat()).toHaveAccessibleDescription("Elige un formato.");
    expect(select("Cuenta")).toHaveAccessibleDescription("Elige una cuenta.");
    expect(screen.getByRole("textbox", { name: "Nombre" })).toBeInvalid();
    await focused(() => select("Fecha"));
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  const refusals: [string, string, () => HTMLElement, string][] = [
    ["mapping.amount.creditColumn", "duplicate", () => select("Abono"), OWN_COPY.usedTwice],
    ["mapping.headerRow", "invalid", headerRow, OWN_COPY.headerRow],
    ["mapping.dateColumn", "invalid", () => select("Fecha"), OWN_COPY.noDates],
    ["mapping.amount.debitColumn", "invalid", () => select("Cargo"), OWN_COPY.noAmounts],
    ["name", "duplicate", () => screen.getByRole("textbox", { name: "Nombre" }), OWN_COPY.nameTaken],
  ];
  it.each(refusals)("Rust's refusal of %s (%s) shows under its field, which takes focus", async (path, code, field, text) => {
    const { at } = await openColumns();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    api.import.stage.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { [path]: `errors.field.${code}` }));
    await prepare();
    await waitFor(() => expect(field()).toHaveAccessibleDescription(text));
    expect(field()).toBeInvalid();
    await focused(field);
    expect(at()).toBe("/import/columns");
  });

  it("Enter in a text field prepares the review", async () => {
    await openColumns();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    const field = headerRow();
    act(() => field.focus());
    // jsdom submits a form only on a real key; the app may listen to either.
    if (fireEvent.keyDown(field, { key: "Enter" }) && field.closest("form")) fireEvent.submit(field.closest("form")!);
    await title("Revisar importación");
    expect(api.import.stage).toHaveBeenCalledTimes(1);
  });
});

describe("C27: Cuenta", () => {
  it("offers live accounts by group, never Por cobrar or an archived one", async () => {
    await openColumns();
    const cuenta = select("Cuenta");
    await waitFor(() => expect(within(cuenta).getByRole("option", { name: "Visa Hogar" })).toBeInTheDocument());
    expect(within(cuenta).getAllByRole("group").length).toBeGreaterThan(1);
    for (const name of ["Por cobrar", "Cuenta antigua"]) expect(within(cuenta).queryByRole("option", { name })).not.toBeInTheDocument();
  });

  it("without accounts says to create one, and the primary is out of reach for that reason", async () => {
    api.account.list.mockResolvedValue([]);
    await openColumns();
    expect(await screen.findByText("Crea una cuenta para importar.")).toBeInTheDocument();
    await expectLocked("Preparar revisión", "Crea una cuenta para importar.");
    await prepare();
    expect(api.import.stage).not.toHaveBeenCalled();
  });
});

it("Cancelar goes back to Importar with focus on its title and keeps nothing", async () => {
  const { at } = await openColumns();
  fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
  await focused(() => screen.getByRole("heading", { level: 1, name: "Importar" }));
  expect(at()).toBe("/import");
  expect(api.import.stage).not.toHaveBeenCalled();
});
