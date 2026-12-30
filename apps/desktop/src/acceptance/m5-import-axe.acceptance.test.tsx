// REQ-515, criterion 37 of `.workflow/brief.md` (U1): axe (M9/DEC-903 Q8).
import { act, fireEvent, screen } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportDetectDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { expectNoAxeViolations } from "@/test/axe";

import {
  api, batch, committed, db, deferred, detected, detectedPdf, draft, profile, report, resetImports, step, OWN_COPY, undone, undoPreview,
} from "./m5-import-fixtures";
import { choose, chooseFile, fillRequired, openColumns, openImport, prepare, press, radio, rowOf, showResult } from "./m5-import-screen";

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
describe("C37: axe finds nothing on Importar", () => {
  it("empty", async () => {
    await openImport();
    await screen.findByText(OWN_COPY.empty);
    await expectNoAxeViolations();
  });

  it("with every kind of row, a refusal and the progress block", async () => {
    db.batches = [batch("b-1", "abierta.csv"), committed("b-2", "lista.csv"), undone("b-3", "deshecha.csv"), committed("b-4", "ajena.csv", { canUndo: false })];
    db.profiles = [profile("p-1", "Banco Prueba")];
    await openImport();
    await rowOf("ajena.csv");
    await rowOf("Banco Prueba");
    await expectNoAxeViolations();
    api.import.detect.mockRejectedValueOnce(new ApiError("IMPORT_PARSE", "x", { file: "errors.import.damaged" }));
    await chooseFile();
    await screen.findByRole("alert");
    await expectNoAxeViolations();
    api.import.detect.mockReturnValueOnce(deferred<ImportDetectDto>().promise);
    await chooseFile();
    await act(async () => report(step({ step: "matching", done: 10, total: 47 })));
    await screen.findByRole("progressbar");
    await expectNoAxeViolations();
  });

  it("on the format and discard dialogs", async () => {
    db.batches = [batch("b-1", "abierta.csv")];
    db.profiles = [profile("p-1", "Banco Prueba", { scope: "device", lastAccountId: "a-priv" })];
    await openImport();
    await choose("Banco Prueba", "Cambiar nombre o alcance…");
    await screen.findByRole("dialog", { name: "Cambiar formato" });
    fireEvent.click(radio("Hogar"));
    await expectNoAxeViolations();
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    await choose("abierta.csv", "Descartar…");
    await screen.findByRole("dialog", { name: "¿Descartar esta revisión?" });
    await expectNoAxeViolations();
  });

  it("on a PDF's password and account dialogs, with and without errors", async () => {
    const locked = (reason: string) => new ApiError("IMPORT_PARSE", "x", { file: `errors.import.${reason}` });
    api.import.detect.mockRejectedValueOnce(locked("passwordNeeded")).mockRejectedValueOnce(locked("passwordWrong")).mockResolvedValueOnce(detectedPdf());
    await openImport();
    await chooseFile();
    await screen.findByRole("dialog", { name: "Abrir archivo con contraseña" });
    await expectNoAxeViolations();
    const enter = async () => {
      fireEvent.change(screen.getByLabelText("Contraseña del archivo"), { target: { value: "inventada" } });
      await press("Abrir archivo");
    };
    await enter();
    await screen.findByText("La contraseña no es correcta. Escríbela de nuevo.");
    await expectNoAxeViolations();
    await enter();
    await screen.findByRole("dialog", { name: "Elegir cuenta" });
    await expectNoAxeViolations();
    await prepare();
    await screen.findByText("Elige una cuenta.");
    await expectNoAxeViolations();
  });

  it("on the undo dialog, allowed and blocked", async () => {
    db.batches = [committed("b-2", "lista.csv")];
    api.import.undoPreview.mockResolvedValueOnce(undoPreview({ editedCount: 1, changesSettlement: true }));
    await openImport();
    await press("Deshacer la importación de lista.csv");
    await screen.findByText(/pago entre ustedes/);
    await expectNoAxeViolations();
    fireEvent.click(screen.getByRole("button", { name: "Cancelar" }));
    api.import.undoPreview.mockResolvedValueOnce(
      undoPreview({ blockers: [{ entryId: "t-1", date: "2026-11-12", description: "CENA", reason: "reconciled", participantName: null }] }),
    );
    await press("Deshacer la importación de lista.csv");
    await screen.findByText("No se puede deshacer todavía:");
    await expectNoAxeViolations();
  });
});

describe("C37: axe finds nothing on Asociar columnas", () => {
  // One test for each state: three checks of this page in one are too many for a loaded Mac (X-581).
  describe.each([
    ["CSV", detected()],
    ["Excel", detected({ fileName: "tarjeta.xlsx", format: "xlsx", sheets: ["Pesos", "Dólares"], mapping: { ...draft, format: "xlsx", sheet: "Pesos", encoding: null, delimiter: null } })],
  ])("for %s", (_, answer) => {
    beforeEach(async () => {
      api.import.detect.mockResolvedValue(answer);
      await openColumns();
    });

    it("as it opens, on the file's preview", async () => {
      await expectNoAxeViolations();
    });

    it("with errors", async () => {
      await prepare();
      await screen.findByText("Elige una cuenta.");
      await expectNoAxeViolations();
    });

    it("filled in, on the result's preview", async () => {
      await prepare();
      await screen.findByText("Elige una cuenta.");
      fillRequired();
      showResult();
      await screen.findByText("SUPERMERCADO UNO");
      await expectNoAxeViolations();
    });
  });
});
