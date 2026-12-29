// REQ-515, criteria 32–36 of `.workflow/brief.md` (U1): the undo preview
// (design-system/mr-krabs/pages/importar.md "Undo preview") and a review that is gone.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportUndoDto, type ImportUndoPreviewDto, type UndoBlockerDto } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, committed, db, deferred, report, resetImports, step, undone, undoPreview } from "./m5-import-fixtures";
import { button, dialogGone, focused, open, openImport, press, rowOf } from "./m5-import-screen";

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
beforeEach(() => {
  db.batches = [committed("b-1", "uno.csv"), committed("b-2", "cartola-nov.csv"), committed("b-3", "tres.csv")];
});
const opener = "Deshacer la importación de cartola-nov.csv";
async function openUndo() {
  await press(opener);
  return within(await screen.findByRole("dialog", { name: "Deshacer importación" }));
}
type Dialog = Awaited<ReturnType<typeof openUndo>>;
const confirm = (d: Dialog) => fireEvent.click(d.getByRole("button", { name: "Deshacer importación" }));
const KEEPS = "Las categorías, formatos y reglas creados se quedan.";

describe("C32: the preview", () => {
  it("shows every line that applies, in the plural, with focus on the title", async () => {
    api.import.undoPreview.mockResolvedValue(
      undoPreview({
        editedCount: 2,
        restoredCount: 4,
        unpaidRecurring: { count: 2, names: ["Arriendo", "Luz"] },
        laterMerges: [{ count: 3, fileName: "visa.xlsx" }, { count: 1, fileName: "otra.csv" }],
        changesSettlement: true,
      }),
    );
    await openImport();
    const d = await openUndo();
    expect(api.import.undoPreview).toHaveBeenCalledWith("b-2");
    for (const text of [
      "Se eliminan 38 movimientos creados por la importación.",
      "2 de ellos los editaste después; también se eliminan.",
      "4 movimientos que ya tenías se quedan y vuelven a como estaban, salvo lo que cambiaste después.",
      "2 recurrentes vuelven a quedar pendientes: Arriendo, Luz.",
      "3 movimientos también están unidos a otra importación (visa.xlsx); se eliminan igual.",
      "1 movimiento también está unido a otra importación (otra.csv); se elimina igual.",
      "Hay un pago entre ustedes posterior: va a cambiar quién le debe a quién.",
      KEEPS,
    ])
      expect(await d.findByText(text)).toBeInTheDocument();
    expect(screen.getByRole("dialog")).toHaveTextContent("cartola-nov.csv · 20 dic 2026");
    await focused(() => d.getByRole("heading", { name: "Deshacer importación" }));
  });

  it("uses the singular, and leaves out what doesn't apply", async () => {
    api.import.undoPreview.mockResolvedValue(
      undoPreview({ deletedCount: 1, editedCount: 1, restoredCount: 1, unpaidRecurring: { count: 1, names: ["Luz"] } }),
    );
    await openImport();
    const d = await openUndo();
    for (const text of [
      "Se elimina 1 movimiento creado por la importación.",
      "1 de ellos lo editaste después; también se elimina.",
      "1 movimiento que ya tenías se queda y vuelve a como estaba, salvo lo que cambiaste después.",
      "1 recurrente vuelve a quedar pendiente: Luz.",
    ])
      expect(await d.findByText(text)).toBeInTheDocument();
    expect(d.queryByText(/unid[oa]s? a otra importación|pago entre ustedes/)).not.toBeInTheDocument();
  });

  it("says so when the import wrote nothing", async () => {
    api.import.undoPreview.mockResolvedValue(undoPreview({ deletedCount: 0 }));
    await openImport();
    const d = await openUndo();
    expect(await d.findByText("No creó ni cambió movimientos.")).toBeInTheDocument();
    expect(d.queryByText(/Se eliminan? 0/)).not.toBeInTheDocument();
  });

  it("nothing is undone without its button, which sends the preview's token", async () => {
    await openImport();
    let d = await openUndo();
    await d.findByText(KEEPS);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: opener }));
    expect(api.import.undo).not.toHaveBeenCalled();
    d = await openUndo();
    await d.findByText(KEEPS);
    confirm(d);
    expect(api.import.undo).toHaveBeenCalledTimes(1);
    expect(api.import.undo).toHaveBeenCalledWith({ batchId: "b-2", token: "tok-1" });
  });
});

describe("C33: undoing", () => {
  it("locks the dialog until Rust accepts, then the block shows and the row says it was undone", async () => {
    const answer = api.import.undo.getMockImplementation()!;
    const late = deferred<void>();
    api.import.undo.mockImplementation(async (input) => (await late.promise, answer(input)));
    const { qc } = await openImport();
    const refreshed = vi.spyOn(qc, "invalidateQueries");
    const accounts = api.account.list.mock.calls.length;
    const d = await openUndo();
    await d.findByText(KEEPS);
    confirm(d);
    await waitFor(() => expect(d.getByRole("button", { name: "Deshacer importación" })).toHaveAttribute("aria-disabled", "true"));
    expect(d.getByRole("button", { name: "Cancelar" })).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    expect(screen.getByRole("dialog")).toBeInTheDocument();
    await act(async () => report(step({ step: "undoing", cancellable: false })));
    await dialogGone();
    await screen.findByRole("progressbar", { name: "Deshaciendo…" });
    expect(screen.queryByRole("button", { name: "Deshacer la importación de cartola-nov.csv" })).not.toBeInTheDocument();
    await focused(() => screen.getByRole("heading", { level: 2, name: "Importar" }));
    await act(async () => {
      late.resolve();
      report(null);
    });
    expect(await screen.findByText("Importación deshecha")).toBeInTheDocument();
    const row = await rowOf("cartola-nov.csv");
    await waitFor(() => expect(row).toHaveTextContent("Deshecha el 27 dic 2026"));
    expect(within(row).queryByRole("button")).not.toBeInTheDocument();
    await focused(() => screen.getByRole("button", { name: "Deshacer la importación de tres.csv" }));
    expect(api.account.list.mock.calls.length).toBeGreaterThan(accounts);
    expect(refreshed).toHaveBeenCalledWith(); // no filter: transactions, budgets and the rest too
    expect(screen.queryByRole("button", { name: "Deshacer" })).not.toBeInTheDocument();
  });

  it("answered at once, closes too, and focus goes to the previous row, then Elegir archivo", async () => {
    db.batches = [committed("b-1", "uno.csv"), committed("b-2", "cartola-nov.csv")];
    await openImport();
    const d = await openUndo();
    await d.findByText(KEEPS);
    confirm(d);
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Deshacer la importación de uno.csv" }));
    await press("Deshacer la importación de uno.csv");
    const last = within(await screen.findByRole("dialog", { name: "Deshacer importación" }));
    await last.findByText(KEEPS);
    confirm(last);
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
  });
});

it("C34: blocked, it lists each reason with a link to its transaction, and only Cerrar", async () => {
  const blocker = (over: Partial<UndoBlockerDto>): UndoBlockerDto => ({
    entryId: "t-1", date: "2026-11-12", description: "FARMACIA SUR", reason: "reconciled", participantName: null, ...over,
  });
  api.import.undoPreview.mockResolvedValue(
    undoPreview({ blockers: [blocker({}), blocker({ entryId: "t-2", description: "CENA", reason: "reimbursed", participantName: "Amiga Prueba" })] }),
  );
  const { at, href } = await openImport();
  const d = await openUndo();
  expect(await d.findByText("No se puede deshacer todavía:")).toBeInTheDocument();
  const reasons = d.getAllByRole("listitem").map((li) => li.textContent);
  expect(reasons).toEqual(["FARMACIA SUR, 12 nov 2026: está conciliado.", "CENA, 12 nov 2026: Amiga Prueba ya te reembolsó su parte."]);
  expect(d.getByText("Se deshace todo o nada.")).toBeInTheDocument();
  expect(d.getAllByRole("button").map((b) => b.textContent)).toEqual(["Cerrar"]);
  const links = d.getAllByRole("link");
  expect(links).toHaveLength(2);
  fireEvent.click(links[1]!);
  await waitFor(() => expect(at()).toBe("/transactions"));
  expect(href()).toContain("entryId=t-2");
  expect(api.import.undo).not.toHaveBeenCalled();
});

describe("C35: when it can't go on", () => {
  it("something changed: shows the new preview and undoes nothing until asked again", async () => {
    await openImport();
    const d = await openUndo();
    await d.findByText(KEEPS);
    api.import.undo.mockResolvedValueOnce({ type: "preview_changed", preview: undoPreview({ token: "tok-2", deletedCount: 37 }) });
    confirm(d);
    expect(await d.findByText("Algo cambió; revisa de nuevo.")).toBeInTheDocument();
    expect(d.getByText("Se eliminan 37 movimientos creados por la importación.")).toBeInTheDocument();
    expect(db.batches[1]!.status).toBe("committed");
    expect(api.import.undo).toHaveBeenCalledTimes(1);
    confirm(d);
    await waitFor(() => expect(api.import.undo).toHaveBeenLastCalledWith({ batchId: "b-2", token: "tok-2" }));
  });

  it("loading shows only Cancelar, and an answer after closing is dropped", async () => {
    const late = deferred<ImportUndoPreviewDto>();
    api.import.undoPreview.mockReturnValueOnce(late.promise);
    await openImport();
    const d = await openUndo();
    expect(d.getByText("Cargando…").closest('[aria-busy="true"]')).not.toBeNull();
    expect(d.getAllByRole("button").map((b) => b.textContent)).toEqual(["Cancelar"]);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await act(async () => late.resolve(undoPreview({ deletedCount: 5 })));
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(await (await openUndo()).findByText("Se eliminan 38 movimientos creados por la importación.")).toBeInTheDocument();
  });

  it("a load error offers Reintentar", async () => {
    api.import.undoPreview.mockRejectedValueOnce(new ApiError("INTERNAL", "x"));
    await openImport();
    const d = await openUndo();
    fireEvent.click(await d.findByRole("button", { name: "Reintentar" }));
    expect(await d.findByText(KEEPS)).toBeInTheDocument();
  });

  it("not yet available: says so in the dialog, never as an error", async () => {
    api.import.undoPreview.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    await openImport();
    const d = await openUndo();
    expect(await d.findByText("Aún no disponible")).toBeInTheDocument();
    expect(d.queryByRole("alert")).not.toBeInTheDocument();
    expect(d.queryByRole("button", { name: "Deshacer importación" })).not.toBeInTheDocument();
  });

  it("a refused undo keeps the dialog open with its message", async () => {
    const late = deferred<ImportUndoDto>();
    api.import.undo.mockReturnValueOnce(late.promise);
    await openImport();
    const d = await openUndo();
    await d.findByText(KEEPS);
    confirm(d);
    await act(async () => late.reject(new ApiError("INTERNAL", "x")));
    expect(await d.findByText("Algo salió mal. Intenta de nuevo.")).toBeInTheDocument();
    expect(await rowOf("cartola-nov.csv")).not.toHaveTextContent("Deshecha");
  });
});

describe("C36: a review that isn't open any more", () => {
  it.each([
    ["one that doesn't exist", () => {}],
    ["one already undone", () => void (db.batches = [undone("b-9", "vieja.csv")])],
  ])("%s goes to Importar and says so", async (_, arrange) => {
    arrange();
    const { at } = open("/import/b-9");
    await focused(() => screen.getByRole("heading", { level: 2, name: "Importar" }));
    expect(at()).toBe("/import");
    expect(await screen.findByText("Esa revisión ya no existe.")).toBeInTheDocument();
    expect(await button("Elegir archivo")).toBeInTheDocument();
  });
});

describe("A file name with marks that turn the reading direction", () => {
  const NAME = "cartola\u202e.csv";
  it("no file name turns the undo dialog", async () => {
    db.batches = [committed("b-9", NAME)];
    api.import.undoPreview.mockResolvedValue(undoPreview({ laterMerges: [{ count: 2, fileName: NAME }] }));
    await openImport();
    await press(/^Deshacer la importación/);
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(dialog).toHaveTextContent(/2 .*cartola\.csv/));
    expect(dialog.textContent).not.toMatch(/\u202e/);
  });

  it.each([
    ["what blocks it", { blockers: [{ entryId: "t-1", date: "2026-11-12", description: "CENA\u202e", reason: "reimbursed", participantName: "Amiga\u202e" }] }, "CENA, 12 nov 2026: Amiga ya te reembolsó su parte."],
    ["the items to pay again", { unpaidRecurring: { count: 2, names: ["Luz\u202e", "Agua"] } }, /Luz, Agua/],
  ] as const)("nor any other text in it: %s", async (_, over, text) => {
    db.batches = [committed("b-9", "cartola.csv")];
    api.import.undoPreview.mockResolvedValue(undoPreview(over as never));
    await openImport();
    await press(/^Deshacer la importación/);
    const dialog = await screen.findByRole("dialog");
    await waitFor(() => expect(dialog).toHaveTextContent(text));
  });
});
