// REQ-518, criteria 1 to 9, 34, 35 and 37 of `.workflow/brief.md` (U4): the dialog that asks the year, the account and the headings (pages/importar-planilla.md), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, book, BOOK_PATH, committed, db, deferred, expenses, FILE, FOLDER, heading, ID, income, none, plant, refusal, report, resetBook, step } from "./m5-workbook-fixtures";
import {
  accountIn, button, chooseFile, choose, click, combo, dialog, dialogGone, everywhere, focused, go, LEAD, open, openImport, optionsOf, shown, STEP, text, title, TITLE, toHeadings, type, type Scope,
} from "./m5-workbook-screen";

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

const chosenFile = async () => {
  const app = await openImport();
  await chooseFile();
  return app;
};
/** Importar, the file chosen and its headings on screen. */
const atHeadings = async () => {
  const app = await chosenFile();
  return { ...app, d: await toHeadings() };
};
const stagedWith = () => api.importWorkbook.stage.mock.calls.map(([input]) => input as unknown);
const askedWith = () => api.importWorkbook.headings.mock.calls.map(([input]) => input as unknown);
const isEmpty = (d: Scope, name: string | RegExp) => combo(d, name).value === "";
/** The button that says a name of the last line is a heading. */
const makeHeading = (d: Scope, name: string) => click(d, new RegExp(`(?=.*${name})(?=.*Es un encabezado)`));

describe("C1: the tracer bullet", () => {
  it("goes from the file to the workbook's page with one request", async () => {
    const { at } = await chosenFile();
    const d = await dialog(STEP);
    expect(d.getByLabelText("Año")).toHaveValue("2026");
    choose(accountIn(d), "Visa Hogar");
    click(d, "Continuar");
    await d.findByText(LEAD);
    click(d, "Confirmar");
    await title(TITLE);
    expect(at()).toBe(`/import/${ID}/workbook`);
    expect(stagedWith()).toEqual([
      {
        path: BOOK_PATH,
        year: 2026,
        accountId: "a-home",
        answers: [
          { key: "INGRESOS", answer: "income" },
          { key: "GASTOS FIJOS", answer: "expense" },
        ],
        fingerprint: "f-1",
      },
    ]);
    await dialogGone();
    await focused(() => screen.getByRole("heading", { level: 1, name: TITLE }));
  });
});

describe("C2: the year and the default account", () => {
  it("opens on the account when Rust found the year, else on the year", async () => {
    const first = await chosenFile();
    const d = await dialog(STEP);
    await focused(() => accountIn(d));
    first.unmount();
    api.import.detect.mockResolvedValueOnce({ ...((await api.import.detect({ path: BOOK_PATH })) as object), year: null });
    await chosenFile();
    const other = await dialog(STEP);
    expect(other.getByLabelText("Año")).toHaveValue("");
    await focused(() => other.getByLabelText("Año"));
  });

  it("offers live accounts in the household's currency, without Por cobrar", async () => {
    await chosenFile();
    const d = await dialog(STEP);
    await waitFor(() => expect(optionsOf(accountIn(d))).toContain("Visa Hogar"));
    const names = optionsOf(accountIn(d));
    for (const name of ["Cuenta propia", "Ahorro casa"]) expect(names).toContain(name);
    for (const name of ["Dólares", "Cuenta antigua", "Por cobrar"]) expect(names).not.toContain(name);
  });

  it("the currency is the household's, whatever it is", async () => {
    api.settings.get.mockResolvedValue({ baseCurrency: "USD", locale: "es-CL", budgetMode: "at_purchase" });
    await chosenFile();
    const d = await dialog(STEP);
    await waitFor(() => expect(optionsOf(accountIn(d))).toContain("Dólares"));
    expect(optionsOf(accountIn(d))).not.toContain("Visa Hogar");
  });

  it("says what is missing, focuses the first and sends nothing", async () => {
    await chosenFile();
    const d = await dialog(STEP);
    type(d, "Año", "");
    click(d, "Continuar");
    expect(await d.findByText("Escribe un año.")).toBeInTheDocument();
    expect(d.getByText("Elige una cuenta.")).toBeInTheDocument();
    await focused(() => d.getByLabelText("Año"));
    type(d, "Año", "2026");
    click(d, "Continuar");
    await waitFor(() => expect(d.queryByText("Escribe un año.")).not.toBeInTheDocument());
    await focused(() => accountIn(d));
    expect(accountIn(d)).toHaveAccessibleDescription(expect.stringContaining("Elige una cuenta.") as unknown as string);
    expect(api.importWorkbook.headings).not.toHaveBeenCalled();
  });

  it("says there is no account to choose", async () => {
    api.account.list.mockResolvedValue([]);
    await chosenFile();
    const d = await dialog(STEP);
    expect(await d.findByText("Crea una cuenta para importar.")).toBeInTheDocument();
    click(d, "Continuar");
    expect(api.importWorkbook.headings).not.toHaveBeenCalled();
  });

  it("cancelled, returns to Elegir archivo and keeps nothing", async () => {
    await chosenFile();
    click(await dialog(STEP), "Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Elegir archivo" }));
    expect(db.batches).toEqual([]);
  });
});

describe("C3: the headings", () => {
  beforeEach(() => (book.headings = [income, expenses, plant, none]));

  it("lists each in the file's order with what is under it, as Rust says it", async () => {
    const { d } = await atHeadings();
    const names = ["INGRESOS", "GASTOS FIJOS", "PLANTA", "Sin encabezado"];
    expect(d.getAllByRole("combobox")).toEqual(names.map((name) => combo(d, new RegExp(`^${name}`))));
    for (const line of [
      "Sueldo, Bono · 14 montos en 12 meses · $9.600.000",
      "Luz, Agua, Gas y 2 más · 60 montos en 12 meses · $2.400.000",
      "Horas extra · 3 montos en 3 meses · $180.000",
      "Arriendo · 1 monto en 1 mes · $300.000",
    ])
      expect(d.getByText(line)).toBeInTheDocument();
  });

  it("starts with Rust's proposal, or asks", async () => {
    const { d } = await atHeadings();
    expect(["INGRESOS", "GASTOS FIJOS", "PLANTA", "Sin encabezado"].map((name) => shown(combo(d, new RegExp(`^${name}`))))).toEqual(["Ingresos", "Gastos", "Elige", "Elige"]);
  });

  it("offers Depende de la fila only where Rust allows it, and no way to unmake Sin encabezado", async () => {
    const { d } = await atHeadings();
    const offered = (name: RegExp) => optionsOf(combo(d, name)).filter((o) => o !== "Elige");
    expect(offered(/^INGRESOS/)).toEqual(["Ingresos", "Gastos", "Ahorro", "No es un encabezado"]);
    expect([...offered(/^PLANTA/)].sort()).toEqual(["Ahorro", "Depende de la fila", "Gastos", "Ingresos", "No es un encabezado"]);
    expect([...offered(/^Sin encabezado/)].sort()).toEqual(["Ahorro", "Depende de la fila", "Gastos", "Ingresos"]);
  });
});

describe("C4: an unanswered heading holds Confirmar", () => {
  it("opens on the first empty one, and a press on Confirmar goes back to it", async () => {
    book.headings = [income, plant, none];
    const { d } = await atHeadings();
    await focused(() => combo(d, /^PLANTA/));
    expect(d.getByRole("button", { name: "Confirmar" })).toHaveAttribute("aria-disabled", "true");
    choose(combo(d, /^PLANTA/), "Depende de la fila");
    click(d, "Confirmar");
    await focused(() => combo(d, /^Sin encabezado/));
    expect(api.importWorkbook.stage).not.toHaveBeenCalled();
    choose(combo(d, /^Sin encabezado/), "Gastos");
    await waitFor(() => expect(d.getByRole("button", { name: "Confirmar" })).not.toHaveAttribute("aria-disabled", "true"));
    click(d, "Confirmar");
    await title(TITLE);
    expect(stagedWith()).toEqual([
      expect.objectContaining({
        answers: [
          { key: "INGRESOS", answer: "income" },
          { key: "PLANTA", answer: "depends_on_row" },
          { key: "none", answer: "expense" },
        ],
      }),
    ]);
  });

  it("opens on Confirmar when none is empty", async () => {
    const { d } = await atHeadings();
    await focused(() => d.getByRole("button", { name: "Confirmar" }));
  });
});

describe("C5: what is and isn't a heading", () => {
  it("asks for the list again with the answers given, and keeps focus on the select", async () => {
    book.headings = [income, expenses, plant];
    const { d } = await atHeadings();
    choose(combo(d, /^INGRESOS/), "Ahorro");
    choose(combo(d, /^PLANTA/), "No es un encabezado");
    expect(await d.findByText(/63 montos en 12 meses/)).toBeInTheDocument();
    expect(askedWith().at(-1)).toEqual({
      path: BOOK_PATH,
      year: 2026,
      answers: expect.arrayContaining([
        { key: "INGRESOS", answer: "savings" },
        { key: "PLANTA", answer: "not_heading" },
      ]) as unknown,
    });
    expect(shown(combo(d, /^INGRESOS/))).toBe("Ahorro");
    expect(shown(combo(d, /^PLANTA/))).toBe("No es un encabezado"); // it can be changed back
    await focused(() => combo(d, /^PLANTA/));
  });

  it("a name without amounts becomes a heading to answer, and goes back when it is said to be none", async () => {
    book.unused = [{ key: "Gas", name: "Gas" }, { key: "Varios", name: "Varios" }];
    const { d } = await atHeadings();
    expect(d.getByText(/^Sin montos en el año:/)).toBeInTheDocument();
    makeHeading(d, "Gas");
    await waitFor(() => expect(isEmpty(d, /^Gas/)).toBe(true));
    expect((askedWith().at(-1) as { answers: unknown[] }).answers).toContainEqual({ key: "Gas", answer: null });
    await focused(() => combo(d, /^Gas/));
    expect(d.getByText(/55 montos en 12 meses/)).toBeInTheDocument();
    choose(combo(d, /^Gas/), "No es un encabezado");
    await waitFor(() => expect(d.queryByRole("combobox", { name: /^Gas/ })).not.toBeInTheDocument());
    expect((askedWith().at(-1) as { answers: { key: string }[] }).answers.map((a) => a.key)).not.toContain("Gas");
    expect(d.getByRole("button", { name: /(?=.*Gas)(?=.*Es un encabezado)/ })).toBeInTheDocument();
  });

  it("one that leaves the list when it is said to be none is still sent as none", async () => {
    book.headings = [income, expenses, plant];
    book.hollow = [plant.key];
    const { d } = await atHeadings();
    choose(combo(d, /^PLANTA/), "No es un encabezado");
    await waitFor(() => expect(d.queryByRole("combobox", { name: /^PLANTA/ })).not.toBeInTheDocument());
    click(d, "Confirmar");
    await title(TITLE);
    expect(stagedWith().at(-1)).toMatchObject({ answers: expect.arrayContaining([{ key: plant.key, answer: "not_heading" }]) as unknown });
  });

  it("has no last line without such names", async () => {
    const { d } = await atHeadings();
    expect(d.queryByText(/^Sin montos en el año/)).not.toBeInTheDocument();
  });

  it("shows only the latest list when two are asked for quickly", async () => {
    book.headings = [income, expenses, plant];
    const { d } = await atHeadings();
    const slow = deferred<unknown>();
    api.importWorkbook.headings.mockReturnValueOnce(slow.promise);
    choose(combo(d, /^PLANTA/), "No es un encabezado");
    choose(combo(d, /^PLANTA/), "Gastos");
    await act(async () => slow.resolve({ fingerprint: "f-1", headings: [income, heading("GASTOS FIJOS", { amountCount: 63 }), plant], unused: [] }));
    await waitFor(() => expect(d.getByText(/60 montos en 12 meses/)).toBeInTheDocument());
    expect(shown(combo(d, /^PLANTA/))).toBe("Gastos");
  });
});

describe("C6: Volver", () => {
  it("keeps the answers for the same year and asks again for another", async () => {
    book.years = [2025, 2026];
    const { d } = await atHeadings();
    choose(combo(d, /^GASTOS FIJOS/), "Ahorro");
    click(d, "Volver");
    await focused(() => d.getByLabelText("Año"));
    expect(shown(accountIn(d))).toBe("Visa Hogar");
    click(d, "Continuar");
    await d.findByText(LEAD);
    expect(shown(combo(d, /^GASTOS FIJOS/))).toBe("Ahorro");
    click(d, "Volver");
    type(d, "Año", "2025");
    click(d, "Continuar");
    await d.findByText(LEAD);
    expect(shown(combo(d, /^GASTOS FIJOS/))).toBe("Gastos");
    expect(askedWith().at(-1)).toEqual({ path: BOOK_PATH, year: 2025, answers: [] });
  });

  /** The headings on screen, and the list being read again because PLANTA was said to be none. */
  const readingAgain = async () => {
    book.headings = [income, expenses, plant];
    const { d } = await atHeadings();
    choose(combo(d, /^GASTOS FIJOS/), "Ahorro");
    const slow = deferred<unknown>();
    api.importWorkbook.headings.mockReturnValueOnce(slow.promise);
    choose(combo(d, /^PLANTA/), "No es un encabezado");
    await waitFor(() => expect(d.getByRole("button", { name: "Confirmar" })).toHaveAttribute("aria-busy", "true"));
    return { d, slow };
  };

  it("C61: while the list is read again it cancels that and shows Año at once", async () => {
    const { d } = await readingAgain();
    expect(d.getByRole("button", { name: "Volver" })).not.toHaveAttribute("aria-disabled");
    click(d, "Volver");
    await focused(() => d.getByLabelText("Año"));
    expect(d.getByLabelText("Año")).not.toHaveAttribute("readonly");
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
  });

  it.each([
    ["its answer, too late", (slow: { resolve: (v: unknown) => void }) => slow.resolve({ fingerprint: "f-other", headings: [income], unused: [] })],
    ["its cancellation", (slow: { reject: (e: unknown) => void }) => slow.reject(reject("IMPORT_CANCELLED"))],
    ["its failure", (slow: { reject: (e: unknown) => void }) => slow.reject(reject("INTERNAL"))],
  ])("C62: keeps every answer; %s changes nothing", async (_, end) => {
    const { d, slow } = await readingAgain();
    click(d, "Volver");
    const year = d.getByLabelText("Año");
    await focused(() => year);
    const asked = askedWith().length;
    await act(async () => end(slow as never));
    expect(year).toHaveFocus();
    expect(d.queryByRole("alert")).not.toBeInTheDocument();
    expect(askedWith()).toHaveLength(asked);
    await waitFor(() => expect(d.getByRole("button", { name: "Continuar" })).not.toHaveAttribute("aria-disabled", "true"));
    click(d, "Continuar");
    await d.findByText(LEAD);
    expect(askedWith().at(-1)).toMatchObject({ answers: expect.arrayContaining([{ key: plant.key, answer: "not_heading" }, { key: "GASTOS FIJOS", answer: "savings" }]) as unknown });
    expect(shown(combo(d, /^GASTOS FIJOS/))).toBe("Ahorro");
    click(d, "Confirmar");
    await title(TITLE);
    expect(stagedWith().at(-1)).toMatchObject({ answers: expect.arrayContaining([{ key: plant.key, answer: "not_heading" }, { key: "GASTOS FIJOS", answer: "savings" }]) as unknown });
  });

  it.each(["the first reading", "the second one, of a file that changed"])("C62: %s ends although its cancellation failed, and changes nothing", async (which) => {
    const { d, slow } = await readingAgain();
    const other = { fingerprint: "f-other", headings: [income], unused: [] };
    let end = slow;
    if (which !== "the first reading") {
      end = deferred<unknown>();
      api.importWorkbook.headings.mockReturnValueOnce(end.promise);
      await act(async () => slow.resolve(other));
    }
    api.import.cancel.mockRejectedValueOnce(reject("TRANSPORT"));
    click(d, "Volver");
    const year = d.getByLabelText("Año");
    await focused(() => year);
    fireEvent.change(year, { target: { value: "2025" } });
    const asked = askedWith().length;
    await act(async () => end.resolve(other));
    expect(askedWith()).toHaveLength(asked);
    expect(year).toHaveValue("2025");
    expect(year).toHaveFocus();
    expect(d.queryByText(/^La planilla cambió/)).not.toBeInTheDocument();
    fireEvent.change(year, { target: { value: "2026" } });
    await waitFor(() => expect(d.getByRole("button", { name: "Continuar" })).not.toHaveAttribute("aria-disabled", "true"));
    click(d, "Continuar");
    await d.findByText(LEAD);
    expect(shown(combo(d, /^GASTOS FIJOS/))).toBe("Ahorro");
  });

  it("closing loses them", async () => {
    const { d } = await atHeadings();
    choose(combo(d, /^GASTOS FIJOS/), "Ahorro");
    fireEvent.keyDown(document.activeElement!, { key: "Escape" });
    await dialogGone();
    await chooseFile();
    expect(shown(combo(await toHeadings(), /^GASTOS FIJOS/))).toBe("Gastos");
  });
});

describe("C7: every refusal comes back at its step", () => {
  it("a year without data, under Año and with that year", async () => {
    await chosenFile();
    const d = await dialog(STEP);
    choose(accountIn(d), "Visa Hogar");
    type(d, "Año", "2027");
    click(d, "Continuar");
    expect(await d.findByText("La planilla no tiene datos para 2027.")).toBeInTheDocument();
    const field = d.getByLabelText("Año");
    expect(field).toHaveAccessibleDescription(expect.stringContaining("2027") as unknown as string);
    await focused(() => field);
    expect(shown(accountIn(d))).toBe("Visa Hogar");
  });

  it("a year out of range, under Año", async () => {
    await chosenFile();
    const d = await dialog(STEP);
    choose(accountIn(d), "Visa Hogar");
    type(d, "Año", "1200");
    click(d, "Continuar");
    await waitFor(() => expect(d.getByLabelText("Año")).toHaveAccessibleDescription(expect.stringContaining("Está fuera del rango permitido") as unknown as string));
    await focused(() => d.getByLabelText("Año"));
  });

  it.each([
    ["sheetsMissing", "No encontramos las hojas de los doce meses. Revisa que sea la planilla del hogar."],
    ["daysUnreadable", "No pudimos leer los días de la planilla. Cada mes necesita una fila con los días 1, 2, 3… y un nombre en cada fila con montos."],
  ])("%s, as the form's message", async (reason, message) => {
    await chosenFile();
    const d = await dialog(STEP);
    choose(accountIn(d), "Visa Hogar");
    api.importWorkbook.headings.mockRejectedValueOnce(refusal(reject, reason));
    click(d, "Continuar");
    const alert = await d.findByRole("alert");
    expect(alert).toHaveTextContent(message);
    await focused(() => d.getByRole("button", { name: "Continuar" }));
    expect(d.getByLabelText("Año")).toHaveValue("2026");
    expect(shown(accountIn(d))).toBe("Visa Hogar");
  });

  it.each([
    ["file", "sheetsMissing", "No encontramos las hojas de los doce meses. Revisa que sea la planilla del hogar."],
    ["year", "yearEmpty", "La planilla no tiene datos para 2026."],
  ])("refused as it is prepared because of the %s, on the first step", async (field, reason, message) => {
    const { d } = await atHeadings();
    api.importWorkbook.stage.mockRejectedValueOnce(reject("IMPORT_PARSE", { [field]: `errors.import.${reason}` }));
    click(d, "Confirmar");
    await text(message);
    const back = await dialog(STEP);
    expect(back.getByLabelText("Año")).toHaveValue("2026");
    expect(shown(accountIn(back))).toBe("Visa Hogar");
  });

  it("a heading without an answer, on the second step with the others kept", async () => {
    const { d } = await atHeadings();
    choose(combo(d, /^GASTOS FIJOS/), "Ahorro");
    api.importWorkbook.stage.mockRejectedValueOnce(reject("IMPORT_PARSE", { headings: "errors.import.headingsMissing" }));
    click(d, "Confirmar");
    await text("Falta decir qué hay bajo algún encabezado.");
    const back = await dialog(STEP);
    expect(back.getByText(LEAD)).toBeInTheDocument();
    expect(shown(combo(back, /^GASTOS FIJOS/))).toBe("Ahorro");
  });

  it("an account that can no longer be used, on the first step under it", async () => {
    const { d } = await atHeadings();
    api.importWorkbook.stage.mockRejectedValueOnce(reject("CURRENCY_MISMATCH", { accountId: "errors.field.currencyMismatch" }));
    click(d, "Confirmar");
    const back = await waitFor(async () => {
      const now = await dialog(STEP);
      expect(accountIn(now)).toHaveAttribute("aria-invalid", "true");
      return now;
    });
    expect(back.getByLabelText("Año")).toHaveValue("2026");
  });
});

describe("C8: the file changed since its headings were read", () => {
  it("shows the new list with its notice, and sends no old answer", async () => {
    book.unused = [{ key: "Gas", name: "Gas" }];
    const { d } = await atHeadings();
    choose(combo(d, /^GASTOS FIJOS/), "Ahorro");
    choose(combo(d, /^INGRESOS/), "Ahorro"); // still there in the new list, as Rust proposes it
    Object.assign(book, { fingerprint: "f-2", headings: [income, heading("COMIDA")], unused: [] });
    click(d, "Confirmar");
    await waitFor(async () => expect((await dialog(STEP)).getByRole("alert")).toHaveTextContent("La planilla cambió. Confirma los encabezados de nuevo."));
    const now = await dialog(STEP);
    expect(shown(combo(now, /^COMIDA/))).toBe("Gastos");
    expect(now.queryByRole("combobox", { name: /^GASTOS FIJOS/ })).not.toBeInTheDocument();
    click(now, "Confirmar");
    await title(TITLE);
    expect(stagedWith().at(-1)).toMatchObject({
      fingerprint: "f-2",
      answers: [
        { key: "INGRESOS", answer: "income" },
        { key: "COMIDA", answer: "expense" },
      ],
    });
  });
});

describe("C9: while it is prepared", () => {
  const preparing = async () => {
    const { d, ...app } = await atHeadings();
    const late = deferred<unknown>();
    const make = api.importWorkbook.stage.getMockImplementation()!;
    api.importWorkbook.stage.mockImplementationOnce((input: unknown) => late.promise.then(() => make(input) as Promise<unknown>));
    click(d, "Confirmar");
    await dialogGone();
    await act(async () => report(step({ step: "matching", done: 100, total: 1000 })));
    return { ...app, late };
  };
  const bar = () => screen.findByRole("progressbar", { name: "Buscando duplicados…" });
  const cards = () => within(screen.getByRole("main")).queryAllByRole("heading", { level: 2 });

  it("the block takes the cards' place, and ends on the workbook's page", async () => {
    db.batches = [committed("b-7", "abril.csv")];
    const before = await openImport();
    await waitFor(() => expect(cards().length).toBeGreaterThan(0));
    before.unmount();
    const { late } = await preparing();
    await bar();
    expect(cards()).toEqual([]);
    expect(screen.getByText("100 de 1.000 filas")).toBeInTheDocument();
    await act(async () => late.resolve(null));
    await title(TITLE);
  });

  it("cancelled, stays on Importar and says so", async () => {
    const { late, at } = await preparing();
    await bar();
    api.import.cancel.mockImplementation(() => {
      late.reject(reject("IMPORT_CANCELLED"));
      return Promise.resolve(true);
    });
    fireEvent.click(await button("Cancelar"));
    await text("Importación cancelada.");
    expect(at()).toBe("/import");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("ready while the user is elsewhere, only offers to open it", async () => {
    const { late, at } = await preparing();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.resolve(null));
    await text(`Revisión lista: ${FILE}`);
    expect(at()).toBe("/categories");
    fireEvent.click(await button("Abrir"));
    await title(TITLE);
  });

  it("refused while the user is elsewhere, waits in Importar at its step", async () => {
    const { late, at } = await preparing();
    go("Categorías");
    await title("Categorías");
    await act(async () => late.reject(reject("IMPORT_PARSE", { headings: "errors.import.headingsMissing" })));
    await text(`Falta un paso para importar ${FILE}.`);
    expect(at()).toBe("/categories");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    go("Importar");
    const d = await dialog(STEP);
    expect(d.getByText("Falta decir qué hay bajo algún encabezado.")).toBeInTheDocument();
    expect(d.getByText(LEAD)).toBeInTheDocument();
  });

  it("cancelling while the headings are read closes the dialog", async () => {
    await chosenFile();
    const d = await dialog(STEP);
    choose(accountIn(d), "Visa Hogar");
    const late = deferred<unknown>();
    api.importWorkbook.headings.mockReturnValueOnce(late.promise);
    api.import.cancel.mockImplementation(() => {
      late.reject(reject("IMPORT_CANCELLED"));
      return Promise.resolve(true);
    });
    click(d, "Continuar");
    await waitFor(() => expect(d.getByRole("button", { name: "Continuar" })).toHaveAttribute("aria-busy", "true"));
    await act(async () => report(step({})));
    click(d, "Cancelar");
    await dialogGone();
    expect(api.import.cancel).toHaveBeenCalledTimes(1);
    expect(db.batches).toEqual([]);
  });
});

describe("C34: never twice, never two at a time", () => {
  it("a second press on Continuar or Confirmar sends nothing more", async () => {
    await chosenFile();
    const d = await dialog(STEP);
    choose(accountIn(d), "Visa Hogar");
    click(d, "Continuar");
    click(d, "Continuar");
    await d.findByText(LEAD);
    expect(api.importWorkbook.headings).toHaveBeenCalledTimes(1);
    const confirm = d.getByRole("button", { name: "Confirmar" });
    fireEvent.click(confirm);
    fireEvent.click(confirm);
    await title(TITLE);
    expect(api.importWorkbook.stage).toHaveBeenCalledTimes(1);
  });
});

describe("C35: a total that Rust couldn't add", () => {
  it("shows the counts, without an amount or a loose separator", async () => {
    book.headings = [income, heading("GASTOS FIJOS", { total: null })];
    const { d } = await atHeadings();
    expect(d.getByText("Luz, Agua, Gas y 2 más · 60 montos en 12 meses")).toBeInTheDocument();
  });
});

describe("C37: the file's path stays in memory", () => {
  it("is in no address, text or storage, before and after it is prepared", async () => {
    const { d, href } = await atHeadings();
    expect(href()).toBe("/import");
    expect(everywhere()).not.toContain(FOLDER);
    click(d, "Confirmar");
    await title(TITLE);
    expect(href()).toBe(`/import/${ID}/workbook`);
    expect(everywhere()).not.toContain(FOLDER);
  });

  it("nor in what a refusal says", async () => {
    const { d } = await atHeadings();
    api.importWorkbook.stage.mockRejectedValueOnce(refusal(reject, "sheetsMissing"));
    click(d, "Confirmar");
    await text(/^No encontramos las hojas/);
    expect(everywhere()).not.toContain(FOLDER);
  });

  it("a reload in the middle keeps nothing", async () => {
    const app = await atHeadings();
    app.unmount();
    open("/import");
    await title("Importar");
    await button("Elegir archivo");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });
});
