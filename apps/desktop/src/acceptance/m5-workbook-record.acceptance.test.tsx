// REQ-518 (U4), PR 2 of `.workflow/brief.md`: recording the household's workbook and undoing it
// (pages/importar-planilla.md, pages/importar.md), and what the page's lock left open. Through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";
import { undoToast } from "@/lib/undoToast";

import { undoPreview } from "./m5-import-fixtures";
import { record, review } from "./m5-review-fixtures";
import { filter, rowOf } from "./m5-review-screen";
import { menuItem } from "./m5-import-screen";
import { api, book, change, committed, db, deferred, FILE, holdUpdate, ID, label, loadBook, loose, resetBook, row, settle } from "./m5-workbook-fixtures";
import { absent, accountIn, action, button, choose, click, combo, control, dialog, dialogGone, focused, go, open, openBook, openImport, pick, pickTarget, press, saved, sent, text, title, TITLE, type } from "./m5-workbook-screen";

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

const REVIEW = "Revisar importación";
const BOOK = `/import/${ID}/workbook`;
const NOTHING = "No se importó nada.";
const settle30 = () => act(() => new Promise<void>((r) => setTimeout(r, 30)));
const alerted = (what: string) => waitFor(() => expect(screen.getAllByRole("alert").some((a) => a.textContent?.includes(what))).toBe(true));

/** The review of a prepared workbook, with its rows on screen. */
async function openReview(rows = [row(9, "Feria"), row(10, "Bencina")], over: Parameters<typeof loadBook>[0] = {}) {
  loadBook({ isPrepared: true, ...over }, {}, rows);
  const app = open(`/import/${ID}?filter=all`);
  await title(REVIEW);
  await rowOf("Feria");
  return app;
}
const recorded = () => record({ kind: "workbook", year: 2026, fileName: FILE });

describe("C28: recording", () => {
  it("records once, goes to Importar, focuses the new row's Deshacer… and says how many", async () => {
    const { at } = await openReview();
    const answer = deferred<unknown>();
    api.import.commit.mockReturnValueOnce(answer.promise);
    fireEvent.click(await button("Importar 2 movimientos"));
    fireEvent.click(await button("Importar 2 movimientos"));
    expect(await button("Importar 2 movimientos")).toHaveFocus(); // C43: a mouse press gives none in WebKit, nor here
    await act(async () => answer.resolve(record({ kind: "workbook", year: 2026, fileName: FILE, transactionCount: 3 })));
    await title("Importar");
    expect(at()).toBe("/import");
    await text("Se importaron 3 movimientos"); // Rust's, not what the review counted
    await focused(() => screen.getByRole("button", { name: `Deshacer la importación de ${FILE}` }));
    expect(api.import.commit).toHaveBeenCalledExactlyOnceWith(ID);
  });
});

describe("C29: nothing was recorded", () => {
  it("the data changed: back on Por resolver, at the first row that asks", async () => {
    await openReview();
    api.import.commit.mockImplementationOnce(() => {
      change("r-10", { decision: "pending", pendingReason: "choose_match" });
      return Promise.resolve({ type: "needs_review", rowIds: ["r-10"] });
    });
    await press("Importar 2 movimientos");
    await alerted("Tus datos cambiaron mientras revisabas. 1 fila necesita que elijas de nuevo; no se importó nada.");
    await waitFor(async () => expect(await filter("Por resolver")).toBeChecked());
    const back = await rowOf("Bencina");
    await focused(() => back);
  });

  /** A label lost its account: Rust closes the workbook and refuses, without saying which field. */
  const loses = () => {
    book.labels = [label("Bencina"), label("Feria", { accountId: "a-old" })];
    settle();
    return reject("VALIDATION");
  };

  it("a label lost its account: the workbook's page, at the control that says so", async () => {
    const { at } = await openReview();
    api.import.commit.mockImplementationOnce(() => Promise.reject(loses()));
    await press("Importar 2 movimientos");
    await title(TITLE);
    expect(at()).toBe(BOOK);
    await text(NOTHING);
    await focused(() => combo(screen, "Cuenta de Feria"));
    expect(combo(screen, "Cuenta de Feria")).toHaveAccessibleDescription(expect.stringContaining("Está archivada; elige otra opción.") as unknown as string);
    absent(/Tus elecciones siguen aquí/);
  });

  it("a label lost its category, deleted meanwhile: the workbook's page, at the control that is empty", async () => {
    loadBook({ isPrepared: true, labels: [label("Bencina"), label("Feria")] }, {}, [row(9, "Feria"), row(10, "Bencina")]);
    await openBook();
    await press("Revisar movimientos");
    await rowOf("Feria");
    api.import.commit.mockImplementationOnce(() => {
      book.labels = [loose("Feria"), label("Bencina")];
      settle();
      return Promise.reject(reject("VALIDATION"));
    });
    await press("Importar 2 movimientos");
    await title(TITLE);
    await text(NOTHING);
    await focused(() => combo(screen, "Va a de Feria"));
    // Rust lists the empty one first, and so does the page: not as it was when the user left it.
    expect(screen.getAllByRole("combobox", { name: /^Va a de/ })[0]).toBe(combo(screen, "Va a de Feria"));
  });

  it("isn't available: says so, and keeps everything", async () => {
    const { at } = await openReview();
    api.import.commit.mockRejectedValueOnce(reject("NOT_IMPLEMENTED"));
    await press("Importar 2 movimientos");
    await text("Aún no disponible");
    absent(/^No se importó nada/);
    expect(at()).toBe(`/import/${ID}`);
    await rowOf("Feria");
  });

  it("the same after preparing it on its page, when Rust takes long enough to show its progress", async () => {
    loadBook({ labels: [label("Bencina"), label("Feria")] }, {}, [row(9, "Feria"), row(10, "Bencina")]);
    const { at } = await openBook();
    await press("Revisar movimientos");
    await rowOf("Feria");
    const answer = deferred<unknown>();
    api.import.commit.mockReturnValueOnce(answer.promise);
    await press("Importar 2 movimientos");
    await act(() => new Promise<void>((r) => setTimeout(r, 350)));
    await act(async () => answer.reject(loses()));
    await title(TITLE);
    expect(at()).toBe(BOOK);
    await focused(() => combo(screen, "Cuenta de Feria"));
  });

  it("recorded, though its answer was lost: never says that nothing was", async () => {
    const { at } = await openReview();
    api.import.commit.mockImplementationOnce(() => {
      record({ kind: "workbook", year: 2026, isPrepared: false });
      return Promise.reject(reject("INTERNAL"));
    });
    await press("Importar 2 movimientos");
    await title("Importar");
    expect(at()).toBe("/import");
    absent(NOTHING);
  });

  it("and if the user is elsewhere, only the toast says it", async () => {
    const { at } = await openReview();
    const answer = deferred<unknown>();
    api.import.commit.mockReturnValueOnce(answer.promise);
    await press("Importar 2 movimientos");
    go("Categorías");
    await title("Categorías");
    await act(async () => answer.reject(loses()));
    await text(NOTHING);
    expect(at()).toBe("/categories");
  });
});

describe("C30: the opening balances in the undo's preview", () => {
  const preview = async (over: Parameters<typeof undoPreview>[0]) => {
    db.batches = [committed("b-2", FILE, { kind: "workbook", year: 2026 })];
    api.import.undoPreview.mockResolvedValue(undoPreview(over));
    await openImport();
    await press(`Deshacer la importación de ${FILE}`);
    const d = await dialog("Deshacer importación");
    await d.findByText("Las categorías, formatos y reglas creados se quedan.");
    return d;
  };

  it("several, in the plural", async () => {
    expect((await preview({ openingBalanceCount: 3 })).getByText("A 3 saldos iniciales se les devuelve lo que movió esta importación.")).toBeInTheDocument();
  });

  it("one, in the singular, also when nothing else changes", async () => {
    const d = await preview({ openingBalanceCount: 1, deletedCount: 0 });
    expect(d.getByText("A 1 saldo inicial se le devuelve lo que movió esta importación.")).toBeInTheDocument();
    expect(d.queryByText("No creó ni cambió movimientos.")).not.toBeInTheDocument();
  });

  it("in English", async () => {
    await preview({ openingBalanceCount: 1 });
    await act(async () => void (await i18n.changeLanguage("en")));
    await text("1 opening balance gets back what this import moved.");
  });

  it("none, no line", async () => {
    // Its contrast: with one, there is a line.
    const one = await preview({ openingBalanceCount: 1 });
    expect(one.getByText(/saldo inicial/)).toBeInTheDocument();
    click(one, "Cancelar");
    await dialogGone();
    api.import.undoPreview.mockResolvedValue(undoPreview());
    await press(`Deshacer la importación de ${FILE}`);
    const none = await dialog("Deshacer importación");
    await none.findByText(/Se eliminan 38/);
    expect(none.queryByText(/saldos? inicial/)).not.toBeInTheDocument();
  });
});

describe("C38: one request, with the last saved state", () => {
  it("and the rows on screen are the ones that state has", async () => {
    loadBook({ isPrepared: true, labels: [label("Feria"), label("Bencina")] }, {}, [row(9, "Feria")]);
    const app = open(`/import/${ID}?filter=all`);
    await rowOf("Feria");
    await press("Ver planilla");
    await title(TITLE);
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    app.back();
    await rowOf("Feria");
    change("r-9", { fileDescription: "Feria de los sábados" });
    await act(async () => answer());
    await rowOf("Feria de los sábados");
  });

  const changing = async () => {
    loadBook({ isPrepared: true, labels: [label("Feria"), label("Bencina")] }, {}, [row(9, "Feria")]);
    const app = open(`/import/${ID}?filter=all`);
    await rowOf("Feria");
    await press("Ver planilla");
    await title(TITLE);
    return app;
  };

  it("and the button waits for them", async () => {
    const app = await changing();
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    app.back();
    await rowOf("Feria");
    await settle30();
    const rows = deferred<void>();
    const read = api.import.rows.getMockImplementation()!;
    api.import.rows.mockImplementation(async (input: unknown) => (await rows.promise, read(input as never)));
    await act(async () => answer());
    await settle30();
    expect(await button("Importar 1 movimiento")).toHaveAttribute("aria-busy", "true");
    await act(async () => rows.resolve());
    await waitFor(() => expect(screen.getByRole("button", { name: "Importar 1 movimiento" })).not.toHaveAttribute("aria-busy", "true"));
  });

  it("also when it was saved and only its answer failed", async () => {
    const app = await changing();
    const answer = deferred<never>();
    api.importWorkbook.update.mockReturnValueOnce(answer.promise);
    await pickTarget("Va a de Bencina", "Salud");
    app.back();
    await rowOf("Feria");
    review.rows = [...review.rows, row(10, "Bencina")];
    settle();
    await act(async () => answer.reject(reject("TRANSPORT")));
    await rowOf("Bencina");
    await button("Importar 2 movimientos");
  });

  it.each(["rows", "get"] as const)("C66: one that failed with nothing answering is told at once, and the button waits for import.%s", async (held) => {
    const app = await changing();
    const answer = deferred<never>();
    api.importWorkbook.update.mockReturnValueOnce(answer.promise);
    await pickTarget("Va a de Bencina", "Salud");
    app.back();
    await rowOf("Feria");
    await settle30();
    review.rows = [...review.rows, row(10, "Bencina")];
    settle();
    api.importWorkbook.get.mockRejectedValueOnce(reject("TRANSPORT"));
    const late = deferred<void>();
    const call = api.import[held] as unknown as ReturnType<typeof vi.fn>;
    const read = call.getMockImplementation()!;
    call.mockImplementation(async (input: unknown) => (await late.promise, read(input) as unknown));
    await act(async () => answer.reject(reject("TRANSPORT")));
    await waitFor(() => expect(document.querySelector("[data-sonner-toast]")).toHaveTextContent("No pudimos conectar con el núcleo. Intenta de nuevo."));
    expect(await button(/^Importar \d movimiento/)).toHaveAttribute("aria-disabled", "true");
    await settle30();
    expect(await button(/^Importar \d movimiento/)).toHaveAttribute("aria-busy", "true");
    await act(async () => late.resolve());
    await rowOf("Bencina");
    const primary = await button("Importar 2 movimientos");
    await waitFor(() => expect(primary).not.toHaveAttribute("aria-busy"));
    expect(primary).not.toHaveAttribute("aria-disabled");
  });

  it("with no row left, the one that had focus gives it to the button", async () => {
    loadBook({ isPrepared: true, labels: [label("Feria"), label("Bencina")] }, {}, [row(9, "Feria", { decision: "pending" }), row(10, "Bencina")]);
    const app = open(`/import/${ID}?filter=unresolved`);
    await rowOf("Feria");
    await press("Ver planilla");
    await title(TITLE);
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    app.back();
    const feria = await rowOf("Feria");
    act(() => feria.focus());
    review.rows = review.rows.filter((r) => r.id !== "r-9");
    settle();
    await act(async () => answer());
    await waitFor(() => expect(screen.queryByText("Feria")).not.toBeInTheDocument());
    await focused(() => screen.getByRole("button", { name: "Importar 1 movimiento" }));
  });

  it("waits for a change of the workbook's page that is still being saved", async () => {
    loadBook({ isPrepared: true, labels: [label("Feria"), label("Bencina")] }, {}, [row(9, "Feria")]);
    const app = open(`/import/${ID}?filter=all`);
    await rowOf("Feria");
    await press("Ver planilla");
    await title(TITLE);
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    app.back();
    await title(REVIEW);
    await rowOf("Feria");
    api.import.commit.mockImplementation(() => Promise.resolve(recorded()));
    await press("Importar 1 movimiento");
    await settle30();
    expect(api.import.commit).not.toHaveBeenCalled();
    await act(async () => answer());
    // Whether it goes on by itself or asks for another press.
    await settle30();
    if (api.import.commit.mock.calls.length === 0) await press("Importar 1 movimiento");
    await title("Importar");
    expect(api.import.commit).toHaveBeenCalledExactlyOnceWith(ID);
    expect(book.labels[1]!.categoryId).toBe("c-health");
  });
});

it("C45: from Ver planilla, a row with an empty Va a and an archived Cuenta gives focus to Cuenta", async () => {
  await openReview();
  book.labels = [loose("Feria", { accountId: "a-old" })];
  await press("Ver planilla");
  await title(TITLE);
  await focused(() => combo(screen, "Cuenta de Feria"));
});

it("C47: a suggestion being ignored is no choice: changing Tipo doesn't ask", async () => {
  await openReview([row(9, "Feria", { categorySource: "suggested" })]);
  api.suggestion.ignore.mockReturnValueOnce(new Promise(() => {}));
  fireEvent.click(await menuItem("Feria", "No sugerir más esta categoría"));
  await waitFor(() => expect(api.suggestion.ignore).toHaveBeenCalled());
  await press("Ver planilla");
  await title(TITLE);
  await pick("Tipo de Feria", "No importar");
  await settle30();
  expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  await saved();
  expect(sent()[0]).toEqual({ labels: [expect.objectContaining({ name: "Feria", kind: "skip" })] });
});

describe("the lock of the workbook's page", () => {
  it("C48: stays until the review has taken the page's place", async () => {
    loadBook();
    const { at } = await openBook();
    const answer = holdUpdate();
    const primary = await press("Revisar movimientos");
    await waitFor(() => expect(primary).toHaveAttribute("aria-disabled", "true"));
    let wasFreed = false;
    const watch = new MutationObserver(() => (wasFreed ||= primary.isConnected && primary.getAttribute("aria-disabled") !== "true"));
    watch.observe(document.body, { subtree: true, childList: true, attributes: true });
    await act(async () => answer());
    await title(REVIEW);
    watch.disconnect();
    expect(at()).toBe(`/import/${ID}`);
    expect(wasFreed).toBe(false);
  });

  it("C49: lets ⌘Z undo what a toast offers", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    await openBook();
    holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    const undo = vi.fn();
    act(() => undoToast("Movimiento eliminado", "Deshacer", undo));
    await text("Movimiento eliminado");
    const kind = await control("Tipo de Feria");
    act(() => kind.focus());
    fireEvent.keyDown(kind, { key: "z", metaKey: true });
    expect(undo).toHaveBeenCalledTimes(1);
  });

  it("stays when the default account saved from a page the user had left is refused, and says so", async () => {
    loadBook();
    const app = await openImport();
    await press(`Continuar con ${FILE}`);
    await title(TITLE);
    await action("Cambiar cuenta…");
    const d = await dialog("Cuenta por defecto");
    choose(accountIn(d), "Cuenta propia");
    const answer = deferred<never>();
    api.importWorkbook.update.mockReturnValueOnce(answer.promise);
    click(d, "Guardar");
    app.back();
    await title("Importar");
    await press(`Continuar con ${FILE}`);
    await press("Revisar movimientos");
    await act(async () => answer.reject(reject("INTERNAL")));
    await text("Algo salió mal. Intenta de nuevo.");
    await settle30();
    expect(app.at()).toBe(BOOK);
    expect(sent().some((s) => s.isPrepared)).toBe(false);
  });

  it("C50: waits too for a category that arrives late, and stays when its row is refused", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const app = await openImport();
    await press(`Continuar con ${FILE}`);
    fireEvent.click(await control("Va a de Feria"));
    fireEvent.click(await within(await screen.findByRole("listbox")).findByRole("option", { name: "Crear categoría…" }));
    const d = await dialog("Nueva categoría");
    const made = deferred<unknown>();
    api.category.create.mockReturnValueOnce(made.promise);
    type(d, "Nombre", "Ferias");
    click(d, "Crear");
    app.back();
    await title("Importar");
    await press(`Continuar con ${FILE}`);
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    // The fake doesn't know the category: it refuses the row's change, as Rust would for one that is gone.
    await act(async () => made.resolve({ id: "c-late", name: "Ferias", kind: "expense", parentId: null, icon: null, isArchived: false, sortOrder: 9 }));
    await act(async () => answer());
    await waitFor(() => expect(sent().some((s) => s.labels?.[0]?.categoryId === "c-late")).toBe(true));
    await settle30();
    expect(app.at()).toBe(BOOK);
    expect(sent().some((s) => s.isPrepared)).toBe(false);
  });
});
