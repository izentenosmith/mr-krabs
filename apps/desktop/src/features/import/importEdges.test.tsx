// Defects the review of U1 found by reading: each test failed before its fix.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type ImportBatchDto, type ImportDetectDto, type ImportPreviewInput, type ImportUndoDto } from "@mr-krabs/api-client";

import "@/i18n";
import {
  api, batch, COLUMNS, committed, db, deferred, detected, draft, mapping, previewOf, profile, remembered, report, resetImports, step,
} from "@/acceptance/m5-import-fixtures";
import {
  choose, chooseFile, chosen, fillRequired, go, openColumns, openImport, pick, prepare, press, radio, savedFormat, select, staged, title,
} from "@/acceptance/m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("@/acceptance/m5-import-fixtures")).api,
  transport: "http",
}));

beforeEach(() => resetImports((code) => new ApiError(code as "NOT_FOUND", "x")));

const found = (over: Partial<ImportDetectDto>) => api.import.detect.mockResolvedValue(detected(over));
const saves = () => screen.queryByRole("group", { name: "Guardar este formato" });

describe("a saved format", () => {
  it("keeps its columns when Rust's suggestion reads a narrower table", async () => {
    found({
      preview: previewOf(draft, { columns: COLUMNS.slice(0, 2), lines: [] }),
      profiles: [profile("p-1", "Banco Prueba", { lastAccountId: null, mapping: { ...mapping, headerRow: 3 } })],
    });
    await openColumns();
    await waitFor(() => expect(chosen(select("Cargo"))).toBe("Cargo"));
    expect(chosen(select("Abono"))).toBe("Abono");
    expect(saves()).not.toBeInTheDocument();
    pick(select("Cuenta"), "Visa Hogar");
    await prepare();
    await title("Revisar importación");
    expect(staged().profile).toEqual({ type: "saved", id: "p-1" });
  });

  it("chosen, brings the account last used with it, or asks for one", async () => {
    found({
      profiles: [profile("p-1", "Uno"), profile("p-2", "Dos", { lastAccountId: "a-usd" }), profile("p-3", "Tres", { lastAccountId: null })],
    });
    await openColumns();
    await waitFor(() => expect(select("Cuenta")).toHaveValue("a-home"));
    pick(savedFormat(), "Dos");
    expect(select("Cuenta")).toHaveValue("a-usd");
    pick(savedFormat(), "Tres");
    expect(select("Cuenta")).toHaveValue("");
  });

  it("isn't changed by trying the other way of reading amounts", async () => {
    found({ profiles: [profile("p-1", "Uno", { lastAccountId: null })] });
    await openColumns();
    fireEvent.click(radio("Una columna"));
    pick(select("Monto"), "Cargo");
    fireEvent.click(radio("Cargo y abono"));
    expect(saves()).not.toBeInTheDocument();
  });

  it("that is gone lets the user go on with a new one", async () => {
    found({ profiles: [profile("p-1", "Uno", { lastAccountId: null })] });
    api.import.stage.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { profile: "errors.field.notFound" }));
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    await prepare();
    await screen.findByText("Ese formato ya no existe.");
    pick(savedFormat(), "Uno nuevo");
    expect(screen.getByRole("textbox", { name: "Nombre" })).toBeInTheDocument();
  });

  it("the file no longer has isn't said to be gone", async () => {
    found({ profiles: [profile("p-1", "Uno", { lastAccountId: null })] });
    api.import.stage.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { profile: "errors.field.invalid" }));
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    await prepare();
    await screen.findByRole("alert");
    expect(screen.queryByText("Ese formato ya no existe.")).not.toBeInTheDocument();
  });
});

describe("Asociar columnas", () => {
  const xlsx = { ...draft, format: "xlsx", encoding: null, delimiter: null } as const;

  it("reads the sheet chosen, whose name may end with a space", async () => {
    found({ format: "xlsx", sheets: ["Datos", "Datos "], mapping: { ...xlsx, sheet: "Datos " } });
    await openColumns();
    const sheet = select("Hoja");
    expect(sheet.selectedIndex).toBe(1);
    fireEvent.change(sheet, { target: { selectedIndex: 0 } });
    fireEvent.change(sheet, { target: { selectedIndex: 1 } });
    fillRequired();
    await waitFor(() => expect((api.import.preview.mock.lastCall?.[0] as ImportPreviewInput).mapping!.sheet).toBe("Datos "));
  });

  it("says that the only sheet is gone", async () => {
    found({ format: "xlsx", sheets: ["Datos"], mapping: { ...xlsx, sheet: "Datos" }, profiles: [profile("p-1", "Uno", { lastAccountId: null })] });
    api.import.stage.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { "mapping.sheet": "errors.field.notFound" }));
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    await prepare();
    expect(await screen.findByText("Ya no existe; elige otra opción")).toBeInTheDocument();
  });

  it("a repeated column stops being wrong when the other one changes", async () => {
    found({ profiles: [profile("p-1", "Uno", { lastAccountId: null })] });
    api.import.stage.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { "mapping.descriptionColumn": "errors.field.duplicate" }));
    await openColumns();
    pick(select("Cuenta"), "Visa Hogar");
    await prepare();
    const text = "Ya usaste esta columna en otro campo.";
    await screen.findByText(text);
    pick(select("Fecha"), "Rubro");
    expect(screen.queryByText(text)).not.toBeInTheDocument();
  });

  it("accounts that fail to load can be asked again", async () => {
    const answer = api.account.list.getMockImplementation()!;
    api.account.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    found({});
    await openColumns();
    const field = within(await screen.findByRole("group", { name: "Cómo leer el archivo" }));
    expect(await field.findByText("Algo salió mal. Intenta de nuevo.", {}, { timeout: 5000 })).toBeInTheDocument();
    expect(await screen.findByRole("button", { name: "Preparar revisión" })).toHaveAttribute("aria-disabled", "true");
    api.account.list.mockImplementation(answer);
    fireEvent.click(field.getByRole("button", { name: "Reintentar" }));
    await field.findByRole("option", { name: "Visa Hogar" });
  });
});

describe("the running import", () => {
  it("cancelled between reading and preparing, prepares nothing", async () => {
    const late = deferred<ImportDetectDto>();
    api.import.detect.mockReturnValueOnce(late.promise);
    api.import.cancel.mockResolvedValue(false); // Rust runs nothing at that moment
    await openImport();
    await chooseFile();
    await screen.findByRole("progressbar");
    await press("Cancelar");
    await act(async () => late.resolve(detected({ profiles: [profile("p-1", "Uno")] })));
    expect(await screen.findByText("Importación cancelada.")).toBeInTheDocument();
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("cancelled before Rust starts it, is cancelled as soon as it starts", async () => {
    const late = deferred<ImportBatchDto>();
    found({ profiles: [profile("p-1", "Uno")] });
    api.import.stage.mockReturnValueOnce(late.promise);
    api.import.cancel.mockResolvedValueOnce(false);
    await openImport();
    await chooseFile();
    await screen.findByRole("progressbar");
    await press("Cancelar");
    await act(async () => report(step({ step: "matching" })));
    expect(api.import.cancel).toHaveBeenCalledTimes(2);
    await act(async () => report(step({ step: "matching", done: 5, total: 9 })));
    expect(api.import.cancel).toHaveBeenCalledTimes(2);
    await act(async () => late.reject(new ApiError("IMPORT_CANCELLED", "x")));
  });

  it("a cancel that fails says so", async () => {
    api.import.detect.mockReturnValueOnce(deferred<ImportDetectDto>().promise);
    api.import.cancel.mockRejectedValueOnce(new ApiError("TRANSPORT", "x"));
    await openImport();
    await chooseFile();
    await screen.findByRole("progressbar");
    await press("Cancelar");
    expect(await screen.findByText("No pudimos conectar con el núcleo. Intenta de nuevo.")).toBeInTheDocument();
  });

  it("found running after a reload, its review is listed when it ends", async () => {
    db.progress = step({ step: "matching" });
    await openImport();
    await screen.findByRole("progressbar");
    db.batches = [batch("b-9", "recien.csv")];
    await act(async () => report(null));
    expect(await screen.findByText("recien.csv")).toBeInTheDocument();
  });

  it("an undo found running after a reload refreshes everything when it ends", async () => {
    db.progress = step({ step: "undoing", cancellable: false });
    const { qc } = await openImport();
    await screen.findByRole("progressbar");
    const refreshed = vi.spyOn(qc, "invalidateQueries");
    await act(async () => report(null));
    await waitFor(() => expect(refreshed).toHaveBeenCalledWith());
  });

  it("names its file while it is read", async () => {
    api.import.detect.mockReturnValueOnce(deferred<ImportDetectDto>().promise);
    await openImport();
    await chooseFile();
    await screen.findByRole("progressbar");
    expect(screen.getByText("cartola-dic.csv")).toBeInTheDocument();
  });

  it("refused after leaving Asociar columnas and going Back, says why with the fields kept", async () => {
    const late = deferred<ImportBatchDto>();
    api.import.stage.mockReturnValueOnce(late.promise);
    const app = await openColumns();
    await screen.findByRole("option", { name: "Visa Hogar" });
    fillRequired();
    fireEvent.change(screen.getByRole("textbox", { name: "Nombre" }), { target: { value: "Inventado" } });
    await prepare();
    go("Categorías");
    await title("Categorías");
    app.back();
    await waitFor(() => expect(app.at()).not.toBe("/categories"));
    await screen.findByRole("progressbar");
    await act(async () => late.reject(new ApiError("VALIDATION", "x", { name: "errors.field.duplicate" })));
    await title("Asociar columnas");
    expect(await screen.findByText(/Ya hay un formato con ese nombre/)).toBeInTheDocument();
    expect(screen.getByRole("textbox", { name: "Nombre" })).toHaveValue("Inventado");
  });

  it("an undo that fails after its dialog closed says so", async () => {
    db.batches = [committed("b-2", "lista.csv")];
    const late = deferred<ImportUndoDto>();
    api.import.undo.mockReturnValueOnce(late.promise);
    await openImport();
    await press("Deshacer la importación de lista.csv");
    const dialog = within(await screen.findByRole("dialog"));
    fireEvent.click(await dialog.findByRole("button", { name: "Deshacer importación" }));
    await act(async () => report(step({ step: "undoing", cancellable: false })));
    await screen.findByRole("progressbar");
    await act(async () => late.reject(new ApiError("INTERNAL", "x")));
    expect(await screen.findByText("Algo salió mal. Intenta de nuevo.")).toBeInTheDocument();
  });
});

it("a review discarded after it was seen doesn't open again with Back", async () => {
  found({ profiles: [profile("p-1", "Uno")] });
  const app = await openImport();
  await chooseFile();
  await title("Revisar importación");
  go("Importar");
  await choose("cartola-dic.csv", "Descartar…");
  await press("Descartar");
  await waitFor(() => expect(api.import.discard).toHaveBeenCalled());
  app.back();
  await screen.findByText("Esa revisión ya no existe.");
  await waitFor(() => expect(app.at()).toBe("/import"));
});

describe("Hogar, while what the format remembers", () => {
  const open = async () => {
    db.profiles = [profile("p-1", "Mío", { scope: "device" })];
    db.mappings = [remembered("m-1", "SUPER", "p-1")];
    await openImport();
    await choose("Mío", "Cambiar nombre o alcance…");
    fireEvent.click(radio("Hogar"));
  };
  const save = () => screen.findByRole("button", { name: "Guardar" });

  it("is loading, can't be saved", async () => {
    api.importMapping.list.mockReturnValue(new Promise(() => {}));
    await open();
    expect(await save()).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(await save());
    expect(api.importProfile.save).not.toHaveBeenCalled();
    fireEvent.click(radio("Solo en este Mac"));
    expect(await save()).not.toHaveAttribute("aria-disabled", "true");
  });

  it("failed to load, can be asked again and then warns", async () => {
    const answer = api.importMapping.list.getMockImplementation()!;
    api.importMapping.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    await open();
    const retry = await screen.findByRole("button", { name: "Reintentar" }, { timeout: 5000 });
    expect(await save()).toHaveAttribute("aria-disabled", "true");
    api.importMapping.list.mockImplementation(answer);
    fireEvent.click(retry);
    await screen.findByText(/Este formato recuerda 1 nombre/);
    expect(await save()).not.toHaveAttribute("aria-disabled", "true");
  });
});

it("a file refused while its review is prepared says its own reason on Asociar columnas", async () => {
  api.import.stage.mockRejectedValueOnce(new ApiError("IMPORT_PARSE", "x", { file: "errors.import.noRows" }));
  await openColumns();
  await screen.findByRole("option", { name: "Visa Hogar" });
  fillRequired();
  fireEvent.change(screen.getByRole("textbox", { name: "Nombre" }), { target: { value: "Inventado" } });
  await prepare();
  expect(await screen.findByText("No encontramos movimientos en el archivo.")).toBeInTheDocument();
});

describe("Reintentar", () => {
  const retry = () => screen.findByRole("button", { name: "Reintentar" }, { timeout: 5000 });
  const pressFocused = (button: HTMLElement) => {
    act(() => button.focus());
    fireEvent.click(button);
  };
  const failure = new ApiError("INTERNAL", "x");

  it("of the preview asks for it again and prepares nothing", async () => {
    const answer = api.import.preview.getMockImplementation()!;
    api.import.preview.mockRejectedValue(failure);
    await openColumns();
    await screen.findByRole("option", { name: "Visa Hogar" });
    fillRequired();
    fireEvent.change(screen.getByRole("textbox", { name: "Nombre" }), { target: { value: "Inventado" } });
    const button = await retry();
    api.import.preview.mockImplementation(answer);
    pressFocused(button);
    await waitFor(() => expect(screen.getByRole("button", { name: "Preparar revisión" })).toHaveFocus());
    expect(api.import.stage).not.toHaveBeenCalled();
    expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
  });

  it("of the accounts leaves focus on the primary", async () => {
    const answer = api.account.list.getMockImplementation()!;
    api.account.list.mockRejectedValue(failure);
    await openColumns();
    const field = within(await screen.findByRole("group", { name: "Cómo leer el archivo" }));
    const button = await field.findByRole("button", { name: "Reintentar" }, { timeout: 4000 });
    api.account.list.mockImplementation(answer);
    pressFocused(button);
    await waitFor(() => expect(screen.getByRole("button", { name: "Preparar revisión" })).toHaveFocus());
  }, 8000);

  it("of a list leaves focus on the primary, or on itself if it failed again", async () => {
    const answer = api.import.list.getMockImplementation()!;
    api.import.list.mockRejectedValue(failure);
    await openImport();
    const button = await retry();
    const late = deferred<ImportBatchDto[]>();
    api.import.list.mockReturnValue(late.promise);
    pressFocused(button);
    await waitFor(() => expect(button).not.toBeInTheDocument());
    await act(async () => late.reject(failure));
    const again = await retry();
    await waitFor(() => expect(again).toHaveFocus());
    api.import.list.mockImplementation(answer);
    pressFocused(await retry());
    await waitFor(() => expect(screen.getByRole("button", { name: "Elegir archivo" })).toHaveFocus());
  });
});

it("a format never used with an account leaves the one the user chose", async () => {
  found({ profiles: [profile("p-1", "Uno", { lastAccountId: null }), profile("p-2", "Dos", { lastAccountId: null })] });
  await openColumns();
  await screen.findByRole("option", { name: "Visa Hogar" });
  pick(select("Cuenta"), "Visa Hogar");
  pick(savedFormat(), "Dos");
  expect(chosen(select("Cuenta"))).toBe("Visa Hogar");
});

it("a cancel answered after its import ended doesn't cancel the next one", async () => {
  const late = deferred<boolean>();
  const first = deferred<ImportDetectDto>();
  api.import.detect.mockReturnValueOnce(first.promise);
  api.import.cancel.mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  await screen.findByRole("progressbar");
  await press("Cancelar");
  await act(async () => first.reject(new ApiError("IMPORT_CANCELLED", "x")));
  api.import.detect.mockReturnValueOnce(deferred<ImportDetectDto>().promise);
  await chooseFile();
  await screen.findByRole("progressbar");
  await act(async () => late.resolve(false));
  await act(async () => report(step({ step: "reading" })));
  expect(api.import.cancel).toHaveBeenCalledTimes(1);
});

describe("Reintentar, where more than one can fail or a dialog holds focus", () => {
  const failure = new ApiError("INTERNAL", "x");
  const card = (name: string) => within(screen.getByRole("heading", { level: 3, name }).closest("section")!);
  const pressRetry = async (name: string) => {
    const button = await waitFor(() => card(name).getByRole("button", { name: "Reintentar" }));
    act(() => button.focus());
    fireEvent.click(button);
    await waitFor(() => expect(button).not.toBeInTheDocument());
  };

  it("the other list's Reintentar never takes focus", async () => {
    const answer = api.import.list.getMockImplementation()!;
    api.import.list.mockRejectedValue(failure);
    api.importProfile.list.mockRejectedValue(failure);
    await openImport();
    const late = deferred<never>();
    await waitFor(() => card("Formatos guardados").getByRole("button", { name: "Reintentar" }));
    api.importProfile.list.mockReturnValue(late.promise);
    await pressRetry("Formatos guardados");
    await act(async () => late.reject(failure));
    await waitFor(() => expect(card("Formatos guardados").getByRole("button", { name: "Reintentar" })).toHaveFocus());
    api.import.list.mockImplementation(answer);
    await pressRetry("Importaciones");
    await waitFor(() => expect(screen.getByRole("button", { name: "Elegir archivo" })).toHaveFocus());
  });

  it("in a dialog, one that fails again has focus again", async () => {
    db.profiles = [profile("p-1", "Mío", { scope: "device" })];
    api.importMapping.list.mockRejectedValue(failure);
    await openImport();
    await choose("Mío", "Cambiar nombre o alcance…");
    fireEvent.click(radio("Hogar"));
    const button = await screen.findByRole("button", { name: "Reintentar" });
    const late = deferred<never>();
    api.importMapping.list.mockReturnValue(late.promise);
    act(() => button.focus());
    fireEvent.click(button);
    await waitFor(() => expect(button).not.toBeInTheDocument());
    await act(async () => late.reject(failure));
    await waitFor(() => expect(screen.getByRole("button", { name: "Reintentar" })).toHaveFocus());
  });
});

it("an account a format brought goes with it, also through Uno nuevo; one the user chose stays", async () => {
  found({ profiles: [profile("p-1", "Uno"), profile("p-3", "Tres", { lastAccountId: null })] });
  await openColumns();
  await waitFor(() => expect(select("Cuenta")).toHaveValue("a-home"));
  pick(savedFormat(), "Uno nuevo");
  pick(savedFormat(), "Tres");
  expect(select("Cuenta")).toHaveValue("");
  pick(select("Cuenta"), "Visa Hogar");
  pick(savedFormat(), "Uno nuevo");
  pick(savedFormat(), "Tres");
  expect(select("Cuenta")).toHaveValue("a-home");
});

it("the notice of an open review goes when the user leaves, also if they were on it when the answer came", async () => {
  db.batches = [batch("b-1", "cartola-dic.csv")];
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockReturnValueOnce(late.promise);
  const app = await openImport();
  await press("Continuar con cartola-dic.csv");
  await title("Revisar importación");
  go("Importar");
  await title("Importar");
  await chooseFile();
  app.back();
  await title("Revisar importación");
  await act(async () => late.resolve(detected({ openBatchId: "b-1" })));
  expect(await screen.findByText("Ya tenías este archivo en revisión.")).toBeInTheDocument();
  go("Importar");
  await press("Continuar con cartola-dic.csv");
  await title("Revisar importación");
  expect(screen.queryByText("Ya tenías este archivo en revisión.")).not.toBeInTheDocument();
});
