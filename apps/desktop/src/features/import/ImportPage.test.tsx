// What the acceptance tests of U1 left unproven: each of these behaviours could be removed unnoticed.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { ApiError, type ImportDetectDto } from "@mr-krabs/api-client";

import "@/i18n";
import { api, committed, db, deferred, profile, resetImports, undoPreview } from "@/acceptance/m5-import-fixtures";
import { chooseFile, choose, openImport } from "@/acceptance/m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("@/acceptance/m5-import-fixtures")).api,
  transport: "http",
}));

beforeEach(() => resetImports((code) => new ApiError(code as "NOT_FOUND", "x")));

it("a file refused after focus moved on brings it back to Elegir archivo", async () => {
  const late = deferred<ImportDetectDto>();
  api.import.detect.mockReturnValueOnce(late.promise);
  await openImport();
  await chooseFile();
  act(() => screen.getByRole("link", { name: "Reglas" }).focus());
  await act(async () => late.reject(new ApiError("IMPORT_PARSE", "x", { file: "errors.import.damaged" })));
  await waitFor(() => expect(screen.getByRole("button", { name: "Elegir archivo" })).toHaveFocus());
});

it("a format that is already Hogar doesn't warn about sharing it", async () => {
  db.profiles = [profile("p-1", "Compartido", { scope: "household", lastAccountId: "a-priv" })];
  await openImport();
  await choose("Compartido", "Cambiar nombre o alcance…");
  const dialog = within(await screen.findByRole("dialog", { name: "Cambiar formato" }));
  expect(dialog.getByRole("radio", { name: "Hogar" })).toBeChecked();
  expect(dialog.getByRole("status")).toBeEmptyDOMElement();
  fireEvent.click(dialog.getByRole("radio", { name: "Solo en este Mac" }));
  fireEvent.click(dialog.getByRole("radio", { name: "Hogar" }));
  expect(dialog.getByRole("status")).toBeEmptyDOMElement();
});

it("a big import's counts are written as in the progress block", async () => {
  db.batches = [committed("b-1", "grande.csv", { createdCount: 1900 })];
  api.import.undoPreview.mockResolvedValueOnce(undoPreview({ deletedCount: 1900 }));
  await openImport();
  expect((await screen.findByText("grande.csv")).closest("li")).toHaveTextContent("1.900 nuevos");
  fireEvent.click(screen.getByRole("button", { name: "Deshacer la importación de grande.csv" }));
  expect(await screen.findByText("Se eliminan 1.900 movimientos creados por la importación.")).toBeInTheDocument();
});
