// REQ-518, criteria 22 to 27 of `.workflow/brief.md` (U4): the way into the review, the review of a workbook, Importar's lists and axe (pages/importar-planilla.md), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { expectNoAxeViolations } from "@/test/axe";

import { api, balance, bare, book, change, clp, committed, corrects, db, deferred, FILE, ID, label, loadBook, loose, month, none, plant, income, report, resetBook, review, row, step, warning, year } from "./m5-workbook-fixtures";
import {
  absent, action, actions, button, chooseFile, choose, click, combo, control, dialog, dialogGone, expectLocked, focused, open, openBook, openImport, optionsOf, press, saved, sent, shown, text, title, TITLE, toHeadings,
} from "./m5-workbook-screen";
import { openRow, openTable, patch, rowOf, saved as rowSaved } from "./m5-review-screen";
import { load as loadStatement, record, unknown } from "./m5-review-fixtures";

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
const opened = (batch: Parameters<typeof loadBook>[1] = {}, rows = [row(9, "Feria")], over: Parameters<typeof loadBook>[0] = {}) => loadBook({ isPrepared: true, ...over }, batch, rows);

describe("C22: from the page to the review and back", () => {
  it("Revisar movimientos saves that the page is done and opens the review", async () => {
    loadBook();
    const { at } = await openBook();
    await press("Revisar movimientos");
    await title(REVIEW);
    expect(at()).toBe(`/import/${ID}`);
    expect(sent()).toEqual([{ isPrepared: true }]);
    await rowOf("Feria");
    await focused(() => screen.getByRole("heading", { level: 1, name: REVIEW }));
  });

  it("Continuar and the review's address lead where it was left", async () => {
    for (const [isPrepared, name, path] of [
      [false, TITLE, `/import/${ID}/workbook`],
      [true, REVIEW, `/import/${ID}`],
    ] as const) {
      loadBook({ isPrepared });
      const app = await openImport();
      fireEvent.click(await button(`Continuar con ${FILE}`));
      await title(name);
      expect(app.at()).toBe(path);
      app.unmount();
      const direct = open(`/import/${ID}`);
      await title(name);
      expect(direct.at()).toBe(path);
      direct.unmount();
    }
  });

  it("a review that Rust closes while it is shown leads to the page", async () => {
    opened();
    const app = await openTable();
    book.labels = [label("Feria", { categoryId: "c-old" })];
    await api.importWorkbook.get(ID); // Rust closes it
    await act(async () => void app.qc.invalidateQueries());
    await title(TITLE);
    expect(app.at()).toBe(`/import/${ID}/workbook`);
    await text("Está archivada; elige otra opción.");
  });

  it("Rust's refusal to open it keeps the user on the page", async () => {
    loadBook();
    const { at } = await openBook();
    book.labels = [loose("Feria")];
    await press("Revisar movimientos");
    await saved();
    await text("Falta 1 fila por asociar.");
    expect(at()).toBe(`/import/${ID}/workbook`);
  });

  it("Ver planilla goes back to the page, and the review keeps its choices", async () => {
    opened({}, [bare(9, "Kiosco"), row(10, "Feria")]);
    const app = await openTable();
    change("r-9", { decision: "skip" });
    await press("Ver planilla");
    await title(TITLE);
    expect(app.at()).toBe(`/import/${ID}/workbook`);
    await focused(() => screen.getByRole("heading", { level: 1, name: TITLE }));
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    expect(review.rows[0]!.decision).toBe("skip");
  });

  it("Ver planilla with something archived since goes to what says so", async () => {
    opened();
    await openTable();
    book.labels = [label("Bencina"), label("Feria", { accountId: "a-old" })];
    await press("Ver planilla");
    await title(TITLE);
    await focused(() => combo(screen, "Cuenta de Feria"));
  });
});

describe("C23: the review of a workbook", () => {
  it("names the year and the way to its page, and has nothing of a statement's", async () => {
    opened();
    await openTable();
    const main = screen.getByRole("main");
    expect(main).toHaveTextContent(FILE);
    expect(main).toHaveTextContent(TITLE);
    expect(await button("Ver planilla")).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: "Cambiar" })).not.toBeInTheDocument();
    expect(main).not.toHaveTextContent(/ene 2026|dic 2026|saldo final/i);
    expect(api.import.unknownCategories).not.toHaveBeenCalled();
    absent(/que no reconocemos/);
    expect((await actions()).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Descartar…"]);
  });

  it.each([
    [1, "Importar 1 movimiento"],
    [1200, "Importar 1.200 movimientos"],
  ])("its primary counts %i and names no account", async (transactionCount, name) => {
    opened({ transactionCount });
    await openTable();
    expect(await button(name)).toBeInTheDocument();
    expect(screen.queryByRole("button", { name: /^Importar.*Visa Hogar/ })).not.toBeInTheDocument();
  });

  it("with nothing left to write it finishes without transactions", async () => {
    opened({}, [row(9, "Feria", { decision: "skip" })]);
    await openTable();
    expect(await button("Terminar sin movimientos")).toBeInTheDocument();
    expect(await button("Ver planilla")).toBeInTheDocument();
  });

  it("with no row ready it says only Importar, with what is left beside it", async () => {
    opened({}, [bare(9, "Kiosco")]);
    await openTable();
    await expectLocked("Importar", "Falta 1 por resolver.");
    expect(await button("Importar")).toHaveTextContent(/^Importar$/);
  });

  it("without anything to import, says how to get it and goes there", async () => {
    opened({}, []);
    open(`/import/${ID}`);
    await title(REVIEW);
    const line = "No hay movimientos para importar. Marca un mes o elige un tipo en «Ver planilla».";
    await text(line);
    absent(/Todo resuelto/);
    await expectLocked("Terminar sin movimientos", line);
    await press("Terminar sin movimientos");
    await focused(() => screen.getByRole("button", { name: "Ver planilla" }));
    expect(api.import.commit).not.toHaveBeenCalled();
  });

  it("a row in another account than the default says which", async () => {
    opened({}, [row(9, "Feria"), row(10, "Bencina", { accountId: "a-mine" })]);
    await openTable();
    expect(await rowOf("Bencina")).toHaveTextContent("Cuenta propia");
    expect(await rowOf("Feria")).not.toHaveTextContent("Visa Hogar");
  });

  it("until it can be recorded, a press says so and keeps everything", async () => {
    opened();
    const { at } = await openTable();
    await press("Importar 1 movimiento");
    await text("Aún no disponible");
    absent(/^No se importó nada/);
    expect(at()).toBe(`/import/${ID}`);
    await rowOf("Feria");
    expect(api.import.commit).toHaveBeenCalledExactlyOnceWith(ID);
  });

  it("recorded while its page is on screen, goes to Importar and never says that it no longer exists", async () => {
    loadBook();
    const answer = deferred<unknown>();
    api.import.commit.mockReturnValueOnce(answer.promise);
    const { at, back } = await openBook();
    await press("Revisar movimientos");
    await rowOf("Feria");
    await press(/^Importar \d/);
    back();
    await title(TITLE);
    await act(async () => answer.resolve(record({ kind: "workbook", year: 2026, transactionCount: 1 })));
    await title("Importar");
    expect(at()).toBe("/import");
    await text("Se importó 1 movimiento");
    absent("Esa revisión ya no existe.");
  });
});

describe("C24: one transaction in another account", () => {
  it("offers Cuenta, and sends it only when it was changed", async () => {
    opened({}, [row(9, "Feria"), row(10, "Bencina")]);
    await openTable();
    const d = await openRow("Feria");
    const account = combo(d, "Cuenta");
    expect(shown(account)).toBe("Visa Hogar");
    for (const name of ["Dólares", "Cuenta antigua", "Por cobrar"]) expect(optionsOf(account)).not.toContain(name);
    choose(account, "Cuenta propia");
    click(d, "Guardar");
    await rowSaved();
    await dialogGone();
    expect(patch()).toMatchObject({ rows: { type: "ids", ids: ["r-9"] }, patch: { accountId: "a-mine" } });
    expect(await rowOf("Feria")).toHaveTextContent("Cuenta propia");

    const other = await openRow("Bencina");
    fireEvent.change(other.getByLabelText("Nota"), { target: { value: "a medias" } });
    click(other, "Guardar");
    await rowSaved(2);
    expect(patch().patch).not.toHaveProperty("accountId");
  });

  it("stays open when Rust asks again, looking for duplicates in that account", async () => {
    opened();
    await openTable();
    const d = await openRow("Feria");
    choose(combo(d, "Cuenta"), "Cuenta propia");
    corrects("r-9", { accountId: "a-mine", decision: "pending", pendingReason: "category_missing", categoryId: null }, { dropped: ["category"] });
    click(d, "Guardar");
    expect(await d.findByText("Con este cambio se perdió: la categoría.")).toBeInTheDocument();
    expect(shown(combo(d, "Cuenta"))).toBe("Cuenta propia");
  });

  it("a statement's row has no Cuenta", async () => {
    // The workbook's does, in the same dialog.
    opened();
    const book_ = await openTable();
    expect(combo(await openRow("Feria"), "Cuenta")).toBeInTheDocument();
    book_.unmount();
    loadStatement([row(9, "Cine")]);
    await openTable();
    expect((await openRow("Cine")).queryByRole("combobox", { name: "Cuenta" })).not.toBeInTheDocument();
  });
});

describe("C25: what the review says of the accounts", () => {
  const changes = (...accountIds: string[]) => ({ openingBalanceCount: accountIds.length, warnings: [warning("opening_balance_changes", { accountIds })] });

  it("one opening balance, with both amounts", async () => {
    opened(changes("a-home"));
    await openTable();
    expect(await text("Saldo inicial de Visa Hogar: $500.000 → $1.840.000")).toBeInTheDocument();
  });

  it("one that had none", async () => {
    opened(changes("a-mine"), undefined, { balances: [balance({ accountId: "a-mine", openingBefore: null, openingBeforeDate: null, openingAfter: clp("$77.000") })] });
    await openTable();
    const line = await text("Saldo inicial nuevo de Cuenta propia: $77.000");
    expect(line.closest("p")!.querySelector("svg.lucide-info")).toBeInTheDocument();
    expect(line.closest("p")).toHaveClass("text-muted-foreground");
  });

  it("several, counted, with the way to see them", async () => {
    opened(changes("a-home", "a-mine", "a-save"));
    await openTable();
    const line = await text(/^Cambian 3 saldos iniciales/);
    expect(line.closest("p")!.querySelector("svg.lucide-info")).toBeInTheDocument();
    fireEvent.click(within(line.closest<HTMLElement>("li, p, div")!).getByRole("button", { name: "Ver planilla" }));
    await title(TITLE);
  });

  it("none, no line", async () => {
    opened();
    await openTable();
    await button("Ver planilla");
    absent(/Saldo inicial de|saldos iniciales/);
  });

  it("rows that go to an archived account block it, with the way to them", async () => {
    opened({ warnings: [warning("account_archived", { accountIds: ["a-old"], rowIds: ["r-9"], rowCount: 1 })] }, [row(9, "Feria", { accountId: "a-old" }), row(10, "Bencina")]);
    await openTable();
    const line = "Hay filas que van a Cuenta antigua, que está archivada. Reactívala o elige otra cuenta en esas filas.";
    expect(await screen.findByRole("alert")).toHaveTextContent(line);
    await expectLocked(/^Importar 2/, line);
    await press(/^Importar 2/);
    await focused(() => screen.getByRole("button", { name: "Ver" }));
    await press("Ver");
    await waitFor(() => expect(screen.getByRole("checkbox", { name: "Seleccionar Feria" })).toBeChecked());
  });

  it("an archived default account blocks it, and says where to change it", async () => {
    opened({ accountId: "a-old", warnings: [warning("account_archived", { accountIds: ["a-old"] })] });
    await openTable();
    const line = "La cuenta Cuenta antigua está archivada. Reactívala o elige otra en «Ver planilla».";
    expect(await screen.findByRole("alert")).toHaveTextContent(line);
    await expectLocked(/^Importar 1/, line);
    await press(/^Importar 1/);
    await focused(() => screen.getByRole("button", { name: "Ver planilla" }));
    expect(api.import.commit).not.toHaveBeenCalled();
  });
});

describe("C26: Importar's lists, and a locked search list", () => {
  it("an opened workbook shows its year and what is left", async () => {
    opened({}, [bare(9, "Kiosco"), row(10, "Feria")]);
    await openImport();
    const line = (await text(FILE)).closest("li")!;
    expect(line).toHaveTextContent(TITLE);
    expect(line).toHaveTextContent("1 por resolver · 2 filas");
    expect(line).not.toHaveTextContent(/ene|dic/);
  });

  it("one whose review was never opened has no counts", async () => {
    loadBook();
    await openImport();
    const line = (await text(FILE)).closest("li")!;
    expect(line).toHaveTextContent(TITLE);
    expect(line).not.toHaveTextContent(/por resolver|fila/);
  });

  it("a recorded one shows the year as its period", async () => {
    db.batches = [committed("b-7", FILE, { kind: "workbook", year: 2026, periodStart: "2026-01-05", periodEnd: "2026-12-28", committedAt: "2027-01-10T15:00:00.000000Z" })];
    await openImport();
    const line = (await text(FILE)).closest("li")!;
    expect(within(line).getByText("2026")).toBeInTheDocument();
    expect(line).not.toHaveTextContent(/5 ene|28 dic/);
  });

  it("locked, it doesn't open, and it closes if it was open", async () => {
    loadStatement([bare(9, "KIOSCO")], {}, [unknown("Super", 14)]);
    await openTable();
    const picker = await control("Categoría para Super");
    fireEvent.click(picker);
    await screen.findByRole("listbox");
    await act(async () => report(step({ step: "matching" })));
    await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
    expect(picker).toHaveAttribute("aria-disabled", "true");
    act(() => picker.focus());
    fireEvent.click(picker);
    await act(async () => {});
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    expect(picker).toHaveFocus();
    await act(async () => report(null));
    await waitFor(() => expect(picker).not.toHaveAttribute("aria-disabled", "true"));
    fireEvent.click(picker);
    await screen.findByRole("listbox");
  });
});

describe("C27: axe and English", () => {
  it("nothing on either step of the dialog", async () => {
    book.headings = [income, plant, none];
    book.unused = [{ key: "Gas", name: "Gas" }];
    await openImport();
    await chooseFile();
    await dialog("Importar planilla del hogar");
    await expectNoAxeViolations();
    await toHeadings();
    await expectNoAxeViolations();
  });

  it("nothing on the page with rows missing, a month in use and one that doesn't add up", async () => {
    loadBook({
      labels: [loose("Feria", { kind: null, part: null }), label("Perro", { categoryId: "c-old" }), label("Bencina", { accountId: "a-mine" })],
      months: year(month(1, 84), month(2, 60, { agrees: false }), month(11, 91, { isIncluded: false, existingCount: 37 })),
      sumsLeftOut: 3,
    });
    await openBook();
    await expectNoAxeViolations();
    await action("Cambiar cuenta…");
    await dialog("Cuenta por defecto");
    await expectNoAxeViolations();
  });

  it("nothing on the review of a workbook, nor its row dialog", async () => {
    opened({ openingBalanceCount: 1, warnings: [warning("opening_balance_changes", { accountIds: ["a-home"] })] }, [row(9, "Feria"), row(10, "Bencina", { accountId: "a-mine" })]);
    await openTable();
    await button("Ver planilla");
    await expectNoAxeViolations();
    await openRow("Feria");
    await expectNoAxeViolations();
  });

  const english = () => act(async () => void (await i18n.changeLanguage("en")));

  it("the dialog in English, with its refusals", async () => {
    book.headings = [income, plant, none];
    book.unused = [{ key: "Gas", name: "Gas" }];
    await openImport();
    await chooseFile();
    const d = await dialog("Importar planilla del hogar");
    await english();
    expect(d.getByRole("heading", { name: "Import household workbook" })).toBeInTheDocument();
    fireEvent.change(d.getByLabelText("Year"), { target: { value: "" } });
    fireEvent.click(d.getByRole("button", { name: "Continue" }));
    for (const line of ["Enter a year.", "Choose an account.", "Default account"]) expect(d.getByText(line)).toBeInTheDocument();
    fireEvent.change(d.getByLabelText("Year"), { target: { value: "2024" } });
    choose(combo(d, "Default account"), "Visa Hogar");
    fireEvent.click(d.getByRole("button", { name: "Continue" }));
    expect(await d.findByText("The workbook has no data for 2024.")).toBeInTheDocument();
    fireEvent.change(d.getByLabelText("Year"), { target: { value: "2026" } });
    fireEvent.click(d.getByRole("button", { name: "Continue" }));
    expect(await d.findByText("Confirm what is under each heading.")).toBeInTheDocument();
    const el = screen.getByRole("dialog");
    for (const line of ["1 amount in 1 month", "No amounts this year:", "It's a heading", "Back", "Confirm", "No heading"]) expect(el).toHaveTextContent(line);
    expect(optionsOf(combo(d, /^PLANTA/))).toEqual(["Choose", "Income", "Expenses", "Savings", "It depends on the row", "Not a heading"]);
    for (const [reason, line] of [
      ["sheetsMissing", "We couldn't find the twelve monthly sheets. Check that it is the household workbook."],
      ["daysUnreadable", "We couldn't read the workbook's days. Each month needs a row with the days 1, 2, 3… and a name on every row with amounts."],
      ["headingsChanged", "The workbook changed. Confirm the headings again."],
      ["headingsMissing", "Say what is under each heading."],
    ] as const)
      expect(i18n.t(`errors.import.${reason}`)).toBe(line);
  });

  it("the question and the menu in English", async () => {
    loadBook({ labels: [label("Feria"), label("Perro", { categoryId: "c-old" })] }, { hasChoices: true, accountId: "a-old" });
    await openBook();
    await english();
    const main = screen.getByRole("main");
    for (const line of ["It's archived; choose another option.", "The account Cuenta antigua is archived. Reactivate it or choose another in “Change account…”."]) expect(main).toHaveTextContent(line);
    choose(combo(screen, "Type of Feria"), "Don't import");
    const d = await screen.findByRole("alertdialog", { name: "Change “Feria”?" });
    expect(d).toHaveTextContent("What you chose for its rows in the review is lost.");
    fireEvent.click(within(d).getByRole("button", { name: "Cancel" }));
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    fireEvent.keyDown(screen.getByRole("button", { name: "More actions" }), { key: "Enter" });
    expect(within(await screen.findByRole("menu")).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Change account…", "Change headings…", "Change year…", "Discard…"]);
  });

  it.each([
    [["a-home"], [balance()], "Opening balance of Visa Hogar: $500.000 → $1.840.000"],
    [["a-home"], [balance({ openingBefore: null, openingBeforeDate: null })], "New opening balance of Visa Hogar: $1.840.000"],
    [["a-home", "a-mine"], [balance()], "2 opening balances change"],
  ])("the review in English, with the balances of %j", async (accountIds, balances, line) => {
    opened({ openingBalanceCount: accountIds.length, warnings: [warning("opening_balance_changes", { accountIds }), warning("account_archived", { accountIds: ["a-old"], rowIds: ["r-9"], rowCount: 1 })] }, undefined, { balances });
    await openTable();
    await english();
    const main = screen.getByRole("main");
    await waitFor(() => expect(main).toHaveTextContent(line));
    for (const said of ["Workbook 2026", "See workbook", "Some rows go to Cuenta antigua, which is archived. Reactivate it or choose another account on those rows."]) expect(main).toHaveTextContent(said);
    expect(await button("Import 1 transaction")).toBeInTheDocument();
  });

  it("an empty review in English", async () => {
    opened({}, []);
    open(`/import/${ID}`);
    await title(REVIEW);
    await english();
    expect(await text("There are no transactions to import. Tick a month or choose a type in “See workbook”.")).toBeInTheDocument();
  });

  it("in English, with its singular forms", async () => {
    loadBook({
      labels: [loose("Feria", { kind: null }), label("Bencina", { accountId: "a-mine" })],
      months: year(month(1, 1), month(2, 60, { agrees: false, rowsTotal: clp("−$190.000"), sheetTotal: clp("−$200.000") }), month(11, 91, { isIncluded: false, existingCount: 1 })),
      sumsLeftOut: 1,
    });
    await openBook();
    await act(async () => void (await i18n.changeLanguage("en")));
    await title("Workbook 2026");
    const main = screen.getByRole("main");
    for (const line of [
      "1 row left to match.",
      "Workbook rows",
      "Expense",
      "For this import only",
      "1 row that only adds others up was left out.",
      "1 transaction",
      "60 transactions",
      "You already have 1 transaction this month",
      "The rows add up to −$190.000; the sheet says −$200.000.",
      "No transactions",
      "Opening balance after",
      "Today's balance doesn't change: the opening balance is adjusted.",
    ])
      expect(main).toHaveTextContent(line);
    expect(combo(screen, "Type of Feria")).toBeInTheDocument();
    expect(combo(screen, "Target of Bencina")).toBeInTheDocument();
    expect(combo(screen, "Account of Bencina")).toBeInTheDocument();
    expect(await button("Review transactions")).toBeInTheDocument();
  });
});
