// REQ-516, criteria 23–25 of `.workflow/brief.md` (U2): Commit, another account, discarding and ⌘Z.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, bare, change, db, deferred, FILE, ID, load, record, report, resetReview, review, row, step, undoPreview, unknown, warning } from "./m5-review-fixtures";
import { button, check, dialog, dialogGone, expectLocked, filter, focused, openReview, openTable, pickNative, press, primary, rowOf, title, undoKey } from "./m5-review-screen";
import { go, menuItem, open } from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-review-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetReview((code, fields) => new ApiError(code as "NOT_FOUND", "x", fields));
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const bar = (name: string) => screen.findByRole("progressbar", { name });
const say = (over: Parameters<typeof step>[0]) => act(async () => report(step(over)));
const alone = (text: string | RegExp) => screen.findByText(text);
const alerted = (text: string) => waitFor(() => expect(screen.getAllByRole("alert").some((a) => a.textContent?.includes(text))).toBe(true));
const two = [row(9, "CINE"), row(10, "FERIA")];
const FAILED = "No se importó nada. Tus elecciones siguen aquí; inténtalo de nuevo.";
const refuse = (code: "INTERNAL" | "NOT_FOUND") => new ApiError(code, "developer message");

/** Commit pressed, and still running when this returns. */
async function saving() {
  load(two);
  const late = deferred<unknown>();
  api.import.commit.mockReturnValueOnce(late.promise);
  const app = await openTable();
  await press("Importar 2 en Visa Hogar");
  await say({ step: "saving", done: 1, total: 2, cancellable: false });
  await bar("Guardando…");
  return { ...app, late };
}

describe("C23: while it is saved, and how it ends", () => {
  it("puts the block in the table's place and holds every control", async () => {
    const { late } = await saving();
    expect(screen.queryByRole("treegrid")).not.toBeInTheDocument();
    const el = await button("Importar 2 en Visa Hogar");
    expect(el).toHaveFocus();
    expect(el).toHaveAttribute("aria-disabled", "true");
    expect(el).toHaveAttribute("aria-busy", "true");
    fireEvent.click(el);
    await expectLocked("Cambiar", "Guardando…");
    await expectLocked("Cancelar", "Ya no se puede cancelar: se está guardando.");
    expect(api.import.commit).toHaveBeenCalledTimes(1);
    await act(async () => late.resolve(record()));
    await title("Importar");
  });

  it("goes on when the user leaves, and only a toast tells the end", async () => {
    const { late, at } = await saving();
    go("Categorías");
    await title("Categorías");
    expect(api.import.cancel).not.toHaveBeenCalled();
    await act(async () => late.resolve(record()));
    expect(await alone("Se importaron 2 movimientos")).toBeInTheDocument();
    expect(at()).toBe("/categories");
  });

  it("returns to what has to be chosen again when the data changed", async () => {
    load(two);
    await openTable();
    api.import.commit.mockImplementationOnce(() => {
      change("r-10", { decision: "pending", pendingReason: "choose_match" });
      return Promise.resolve({ type: "needs_review", rowIds: ["r-10"], budgetsChanged: false });
    });
    await press("Importar 2 en Visa Hogar");
    await alerted("Tus datos cambiaron mientras revisabas. 1 fila necesita que elijas de nuevo; no se importó nada.");
    await waitFor(async () => expect(await filter("Por resolver")).toBeChecked());
    const back = await rowOf("FERIA");
    await focused(() => back);
    expect(within(screen.getByRole("treegrid")).queryByText("CINE")).not.toBeInTheDocument();
  });

  it("keeps the filter when only the account was archived", async () => {
    load(two);
    await openTable();
    api.import.commit.mockImplementationOnce(() => {
      load(review.rows, { accountId: "a-old", warnings: [warning("account_archived", { accountIds: ["a-old"] })] });
      return Promise.resolve({ type: "needs_review", rowIds: [], budgetsChanged: false });
    });
    await press("Importar 2 en Visa Hogar");
    await alerted("No se importó nada.");
    await alerted("La cuenta Cuenta antigua está archivada.");
    expect(screen.queryByText(/necesita/)).not.toBeInTheDocument();
    expect(await filter("Todas")).toBeChecked();
    await focused(() => screen.getByRole("button", { name: "Cambiar" }));
  });

  it("says that nothing was recorded only when the review is still open", async () => {
    load(two);
    await openTable();
    api.import.commit.mockRejectedValueOnce(refuse("INTERNAL"));
    await press("Importar 2 en Visa Hogar");
    await alerted(FAILED);
    await rowOf("CINE");
    await focused(() => screen.getByRole("button", { name: "Importar 2 en Visa Hogar" }));
    expect(screen.queryByText("developer message")).not.toBeInTheDocument();
    // The save went through and only its answer failed.
    api.import.commit.mockImplementationOnce(() => {
      record();
      return Promise.reject(refuse("INTERNAL"));
    });
    await press("Importar 2 en Visa Hogar");
    await title("Importar");
    expect(await alone("Esa revisión ya no existe.")).toBeInTheDocument();
    expect(screen.queryByText(FAILED)).not.toBeInTheDocument();
  });

  it("tells in a toast why it recorded nothing when the user is elsewhere", async () => {
    const { late, at } = await saving();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve({ type: "needs_review", rowIds: ["r-10"], budgetsChanged: false }));
    expect(await alone("Tus datos cambiaron mientras revisabas. 1 fila necesita que elijas de nuevo; no se importó nada.")).toBeInTheDocument();
    expect(at()).toBe("/categories");
  });

  it("cancelled before saving starts, it comes back as it was, and nothing says it failed", async () => {
    const { late } = await saving();
    await act(async () => late.reject(new ApiError("IMPORT_CANCELLED", "developer message")));
    expect(await alone("Importación cancelada.")).toBeInTheDocument();
    await rowOf("FERIA");
    expect(screen.queryByText(FAILED)).not.toBeInTheDocument();
    expect(await primary()).not.toHaveAttribute("aria-disabled", "true");
  });

  it("waits, with the reason, while another import runs", async () => {
    load(two);
    db.progress = step({ step: "matching", done: 1, total: 9 });
    await openReview();
    expect(await alone("Hay otra importación en curso. Esta revisión sigue cuando termine.")).toBeInTheDocument();
    const el = await primary();
    expect(el).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(el);
    expect(api.import.commit).not.toHaveBeenCalled();
    await act(async () => report(null));
    await waitFor(async () => expect(await primary()).not.toHaveAttribute("aria-disabled", "true"));
  });
});

describe("C24: another account, and discarding", () => {
  const change = async () => {
    await press("Cambiar");
    return dialog("Cambiar cuenta");
  };
  const prepare = (d: Awaited<ReturnType<typeof change>>) => fireEvent.click(d.getByRole("button", { name: "Preparar revisión" }));

  it("warns, prepares again and shows the new one", async () => {
    load([bare(9, "CINE")]);
    await openTable();
    const d = await change();
    expect(d.getByText("La revisión se prepara de nuevo y se pierde lo que elegiste.")).toBeInTheDocument();
    const list = within(d.getByLabelText("Cuenta"));
    for (const name of ["Dólares", "Cuenta antigua", "Por cobrar"]) expect(list.queryByRole("option", { name })).not.toBeInTheDocument();
    pickNative(d, "Cuenta", "Ahorro casa");
    const late = deferred<unknown>();
    const real = api.import.setAccount.getMockImplementation()!;
    api.import.setAccount.mockImplementationOnce((input: unknown) => late.promise.then(() => real(input) as unknown));
    prepare(d);
    await say({ step: "preparing", done: 0, total: 1 });
    await bar("Preparando la revisión…");
    await act(async () => late.resolve(null));
    await dialogGone();
    expect(api.import.setAccount).toHaveBeenCalledExactlyOnceWith({ batchId: ID, accountId: "a-save" });
    expect(await button("Importar en Ahorro casa")).toBeInTheDocument();
    await focused(() => screen.getByRole("heading", { level: 2, name: "Revisar importación" }));
  });

  it("sends nothing for the same account, and cancelled returns to its button", async () => {
    load(two);
    await openTable();
    prepare(await change());
    await dialogGone();
    fireEvent.click((await change()).getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.import.setAccount).not.toHaveBeenCalled();
    await focused(() => screen.getByRole("button", { name: "Cambiar" }));
  });

  it("shows Rust's refusal under «Cuenta»", async () => {
    load(two);
    await openTable();
    const d = await change();
    pickNative(d, "Cuenta", "Ahorro casa");
    api.import.setAccount.mockRejectedValueOnce(new ApiError("CURRENCY_MISMATCH", "x", { accountId: "errors.field.currencyMismatch" }));
    prepare(d);
    const again = await dialog("Cambiar cuenta");
    expect(await again.findByText(/^Elige una cuenta en .+: los montos de esta revisión están en esa moneda\.$/)).toBeInTheDocument();
    expect(again.getByLabelText("Cuenta")).toHaveAttribute("aria-invalid", "true");
  });

  it("«Descartar…» asks first, and goes to Importar", async () => {
    load(two);
    const { at } = await openTable();
    const discard = async () => {
      const menu = await button("Más acciones");
      menu.focus();
      fireEvent.keyDown(menu, { key: "Enter" });
      fireEvent.click(await screen.findByRole("menuitem", { name: "Descartar…" }));
      return dialog("¿Descartar esta revisión?");
    };
    let d = await discard();
    await focused(() => d.getByRole("button", { name: "Cancelar" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.import.discard).not.toHaveBeenCalled();
    d = await discard();
    fireEvent.click(d.getByRole("button", { name: "Descartar" }));
    await title("Importar");
    expect(at()).toBe("/import");
    expect(api.import.discard).toHaveBeenCalledExactlyOnceWith(ID);
    expect(screen.queryByText(FILE)).not.toBeInTheDocument();
    await focused(() => screen.getByRole("heading", { level: 2, name: "Importar" }));
  });

  it("a refused discard stays and says so, and one already gone ends the same way", async () => {
    load([row(9, "CINE")]);
    await openTable();
    const menu = await button("Más acciones");
    menu.focus();
    fireEvent.keyDown(menu, { key: "Enter" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Descartar…" }));
    const d = await dialog("¿Descartar esta revisión?");
    api.import.discard.mockRejectedValueOnce(refuse("INTERNAL"));
    fireEvent.click(d.getByRole("button", { name: "Descartar" }));
    expect(await d.findByRole("alert")).not.toHaveTextContent("developer message");
    api.import.discard.mockRejectedValueOnce(refuse("NOT_FOUND"));
    fireEvent.click(d.getByRole("button", { name: "Descartar" }));
    await title("Importar");
    await dialogGone();
  });
});

describe("C25: ⌘Z", () => {
  const archive = async (name: string) => {
    api.category.archive.mockResolvedValue({});
    fireEvent.click(await menuItem(name, "Archivar"));
    await waitFor(() => expect(api.category.archive).toHaveBeenCalledWith(expect.objectContaining({ archived: true })));
    await screen.findAllByText("Categoría archivada");
  };

  it("opens the preview of the import just made, and undoes nothing by itself", async () => {
    load(two);
    api.import.undoPreview.mockResolvedValue(undoPreview({ batchId: ID, deletedCount: 2 }));
    await openTable();
    await press("Importar 2 en Visa Hogar");
    await alone("Se importaron 2 movimientos");
    undoKey();
    const d = await dialog("Deshacer importación");
    expect(await d.findByText("Se eliminan 2 movimientos creados por la importación.")).toBeInTheDocument();
    expect(api.import.undoPreview).toHaveBeenCalledWith(ID);
    expect(api.import.undo).not.toHaveBeenCalled();
  });

  // The toast gives focus back to where it was as soon as it loses it, which was behind the dialog.
  it.each([
    ["the toast's own button", (undo: HTMLElement) => fireEvent.click(undo)],
    ["⌘Z over the toast", (undo: HTMLElement) => undoKey(undo)],
  ])("from %s the preview takes focus, and gives it back", async (_, start) => {
    load(two);
    api.import.undoPreview.mockResolvedValue(undoPreview({ batchId: ID, deletedCount: 2 }));
    await openTable();
    await press("Importar 2 en Visa Hogar");
    await focused(() => screen.getByRole("button", { name: `Deshacer la importación de ${FILE}` }));
    const undo = await button("Deshacer");
    act(() => undo.focus());
    start(undo);
    const d = await dialog("Deshacer importación");
    await d.findByText("Se eliminan 2 movimientos creados por la importación.");
    await focused(() => d.getByRole("heading", { name: "Deshacer importación" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: `Deshacer la importación de ${FILE}` }));
  });

  it.each([
    ["the toast", async () => fireEvent.click(await button("Deshacer"))],
    ["⌘Z", async () => undoKey()],
    ["⌘Z with the focus nowhere", async () => (act(() => (document.activeElement as HTMLElement).blur()), undoKey())],
  ])("undone from %s on Importar, focus ends where the row's own button would leave it", async (_, undo) => {
    load(two);
    api.import.undoPreview.mockResolvedValue(undoPreview({ batchId: ID, deletedCount: 2 }));
    await openTable();
    await press("Importar 2 en Visa Hogar");
    await focused(() => screen.getByRole("button", { name: `Deshacer la importación de ${FILE}` }));
    await undo();
    const d = await dialog("Deshacer importación");
    await d.findByText("Se eliminan 2 movimientos creados por la importación.");
    // As Rust: the list comes after the dialog closed.
    const list = api.import.list.getMockImplementation()!;
    api.import.list.mockImplementation(async () => (await new Promise((r) => setTimeout(r, 30)), list()));
    fireEvent.click(d.getByRole("button", { name: "Deshacer importación" }));
    await dialogGone();
    await waitFor(() => expect(screen.queryByRole("button", { name: /^Deshacer la importación/ })).not.toBeInTheDocument());
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
  });

  it("brings back an archived category once, then does nothing", async () => {
    open("/categories");
    await title("Categorías");
    await archive("Ropa");
    undoKey();
    await waitFor(() => expect(api.category.archive).toHaveBeenLastCalledWith({ id: "c-clothes", archived: false }));
    const calls = api.category.archive.mock.calls.length;
    undoKey();
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(api.category.archive).toHaveBeenCalledTimes(calls);
  });

  it("brings back a deleted transaction", async () => {
    api.tx.delete.mockResolvedValue(null);
    api.tx.restore.mockResolvedValue(null);
    open("/transactions?entryId=t-1");
    fireEvent.click(await within(await screen.findByRole("dialog")).findByRole("button", { name: "Eliminar" }));
    await alone("Transacción eliminada");
    await dialogGone();
    undoKey();
    await waitFor(() => expect(api.tx.restore).toHaveBeenCalledWith("t-1"));
  });

  it("takes the latest of two, and looks past a toast that undoes nothing", async () => {
    open("/categories");
    await title("Categorías");
    await archive("Ropa");
    await archive("Salud");
    act(() => void toast("Un aviso cualquiera"));
    await alone("Un aviso cualquiera");
    undoKey();
    await waitFor(() => expect(api.category.archive).toHaveBeenLastCalledWith({ id: "c-health", archived: false }));
    undoKey();
    await waitFor(() => expect(api.category.archive).toHaveBeenLastCalledWith({ id: "c-clothes", archived: false }));
  });

  it("leaves a text field its own, and does nothing over a dialog", async () => {
    open("/categories");
    await title("Categorías");
    await archive("Ropa");
    const calls = api.category.archive.mock.calls.length;
    await press("Nueva categoría");
    const d = await dialog("Nueva categoría");
    undoKey(d.getByLabelText("Nombre"));
    undoKey(d.getByRole("button", { name: "Cancelar" }));
    await act(() => new Promise((r) => setTimeout(r, 20)));
    expect(api.category.archive).toHaveBeenCalledTimes(calls);
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    undoKey();
    await waitFor(() => expect(api.category.archive).toHaveBeenLastCalledWith({ id: "c-clothes", archived: false }));
  });
});

describe("C23: what it holds, and an end nobody can tell", () => {
  it.each(["saved", "elsewhere"])("holds the filters, «Descartar…», the names and the bar: %s", async (how) => {
    load([row(9, "CINE"), row(10, "FERIA")], {}, [unknown("Taxi", 1)]);
    const late = deferred<unknown>();
    api.import.commit.mockReturnValueOnce(late.promise);
    await openTable();
    await check("CINE");
    if (how === "saved") await press("Importar 2 en Visa Hogar");
    await say(how === "saved" ? { step: "saving", done: 1, total: 2, cancellable: false } : { step: "matching" });
    const why = how === "saved" ? "Guardando…" : "Buscando duplicados…";
    for (const name of ["Omitir", "Poner categoría…", "Crear categoría para Taxi"]) await expectLocked(name, why);
    const names = screen.getByRole("combobox", { name: "Categoría para Taxi" });
    expect(names).toHaveAttribute("aria-disabled", "true");
    expect(names).toHaveAccessibleDescription(expect.stringContaining(why) as unknown as string);
    fireEvent.click(await button("Quitar selección"));
    const all = await filter("Todas");
    expect(all).toHaveAttribute("aria-disabled", "true");
    expect(all).toHaveAccessibleDescription(expect.stringContaining(why) as unknown as string);
    const more = await button("Más acciones");
    more.focus();
    fireEvent.keyDown(more, { key: "Enter" });
    const discard = await screen.findByRole("menuitem", { name: "Descartar…" });
    expect(discard).toHaveAttribute("aria-disabled", "true");
    expect(discard).toHaveAccessibleDescription(expect.stringContaining(why) as unknown as string);
  });

  it("says only that something failed when neither Commit nor the read after it answers", async () => {
    load(two);
    await openTable();
    api.import.commit.mockRejectedValueOnce(refuse("INTERNAL"));
    api.import.get.mockRejectedValue(refuse("INTERNAL"));
    await press("Importar 2 en Visa Hogar");
    await waitFor(() => expect(screen.getAllByRole("alert").length).toBeGreaterThan(0));
    for (const alert of screen.getAllByRole("alert")) expect(alert).toHaveTextContent(/^Algo salió mal\. Intenta de nuevo\.$/);
    await title("Revisar importación");
    expect(screen.queryByText(/No se importó nada/)).not.toBeInTheDocument();
    expect(screen.queryByText("developer message")).not.toBeInTheDocument();
  });
});
