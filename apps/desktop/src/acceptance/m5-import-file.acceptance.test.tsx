// REQ-515, criteria 1–7 of `.workflow/brief.md` (U1): choosing a file on Importar
// (design-system/mr-krabs/pages/importar.md), through the whole App against a mocked `api`.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, batch, db, detected, mapping, PATH, profile, resetImports } from "./m5-import-fixtures";
import {
  button, chooseFile, chosen, fillRequired, focused, go, nameFormat, open, openColumns, openImport, prepare, press, savedFormat, select, staged, title,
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

const nav = () => within(screen.getByRole("navigation", { name: "Principal" }));
const refusal = (reason: string) => new ApiError("IMPORT_PARSE", `raw text of ${PATH}`, { file: `errors.import.${reason}` });

it("C1: a new CSV goes through Asociar columnas to its review, with the path, the account and the new format", async () => {
  const app = await openImport();
  await chooseFile();
  expect(api.import.detect).toHaveBeenCalledWith({ path: PATH });
  await focused(() => screen.getByRole("heading", { level: 2, name: "Asociar columnas" }));
  expect(app.at()).toBe("/import/columns");
  expect(screen.getByText("cartola-dic.csv")).toBeInTheDocument();
  fillRequired();
  nameFormat("Cartola Banco Prueba");
  await prepare();
  await title("Revisar importación");
  expect(app.at()).toBe("/import/b-new");
  expect(api.import.stage).toHaveBeenCalledTimes(1);
  expect(staged()).toMatchObject({
    path: PATH,
    accountId: "a-home",
    profile: { type: "new", name: "Cartola Banco Prueba", scope: "household", mapping },
  });
  expect(staged().replacesBatchId ?? null).toBeNull();
});

it("C2: Importar sits between Categorías and Recurrentes, is active on every import route, and opens Reglas", async () => {
  db.batches = [batch("b-1", "cartola-dic.csv")];
  const app = await openImport();
  const labels = nav().getAllByRole("link").map((l) => l.textContent);
  const at = labels.indexOf("Importar");
  expect(labels.slice(at - 1, at + 2)).toEqual(["Categorías", "Importar", "Recurrentes"]);
  const isActive = () => expect(nav().getByRole("link", { name: "Importar" })).toHaveAttribute("aria-current", "page");
  isActive();
  await press("Continuar con cartola-dic.csv");
  await title("Revisar importación");
  isActive();
  go("Importar");
  await chooseFile();
  await title("Asociar columnas");
  isActive();
  go("Importar");
  await title("Importar");
  const rules = screen.getByRole("link", { name: "Reglas" });
  act(() => rules.focus());
  fireEvent.click(rules);
  await focused(() => screen.getByRole("heading", { level: 2, name: "Reglas de movimientos" }));
  expect(app.at()).toBe("/rules");
});

describe("C3: one saved format", () => {
  it("with an account goes straight to the review, sending only its id", async () => {
    api.import.detect.mockResolvedValue(detected({ profiles: [profile("p-1", "Banco Prueba")] }));
    const app = await openImport();
    await chooseFile();
    await focused(() => screen.getByRole("heading", { level: 2, name: "Revisar importación" }));
    expect(app.at()).toBe("/import/b-new");
    expect(staged()).toMatchObject({ path: PATH, accountId: "a-home" });
    expect(staged().profile).toEqual({ type: "saved", id: "p-1" });
  });

  it("without a live account opens Asociar columnas filled in, with only Cuenta missing", async () => {
    api.import.detect.mockResolvedValue(detected({ profiles: [profile("p-1", "Banco Prueba", { lastAccountId: null })] }));
    await openColumns();
    expect(api.import.stage).not.toHaveBeenCalled();
    expect([chosen(select("Cargo")), chosen(select("Abono")), select("Cuenta").value]).toEqual(["Cargo", "Abono", ""]);
    await prepare();
    expect(await screen.findByText("Elige una cuenta.")).toBeInTheDocument();
    expect(screen.queryByText("Elige una columna.")).not.toBeInTheDocument();
    expect(api.import.stage).not.toHaveBeenCalled();
  });
});

it("C4: several saved formats are listed under Formato, with Rust's first one chosen", async () => {
  const other = { ...mapping, amount: { type: "single", column: 2, charges: "negative" } as const };
  api.import.detect.mockResolvedValue(
    detected({ profiles: [profile("p-2", "Tarjeta Prueba", { mapping: other }), profile("p-1", "Banco Prueba")] }),
  );
  await openColumns();
  expect(within(savedFormat()).getAllByRole("option").map((o) => o.textContent)).toEqual(["Tarjeta Prueba", "Banco Prueba", "Uno nuevo"]);
  expect(chosen(savedFormat())).toBe("Tarjeta Prueba");
  expect(screen.getByRole("radio", { name: "Una columna" })).toBeChecked();
  fireEvent.change(savedFormat(), { target: { value: within(savedFormat()).getByRole<HTMLOptionElement>("option", { name: "Banco Prueba" }).value } });
  expect(screen.getByRole("radio", { name: "Cargo y abono" })).toBeChecked();
  expect(api.import.stage).not.toHaveBeenCalled();
});

describe("C5: a file already under review", () => {
  const SHEETS = "Para leer otra hoja, termina o descarta esta revisión.";
  it("opens that review with a notice that goes when the user leaves", async () => {
    db.batches = [batch("b-1", "cartola-dic.csv")];
    api.import.detect.mockResolvedValue(detected({ openBatchId: "b-1", profiles: [profile("p-1", "Banco Prueba")] }));
    const app = await openImport();
    await chooseFile();
    await title("Revisar importación");
    expect(app.at()).toBe("/import/b-1");
    const notice = await screen.findByText("Ya tenías este archivo en revisión.");
    expect(notice.closest('[role="status"]')).not.toBeNull();
    expect(screen.queryByText(SHEETS)).not.toBeInTheDocument();
    expect(api.import.stage).not.toHaveBeenCalled();
    go("Importar");
    await press("Continuar con cartola-dic.csv");
    await title("Revisar importación");
    expect(screen.queryByText("Ya tenías este archivo en revisión.")).not.toBeInTheDocument();
  });

  it("says how to read another sheet when it has several", async () => {
    db.batches = [batch("b-1", "tarjeta.xlsx")];
    api.import.detect.mockResolvedValue(detected({ fileName: "tarjeta.xlsx", format: "xlsx", sheets: ["Pesos", "Dólares"], openBatchId: "b-1" }));
    await openImport();
    await chooseFile();
    expect(await screen.findByText(new RegExp(SHEETS))).toBeInTheDocument();
  });
});

it("C6: cancelling the file dialog does nothing and leaves focus on Elegir archivo", async () => {
  api.dialog.openFile.mockResolvedValue(null);
  const app = await openImport();
  const opener = await chooseFile();
  await waitFor(() => expect(api.dialog.openFile).toHaveBeenCalledTimes(1));
  const { filters } = api.dialog.openFile.mock.lastCall![0];
  expect(filters[0].extensions).toEqual(expect.arrayContaining(["csv", "txt", "xlsx", "xls"]));
  await act(async () => {});
  expect(opener).toHaveFocus();
  expect(api.import.detect).not.toHaveBeenCalled();
  expect(app.at()).toBe("/import");
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
});

describe("C7: a refused file", () => {
  const texts: [string, string, string][] = [
    ["tooLarge", "El archivo pesa más de 10 MB. Exporta un período más corto.", "The file is over 10 MB. Export a shorter period."],
    ["tooLargeUnpacked", "El archivo ocupa más de 100 MB al abrirlo. Exporta un período más corto.", "The file takes over 100 MB once opened. Export a shorter period."],
    ["tooManyRows", "El archivo tiene más de 20.000 filas. Exporta un período más corto.", "The file has over 20,000 rows. Export a shorter period."],
    ["damaged", "El archivo está dañado y no se puede leer. Descárgalo de nuevo.", "The file is damaged and can't be read. Download it again."],
    ["password", "El archivo tiene contraseña. Guarda una copia sin contraseña y elígela.", "The file has a password. Save a copy without one and choose it."],
    ["typeMismatch", "El contenido no corresponde al tipo de archivo. Descárgalo de nuevo como CSV, XLSX o XLS.", "The content doesn't match the file type. Download it again as CSV, XLSX or XLS."],
    ["oldExcel", "El archivo es de una versión muy antigua de Excel. Ábrelo y guárdalo como .xlsx.", "The file is from a very old version of Excel. Open it and save it as .xlsx."],
    ["notATable", "El archivo no parece una lista de movimientos. Revisa que sea el correcto.", "The file doesn't look like a list of transactions. Check that it's the right one."],
    ["noDates", "No pudimos leer ninguna fecha. Revisa la columna y el formato de la fecha.", "We couldn't read any date. Check the date column and its format."],
    ["noRows", "No encontramos movimientos en el archivo.", "We found no transactions in the file."],
    ["cannotOpen", "No se pudo abrir el archivo. Elige otro.", "The file couldn't be opened. Choose another."],
  ];

  it.each(texts)("%s: says so on Importar in both languages, quotes nothing and keeps focus on Elegir archivo", async (reason, es, en) => {
    api.import.detect.mockRejectedValueOnce(refusal(reason));
    const app = await openImport();
    await chooseFile();
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent(es);
    expect(alert).not.toHaveTextContent(/privado|raw text/);
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
    expect(app.at()).toBe("/import");
    await act(async () => void (await i18n.changeLanguage("en")));
    expect(screen.getByRole("alert")).toHaveTextContent(en);
  });

  it("stays until the next attempt", async () => {
    api.import.detect.mockRejectedValueOnce(refusal("damaged"));
    await openImport();
    await chooseFile();
    await screen.findByRole("alert");
    api.dialog.openFile.mockResolvedValueOnce(null);
    await chooseFile();
    await act(async () => {});
    expect(screen.getByRole("alert")).toBeInTheDocument();
    await chooseFile();
    await title("Asociar columnas");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  });

  it("on Asociar columnas keeps the fields and sends focus to Preparar revisión", async () => {
    const app = await openColumns();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    api.import.stage.mockRejectedValueOnce(refusal("cannotOpen"));
    await prepare();
    expect(await screen.findByRole("alert")).toHaveTextContent("No se pudo abrir el archivo. Elige otro.");
    await focused(() => screen.getByRole("button", { name: "Preparar revisión" }));
    expect(app.at()).toBe("/import/columns");
    expect(chosen(select("Cargo"))).toBe("Cargo");
    expect(screen.getByRole("textbox", { name: "Nombre" })).toHaveValue("Cartola Banco Prueba");
    await prepare();
    await title("Revisar importación");
  });

  it("shows when the file stops being readable while its columns are matched", async () => {
    await openColumns();
    api.import.preview.mockRejectedValue(refusal("cannotOpen"));
    fillRequired();
    expect(await screen.findByRole("alert")).toHaveTextContent("No se pudo abrir el archivo. Elige otro.");
    expect(await button("Preparar revisión")).toBeInTheDocument();
  });
});

it("C7: an answer that isn't about the file shows its own text, not a refusal", async () => {
  api.import.detect.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
  open();
  await title("Importar");
  await chooseFile();
  expect(await screen.findByText("Algo salió mal. Intenta de nuevo.")).toBeInTheDocument();
});
