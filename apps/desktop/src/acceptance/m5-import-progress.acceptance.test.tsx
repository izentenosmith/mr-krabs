// REQ-515, criteria 8–12 of `.workflow/brief.md` (U1): an import's progress, cancelling it and leaving
// it running (pages/importar.md "Progress and cancelling"), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportBatchDto, type ImportDetectDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import {
  api, batch, committed, db, deferred, detected, FOLDER, PATH, profile, report, resetImports, step,
} from "./m5-import-fixtures";
import {
  button, chooseFile, chosen, expectLocked, fillRequired, focused, go, nameFormat, open, openColumns, openImport, prepare, press, select, title,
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

const bar = (name: string) => screen.findByRole("progressbar", { name });
const noBar = () => waitFor(() => expect(screen.queryByRole("progressbar")).not.toBeInTheDocument());
const say = (over: Parameters<typeof step>[0]) => act(async () => report(step(over)));
const cancelled = () => new ApiError("IMPORT_CANCELLED", "x");

/** Starts reading a file that Rust answers when the test says so. */
async function reading() {
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockReturnValueOnce(late.promise);
  const app = await openImport();
  const from = performance.now();
  await chooseFile();
  await waitFor(() => expect(api.import.detect).toHaveBeenCalled());
  await say({});
  return { ...app, late, from };
}

describe("C8: the progress block", () => {
  it("shows after 300 ms in place of the cards, and only a change of step is announced", async () => {
    db.batches = [batch("b-1", "otra.csv")];
    const { from, late } = await reading();
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
    expect(screen.getByText("otra.csv")).toBeInTheDocument();
    const reads = await bar("Leyendo el archivo…");
    expect(performance.now() - from).toBeGreaterThanOrEqual(295);
    expect(screen.queryByText("otra.csv")).not.toBeInTheDocument();
    expect(reads).not.toHaveAttribute("aria-valuenow");
    expect(screen.queryByText(/ de .* filas/)).not.toBeInTheDocument();

    await say({ step: "matching", done: 8200, total: 20000 });
    const matches = await bar("Buscando duplicados…");
    expect(matches).toHaveAttribute("aria-valuenow", "8200");
    expect(matches).toHaveAttribute("aria-valuemax", "20000");
    const count = screen.getByText("8.200 de 20.000 filas");
    expect(count.closest('[role="status"], [aria-live]')).toBeNull();
    const said = screen.getAllByRole("status").find((s) => s.textContent?.includes("Buscando duplicados…"))!;
    const before = said.textContent;
    await say({ step: "matching", done: 9000, total: 20000 });
    expect(await screen.findByText("9.000 de 20.000 filas")).toBeInTheDocument();
    expect(said).toHaveTextContent(before!);
    await say({ step: "preparing", done: 0, total: 1 });
    await bar("Preparando la revisión…");
    expect(screen.getByText("0 de 1 fila")).toBeInTheDocument();
    await act(async () => late.resolve(detected()));
    await title("Asociar columnas");
    await noBar();
  });

  it("never shows for a file read at once", async () => {
    await openColumns();
    await new Promise((r) => setTimeout(r, 350));
    expect(screen.queryByRole("progressbar")).not.toBeInTheDocument();
  });

  it("shows with no value when nothing says where the import is", async () => {
    api.import.onProgress.mockImplementation(() => () => {});
    api.import.detect.mockReturnValueOnce(deferred<ImportDetectDto>().promise);
    await openImport();
    await chooseFile();
    expect(await bar("Leyendo el archivo…")).not.toHaveAttribute("aria-valuenow");
  });
});

describe("C9: Cancelar", () => {
  it("stops a reading and leaves the user on Importar with nothing refused", async () => {
    const { at, late } = await reading();
    await bar("Leyendo el archivo…");
    await press("Cancelar");
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
    await act(async () => late.reject(cancelled()));
    await act(async () => report(null));
    expect(await screen.findByText("Importación cancelada.")).toBeInTheDocument();
    await noBar();
    expect(at()).toBe("/import");
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    await focused(() => screen.getByRole("heading", { level: 1, name: "Importar" }));
  });

  it("on Asociar columnas keeps the fields", async () => {
    await openColumns();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    const late = deferred<ImportBatchDto>();
    api.import.stage.mockReturnValueOnce(late.promise);
    await prepare();
    await say({ step: "preparing", done: 10, total: 47 });
    const block = (await bar("Preparando la revisión…")).parentElement!;
    fireEvent.click(within(block).getByRole("button", { name: "Cancelar" }));
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
    await act(async () => late.reject(cancelled()));
    expect(await screen.findByText("Importación cancelada.")).toBeInTheDocument();
    await title("Asociar columnas");
    expect([chosen(select("Cargo")), chosen(select("Cuenta"))]).toEqual(["Cargo", "Visa Hogar"]);
    expect(screen.getByRole("textbox", { name: "Nombre" })).toHaveValue("Cartola Banco Prueba");
  });

  it("on Asociar columnas is the only one while the block shows, and the header's comes back after it", async () => {
    await openColumns();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    const late = deferred<ImportBatchDto>();
    api.import.stage.mockReturnValueOnce(late.promise);
    await prepare();
    const leave = await button("Cancelar");
    act(() => leave.focus());
    await bar("Leyendo el archivo…");
    expect(leave).not.toBeInTheDocument();
    await focused(() => screen.getByRole("button", { name: "Cancelar" }));
    await press("Cancelar");
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
    await act(async () => late.reject(cancelled()));
    await noBar();
    await title("Asociar columnas");
    await press("Cancelar");
    await title("Importar");
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
  });

  it("follows Rust's cancellable: it stays, out of reach, with its reason", async () => {
    await reading();
    await say({ step: "reading", cancellable: true });
    await bar("Leyendo el archivo…");
    expect(await button("Cancelar")).not.toHaveAttribute("aria-disabled", "true");
    await say({ step: "saving", cancellable: false });
    await bar("Guardando…");
    await expectLocked("Cancelar", "Ya no se puede cancelar: se está guardando.");
    fireEvent.click(await button("Cancelar"));
    expect(api.import.cancel).not.toHaveBeenCalled();
    await say({ step: "undoing", cancellable: false });
    await bar("Deshaciendo…");
    await expectLocked("Cancelar", "Deshacer no se puede cancelar.");
  });
});

describe("C10: leaving an import running", () => {
  it("never cancels, and coming back shows the block at its current step", async () => {
    const { late } = await reading();
    await bar("Leyendo el archivo…");
    go("Categorías");
    await title("Categorías");
    expect(api.import.cancel).not.toHaveBeenCalled();
    await say({ step: "matching", done: 10, total: 47 });
    go("Importar");
    await bar("Buscando duplicados…");
    await act(async () => late.resolve(detected()));
    await title("Asociar columnas");
  });

  it("ended elsewhere with a review ready, says so and Abrir opens it", async () => {
    const { at, late } = await reading();
    go("Categorías");
    await title("Categorías");
    const elsewhere = screen.getByRole("link", { name: "Transacciones" });
    act(() => elsewhere.focus());
    await act(async () => late.resolve(detected({ profiles: [profile("p-1", "Banco Prueba")] })));
    expect(await screen.findByText("Revisión lista: cartola-dic.csv")).toBeInTheDocument();
    expect(at()).toBe("/categories");
    expect(elsewhere).toHaveFocus();
    fireEvent.click(await button("Abrir"));
    await title("Revisar importación");
    expect(at()).toBe("/import/b-new");
  });

  it("ended elsewhere with a step missing, keeps it: Importar opens it without the toast", async () => {
    const { at, late } = await reading();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(detected()));
    expect(await screen.findByText("Falta un paso para importar cartola-dic.csv.")).toBeInTheDocument();
    expect(at()).toBe("/categories");
    go("Importar");
    await title("Asociar columnas");
    expect(screen.getByText("cartola-dic.csv")).toBeInTheDocument();
    expect(api.import.detect).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["ready", detected({ fileName: "cartola\u202e.csv", profiles: [profile("p-1", "Banco Prueba")] }), "Revisión lista: cartola.csv"],
    ["with a step missing", detected({ fileName: "cartola\u202e.csv" }), "Falta un paso para importar cartola.csv."],
  ])("no file name turns the toast that says it is %s", async (_, found, text) => {
    api.import.stage.mockImplementation(() => Promise.resolve(batch("b-new", "cartola\u202e.csv")));
    const { late } = await reading();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(found));
    expect(await screen.findByText(text)).toBeInTheDocument();
  });

  it("ended elsewhere with a step missing, Abrir opens it", async () => {
    const { late } = await reading();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(detected()));
    fireEvent.click(await button("Abrir"));
    await title("Asociar columnas");
  });

  it("ended elsewhere refused, says why in a toast", async () => {
    const { at, late } = await reading();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.reject(new ApiError("IMPORT_PARSE", "x", { file: "errors.import.damaged" })));
    expect(await screen.findByText("El archivo está dañado y no se puede leer. Descárgalo de nuevo.")).toBeInTheDocument();
    expect(at()).toBe("/categories");
  });

  it("cancelled after leaving Asociar columnas, its fields are not kept", async () => {
    await openColumns();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    const late = deferred<ImportBatchDto>();
    api.import.stage.mockReturnValueOnce(late.promise);
    await prepare();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.reject(cancelled()));
    expect(await screen.findByText("Importación cancelada.")).toBeInTheDocument();
    go("Importar");
    await title("Importar");
    expect(await button("Elegir archivo")).toBeInTheDocument();
  });
});

describe("C11: the file's path", () => {
  it("is never in the URL, in storage or on screen", async () => {
    const app = await openColumns();
    const nowhere = () => {
      const stored = [localStorage, sessionStorage].map((s) => JSON.stringify({ ...s })).join();
      for (const place of [app.href(), stored, document.body.innerHTML]) expect(place).not.toContain(FOLDER);
    };
    nowhere();
    fillRequired();
    nameFormat("Cartola Banco Prueba");
    await prepare();
    await title("Revisar importación");
    nowhere();
    expect(api.import.stage).toHaveBeenCalledWith(expect.objectContaining({ path: PATH }));
  });

  it("is lost in a reload: Asociar columnas returns to Importar", async () => {
    const { at } = open("/import/columns");
    await title("Importar");
    expect(at()).toBe("/import");
  });

  it("is not needed to show an import still running after a reload, with no file name", async () => {
    db.progress = step({ step: "matching", done: 10, total: 47 });
    await openImport();
    await bar("Buscando duplicados…");
    expect(screen.queryByText(/\.csv/)).not.toBeInTheDocument();
    await act(async () => report(null));
    await noBar();
  });
});

it("C12: while an import runs, what would start or change another is out of reach, described by the step", async () => {
  db.batches = [batch("b-1", "otra.csv"), committed("b-2", "cartola-nov.csv")];
  await reading();
  // Before the block takes the cards' place their controls are still on screen.
  for (const name of ["Elegir archivo", "Continuar con otra.csv", "Deshacer la importación de cartola-nov.csv"])
    await expectLocked(name, "Leyendo el archivo…");
  const menu = await button("Más acciones para otra.csv");
  act(() => menu.focus());
  fireEvent.keyDown(menu, { key: "Enter" });
  const discard = await screen.findByRole("menuitem", { name: "Descartar…" });
  expect(discard).toHaveAttribute("aria-disabled", "true");
  expect(discard).toHaveAccessibleDescription(expect.stringContaining("Leyendo el archivo…") as unknown as string);
  fireEvent.click(discard);
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  fireEvent.keyDown(discard, { key: "Escape" });
  await bar("Leyendo el archivo…");
  await say({ step: "matching", done: 1, total: 2 });
  await expectLocked("Elegir archivo", "Buscando duplicados…");
  await chooseFile();
  expect(api.dialog.openFile).toHaveBeenCalledTimes(1);
});
