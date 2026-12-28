// The edges of a PDF's two dialogs that the acceptance tests of U1 don't reach.
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { ApiError, type ImportBatchDto, type ImportDetectDto } from "@mr-krabs/api-client";

import "@/i18n";
import { api, deferred, detectedPdf, PDF_PATH, profile, resetImports } from "@/acceptance/m5-import-fixtures";
import { chooseFile, dialogGone, go, openImport, pick, press, title } from "@/acceptance/m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("@/acceptance/m5-import-fixtures")).api,
  transport: "http",
}));

const SECRET = "clave-inventada-7";
const refusal = (reason: string) => new ApiError("IMPORT_PARSE", "x", { file: `errors.import.${reason}` });

beforeEach(() => {
  resetImports((code) => new ApiError(code as "NOT_FOUND", "x"));
  api.dialog.openFile.mockResolvedValue(PDF_PATH);
  api.import.detect.mockResolvedValue(detectedPdf());
});

const password = () => screen.findByLabelText<HTMLInputElement>("Contraseña del archivo");
const account = () => screen.findByRole<HTMLSelectElement>("combobox", { name: "Cuenta" });
const typePassword = async () => fireEvent.change(await password(), { target: { value: SECRET } });
async function chooseAccount() {
  await screen.findByRole("option", { name: "Visa Hogar" });
  pick(await account(), "Visa Hogar");
}

it("the password typed is never written into the document", async () => {
  api.import.detect.mockRejectedValueOnce(refusal("passwordNeeded"));
  await openImport();
  await chooseFile();
  await typePassword();
  expect(await password()).toHaveValue(SECRET);
  expect(document.body.innerHTML).not.toContain(SECRET);
});

it("is locked until Rust answers, and Esc doesn't close it", async () => {
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockRejectedValueOnce(refusal("passwordNeeded")).mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  await typePassword();
  await press("Abrir archivo");
  expect(await password()).toHaveAttribute("readonly");
  await press("Abrir archivo");
  await press("Cancelar");
  fireEvent.keyDown(document.activeElement!, { key: "Escape" });
  expect(await password()).toBeInTheDocument();
  expect(api.import.detect).toHaveBeenCalledTimes(2);
  await act(async () => late.resolve(detectedPdf()));
  await account();
});

it("the account sent can't be changed while Rust answers", async () => {
  const late = deferred<ImportBatchDto>();
  api.import.stage.mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  await chooseAccount();
  await press("Preparar revisión");
  pick(await account(), "Dólares");
  expect(await account()).toHaveValue("a-home");
  await act(async () => late.reject(new ApiError("IMPORT_CANCELLED", "x")));
  await dialogGone();
});

it("a slow refusal opens the dialog again, with the reason and the field in focus", async () => {
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockRejectedValueOnce(refusal("passwordNeeded")).mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  await typePassword();
  await press("Abrir archivo");
  await screen.findByRole("progressbar");
  await dialogGone();
  await act(async () => late.reject(refusal("passwordWrong")));
  const field = await password();
  expect(field).toHaveValue("");
  expect(field).toHaveAccessibleDescription(expect.stringContaining("La contraseña no es correcta.") as unknown as string);
  await waitFor(() => expect(field).toHaveFocus());
});

it("a file locked with another password while its account was chosen asks for it again", async () => {
  api.import.stage.mockRejectedValueOnce(refusal("passwordNeeded"));
  await openImport();
  await chooseFile();
  await chooseAccount();
  await press("Preparar revisión");
  expect(await password()).toHaveValue("");
});

it("a kept format that is gone says so, and the account can be sent again", async () => {
  api.import.detect.mockResolvedValue(detectedPdf({ profiles: [profile("p-pdf", "Cartola PDF", { mapping: null })] }));
  api.import.stage.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { profile: "errors.field.notFound" }));
  await openImport();
  await chooseFile();
  await screen.findByText("Ese formato ya no existe.");
  await waitFor(async () => expect(await account()).toHaveValue("a-home"));
  await press("Preparar revisión");
  await title("Revisar importación");
  expect(api.import.stage.mock.lastCall![0]).toMatchObject({ accountId: "a-home", profile: { type: "built_in" } });
});

it("a locked file read while the user is elsewhere waits for its password, through other pages too", async () => {
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  go("Categorías");
  await title("Categorías");
  await act(async () => late.reject(refusal("passwordNeeded")));
  await screen.findByText("Falta un paso para importar cartola-dic.pdf.");
  go("Transacciones");
  await title("Transacciones");
  go("Importar");
  await password();
});

it("leaving with the dialog open forgets the file", async () => {
  await openImport();
  await chooseFile();
  await account();
  // As the history or a shortcut would: the page under a dialog can't be clicked.
  fireEvent.click(screen.getByRole("link", { name: "Categorías", hidden: true }));
  await title("Categorías");
  await dialogGone();
  go("Importar");
  await title("Importar");
  await screen.findByRole("button", { name: "Elegir archivo" });
  expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
});

it("with no account to choose, says why it can't be prepared", async () => {
  api.account.list.mockResolvedValue([]);
  await openImport();
  await chooseFile();
  const submit = await screen.findByRole("button", { name: "Preparar revisión" });
  await waitFor(() => expect(submit).toHaveAttribute("aria-disabled", "true"));
  expect(submit).toHaveAccessibleDescription("Crea una cuenta para importar.");
  fireEvent.submit(submit.closest("form")!); // Enter doesn't go through the button
  expect(screen.queryByText("Elige una cuenta.")).not.toBeInTheDocument();
});

it("an account that is gone is asked again, and the file is kept", async () => {
  api.import.stage.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { accountId: "errors.field.notFound" }));
  await openImport();
  await chooseFile();
  await chooseAccount();
  await press("Preparar revisión");
  expect(await screen.findByText("Ya no existe; elige otra opción")).toBeInTheDocument();
  await press("Preparar revisión");
  await title("Revisar importación");
});

it("the password is forgotten by whoever leaves, even if they are back before Rust answers", async () => {
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockRejectedValueOnce(refusal("passwordNeeded")).mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  await typePassword();
  await press("Abrir archivo");
  await screen.findByRole("progressbar");
  go("Categorías");
  await title("Categorías");
  go("Importar");
  await title("Importar");
  await act(async () => late.resolve(detectedPdf()));
  expect(await password()).toHaveValue("");
});
