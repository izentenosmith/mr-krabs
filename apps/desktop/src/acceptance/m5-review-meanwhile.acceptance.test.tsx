// REQ-516, criteria 1, 5, 7, 9, 23, 24 and 26 of `.workflow/brief.md` (U2): what happens to a review while an answer is on its
// way — the user leaves or moves on, another window ends it, another import starts (pages/importar.md).
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { answer, api, bare, change, db, deferred, ID, load, record, report, resetReview, review, row, step, unknown, warning } from "./m5-review-fixtures";
import { button, check, dialog, dialogGone, expectLocked, filter, focused, layOut, openRow, openTable, pickCategory, pickNative, press, primary, rowOf, save, title } from "./m5-review-screen";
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

type Late = ReturnType<typeof deferred<unknown>>;
type App = Awaited<ReturnType<typeof openTable>>;
const refuse = (code: string) => new ApiError(code as "NOT_FOUND", "developer message");
const settle = () => act(() => new Promise<void>((r) => setTimeout(r, 60)));
const GONE = "Esa revisión ya no existe.";
const OTHER = "Hay otra importación en curso. Esta revisión sigue cuando termine.";
const two = [row(9, "CINE"), row(10, "FERIA")];
const transfer = row(11, "AHORRO", { decision: "transfer", transferAccountId: "a-save" });
const line = (text: string) => within(screen.getByRole("treegrid")).getByText(text).closest<HTMLElement>('[role="row"]')!;
const readAgain = ({ qc }: App) => act(async () => void qc.invalidateQueries({ queryKey: ["import", "get", ID] }));

/** Pressed, and not answered yet. */
async function saving() {
  load(two);
  const late = deferred<unknown>();
  api.import.commit.mockReturnValueOnce(late.promise);
  const app = await openTable();
  await press("Importar 2 en Visa Hogar");
  await act(async () => report(step({ step: "saving", done: 1, total: 2, cancellable: false })));
  await screen.findByRole("progressbar", { name: "Guardando…" });
  return { ...app, late };
}
async function leaveAndComeBack({ back }: App) {
  go("Categorías");
  await title("Categorías");
  back();
  await title("Revisar importación");
}
async function moveTo(accountName: string) {
  await press("Cambiar");
  const d = await dialog("Cambiar cuenta");
  pickNative(d, "Cuenta", accountName);
  fireEvent.click(d.getByRole("button", { name: "Preparar revisión" }));
}
const isGone = async () => {
  await title("Importar");
  expect(await screen.findByText(GONE)).toBeInTheDocument();
};

describe("C23, C24: the user left and came back before the answer", () => {
  it("what has to be chosen again shows as if they had stayed", async () => {
    const { late, ...app } = await saving();
    await leaveAndComeBack(app);
    await screen.findByRole("progressbar", { name: "Guardando…" });
    change("r-10", { decision: "pending", pendingReason: "choose_match" });
    await act(async () => late.resolve({ type: "needs_review", rowIds: ["r-10"], budgetsChanged: false }));
    expect(await screen.findByText(/^Tus datos cambiaron mientras revisabas\. 1 fila/)).toBeInTheDocument();
    await waitFor(async () => expect(await filter("Por resolver")).toBeChecked());
    await rowOf("FERIA");
  });

  it("a failed Commit says so", async () => {
    const { late, ...app } = await saving();
    await leaveAndComeBack(app);
    await act(async () => late.reject(refuse("INTERNAL")));
    expect(await screen.findByText(/^No se importó nada\./)).toBeInTheDocument();
    expect(await primary()).not.toHaveAttribute("aria-disabled", "true");
  });

  it("a refused account asks again", async () => {
    load(two);
    const app = await openTable();
    const late = deferred<unknown>();
    api.import.setAccount.mockReturnValueOnce(late.promise);
    await moveTo("Ahorro casa");
    await leaveAndComeBack(app);
    await act(async () => late.reject(refuse("CURRENCY_MISMATCH")));
    expect(await (await dialog("Cambiar cuenta")).findByText(/^Elige una cuenta en /)).toBeInTheDocument();
  });

  it("what it said is not kept for the next visit", async () => {
    const { late, ...app } = await saving();
    await act(async () => late.reject(refuse("INTERNAL")));
    await screen.findByText(/^No se importó nada\./);
    await act(async () => report(null));
    await leaveAndComeBack(app);
    await rowOf("CINE");
    expect(screen.queryByText(/^No se importó nada\./)).not.toBeInTheDocument();
  });
});

describe("Focus: a user who moved on isn't pulled back", () => {
  const late = () => {
    const answer = deferred<unknown>();
    api.import.updateRows.mockReturnValueOnce(answer.promise);
    return () => {
      change("r-9", { decision: "skip" });
      return act(async () => answer.resolve({ batch: db.batches[0], changed: 1, skipped: 0, askedAgain: [] }));
    };
  };
  const moveOn = async () => {
    const el = await button("Más acciones");
    act(() => el.focus());
    return el;
  };

  it("from the selection bar", async () => {
    load(two);
    await openTable();
    await check("CINE");
    const answered = late();
    await press("Omitir");
    const el = await moveOn();
    await answered();
    await settle();
    expect(el).toHaveFocus();
  });

  it("from a row's menu, and stays on the row when they didn't", async () => {
    load(two);
    await openTable();
    let answered = late();
    fireEvent.click(await menuItem("CINE", "Omitir"));
    await settle();
    const el = await moveOn();
    await answered();
    await settle();
    expect(el).toHaveFocus();
    answered = late();
    fireEvent.click(await menuItem("FERIA", "Omitir"));
    await answered();
    await focused(() => line("FERIA"));
  });

  it("from a press on the primary that looks for what is left", async () => {
    load([...two, bare(12, "KIOSCO"), transfer]);
    await openTable("?filter=transfers");
    const answer = deferred<unknown>();
    const real = api.import.rows.getMockImplementation()!;
    api.import.rows.mockImplementationOnce((q: unknown) => answer.promise.then(() => real(q) as unknown));
    fireEvent.click(await primary());
    const el = await moveOn();
    await act(async () => answer.resolve(null));
    await waitFor(async () => expect(await filter("Todas")).toBeChecked());
    await rowOf("KIOSCO");
    await settle();
    expect(el).toHaveFocus();
  });

  it("from a Commit that is refused", async () => {
    const { late: commit } = await saving();
    const el = await moveOn();
    await act(async () => commit.reject(refuse("INTERNAL")));
    await screen.findByText(/^No se importó nada\./);
    await settle();
    expect(el).toHaveFocus();
  });

  it("from a Commit that needs the user again", async () => {
    const { late: commit } = await saving();
    const el = await moveOn();
    change("r-9", { decision: "pending", pendingReason: "category_missing", categoryId: null });
    await act(async () => commit.resolve({ type: "needs_review", rowIds: ["r-9"], budgetsChanged: false }));
    await act(async () => report(null));
    await rowOf("CINE");
    await settle();
    expect(el).toHaveFocus();
  });

  it("another filter forgets the row that was waited for", async () => {
    load([...two, transfer]);
    await openTable();
    const answered = late();
    fireEvent.click(await menuItem("FERIA", "Omitir"));
    fireEvent.click(await filter("Transferencias"));
    await rowOf("AHORRO");
    await answered();
    // Focus rests on nothing, so only the other filter keeps the row from taking it.
    act(() => (document.activeElement as HTMLElement).blur());
    fireEvent.click(await filter("Todas"));
    await rowOf("CINE");
    await settle();
    expect(document.body).toHaveFocus();
  });
});

describe("C9: gone, whatever asks first", () => {
  const discarded = () => void (db.batches = []);

  it("another account", async () => {
    load(two);
    await openTable();
    discarded();
    api.import.setAccount.mockRejectedValueOnce(refuse("NOT_FOUND"));
    await moveTo("Ahorro casa");
    await isGone();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("another filter", async () => {
    load([...two, transfer]);
    await openTable();
    discarded();
    api.import.rows.mockRejectedValue(refuse("NOT_FOUND"));
    fireEvent.click(await filter("Transferencias"));
    await isGone();
  });

  it("the names it doesn't know", async () => {
    load(two);
    const { qc } = await openTable();
    discarded();
    api.import.unknownCategories.mockRejectedValue(refuse("NOT_FOUND"));
    await act(async () => void qc.invalidateQueries({ queryKey: ["import", "unknown", ID] }));
    await isGone();
  });

  it("the next unresolved row", async () => {
    load([...two, bare(12, "KIOSCO"), transfer]);
    await openTable("?filter=transfers");
    discarded();
    api.import.rows.mockRejectedValue(refuse("NOT_FOUND"));
    fireEvent.click(await primary());
    await isGone();
  });

  it("an address that can't be a review's", async () => {
    api.import.get.mockRejectedValue(refuse("VALIDATION"));
    open("/import/abc");
    await isGone();
  });

  it("a row that is gone from a review still open is no reason to leave", async () => {
    load([...two, transfer]);
    await openTable();
    api.import.rows.mockRejectedValue(refuse("NOT_FOUND"));
    fireEvent.click(await filter("Transferencias"));
    expect(await button("Reintentar")).toBeInTheDocument();
    await title("Revisar importación");
  });
});

describe("The review's counts and account are the last ones Rust gave", () => {
  it("an account that changed though its answer failed is the one named", async () => {
    load(two);
    await openTable();
    api.import.setAccount.mockImplementationOnce(() => {
      load(review.rows, { accountId: "a-save" });
      return Promise.reject(refuse("INTERNAL"));
    });
    await moveTo("Ahorro casa");
    expect(await button("Importar 2 en Ahorro casa")).toBeInTheDocument();
    await dialogGone();
  });

  it("one that didn't change is asked again, with the reason", async () => {
    load(two);
    await openTable();
    api.import.setAccount.mockRejectedValueOnce(refuse("INTERNAL"));
    await moveTo("Ahorro casa");
    await waitFor(async () => expect((await dialog("Cambiar cuenta")).getByRole("alert")).toBeInTheDocument());
    fireEvent.click((await dialog("Cambiar cuenta")).getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(await button("Importar 2 en Visa Hogar")).toBeInTheDocument();
  });

  it("a reading that began before a change doesn't undo it", async () => {
    load([bare(9, "CINE"), row(10, "FERIA")]);
    const app = await openTable();
    const old = { ...db.batches[0]! };
    const late = deferred<unknown>();
    api.import.get.mockReturnValueOnce(late.promise);
    await readAgain(app);
    const d = await openRow("CINE");
    await pickCategory(d, "Ropa");
    save(d);
    await dialogGone();
    await button("Importar 2 en Visa Hogar");
    await act(async () => late.resolve(old));
    await settle();
    expect(await button("Importar 2 en Visa Hogar")).toBeInTheDocument();
  });

  it("its own Commit never reads as a review that is gone", async () => {
    const { late, ...app } = await saving();
    const done = record();
    await readAgain(app);
    await settle();
    expect(screen.queryByText(GONE)).not.toBeInTheDocument();
    expect(screen.getByRole("progressbar", { name: "Guardando…" })).toBeInTheDocument();
    await act(async () => late.resolve(done));
    await title("Importar");
    await screen.findByText("Se importaron 2 movimientos");
    expect(screen.queryByText(GONE)).not.toBeInTheDocument();
  });
});

describe("Another import starts with the review open", () => {
  const starts = () => act(async () => report(step({ step: "matching" })));
  const ends = () => act(async () => report(null));

  it("says so in the table's place, holds everything, and goes on when it ends", async () => {
    load([bare(9, "CINE")], { warnings: [warning("before_opening_balance", { rowCount: 1, rowIds: ["r-9"], accountIds: ["a-home"], date: "2026-12-05" })] }, [unknown("Taxi", 1)]);
    await openTable();
    await settle();
    await starts();
    expect(await screen.findByText(OTHER)).toBeInTheDocument();
    expect(screen.queryByRole("treegrid")).not.toBeInTheDocument();
    for (const name of ["Cambiar", "Ver", "Crear categoría para Taxi"]) await expectLocked(name, "Buscando duplicados…");
    expect(screen.getByRole("combobox", { name: "Categoría para Taxi" })).toHaveAttribute("aria-disabled", "true");
    expect(await filter("Todas")).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(await button("Ver"));
    await settle();
    expect(await filter("Por resolver")).toBeChecked();
    expect(screen.queryByRole("group", { name: /seleccionada/ })).not.toBeInTheDocument();
    expect(await primary()).toHaveAttribute("aria-disabled", "true");
    await ends();
    await rowOf("CINE");
    expect(await button("Ver")).not.toHaveAttribute("aria-disabled", "true");
    await starts(); // and the next one too
    expect(await screen.findByText(OTHER)).toBeInTheDocument();
  });

  it("holds a row's dialog and the selection bar", async () => {
    load(two);
    await openTable();
    await check("CINE");
    await openRow("FERIA");
    await starts();
    const d = await dialog("FERIA");
    expect(d.getByRole("button", { name: "Guardar" })).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await expectLocked("Omitir", "Buscando duplicados…");
    await expectLocked("Poner categoría…", "Buscando duplicados…");
  });

  it("a category created just then is applied once it ends", async () => {
    api.category.create.mockResolvedValue({ id: "c-new" });
    load([bare(9, "CINE")], {}, [unknown("Taxi", 1)]);
    await openTable();
    await press("Crear categoría para Taxi");
    const d = await dialog("Nueva categoría");
    await starts();
    fireEvent.click(d.getByRole("button", { name: "Crear" }));
    await dialogGone();
    expect(api.import.resolveCategory).not.toHaveBeenCalled();
    await ends();
    await waitFor(() => expect(api.import.resolveCategory).toHaveBeenCalledWith(expect.objectContaining({ name: "Taxi", target: { type: "category", categoryId: "c-new" } })));
  });
});

describe("C9, C23: its own Commit, and back", () => {
  it.each([["recorded", "committed"], ["undone since", "reverted"]] as const)("back to a review just recorded leads to Importar: %s", async (_, status) => {
    load(two);
    const app = await openTable();
    await press("Importar 2 en Visa Hogar");
    await title("Importar");
    db.batches = db.batches.map((b) => ({ ...b, status }));
    app.back();
    expect(await screen.findByText("Esa revisión ya no existe.")).toBeInTheDocument();
    await title("Importar");
    expect(app.at()).toBe("/import");
  });
});

describe("C23: refused after coming back", () => {
  const NEEDS = { type: "needs_review", rowIds: ["r-9"] };
  it.each([
    ["a failure", (late: Late) => late.reject(refuse("INTERNAL"))],
    [
      "what has to be chosen again",
      (late: Late) => {
        change("r-9", { decision: "pending", pendingReason: "category_missing", categoryId: null });
        late.resolve(NEEDS);
      },
    ],
  ])("refused after coming back, focus stays where the user put it: %s", async (_, end) => {
    const { late, ...app } = await saving();
    await leaveAndComeBack(app);
    const el = await button("Más acciones");
    act(() => el.focus());
    await act(async () => end(late));
    await act(async () => report(null));
    await rowOf("CINE");
    await settle();
    expect(el).toHaveFocus();
  });

  it("refused after coming back, and on the title, it goes to the first to choose", async () => {
    const { late, ...app } = await saving();
    await leaveAndComeBack(app);
    change("r-9", { decision: "pending", pendingReason: "category_missing", categoryId: null });
    await act(async () => late.resolve(NEEDS));
    await act(async () => report(null));
    await focused(() => line("CINE"));
  });

  it("failed after coming back, and on the title, it goes to the primary", async () => {
    const { late, ...app } = await saving();
    await leaveAndComeBack(app);
    await act(async () => late.reject(refuse("INTERNAL")));
    await act(async () => report(null));
    await focused(() => screen.getByRole("button", { name: "Importar 2 en Visa Hogar" }));
  });
});

it("Focus: from «Ver», a user who moved on isn't pulled back", async () => {
  load([bare(9, "CINE"), row(10, "FERIA")], { warnings: [warning("before_opening_balance", { rowCount: 1, rowIds: ["r-10"], accountIds: ["a-home"], date: "2026-12-05" })] });
  await openTable();
  const answer = deferred<unknown>();
  const real = api.import.rows.getMockImplementation()!;
  api.import.rows.mockImplementationOnce((q: unknown) => answer.promise.then(() => real(q) as unknown));
  await press("Ver");
  const el = await button("Más acciones");
  act(() => el.focus());
  await act(async () => answer.resolve(null));
  await rowOf("FERIA");
  await settle();
  expect(el).toHaveFocus();
});

it("C26: another import that takes the table that had focus leaves it on the title", async () => {
  load(two);
  await openTable();
  const el = await rowOf("CINE");
  act(() => el.focus());
  await act(async () => report(step({ step: "matching" })));
  await focused(() => screen.getByRole("heading", { level: 2, name: "Revisar importación" }));
});

it("C9: a review prepared again elsewhere is read again", async () => {
  load(two);
  await openTable();
  await act(async () => report(step({ step: "preparing" })));
  load([row(9, "CINE"), row(10, "FERIA"), row(12, "KIOSCO")], { accountId: "a-save" });
  await act(async () => report(null));
  expect(await button("Importar 3 en Ahorro casa")).toBeInTheDocument();
  await rowOf("KIOSCO");
});

it("C9: found gone by two at once, it says so once", async () => {
  load(two);
  const { qc } = await openTable();
  const said = vi.spyOn(toast, "error");
  db.batches = [];
  const late = deferred<unknown>();
  api.import.get.mockReset();
  api.import.get.mockReturnValueOnce(late.promise);
  api.import.get.mockRejectedValue(refuse("NOT_FOUND"));
  api.import.updateRows.mockRejectedValueOnce(refuse("NOT_FOUND"));
  fireEvent.click(await menuItem("CINE", "Omitir"));
  await settle();
  api.import.rows.mockRejectedValue(refuse("NOT_FOUND"));
  await act(async () => void qc.invalidateQueries({ queryKey: ["import", "rows"] }));
  await settle();
  await act(async () => late.reject(refuse("NOT_FOUND")));
  await isGone();
  await settle();
  expect(said.mock.calls.map(([text]) => text)).toEqual([GONE]);
  said.mockRestore();
});

describe("C9: what is on screen couldn't be read again", () => {
  it.each(["rows", "unknownCategories"] as const)("a reading that fails after a change says so, and is asked again: %s", async (which) => {
    load(two, {}, [unknown("Taxi", 1)]);
    await openTable();
    await button("Crear categoría para Taxi");
    api.import[which].mockRejectedValueOnce(refuse("INTERNAL"));
    fireEvent.click(await menuItem("CINE", "Omitir"));
    const again = await button("Reintentar");
    expect(screen.getByRole("treegrid")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent("Algo salió mal. Intenta de nuevo.");
    act(() => again.focus());
    fireEvent.click(again);
    await waitFor(() => expect(screen.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument());
    expect(line("CINE")).toHaveTextContent("Omitir");
    expect(document.body).not.toHaveFocus();
  });
});

it("C24: when neither the change of account nor the read after it answers, Commit waits until its account is known", async () => {
  load(two);
  await openTable();
  api.import.setAccount.mockImplementationOnce(() => {
    load(review.rows, { accountId: "a-save" });
    api.import.get.mockRejectedValueOnce(refuse("INTERNAL"));
    return Promise.reject(refuse("INTERNAL"));
  });
  await moveTo("Ahorro casa");
  fireEvent.click((await dialog("Cambiar cuenta")).getByRole("button", { name: "Cancelar" }));
  await dialogGone();
  await expectLocked("Importar 2 en Visa Hogar", "Algo salió mal. Intenta de nuevo.");
  fireEvent.click(await button("Importar 2 en Visa Hogar"));
  expect(api.import.commit).not.toHaveBeenCalled();
  await press("Reintentar");
  expect(await button("Importar 2 en Ahorro casa")).not.toHaveAttribute("aria-disabled", "true");
});

it("C11: a category made while another import runs is used though the user left before it ended", async () => {
  api.category.create.mockResolvedValue({ id: "c-new" });
  load([bare(9, "CINE")], {}, [unknown("Taxi", 1)]);
  await openTable();
  await press("Crear categoría para Taxi");
  const d = await dialog("Nueva categoría");
  await act(async () => report(step({ step: "matching" })));
  fireEvent.click(d.getByRole("button", { name: "Crear" }));
  await dialogGone();
  go("Categorías");
  await title("Categorías");
  expect(api.import.resolveCategory).not.toHaveBeenCalled();
  await act(async () => report(null));
  await waitFor(() => expect(api.import.resolveCategory).toHaveBeenCalledWith({ batchId: ID, name: "Taxi", appliesTo: "charges", target: { type: "category", categoryId: "c-new" } }));
  expect(api.import.resolveCategory).toHaveBeenCalledTimes(1);
});

it("C11: and one that couldn't be used then is told", async () => {
  api.category.create.mockResolvedValue({ id: "c-new" });
  api.import.resolveCategory.mockRejectedValueOnce(refuse("INTERNAL"));
  load([bare(9, "CINE")], {}, [unknown("Taxi", 1)]);
  await openTable();
  await press("Crear categoría para Taxi");
  const d = await dialog("Nueva categoría");
  await act(async () => report(step({ step: "matching" })));
  fireEvent.click(d.getByRole("button", { name: "Crear" }));
  await dialogGone();
  go("Categorías");
  await title("Categorías");
  await act(async () => report(null));
  expect(await screen.findByText("Algo salió mal. Intenta de nuevo.")).toBeInTheDocument();
});

it("C24: after an account change that wasn't answered, the rows are read again too", async () => {
  load(two);
  await openTable();
  api.import.setAccount.mockImplementationOnce(() => {
    load([row(9, "CINE", { decision: "skip" }), row(10, "FERIA")], { accountId: "a-save" });
    api.import.get.mockRejectedValueOnce(refuse("INTERNAL"));
    return Promise.reject(refuse("INTERNAL"));
  });
  await moveTo("Ahorro casa");
  fireEvent.click((await dialog("Cambiar cuenta")).getByRole("button", { name: "Cancelar" }));
  await dialogGone();
  await press("Reintentar");
  await button("Importar 1 en Ahorro casa");
  await waitFor(() => expect(line("CINE")).toHaveTextContent("Omitir"));
});

it("C3: a change whose answer is lost brings the counts with the rows", async () => {
  load([bare(9, "CINE"), row(10, "FERIA")]);
  await openTable();
  api.import.updateRows.mockImplementationOnce(() => {
    change("r-9", { decision: "skip", pendingReason: null });
    return Promise.reject(refuse("INTERNAL"));
  });
  fireEvent.click(await menuItem("CINE", "Omitir"));
  const el = await button("Importar 1 en Visa Hogar");
  await waitFor(() => expect(el).not.toHaveAttribute("aria-disabled", "true"));
});

it("C9: old rows that couldn't be read again stay marked as such while the user goes on", async () => {
  const undo = layOut(1_200);
  load(Array.from({ length: 1_200 }, (_, i) => row(i + 1, `FILA ${i + 1}`)));
  await openTable();
  await rowOf("FILA 1");
  api.import.rows.mockRejectedValueOnce(refuse("INTERNAL"));
  fireEvent.click(await menuItem("FILA 1", "Omitir"));
  await button("Reintentar");
  const el = line("FILA 1");
  act(() => el.focus());
  fireEvent.keyDown(el, { key: "ArrowDown", metaKey: true });
  await settle();
  await settle();
  expect(screen.getByRole("button", { name: "Reintentar" })).toBeInTheDocument();
  undo();
});

it("C13: «Quitar selección» while the bar saves keeps focus on the filter", async () => {
  load(two);
  await openTable();
  await check("CINE");
  const late = deferred<unknown>();
  api.import.updateRows.mockReturnValueOnce(late.promise);
  await press("Omitir");
  await press("Quitar selección");
  const all = await filter("Todas");
  await focused(() => all);
  await act(async () => late.resolve(answer(1)));
  await settle();
  expect(all).toHaveFocus();
});
