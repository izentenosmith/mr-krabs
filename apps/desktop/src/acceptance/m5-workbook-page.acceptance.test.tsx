// REQ-518, criteria 10 to 21, 34 and 36 of `.workflow/brief.md` (U4): the workbook's page (pages/importar-planilla.md), through the whole App.
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, balance, book, clp, db, deferred, FILE, holdUpdate, ID, label, loadBook, loose, month, report, resetBook, step, year } from "./m5-workbook-fixtures";
import { tree } from "./m5-rules-fixtures";
import {
  absent, accountIn, action, actions, button, card, checkbox, choose, click, combo, control, dialog, dialogGone, expectLocked, expectOrder, focused, go, LEAD, LOSES, open, openBook, optionsOf, pick, pickTarget, press, saved, sent, shown, targets, text, title, TITLE, type,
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

const otros = { part: "income", kind: "income", categoryId: "c-other" } as const;

describe("C10: the page as it opens", () => {
  it("shows the year, the file, the three cards and the labels in Rust's order", async () => {
    loadBook({ labels: [label("Arriendo"), loose("Feria"), label("Bencina")] });
    await openBook();
    expect(screen.getByRole("main")).toHaveTextContent(FILE);
    expect(within(screen.getByRole("main")).getAllByRole("heading", { level: 2 }).map((h) => h.textContent)).toEqual(["Filas de la planilla", "Meses", "Saldos"]);
    expectOrder("Feria", "Arriendo", "Bencina");
    expect((await actions()).getAllByRole("menuitem").map((i) => i.textContent)).toEqual(["Cambiar cuenta…", "Cambiar encabezados…", "Cambiar año…", "Descartar…"]);
  });

  it.each([
    [[loose("Feria")], "Falta 1 fila por asociar."],
    [[loose("Feria"), loose("Bencina")], "Faltan 2 filas por asociar."],
  ])("holds the primary while rows are missing, and says how many", async (labels, line) => {
    loadBook({ labels });
    await openBook();
    expect(screen.getByText(line)).toBeInTheDocument();
    await expectLocked("Revisar movimientos", line);
  });

  it("a press on it goes to what is missing: the type when it is empty, else the target", async () => {
    loadBook({ labels: [loose("Feria", { kind: null }), loose("Bencina")] });
    await openBook();
    await press("Revisar movimientos");
    await focused(() => combo(screen, "Tipo de Feria"));
    await pick("Tipo de Feria", "No importar");
    await text("Falta 1 fila por asociar.");
    await press("Revisar movimientos");
    await focused(() => combo(screen, "Va a de Bencina"));
    expect(sent().some((s) => s.isPrepared)).toBe(false);
  });

  it("with nothing missing there is no line and the primary is free", async () => {
    loadBook();
    await openBook();
    absent(/por asociar/);
    expect(await button("Revisar movimientos")).not.toHaveAttribute("aria-disabled", "true");
  });
});

describe("C11: saying what a row is", () => {
  it("saves each choice at once, with the whole label, and keeps focus", async () => {
    loadBook({ labels: [label("Bencina", { accountId: "a-mine" })] });
    await openBook();
    const target = await pickTarget("Va a de Bencina", "Salud");
    await saved(1);
    await focused(() => target);
    const account = await pick("Cuenta de Bencina", "Por defecto");
    await saved(2);
    expect(account).toHaveFocus();
    expect(sent()).toEqual([
      { labels: [{ name: "Bencina", part: "expense", kind: "expense", categoryId: "c-health", accountId: "a-mine" }] },
      { labels: [{ name: "Bencina", part: "expense", kind: "expense", categoryId: "c-health", accountId: null }] },
    ]);
  });

  it("another type empties the target, and offers only its categories", async () => {
    loadBook({ labels: [label("Bencina")] });
    await openBook();
    const kind = await pick("Tipo de Bencina", "Ingreso");
    await waitFor(() => expect(shown(combo(screen, "Va a de Bencina"))).toBe("Elige una categoría"));
    expect(kind).toHaveFocus();
    expect(sent()[0]!.labels![0]).toMatchObject({ kind: "income" });
    expect(sent()[0]!.labels![0]!.categoryId ?? null).toBeNull();
    const names = await targets("Va a de Bencina");
    expect(names).toEqual(expect.arrayContaining(["Sueldo", "Otros ingresos"]));
    expect(names).not.toContain("Supermercado");
    expect(names).not.toContain("Mascotas"); // archived
  });

  it("No importar has no target nor account", async () => {
    loadBook({ labels: [label("Fondo", { part: "savings", kind: "skip", categoryId: null }), loose("Extra", { part: null, kind: null })] });
    await openBook();
    expect(shown(combo(screen, "Tipo de Fondo"))).toBe("No importar");
    expect(shown(combo(screen, "Tipo de Extra"))).toBe("Elige un tipo");
    expect(screen.queryByRole("combobox", { name: /^(Va a|Cuenta) de / })).not.toBeInTheDocument();
  });

  it("a row keeps its place until the page is opened again", async () => {
    loadBook({ labels: [label("Arriendo"), loose("Feria"), label("Bencina")] });
    const app = await openBook();
    expectOrder("Feria", "Arriendo", "Bencina");
    await pickTarget("Va a de Feria", "Salud");
    await waitFor(() => absent(/por asociar/));
    expectOrder("Feria", "Arriendo", "Bencina");
    app.unmount();
    await openBook();
    expectOrder("Arriendo", "Feria", "Bencina");
  });

  it("offers accounts of the household's currency only", async () => {
    loadBook();
    await openBook();
    const names = optionsOf(await control("Cuenta de Feria"));
    expect(names).toEqual(expect.arrayContaining(["Por defecto", "Cuenta propia", "Ahorro casa"]));
    for (const name of ["Dólares", "Cuenta antigua", "Por cobrar"]) expect(names).not.toContain(name);
  });
});

describe("C12: Crear categoría… from Va a", () => {
  const openCreate = async () => {
    loadBook({ labels: [loose("Feria", { ...otros, categoryId: null })] });
    await openBook();
    expect((await targets("Va a de Feria")).at(-1)).toBe("Crear categoría…");
    fireEvent.click(screen.getByRole("option", { name: "Crear categoría…" }));
    return dialog("Nueva categoría");
  };

  it("is the last option, keeps the row's kind and chooses what it made", async () => {
    const made = { id: "c-new", parentId: null, icon: null, isArchived: false, sortOrder: 9 };
    api.category.create.mockImplementation((input: { name: string; kind: "income" }) => {
      tree.push({ ...made, ...input, children: [] } as unknown as (typeof tree)[number]);
      return Promise.resolve({ ...made, ...input });
    });
    onTestFinished(() => void tree.splice(tree.findIndex((c) => c.id === "c-new"), 1));
    const d = await openCreate();
    expect(d.queryByRole("radio")).not.toBeInTheDocument();
    expect(d.getByText(/Ingreso/)).toBeInTheDocument();
    type(d, "Nombre", "Bonos");
    const read = deferred<typeof tree>();
    api.category.tree.mockReturnValueOnce(read.promise);
    click(d, "Crear");
    // It is chosen by its name: not before the categories have it.
    await waitFor(() => expect(api.category.create).toHaveBeenCalled());
    await act(async () => {});
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    await act(async () => read.resolve([...tree]));
    await dialogGone();
    expect(api.category.create).toHaveBeenCalledExactlyOnceWith({ name: "Bonos", kind: "income", parentId: null });
    await saved();
    expect(sent()[0]).toEqual({ labels: [expect.objectContaining({ name: "Feria", categoryId: "c-new" })] });
    await focused(() => combo(screen, "Va a de Feria"));
    expect(shown(combo(screen, "Va a de Feria"))).toBe("Bonos");
  });

  it("cancelled, changes nothing and returns to that row's target", async () => {
    click(await openCreate(), "Cancelar");
    await dialogGone();
    await focused(() => combo(screen, "Va a de Feria"));
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    expect(shown(combo(screen, "Va a de Feria"))).toBe("Elige una categoría");
  });
});

describe("C13: what a row says of itself", () => {
  const row = async (name: string) => (await control(`Tipo de ${name}`)).closest<HTMLElement>("li, tr, [role=listitem], [role=row]")!;

  it("shows its part, and names it where the name is in two", async () => {
    loadBook({ labels: [label("Otros", otros), label("Otros"), label("Feria"), label("Extra", { part: null }), label("Fondo", { part: "savings", kind: "skip", categoryId: null })] });
    await openBook();
    expect(await row("Otros (Ingresos)")).toHaveTextContent("Ingresos");
    for (const what of ["Tipo", "Va a", "Cuenta"]) for (const part of ["Ingresos", "Gastos"]) expect(combo(screen, `${what} de Otros (${part})`)).toBeInTheDocument();
    expect(combo(screen, "Tipo de Feria")).toBeInTheDocument(); // alone, its name is enough
    expect(await row("Feria")).toHaveTextContent("Gastos");
    expect(await row("Extra")).toHaveTextContent("Depende de la fila");
    expect(await row("Fondo")).toHaveTextContent("Ahorro");
  });

  it("the part stays when the type changes", async () => {
    loadBook({ labels: [label("Feria")] });
    await openBook();
    await pick("Tipo de Feria", "Ingreso");
    await saved();
    expect(await row("Feria")).toHaveTextContent("Gastos");
  });

  it("says when the choice is only for this import", async () => {
    loadBook({ labels: [label("Feria", { accountId: "a-mine" }), label("Bencina")] });
    await openBook();
    expect(await row("Feria")).toHaveTextContent("Solo en esta importación");
    expect(await row("Bencina")).not.toHaveTextContent("Solo en esta importación");
  });

  it.each([
    [1, "Se dejó fuera 1 fila que solo suma otras."],
    [1200, "Se dejaron fuera 1.200 filas que solo suman otras."],
  ])("counts the %i rows left out", async (sumsLeftOut, line) => {
    loadBook({ sumsLeftOut });
    await openBook();
    expect(await card("Filas de la planilla")).toHaveTextContent(line);
  });

  it("says nothing when none was", async () => {
    loadBook();
    await openBook();
    absent(/que solo suma/);
  });
});

describe("C14: the months", () => {
  const line = async (name: string) => within(await card("Meses")).getByText(name).closest<HTMLElement>("li, tr, [role=listitem], [role=row]")!;

  it("are twelve, and one without movements has no checkbox", async () => {
    loadBook({ months: year(month(1, 84), month(2, 1)) });
    await openBook();
    const meses = within(await card("Meses"));
    for (const name of ["Enero", "Febrero", "Marzo", "Abril", "Mayo", "Junio", "Julio", "Agosto", "Septiembre", "Octubre", "Noviembre", "Diciembre"]) expect(meses.getByText(name)).toBeInTheDocument();
    expect(meses.getAllByRole("checkbox")).toHaveLength(2);
    expect(await line("Enero")).toHaveTextContent("84 movimientos");
    expect(await line("Febrero")).toHaveTextContent(/1 movimiento(?!s)/);
    expect(await line("Marzo")).toHaveTextContent("Sin movimientos");
  });

  it("one in use starts unticked with its count; ticked, says where duplicates are looked for", async () => {
    loadBook({ months: year(month(10, 5, { isIncluded: false, existingCount: 1 }), month(11, 91, { isIncluded: false, existingCount: 37 })) });
    await openBook();
    expect(await line("Octubre")).toHaveTextContent(/Ya tienes 1 movimiento en este mes/);
    expect(await line("Noviembre")).toHaveTextContent("Ya tienes 37 movimientos en este mes");
    absent("Solo se buscan duplicados en la cuenta de cada fila.");
    const tick = await checkbox(/^Noviembre/);
    expect(tick).not.toBeChecked();
    act(() => tick.focus());
    fireEvent.click(tick);
    await waitFor(async () => expect(await checkbox(/^Noviembre/)).toBeChecked());
    expect(sent()).toEqual([{ months: [{ period: "2026-11", isIncluded: true }] }]);
    expect(await line("Noviembre")).toHaveTextContent("Solo se buscan duplicados en la cuenta de cada fila.");
    expect(await checkbox(/^Noviembre/)).toHaveFocus();
  });

  it("one that doesn't add up says both amounts and holds nothing", async () => {
    loadBook({
      months: year(
        month(1, 84),
        month(2, 60, { agrees: false, rowsTotal: clp("−$190.000"), sheetTotal: clp("−$200.000") }),
        month(3, 9, { sheetTotal: null, rowsTotal: clp("−$77.000") }),
      ),
    });
    await openBook();
    const february = await line("Febrero");
    expect(february).toHaveTextContent("No cuadra con el total de la hoja");
    expect(february).toHaveTextContent("Las filas suman −$190.000; la hoja dice −$200.000.");
    expect(february.querySelector("svg.lucide-triangle-alert")).toBeInTheDocument();
    expect(await line("Enero")).not.toHaveTextContent("No cuadra");
    expect(await line("Marzo")).not.toHaveTextContent(/No cuadra|\$/); // nothing to compare
    expect(await button("Revisar movimientos")).not.toHaveAttribute("aria-disabled", "true");
  });
});

describe("C15: the balances", () => {
  const two = [balance(), balance({ accountId: "a-mine", openingBefore: null, openingBeforeDate: null, openingAfter: clp("$77.000"), openingAfterDate: "2026-02-03", today: clp("$0") })];

  it("shows each account before and after, with its dates, and today's", async () => {
    loadBook({ balances: two });
    await openBook();
    const saldos = await card("Saldos");
    const line = (name: string) => within(saldos).getByText(name).closest<HTMLElement>("li, tr, [role=listitem], [role=row]")!;
    for (const part of ["$500.000", "1 jun 2026", "$1.840.000", "1 ene 2026", "$321.000"]) expect(line("Visa Hogar")).toHaveTextContent(part);
    for (const part of ["Sin saldo inicial", "$77.000", "3 feb 2026", "$0"]) expect(line("Cuenta propia")).toHaveTextContent(part);
    for (const column of ["Cuenta", "Saldo inicial antes", "Saldo inicial después", "Saldo hoy"]) expect(within(saldos).getByRole("columnheader", { name: column })).toBeInTheDocument();
    expect(saldos).toHaveTextContent("El saldo de hoy no cambia: se ajusta el saldo inicial.");
  });

  it("keeps the old amounts, busy, until the new ones arrive", async () => {
    loadBook({ labels: [loose("Feria")], balances: two });
    await openBook();
    const go = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    const saldos = await card("Saldos");
    const isBusy = () => (saldos.matches("[aria-busy=true]") ? saldos : saldos.querySelector("[aria-busy=true]")) !== null;
    await waitFor(() => expect(isBusy()).toBe(true));
    expect(saldos).toHaveTextContent("$1.840.000");
    book.balances = [balance({ openingAfter: clp("$999.000") })];
    await act(async () => go());
    await waitFor(() => expect(saldos).toHaveTextContent("$999.000"));
    expect(saldos).not.toHaveTextContent("$1.840.000");
    await waitFor(() => expect(isBusy()).toBe(false));
  });

  it("says when no opening balance changes", async () => {
    loadBook({ months: year(month(1, 84, { isIncluded: false, existingCount: 9 })) });
    await openBook();
    const saldos = await card("Saldos");
    expect(saldos).toHaveTextContent("Aún no cambia ningún saldo inicial.");
    expect(within(saldos).queryByRole("columnheader")).not.toBeInTheDocument();
    expect(saldos).not.toHaveTextContent("El saldo de hoy no cambia");
    fireEvent.click(await checkbox(/^Enero/));
    await waitFor(() => expect(saldos).toHaveTextContent("$1.840.000"));
    expect(saldos).not.toHaveTextContent("Aún no cambia");
  });

  it("an older read that arrives after a change is dropped", async () => {
    loadBook({ labels: [loose("Feria")] });
    const app = await openBook();
    const old = await (api.importWorkbook.get.getMockImplementation()!(ID) as Promise<object>);
    let answer!: () => void;
    api.importWorkbook.get.mockReturnValueOnce(new Promise((resolve) => (answer = () => resolve({ ...old, balances: [balance({ openingAfter: clp("$111.000") })] }))));
    act(() => void app.qc.invalidateQueries());
    book.balances = [balance({ openingAfter: clp("$999.000") })];
    await pickTarget("Va a de Feria", "Salud");
    await waitFor(async () => expect(await card("Saldos")).toHaveTextContent("$999.000"));
    await act(async () => answer());
    expect(await card("Saldos")).not.toHaveTextContent("$111.000");
    expect(shown(combo(screen, "Va a de Feria"))).toBe("Salud");
  });
});

describe("C16: asked first while the review has choices", () => {
  const ask = "Se pierde lo que elegiste en sus filas en la revisión.";
  beforeEach(() => loadBook({ labels: [label("Otros", otros), label("Otros"), loose("Extra", { kind: null })], months: year(month(1, 84), month(2, 9, { isIncluded: false })) }, { hasChoices: true }));

  it("a type or an account: nothing is sent until Cambiar, and focus stays on it", async () => {
    await openBook();
    const name = "Tipo de Otros (Ingresos)";
    await pick(name, "No importar");
    let d = within(await screen.findByRole("alertdialog", { name: "¿Cambiar «Otros (Ingresos)»?" }));
    expect(d.getByText(ask)).toBeInTheDocument();
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    click(d, "Cancelar");
    await waitFor(() => expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument());
    await focused(() => combo(screen, name));
    expect(shown(combo(screen, name))).toBe("Ingreso");
    expect(api.importWorkbook.update).not.toHaveBeenCalled();

    await pick("Cuenta de Otros (Gastos)", "Cuenta propia");
    d = within(await screen.findByRole("alertdialog", { name: "¿Cambiar «Otros (Gastos)»?" }));
    click(d, "Cambiar");
    await saved();
    expect(sent()[0]).toEqual({ labels: [expect.objectContaining({ name: "Otros", part: "expense", accountId: "a-mine" })] });
    await focused(() => combo(screen, "Cuenta de Otros (Gastos)"));
  });

  it("unticking a month; ticking one has nothing to lose", async () => {
    await openBook();
    fireEvent.click(await checkbox(/^Febrero/));
    await saved(1);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
    fireEvent.click(await checkbox(/^Enero/));
    const d = within(await screen.findByRole("alertdialog", { name: "¿Cambiar «Enero»?" }));
    expect(await screen.findByRole("checkbox", { name: /^Enero/, hidden: true })).toBeChecked();
    click(d, "Cambiar");
    await saved(2);
    expect(sent()[1]).toEqual({ months: [{ period: "2026-01", isIncluded: false }] });
  });

  it("never for another category, nor for a row that had no type", async () => {
    await openBook();
    await pickTarget("Va a de Otros (Gastos)", "Salud");
    await saved(1);
    await pick("Tipo de Extra", "Gasto");
    await saved(2);
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });

  it("never while the review has none", async () => {
    loadBook();
    await openBook();
    await pick("Tipo de Feria", "No importar");
    await saved();
    expect(screen.queryByRole("alertdialog")).not.toBeInTheDocument();
  });
});

describe("C17: changes that cross, fail or outlive the page", () => {
  it("two quick ones are both sent, one at a time", async () => {
    loadBook({ labels: [loose("Feria"), loose("Bencina")] });
    await openBook();
    const go = holdUpdate();
    await pickTarget("Va a de Feria", "Salud");
    const second = await pickTarget("Va a de Bencina", "Ropa");
    await waitFor(() => expect(second).toHaveAttribute("aria-busy", "true"));
    expect(api.importWorkbook.update).toHaveBeenCalledTimes(1);
    await act(async () => go());
    await saved(2);
    await waitFor(() => absent(/por asociar/));
    expect([shown(combo(screen, "Va a de Feria")), shown(combo(screen, "Va a de Bencina"))]).toEqual(["Salud", "Ropa"]);
    expect(book.labels.map((l) => l.categoryId)).toEqual(["c-health", "c-clothes"]);
  });

  it("a refused one goes back to what was saved, with the reason under it", async () => {
    loadBook();
    await openBook();
    api.importWorkbook.update.mockRejectedValueOnce(reject("VALIDATION", { "labels.0.categoryId": "errors.field.archived" }));
    await pickTarget("Va a de Feria", "Salud");
    const target = await control("Va a de Feria");
    await waitFor(() => expect(target).toHaveAccessibleDescription(expect.stringContaining("Está archivada; elige otra opción") as unknown as string));
    expect(shown(target)).toBe("Supermercado");
    expect(target).toHaveAttribute("aria-invalid", "true");
    await pickTarget("Va a de Feria", "Ropa");
    await waitFor(() => expect(target).not.toHaveAttribute("aria-invalid", "true"));
  });

  it("a refused first one doesn't take the second with it", async () => {
    loadBook({ labels: [loose("Feria"), loose("Bencina")] });
    await openBook();
    api.importWorkbook.update.mockRejectedValueOnce(reject("VALIDATION", { "labels.0.categoryId": "errors.field.archived" }));
    await pickTarget("Va a de Feria", "Salud");
    await pickTarget("Va a de Bencina", "Ropa");
    await saved(2);
    await text("Falta 1 fila por asociar.");
    expect(book.labels.map((l) => l.categoryId)).toEqual([null, "c-clothes"]);
  });

  it("one that fails after leaving says so, and moves nobody", async () => {
    loadBook();
    const { at } = await openBook();
    let fail!: () => void;
    api.importWorkbook.update.mockReturnValueOnce(new Promise((_, no) => (fail = () => no(reject("INTERNAL")))));
    await pickTarget("Va a de Feria", "Salud");
    go("Categorías");
    await title("Categorías");
    await act(async () => fail());
    await waitFor(() => expect(document.querySelector("[data-sonner-toast][data-type=error]")).toBeInTheDocument());
    expect(at()).toBe("/categories");
  });
});

describe("C18: changing the account, the headings or the year", () => {
  it("Cambiar cuenta… saves in its dialog", async () => {
    loadBook();
    await openBook();
    await action("Cambiar cuenta…");
    const d = await dialog("Cuenta por defecto");
    await focused(() => accountIn(d));
    expect(d.queryByLabelText("Año")).not.toBeInTheDocument();
    expect(d.queryByText(LOSES)).not.toBeInTheDocument();
    choose(accountIn(d), "Cuenta propia");
    click(d, "Guardar");
    await dialogGone();
    expect(sent()).toEqual([{ accountId: "a-mine" }]);
    await focused(() => screen.getByRole("heading", { level: 1, name: TITLE }));
  });

  it("warns when the review has choices, stays open when Rust refuses, and cancelled goes back to the menu", async () => {
    loadBook({}, { hasChoices: true });
    await openBook();
    await action("Cambiar cuenta…");
    const d = await dialog("Cuenta por defecto");
    expect(d.getByText(LOSES)).toBeInTheDocument();
    choose(accountIn(d), "Cuenta propia");
    api.importWorkbook.update.mockRejectedValueOnce(reject("VALIDATION", { accountId: "errors.field.archived" }));
    click(d, "Guardar");
    await waitFor(() => expect(accountIn(d)).toHaveAccessibleDescription(expect.stringContaining("Está archivada") as unknown as string));
    click(d, "Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Más acciones" }));
  });

  it("Cambiar encabezados… asks for the file and replaces this review with the new answers", async () => {
    loadBook();
    await openBook();
    await action("Cambiar encabezados…");
    click(await dialog("Volver a leer el archivo"), "Elegir archivo");
    await text(LEAD);
    expect(screen.getByText(LOSES)).toBeInTheDocument();
    const d = within(screen.getByRole("dialog"));
    choose(combo(d, /^GASTOS FIJOS/), "Ahorro");
    expect(db.batches).toHaveLength(1); // still there
    click(d, "Confirmar");
    await waitFor(() => expect(api.importWorkbook.stage).toHaveBeenCalledTimes(1));
    expect(api.importWorkbook.stage.mock.lastCall![0]).toMatchObject({
      year: 2026,
      accountId: "a-home",
      replacesBatchId: ID,
      answers: [{ key: "INGRESOS", answer: "income" }, { key: "GASTOS FIJOS", answer: "savings" }],
    });
    await title(TITLE);
  });

  it("Cambiar año… asks for the year with the file", async () => {
    book.years = [2025, 2026];
    loadBook();
    await openBook();
    await action("Cambiar año…");
    const d = await dialog("Volver a leer el archivo");
    expect(d.getByLabelText("Año")).toHaveValue("2026");
    await focused(() => d.getByLabelText("Año"));
    type(d, "Año", "");
    click(d, "Elegir archivo");
    expect(await d.findByText("Escribe un año.")).toBeInTheDocument();
    expect(api.dialog.openFile).not.toHaveBeenCalled();
    type(d, "Año", "2025");
    click(d, "Elegir archivo");
    await text(LEAD);
    click(within(screen.getByRole("dialog")), "Confirmar");
    await waitFor(() => expect(api.importWorkbook.stage).toHaveBeenCalledTimes(1));
    expect(api.importWorkbook.stage.mock.lastCall![0]).toMatchObject({ year: 2025, accountId: "a-home", replacesBatchId: ID });
  });

  it("a year without data is refused there, under Año", async () => {
    loadBook();
    await openBook();
    await action("Cambiar año…");
    const d = await dialog("Volver a leer el archivo");
    type(d, "Año", "2024");
    click(d, "Elegir archivo");
    expect(await d.findByText("La planilla no tiene datos para 2024.")).toBeInTheDocument();
    await focused(() => d.getByLabelText("Año"));
  });

  it("another file is refused there, and cancelled leaves the page as it was", async () => {
    loadBook();
    await openBook();
    await action("Cambiar encabezados…");
    const d = await dialog("Volver a leer el archivo");
    const found = (await api.import.detect({ path: "x" })) as object;
    api.import.detect.mockResolvedValueOnce({ ...found, openBatchId: null });
    click(d, "Elegir archivo");
    expect(await d.findByRole("alert")).toHaveTextContent("No es el mismo archivo.");
    click(d, "Cancelar");
    await dialogGone();
    await focused(() => screen.getByRole("button", { name: "Más acciones" }));
    expect(api.importWorkbook.stage).not.toHaveBeenCalled();
    expectOrder("Feria");
  });
});

describe("C19: archived elsewhere", () => {
  it("a category blocks, is still named and says so", async () => {
    loadBook({ labels: [label("Perro", { categoryId: "c-old" })] });
    await openBook();
    const target = await control("Va a de Perro");
    expect(shown(target)).toContain("Mascotas");
    expect(target).toHaveAccessibleDescription(expect.stringContaining("Está archivada; elige otra opción.") as unknown as string);
    await expectLocked("Revisar movimientos", "Falta 1 fila por asociar.");
  });

  it("an account says so under it, and is where a press on the primary goes", async () => {
    loadBook({ labels: [label("Perro", { accountId: "a-old" })] });
    await openBook();
    const account = await control("Cuenta de Perro");
    expect(shown(account)).toContain("Cuenta antigua");
    expect(account).toHaveAccessibleDescription(expect.stringContaining("Está archivada; elige otra opción.") as unknown as string);
    await press("Revisar movimientos");
    await focused(() => account);
    await pick("Cuenta de Perro", "Por defecto");
    await waitFor(() => absent("Está archivada; elige otra opción."));
  });

  it("the default account shows above the cards", async () => {
    loadBook({}, { accountId: "a-old" });
    await openBook();
    expect(await screen.findByRole("alert")).toHaveTextContent("La cuenta Cuenta antigua está archivada. Reactívala o elige otra en «Cambiar cuenta…».");
  });
});

describe("C20: the page's states", () => {
  it("shows its header at once and the cards waiting", async () => {
    loadBook();
    api.importWorkbook.get.mockReturnValue(new Promise(() => {}));
    open(`/import/${ID}/workbook`);
    await title(TITLE);
    expect((await screen.findAllByText("Cargando…")).length).toBeGreaterThan(0);
    await expectLocked("Revisar movimientos", "Cargando…");
  });

  it("one error for the page, that can be asked again", async () => {
    loadBook();
    api.importWorkbook.get.mockRejectedValueOnce(reject("INTERNAL"));
    open(`/import/${ID}/workbook`);
    await screen.findByRole("alert");
    const again = screen.getAllByRole("button", { name: "Reintentar" });
    expect(again).toHaveLength(1);
    fireEvent.click(again[0]!);
    await control("Tipo de Feria");
  });

  it("says when this version can't do it yet", async () => {
    loadBook();
    api.importWorkbook.get.mockRejectedValue(reject("NOT_IMPLEMENTED"));
    open(`/import/${ID}/workbook`);
    await title(TITLE);
    await text("Aún no disponible");
    expect(screen.queryByRole("heading", { level: 2, name: "Meses" })).not.toBeInTheDocument();
    expect(await button("Revisar movimientos")).toHaveAttribute("aria-disabled", "true");
  });

  it.each(["on opening it", "on changing it"])("goes to Importar when it is gone, %s", async (when) => {
    loadBook();
    const app = when === "on opening it" ? null : await openBook();
    db.batches = [];
    if (app) await pickTarget("Va a de Feria", "Salud");
    else open(`/import/${ID}/workbook`);
    await title("Importar");
    await text("Esa revisión ya no existe.");
    await focused(() => screen.getByRole("heading", { level: 1, name: "Importar" }));
  });

  it("can be discarded from its menu", async () => {
    loadBook();
    await openBook();
    await action("Descartar…");
    click(within(await screen.findByRole("alertdialog", { name: "¿Descartar esta revisión?" }).catch(() => screen.getByRole("dialog", { name: "¿Descartar esta revisión?" }))), "Descartar");
    await title("Importar");
    expect(api.import.discard).toHaveBeenCalledExactlyOnceWith(ID);
  });
});

describe("C21: a long list", () => {
  const sixty = Array.from({ length: 60 }, (_, i) => label(`Fila ${i + 1}`));

  it("renders only part of it, and keeps the focused row and the scroll after a change", async () => {
    vi.stubGlobal("innerHeight", 700);
    const scroll = vi.spyOn(window, "scrollTo").mockImplementation(() => {});
    loadBook({ labels: sixty });
    await openBook();
    scroll.mockClear(); // opening a page starts it at the top
    const kinds = () => screen.getAllByRole("combobox", { name: /^Tipo de / });
    expect(kinds().length).toBeLessThan(60);
    const first = await pickTarget("Va a de Fila 1", "Salud");
    await saved();
    await act(async () => {
      vi.stubGlobal("scrollY", 2500);
      window.dispatchEvent(new Event("scroll"));
    });
    expect(first).toBeInTheDocument();
    expect(first).toHaveFocus();
    expect(scroll).not.toHaveBeenCalled();
    vi.unstubAllGlobals();
    scroll.mockRestore();
  });
});

describe("C34: while another import runs", () => {
  it("every control waits and says why, and nothing is sent", async () => {
    loadBook();
    db.progress = step({ step: "matching" });
    await openBook();
    await act(async () => report(step({ step: "matching" })));
    await expectLocked("Revisar movimientos", "Buscando duplicados…");
    const target = await control("Va a de Feria");
    expect(target).toHaveAttribute("aria-disabled", "true");
    fireEvent.click(target);
    expect(screen.queryByRole("listbox")).not.toBeInTheDocument();
    await press("Revisar movimientos");
    fireEvent.click(await checkbox(/^Enero/));
    await act(async () => {});
    expect(api.importWorkbook.update).not.toHaveBeenCalled();
    await act(async () => report(null));
    await waitFor(() => expect(target).not.toHaveAttribute("aria-disabled", "true"));
  });
});

describe("C36: names from the file are only text", () => {
  it("markup, long ones and symbols show as they are", async () => {
    const names = ["<img src=x onerror=alert(1)>", "A".repeat(200), "%&/()"];
    loadBook({ labels: names.map((n) => label(n)) }, { fileName: "<b>hogar</b>.xlsx" });
    await openBook();
    const filas = await card("Filas de la planilla");
    for (const name of names) expect(within(filas).getByText(name)).toBeInTheDocument();
    expect(filas.querySelector("img")).toBeNull();
    expect(screen.getByText("<b>hogar</b>.xlsx")).toBeInTheDocument();
    expect(within(filas).getByText(names[1]!)).toHaveClass("truncate");
  });
});
