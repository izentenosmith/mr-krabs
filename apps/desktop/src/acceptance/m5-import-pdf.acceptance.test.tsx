// REQ-515, criteria 29–31 of `.workflow/brief.md` (U1): a PDF's password and account
// (design-system/mr-krabs/pages/importar.md "The two dialogs of a PDF"), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportBatchDto, type ImportDetectDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, deferred, detectedPdf, PDF_PATH, profile, resetImports } from "./m5-import-fixtures";
import { button, chooseFile, dialogGone, focused, go, openImport, pick, press, title } from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-import-fixtures")).api,
  transport: "http",
}));

const SECRET = "clave-inventada-7";
const HINT = "La usamos solo para abrir el archivo. No la guardamos.";
const NEEDED = "El archivo tiene contraseña. Escríbela para abrirlo.";
const WRONG = "La contraseña no es correcta. Escríbela de nuevo.";
const NOT_PESOS = "Este PDF está en pesos. Elige una cuenta en pesos.";

const known = (over = {}) => detectedPdf({ profiles: [profile("p-pdf", "Cartola PDF", { mapping: null, ...over })] });
// A raw message is never shown, whatever it holds.
const refusal = (reason: string) => new ApiError("IMPORT_PARSE", `raw ${SECRET} ${PDF_PATH}`, { file: `errors.import.${reason}` });
/** Rust opens the file with the right password only. */
function lock(answer: ImportDetectDto) {
  api.import.detect.mockImplementation(({ password }: { password?: string | null }) =>
    password === SECRET ? Promise.resolve(answer) : Promise.reject(refusal(password ? "passwordWrong" : "passwordNeeded")),
  );
}

beforeEach(() => {
  resetImports((code) => new ApiError(code as "NOT_FOUND", "x"));
  localStorage.clear();
  sessionStorage.clear();
  api.dialog.openFile.mockResolvedValue(PDF_PATH);
  api.import.detect.mockResolvedValue(detectedPdf());
});
afterEach(async () => {
  toast.dismiss();
  vi.restoreAllMocks();
  await i18n.changeLanguage("es-CL");
});

const passwordDialog = () => screen.findByRole("dialog", { name: "Abrir archivo con contraseña" });
const accountDialog = () => screen.findByRole("dialog", { name: "Elegir cuenta" });
const password = () => screen.getByLabelText<HTMLInputElement>("Contraseña del archivo");
const account = () => screen.getByRole<HTMLSelectElement>("combobox", { name: "Cuenta" });
async function enter(text: string) {
  await passwordDialog();
  fireEvent.change(password(), { target: { value: text } });
  await press("Abrir archivo");
}
const lastStage = () => api.import.stage.mock.lastCall?.[0] as Record<string, unknown>;
const lastDetect = () => api.import.detect.mock.lastCall?.[0] as { path: string; password?: string | null };

describe("C29: a PDF never opens Asociar columnas", () => {
  it("with a known layout and account goes straight to the review", async () => {
    api.import.detect.mockResolvedValue(known());
    const app = await openImport();
    await chooseFile();
    await title("Revisar importación");
    expect(app.at()).toBe("/import/b-new");
    expect(lastStage()).toMatchObject({ path: PDF_PATH, accountId: "a-home", profile: { type: "saved", id: "p-pdf" } });
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("the first time asks only for Cuenta, and lets the app keep its format", async () => {
    const app = await openImport();
    await chooseFile();
    const dialog = within(await accountDialog());
    expect(app.at()).toBe("/import");
    expect(dialog.getAllByRole("combobox")).toHaveLength(1);
    expect(dialog.queryByRole("textbox")).not.toBeInTheDocument();
    expect(await dialog.findByRole("option", { name: "Visa Hogar" })).toBeInTheDocument();
    expect(dialog.queryByRole("option", { name: "Por cobrar" })).not.toBeInTheDocument();
    pick(account(), "Visa Hogar");
    await press("Preparar revisión");
    await title("Revisar importación");
    await dialogGone();
    expect(api.import.stage).toHaveBeenCalledTimes(1);
    expect(lastStage()).toMatchObject({ path: PDF_PATH, accountId: "a-home", profile: { type: "built_in" } });
    expect(api.import.preview).not.toHaveBeenCalled();
  });

  it("asks for Cuenta when the one last used is no longer live", async () => {
    api.import.detect.mockResolvedValue(known({ lastAccountId: null }));
    await openImport();
    await chooseFile();
    await accountDialog();
    expect(account()).toHaveValue("");
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("says when no account is chosen, and sends nothing", async () => {
    await openImport();
    await chooseFile();
    await accountDialog();
    await press("Preparar revisión");
    await waitFor(() => expect(account()).toHaveAccessibleDescription("Elige una cuenta."));
    await focused(account);
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("Edge case: an account that isn't in pesos is refused under Cuenta, and another can be chosen", async () => {
    api.import.stage.mockRejectedValueOnce(new ApiError("CURRENCY_MISMATCH", "x", { accountId: "errors.field.invalid" }));
    await openImport();
    await chooseFile();
    await accountDialog();
    await screen.findByRole("option", { name: "Dólares" });
    pick(account(), "Dólares");
    await press("Preparar revisión");
    await screen.findByText(NOT_PESOS);
    expect(account()).toHaveAccessibleDescription(NOT_PESOS);
    expect(account()).toHaveValue("a-usd");
    pick(account(), "Visa Hogar");
    expect(screen.queryByText(NOT_PESOS)).not.toBeInTheDocument();
    await press("Preparar revisión");
    await title("Revisar importación");
    expect(lastStage()).toMatchObject({ accountId: "a-home" });
  });

  it("Edge case: a known account that is refused is asked again, with the reason", async () => {
    api.import.detect.mockResolvedValue(known());
    api.import.stage.mockRejectedValueOnce(new ApiError("CURRENCY_MISMATCH", "x", { accountId: "errors.field.invalid" }));
    const app = await openImport();
    await chooseFile();
    await accountDialog();
    await waitFor(() => expect(account()).toHaveAccessibleDescription(NOT_PESOS));
    expect(app.at()).toBe("/import");
  });

  it("Cancelar leaves Importar as it was", async () => {
    const app = await openImport();
    await chooseFile();
    await accountDialog();
    await press("Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
    expect(app.at()).toBe("/import");
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("read while the user is elsewhere, waits for them on Importar", async () => {
    const late = deferred<ImportDetectDto>();
    api.import.detect.mockReturnValueOnce(late.promise);
    const app = await openImport();
    await chooseFile();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(detectedPdf()));
    await screen.findByText("Falta un paso para importar cartola-dic.pdf.");
    expect(app.at()).toBe("/categories");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    go("Importar");
    await accountDialog();
    expect(app.at()).toBe("/import");
  });
});

describe("C30: a locked PDF", () => {
  it("asks for its password, says when it is wrong and lets the user try again", async () => {
    lock(known());
    await openImport();
    await chooseFile();
    const dialog = await passwordDialog();
    expect(dialog).toHaveTextContent(NEEDED);
    expect(password()).toHaveAttribute("type", "password");
    expect(password()).toHaveAccessibleDescription(HINT);
    await focused(password);
    await enter("otra");
    await screen.findByText(WRONG);
    expect(password()).toHaveAccessibleDescription(expect.stringContaining(WRONG) as unknown as string);
    expect(password()).toHaveValue("");
    await focused(password);
    await enter(SECRET);
    await title("Revisar importación");
    await dialogGone();
    expect(lastDetect()).toEqual({ path: PDF_PATH, password: SECRET });
    expect(lastStage()).toMatchObject({ path: PDF_PATH, password: SECRET, accountId: "a-home" });
  });

  it("asks for its account after its password, and for the password only once", async () => {
    lock(detectedPdf());
    await openImport();
    await chooseFile();
    await enter(SECRET);
    await accountDialog();
    expect(screen.queryByLabelText("Contraseña del archivo")).not.toBeInTheDocument();
    pick(account(), "Visa Hogar");
    await press("Preparar revisión");
    await title("Revisar importación");
    expect(api.import.detect).toHaveBeenCalledTimes(2);
    expect(lastStage()).toMatchObject({ password: SECRET, accountId: "a-home", profile: { type: "built_in" } });
  });

  it("sends nothing while the field is empty", async () => {
    lock(known());
    await openImport();
    await chooseFile();
    await passwordDialog();
    await press("Abrir archivo");
    await waitFor(() => expect(password()).toHaveAttribute("aria-invalid", "true"));
    expect(api.import.detect).toHaveBeenCalledTimes(1);
  });

  it("Abuse case: its password is never in the URL, storage, a cache, the console or on screen", async () => {
    const said = (["log", "info", "warn", "error", "debug"] as const).map((level) => vi.spyOn(console, level));
    lock(detectedPdf());
    const app = await openImport();
    // An error's message and an object's fields too, which a plain conversion to text loses.
    const all = (value: unknown) => JSON.stringify(value, (_, v: unknown) => (v instanceof Error ? { ...v, message: v.message, stack: v.stack } : v));
    const nowhere = () => {
      const stored = [localStorage, sessionStorage].map((s) => JSON.stringify({ ...s })).join();
      const cached = all([
        app.qc.getQueryCache().getAll().map((q) => [q.queryKey, q.state]),
        app.qc.getMutationCache().getAll().map((m) => m.state),
      ]);
      const logged = said.flatMap((spy) => spy.mock.calls.flat().map((x) => (typeof x === "object" ? all(x) : String(x)))).join();
      for (const place of [app.href(), stored, cached, logged, document.body.innerHTML]) expect(place).not.toContain(SECRET);
    };
    await chooseFile();
    await passwordDialog();
    nowhere(); // Rust's raw message holds it here
    await enter(SECRET);
    await accountDialog();
    nowhere();
    api.import.stage.mockRejectedValueOnce(refusal("cannotOpen"));
    pick(account(), "Visa Hogar");
    await press("Preparar revisión");
    await screen.findByText("No se pudo abrir el archivo. Elige otro.");
    nowhere();
  });

  /** Chooses the same file again: Rust is asked without a password, so nothing kept it. */
  async function isForgotten() {
    await chooseFile();
    await passwordDialog();
    expect(lastDetect().password ?? null).toBeNull();
    expect(password()).toHaveValue("");
  }

  it("is forgotten when the user cancels, on either dialog", async () => {
    lock(detectedPdf());
    await openImport();
    await chooseFile();
    await passwordDialog();
    fireEvent.change(password(), { target: { value: SECRET } });
    await press("Cancelar");
    await dialogGone();
    await isForgotten();
    await enter(SECRET);
    await accountDialog();
    await press("Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
    await isForgotten();
  });

  it("is forgotten when the review is ready", async () => {
    lock(known());
    await openImport();
    await chooseFile();
    await enter(SECRET);
    await title("Revisar importación");
    go("Importar");
    await title("Importar");
    await isForgotten();
  });

  it("is forgotten when the user leaves: the step that waits asks for it again", async () => {
    const late = deferred<ImportDetectDto>();
    lock(detectedPdf());
    await openImport();
    await chooseFile();
    await passwordDialog();
    api.import.detect.mockReturnValueOnce(late.promise);
    await enter(SECRET);
    // The dialog gives its place to the block, and the user can go.
    await screen.findByRole("progressbar");
    await dialogGone();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(detectedPdf()));
    await screen.findByText("Falta un paso para importar cartola-dic.pdf.");
    go("Importar");
    await passwordDialog();
    expect(password()).toHaveValue("");
    expect(api.import.stage).not.toHaveBeenCalled();
  });

  it("can be cancelled from the block while it is prepared", async () => {
    const late = deferred<ImportBatchDto>();
    lock(detectedPdf());
    await openImport();
    await chooseFile();
    await enter(SECRET);
    await accountDialog();
    api.import.stage.mockReturnValueOnce(late.promise);
    pick(account(), "Visa Hogar");
    await press("Preparar revisión");
    await screen.findByRole("progressbar");
    await dialogGone();
    await press("Cancelar");
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
    await act(async () => late.reject(new ApiError("IMPORT_CANCELLED", "x")));
    await screen.findByText("Importación cancelada.");
    await waitFor(() => expect(screen.queryByRole("progressbar")).not.toBeInTheDocument());
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await isForgotten();
  });
});

describe("C31: a PDF's own words", () => {
  it("the file dialog offers PDF files", async () => {
    await openImport();
    await chooseFile();
    await waitFor(() => expect(api.dialog.openFile).toHaveBeenCalled());
    const { filters } = api.dialog.openFile.mock.lastCall![0] as { filters: { extensions: string[] }[] };
    expect(filters[0]!.extensions).toEqual(["csv", "txt", "xlsx", "xls", "pdf"]);
  });

  it.each([
    ["lockUnsupported", "No podemos abrir este tipo de contraseña. Guarda una copia sin contraseña y elígela.", "We can't open this type of password. Save a copy without one and choose it."],
    ["noText", "El PDF no tiene texto que podamos leer. Descarga los movimientos como Excel o CSV.", "The PDF has no text we can read. Download the transactions as Excel or CSV."],
    ["unknownLayout", "Todavía no leemos este tipo de PDF. Descarga los movimientos como Excel o CSV.", "We don't read this type of PDF yet. Download the transactions as Excel or CSV."],
    ["typeMismatch", "El contenido no corresponde al tipo de archivo. Descárgalo de nuevo como CSV, XLSX, XLS o PDF.", "The content doesn't match the file type. Download it again as CSV, XLSX, XLS or PDF."],
  ])("%s: says so on Importar in both languages, with no dialog", async (reason, es, en) => {
    api.import.detect.mockRejectedValueOnce(refusal(reason));
    const app = await openImport();
    await chooseFile();
    expect(await screen.findByRole("alert")).toHaveTextContent(es);
    for (const secret of [SECRET, PDF_PATH, "raw"]) expect(document.body.innerHTML).not.toContain(secret);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
    expect(app.at()).toBe("/import");
    await act(async () => void (await i18n.changeLanguage("en")));
    expect(screen.getByRole("alert")).toHaveTextContent(en);
  });

  it("asks for the password and the account in English too", async () => {
    lock(detectedPdf());
    await openImport();
    await chooseFile();
    await passwordDialog();
    await act(async () => void (await i18n.changeLanguage("en")));
    const dialog = await screen.findByRole("dialog", { name: "Open a file with a password" });
    expect(dialog).toHaveTextContent("The file has a password. Enter it to open the file.");
    const field = screen.getByLabelText("File password");
    expect(field).toHaveAccessibleDescription("We only use it to open the file. We don't keep it.");
    fireEvent.change(field, { target: { value: "otra" } });
    await press("Open file");
    await screen.findByText("The password isn't correct. Enter it again.");
    fireEvent.change(screen.getByLabelText("File password"), { target: { value: SECRET } });
    await press("Open file");
    await screen.findByRole("dialog", { name: "Choose account" });
    api.import.stage.mockRejectedValueOnce(new ApiError("CURRENCY_MISMATCH", "x", { accountId: "errors.field.invalid" }));
    pick(await screen.findByRole("combobox", { name: "Account" }), "Dólares");
    await press("Prepare review");
    expect(await screen.findByText("This PDF is in pesos. Choose an account in pesos.")).toBeInTheDocument();
    expect(await button("Cancel")).toBeInTheDocument();
  });
});
