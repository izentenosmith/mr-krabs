// REQ-518 (U4): answers that arrive late, changes that cross and other pages in between, on the workbook's screens (pages/importar-planilla.md "Late results", "Focus"), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, balance, book, db, deferred, holdUpdate, ID, label, loadBook, loose, month, refusal, report, resetBook, row, settle, step, warning, year } from "./m5-workbook-fixtures";
import {
  absent, action, button, checkbox, chooseFile, click, combo, control, dialog, dialogGone, expectLocked, focused, go, LEAD, LOSES, openBook, openImport, pick, pickTarget, press, saved, sent, shown, STEP, text, title, TITLE, toHeadings, type,
} from "./m5-workbook-screen";
import { check, openTable, rowOf } from "./m5-review-screen";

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
const archived = reject("VALIDATION", { "labels.0.categoryId": "errors.field.archived" });
const heading1 = (name: string) => screen.getByRole("heading", { level: 1, name });
/** The next change is refused when the test says so. */
function holdRefusal(error: ApiError = archived) {
  const late = deferred<never>();
  api.importWorkbook.update.mockReturnValueOnce(late.promise);
  return () => act(async () => late.reject(error));
}

describe("Revisar movimientos pressed with changes still being saved", () => {
  it("stays on the page when one of them is refused", async () => {
    loadBook();
    const { at } = await openBook();
    const refuse = holdRefusal();
    const target = await pickTarget("Va a de Feria", "Salud");
    await press("Revisar movimientos");
    await refuse();
    await waitFor(() => expect(target).toHaveAttribute("aria-invalid", "true"));
    await act(() => new Promise<void>((r) => setTimeout(r, 30)));
    expect(at()).toBe(`/import/${ID}/workbook`);
    expect(sent()).not.toContainEqual({ isPrepared: true });
  });

  it("goes on when the last missing row was just answered", async () => {
    loadBook({ labels: [loose("Feria")] });
    const { at } = await openBook();
    const answer = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    await press("Revisar movimientos");
    await act(async () => answer());
    await title(REVIEW);
    expect(at()).toBe(`/import/${ID}`);
  });

  it("stays when one made while it waited is refused", async () => {
    loadBook({ labels: [label("Feria"), label("Bencina")] });
    const { at } = await openBook();
    const answer = holdUpdate();
    await pickTarget("Va a de Bencina", "Salud");
    await press("Revisar movimientos");
    const refuse = holdRefusal();
    const target = await pickTarget("Va a de Feria", "Salud");
    await act(async () => answer());
    await refuse();
    await waitFor(() => expect(target).toHaveAttribute("aria-invalid", "true"));
    await act(() => new Promise<void>((r) => setTimeout(r, 30)));
    expect(at()).toBe(`/import/${ID}/workbook`);
    expect(sent()).not.toContainEqual({ isPrepared: true });
  });

  it("goes on when the refused one was already chosen again", async () => {
    loadBook();
    const { at } = await openBook();
    const refuse = holdRefusal();
    await pickTarget("Va a de Feria", "Salud");
    await pickTarget("Va a de Feria", "Ropa");
    await press("Revisar movimientos");
    await refuse();
    await title(REVIEW);
    expect(at()).toBe(`/import/${ID}`);
  });

  it("goes to the row that the change left without a target", async () => {
    loadBook();
    await openBook();
    const answer = holdUpdate();
    await pick("Tipo de Feria", "Ingreso");
    await press("Revisar movimientos");
    await act(async () => answer());
    await focused(() => combo(screen, "Va a de Feria"));
    expect(sent()).not.toContainEqual({ isPrepared: true });
  });

  it("the first missing row is the first on screen, whatever Rust's order is now", async () => {
    loadBook({ labels: [label("Arriendo"), loose("Bencina")] }); // on screen: Bencina, Arriendo
    await openBook();
    await pick("Tipo de Arriendo", "Ingreso");
    await text("Faltan 2 filas por asociar.");
    await press("Revisar movimientos");
    await focused(() => combo(screen, "Va a de Bencina"));
  });
});

describe("two at once wait for the changes", () => {
  /** Two that wait for each other would never yield: past this many steps, it fails instead of hanging. */
  const capped = (qc: Awaited<ReturnType<typeof openBook>>["qc"]) => {
    const cache = qc.getMutationCache();
    const build = cache.build.bind(cache);
    let left = 50;
    vi.spyOn(cache, "build").mockImplementation(((...args: Parameters<typeof build>) => {
      if (left-- === 0) throw new Error("the waits never end");
      return build(...args);
    }) as typeof cache.build);
  };

  it("Revisar movimientos and then Descartar: it is discarded, and not prepared", async () => {
    loadBook();
    const { qc, at } = await openBook();
    capped(qc);
    const answer = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    await press("Revisar movimientos");
    await action("Descartar…");
    click(await dialog("¿Descartar esta revisión?"), "Descartar");
    await act(async () => answer());
    await title("Importar");
    expect(api.import.discard).toHaveBeenCalledTimes(1);
    expect(sent()).not.toContainEqual({ isPrepared: true });
    expect(at()).toBe("/import");
  });

  it("Revisar movimientos, another page, back and Revisar movimientos again: the review opens", async () => {
    loadBook();
    const { qc, at, back } = await openBook();
    capped(qc);
    const answer = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    await press("Revisar movimientos");
    go("Categorías");
    await title("Categorías");
    back();
    await control("Va a de Feria");
    await press("Revisar movimientos");
    await act(async () => answer());
    await title(REVIEW);
    expect(at()).toBe(`/import/${ID}`);
    expect(sent().filter((s) => "isPrepared" in s)).toHaveLength(1);
  });

  it("a discard that is refused leaves the page as it was, and Revisar movimientos goes on when pressed again", async () => {
    loadBook();
    const { qc } = await openBook();
    capped(qc);
    const answer = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    await press("Revisar movimientos");
    await action("Descartar…");
    api.import.discard.mockRejectedValueOnce(reject("INTERNAL"));
    const d = await dialog("¿Descartar esta revisión?");
    click(d, "Descartar");
    await act(async () => answer());
    await d.findByRole("alert");
    expect(sent()).not.toContainEqual({ isPrepared: true });
    click(d, "Cancelar");
    await dialogGone();
    await press("Revisar movimientos");
    await title(REVIEW);
  });
});

describe("changes that cross", () => {
  it("an old refusal goes away once a later choice there is saved", async () => {
    loadBook();
    await openBook();
    const refuse = holdRefusal();
    const target = await pickTarget("Va a de Feria", "Salud");
    await pickTarget("Va a de Feria", "Ropa");
    await refuse();
    await saved(2);
    await waitFor(() => expect(target).not.toHaveAttribute("aria-busy", "true"));
    expect(shown(target)).toBe("Ropa");
    expect(target).not.toHaveAttribute("aria-invalid", "true");
  });

  it("why one was refused stays when another control of its row is saved", async () => {
    loadBook();
    await openBook();
    const refuse = holdRefusal();
    const target = await pickTarget("Va a de Feria", "Salud");
    await pick("Cuenta de Feria", "Cuenta propia");
    await refuse();
    await saved(2);
    await waitFor(() => expect(combo(screen, "Cuenta de Feria")).not.toHaveAttribute("aria-busy", "true"));
    expect(target).toHaveAttribute("aria-invalid", "true");
  });

  it("two of the same row are both kept", async () => {
    loadBook();
    await openBook();
    const answer = holdUpdate();
    await pick("Tipo de Feria", "Ingreso");
    await pick("Cuenta de Feria", "Cuenta propia");
    await act(async () => answer());
    await saved(2);
    expect(sent()[1]).toEqual({ labels: [expect.objectContaining({ kind: "income", categoryId: null, accountId: "a-mine" })] });
  });

  it("back on the page before the answer, the choice is still there and busy", async () => {
    loadBook();
    const { back } = await openBook();
    const answer = holdUpdate();
    await pick("Tipo de Feria", "No importar");
    go("Categorías");
    await title("Categorías");
    back();
    const kind = await control("Tipo de Feria");
    expect(shown(kind)).toBe("No importar");
    expect(kind).toHaveAttribute("aria-busy", "true");
    await act(async () => answer());
    await waitFor(() => expect(kind).not.toHaveAttribute("aria-busy", "true"));
    expect(shown(kind)).toBe("No importar");
  });

  it("discarded with one on its way, it waits for it and says nothing more", async () => {
    loadBook();
    await openBook();
    const answer = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    await action("Descartar…");
    click(await dialog("¿Descartar esta revisión?"), "Descartar");
    await act(async () => {});
    expect(api.import.discard).not.toHaveBeenCalled();
    await act(async () => answer());
    await title("Importar");
    expect(api.import.discard).toHaveBeenCalledTimes(1);
    expect(document.querySelector("[data-sonner-toast][data-type=error]")).not.toBeInTheDocument();
  });
});

describe("what the review changed is known on the page", () => {
  it("asks before losing choices, also before the page was read again", async () => {
    loadBook();
    await openBook();
    await press("Revisar movimientos");
    await rowOf("Feria");
    book.over = { ...book.over, hasChoices: true };
    settle();
    await check("Feria");
    await press("Omitir");
    await waitFor(() => expect(api.import.updateRows).toHaveBeenCalledTimes(1));
    api.importWorkbook.get.mockReturnValue(new Promise(() => {}));
    await press("Ver planilla");
    await title(TITLE);
    await pick("Tipo de Feria", "No importar");
    click(within(await screen.findByRole("alertdialog", { name: "¿Cambiar «Feria»?" })), "Cancelar");
    expect(sent()).toEqual([{ isPrepared: true }]);
    await waitFor(() => expect(screen.getByRole("table").closest("[aria-busy=true]")).toBeInTheDocument());
  });

  it("Cambiar cuenta… warns too while the choice is still being saved", async () => {
    loadBook({ isPrepared: true });
    await openTable();
    await check("Feria");
    api.import.updateRows.mockReturnValueOnce(new Promise(() => {}));
    await press("Omitir");
    await press("Ver planilla");
    await title(TITLE);
    await action("Cambiar cuenta…");
    expect((await dialog("Cuenta por defecto")).getByText(LOSES)).toBeInTheDocument();
  });

  it("asks too while the choice is still being saved", async () => {
    loadBook({ isPrepared: true });
    await openTable();
    await check("Feria");
    api.import.updateRows.mockReturnValueOnce(new Promise(() => {}));
    await press("Omitir");
    await press("Ver planilla");
    await title(TITLE);
    await pick("Tipo de Feria", "No importar");
    expect(await screen.findByRole("alertdialog", { name: "¿Cambiar «Feria»?" })).toBeInTheDocument();
    expect(sent()).toEqual([]);
  });
});

describe("another import starts with something open on the page", () => {
  it("Cambiar waits and says why", async () => {
    loadBook({}, { hasChoices: true });
    await openBook();
    await pick("Tipo de Feria", "No importar");
    const d = within(await screen.findByRole("alertdialog", { name: "¿Cambiar «Feria»?" }));
    await act(async () => report(step({ step: "matching" })));
    await waitFor(() => expect(d.getByRole("button", { name: "Cambiar" })).toHaveAttribute("aria-disabled", "true"));
    expect(d.getByRole("button", { name: "Cambiar" })).toHaveAccessibleDescription(expect.stringContaining("Buscando duplicados…") as unknown as string);
    click(d, "Cambiar");
    await act(async () => {});
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    await act(async () => report(null));
    await waitFor(() => expect(d.getByRole("button", { name: "Cambiar" })).not.toHaveAttribute("aria-disabled", "true"));
    click(d, "Cambiar");
    await saved();
  });

  it("Descartar waits too, and says why", async () => {
    loadBook();
    await openBook();
    await action("Descartar…");
    const d = await dialog("¿Descartar esta revisión?");
    await act(async () => report(step({ step: "matching" })));
    await expectLocked("Descartar", "Buscando duplicados…");
    click(d, "Descartar");
    await act(async () => {});
    expect(api.import.discard).not.toHaveBeenCalled();
  });

  it("the category just created is chosen once that one ends", async () => {
    loadBook({ labels: [loose("Feria")] });
    await openBook();
    api.category.create.mockImplementation((input: { name: string; kind: "expense" }) =>
      Promise.resolve({ id: "c-clothes", parentId: null, kind: input.kind, name: input.name, icon: null, isArchived: false, sortOrder: 9 }),
    );
    fireEvent.click(await control("Va a de Feria"));
    fireEvent.click(await screen.findByRole("option", { name: "Crear categoría…" }));
    const d = await dialog("Nueva categoría");
    type(d, "Nombre", "Kiosco");
    await act(async () => report(step({ step: "matching" })));
    click(d, "Crear");
    await dialogGone();
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    await act(async () => report(null));
    await saved();
    expect(sent()[0]).toEqual({ labels: [expect.objectContaining({ categoryId: "c-clothes" })] });
  });

  it("the account's dialog and the menu wait too", async () => {
    loadBook();
    await openBook();
    await action("Cambiar cuenta…");
    const d = await dialog("Cuenta por defecto");
    await act(async () => report(step({ step: "matching" })));
    await waitFor(() => expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-disabled", "true"));
    click(d, "Guardar");
    await act(async () => {});
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    click(d, "Cancelar");
    await dialogGone();
    await action("Cambiar encabezados…");
    await act(async () => {});
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("the import's dialog waits on both steps and says why", async () => {
    await openImport();
    await chooseFile();
    const d = await toHeadings();
    await act(async () => report(step({ step: "matching" })));
    await expectLocked("Confirmar", "Buscando duplicados…");
    fireEvent.click(d.getByRole("button", { name: "Confirmar" }));
    click(d, "Volver");
    await expectLocked("Continuar", "Buscando duplicados…");
    const asked = api.importWorkbook.headings.mock.calls.length;
    fireEvent.click(d.getByRole("button", { name: "Continuar" }));
    await act(async () => {});
    expect(api.importWorkbook.headings).toHaveBeenCalledTimes(asked);
    expect(api.importWorkbook.stage).not.toHaveBeenCalled();
  });
});

describe("focus with the mouse in the Mac's engine, which gives a pressed control none", () => {
  it("a month's checkbox has it after the question", async () => {
    loadBook({ months: year(month(1, 84)) }, { hasChoices: true });
    await openBook();
    fireEvent.click(await checkbox(/^Enero/)); // a click alone moves no focus, as in WebKit
    click(within(await screen.findByRole("alertdialog", { name: "¿Cambiar «Enero»?" })), "Cancelar");
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    await focused(() => screen.getByRole("checkbox", { name: /^Enero/ }));
  });
});

describe("arriving at the page", () => {
  it("with Atrás from another page, after the review sent there: its title", async () => {
    loadBook({ isPrepared: true });
    const { back } = await openTable();
    book.labels = [label("Bencina"), label("Perro", { categoryId: "c-old" })];
    settle();
    await press("Ver planilla");
    await focused(() => combo(screen, "Va a de Perro"));
    go("Categorías");
    await title("Categorías");
    act(() => (document.activeElement as HTMLElement).blur());
    back();
    await title(TITLE);
    await control("Va a de Perro");
    await act(() => new Promise<void>((r) => setTimeout(r, 30)));
    expect(heading1(TITLE)).toHaveFocus();
  });

  it("from the review, what was archived stays in view", async () => {
    loadBook({ isPrepared: true });
    await openTable();
    book.labels = [label("Bencina"), label("Perro", { categoryId: "c-old" })];
    settle();
    /** What had focus each time the window went to the top. */
    const left: (Element | null)[] = [];
    vi.spyOn(window, "scrollTo").mockImplementation(() => void left.push(document.activeElement));
    await press("Ver planilla");
    await focused(() => combo(screen, "Va a de Perro"));
    await act(() => new Promise<void>((r) => setTimeout(r, 30)));
    expect(left).not.toContain(combo(screen, "Va a de Perro"));
  });

  it("by its file, with something archived: its title", async () => {
    loadBook({ labels: [label("Bencina"), label("Perro", { categoryId: "c-old" })] });
    await openImport();
    await chooseFile();
    await title(TITLE);
    await control("Va a de Perro");
    await act(() => new Promise<void>((r) => setTimeout(r, 30)));
    expect(heading1(TITLE)).toHaveFocus();
  });
});

describe("the headings or the year of an open review", () => {
  const again = async (item: string) => {
    await action(item);
    const d = await dialog("Volver a leer el archivo");
    return d;
  };
  /** As Rust does: the new review has its own id, and the old one is gone. */
  const replacing = (late?: Promise<unknown>) =>
    api.importWorkbook.stage.mockImplementationOnce(async ({ year: y }: { year: number }) => {
      await late;
      const made = settle();
      const batch = { ...made.batch, id: "b-2", year: y };
      db.batches = [batch];
      api.importWorkbook.get.mockImplementation((id: string) => (id === "b-2" ? Promise.resolve({ ...made, batch }) : Promise.reject(reject("NOT_FOUND"))));
      return { ...made, batch };
    });

  it("another year opens the new review's page on its title, and the old one is never missed", async () => {
    book.years = [2025, 2026];
    loadBook();
    const { at, back } = await openImport();
    await press(/^Continuar con /);
    await control("Tipo de Feria");
    const d = await again("Cambiar año…");
    type(d, "Año", "2025");
    click(d, "Elegir archivo");
    await text(LEAD);
    replacing();
    click(within(screen.getByRole("dialog")), "Confirmar");
    await title("Planilla 2025");
    expect(at()).toBe("/import/b-2/workbook");
    await focused(() => heading1("Planilla 2025"));
    back();
    await title("Importar");
    absent("Esa revisión ya no existe.");
  });

  it("ready while the old review is on screen, takes its place", async () => {
    loadBook({ isPrepared: true });
    const { at, back } = await openTable();
    await press("Ver planilla");
    await title(TITLE);
    click(await again("Cambiar encabezados…"), "Elegir archivo");
    await text(LEAD);
    const late = deferred<unknown>();
    replacing(late.promise);
    click(within(screen.getByRole("dialog")), "Confirmar");
    await dialogGone();
    back();
    await title(REVIEW);
    await act(async () => late.resolve(null));
    await title(TITLE);
    expect(at()).toBe("/import/b-2/workbook");
    absent("Esa revisión ya no existe.");
  });

  it("refused, the old one is still there", async () => {
    loadBook();
    const { at } = await openBook();
    click(await again("Cambiar encabezados…"), "Elegir archivo");
    await text(LEAD);
    api.importWorkbook.stage.mockRejectedValueOnce(reject("IMPORT_PARSE", { headings: "errors.import.headingsMissing" }));
    click(within(screen.getByRole("dialog")), "Confirmar");
    await text("Falta decir qué hay bajo algún encabezado.");
    expect(at()).toBe(`/import/${ID}/workbook`);
    click(within(screen.getByRole("dialog")), "Volver");
    click(within(screen.getByRole("dialog")), "Cancelar");
    await dialogGone();
    expect(await control("Tipo de Feria")).toBeInTheDocument();
  });

  it("with the default account archived, says so and where to change it", async () => {
    loadBook({}, { accountId: "a-old" });
    await openBook();
    click(await again("Cambiar encabezados…"), "Elegir archivo");
    await text(LEAD);
    api.importWorkbook.stage.mockRejectedValueOnce(reject("VALIDATION", { accountId: "errors.field.archived" }));
    click(within(screen.getByRole("dialog")), "Confirmar");
    const d = await dialog("Volver a leer el archivo");
    expect(d.getByRole("alert")).toHaveTextContent("La cuenta Cuenta antigua está archivada. Reactívala o elige otra en «Cambiar cuenta…».");
    await focused(() => d.getByRole("button", { name: "Elegir archivo" }));
  });

  it("a second press of Elegir archivo opens no second picker", async () => {
    loadBook();
    await openBook();
    const d = await again("Cambiar encabezados…");
    const picked = deferred<string | null>();
    api.dialog.openFile.mockReturnValueOnce(picked.promise);
    click(d, "Elegir archivo");
    click(d, "Elegir archivo");
    expect(api.dialog.openFile).toHaveBeenCalledTimes(1);
    await act(async () => picked.resolve(null));
    click(d, "Elegir archivo");
    await text(LEAD);
  });
});

describe("the headings' step", () => {
  it("a list that can't be read undoes only what asked for it", async () => {
    await openImport();
    await chooseFile();
    const d = await toHeadings();
    const late = deferred<never>();
    api.importWorkbook.headings.mockReturnValueOnce(late.promise);
    const asks = combo(d, /^GASTOS FIJOS/);
    fireEvent.change(asks, { target: { value: "not_heading" } });
    fireEvent.change(combo(d, /^INGRESOS/), { target: { value: "savings" } });
    await act(async () => late.reject(refusal(reject, "sheetsMissing") as never));
    await d.findByRole("alert");
    expect(shown(combo(d, /^GASTOS FIJOS/))).toBe("Gastos");
    expect(shown(combo(d, /^INGRESOS/))).toBe("Ahorro");
  });

  it("cancelled as the changed file's list ends, no dialog opens", async () => {
    await openImport();
    await chooseFile();
    const d = await toHeadings();
    const late = deferred<unknown>();
    api.importWorkbook.stage.mockRejectedValueOnce(refusal(reject, "headingsChanged"));
    const list = (await api.importWorkbook.headings({ path: "x", year: 2026, answers: [] })) as unknown;
    api.importWorkbook.headings.mockReturnValueOnce(late.promise);
    api.import.cancel.mockResolvedValue(false); // too late for Rust
    click(d, "Confirmar");
    await dialogGone();
    await act(async () => report(step({ step: "reading" })));
    fireEvent.click(await button("Cancelar"));
    await act(async () => late.resolve(list));
    await text("Importación cancelada.");
    expect(screen.queryByRole("dialog", { name: STEP })).not.toBeInTheDocument();
  });
});

describe("the balances the review tells of", () => {
  const one = { openingBalanceCount: 1, warnings: [warning("opening_balance_changes", { accountIds: ["a-home"] })] };
  const line = /^Saldo inicial de Visa Hogar/;

  it("when they can't be read, say so and can be asked for again", async () => {
    loadBook({ isPrepared: true, balances: [balance()] }, one, [row(9, "Feria")]);
    api.importWorkbook.get.mockRejectedValueOnce(reject("INTERNAL"));
    await openTable();
    absent(line);
    await press("Reintentar");
    await text(line);
  });

  it("read again in vain, focus goes back to Reintentar", async () => {
    loadBook({ isPrepared: true, balances: [balance()] }, one, [row(9, "Feria")]);
    api.importWorkbook.get.mockRejectedValue(reject("INTERNAL"));
    await openTable();
    const retry = await button("Reintentar");
    retry.focus();
    const late = deferred<never>();
    api.importWorkbook.get.mockReturnValueOnce(late.promise);
    fireEvent.click(retry);
    await waitFor(() => expect(retry).not.toBeInTheDocument());
    await act(async () => late.reject(reject("INTERNAL")));
    const again = await button("Reintentar");
    await focused(() => again);
  });

  it("aren't asked for, nor missed, when the review tells of none", async () => {
    loadBook({ isPrepared: true });
    api.importWorkbook.get.mockRejectedValue(reject("INTERNAL"));
    // A page that couldn't be read, and then its review.
    const { back } = await openTable();
    await press("Ver planilla");
    await button("Reintentar");
    back();
    await title(REVIEW);
    await rowOf("Feria");
    absent("Reintentar");
  });

  it("are busy until the new ones arrive", async () => {
    loadBook({ isPrepared: true, balances: [balance()] }, one, [row(9, "Feria"), row(10, "Bencina")]);
    await openTable();
    await text(line);
    api.importWorkbook.get.mockReturnValueOnce(new Promise(() => {}));
    await check("Feria");
    await press("Omitir");
    await waitFor(() => expect(api.import.updateRows).toHaveBeenCalledTimes(1));
    await act(async () => {});
    expect(screen.getByText(line).closest("[aria-busy=true]")).toBeInTheDocument();
  });

  it("Ver planilla is free in both places while another import runs", async () => {
    loadBook({ isPrepared: true }, { openingBalanceCount: 2, warnings: [warning("opening_balance_changes", { accountIds: ["a-home", "a-mine"] })] });
    await openTable();
    await act(async () => report(step({ step: "matching" })));
    await waitFor(async () => expect(await button(/^Importar 1/)).toHaveAttribute("aria-disabled", "true"));
    const both = screen.getAllByRole("button", { name: "Ver planilla" });
    expect(both).toHaveLength(2);
    for (const el of both) expect(el).not.toHaveAttribute("aria-disabled", "true");
  });
});
