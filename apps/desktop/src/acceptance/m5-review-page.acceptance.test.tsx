// REQ-516, criteria 1–9 of `.workflow/brief.md` (U2): reading a review (pages/importar.md "Revisar importación").
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, bare, candidate, clp, db, FILE, ID, load, resetReview, review, row, unread, warning, type Row } from "./m5-review-fixtures";
import { button, check, filter, focused, grid, layOut, openReview, openTable, press, primary, rowOf, scroller, shows, title } from "./m5-review-screen";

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

const waiting = [row(9, "SUPERMERCADO UNO"), bare(10, "KIOSCO"), row(11, "CINE"), bare(12, "FERIA")];
const alone = (text: string | RegExp) => screen.findByText(text);
const absent = (text: string | RegExp) => expect(screen.queryByText(text)).not.toBeInTheDocument();

describe("C1: the tracer bullet", () => {
  it("records a resolved review, and Importar says so with a way back", async () => {
    load([row(9, "SUPERMERCADO UNO"), row(10, "CINE")], { transactionCount: 42 });
    const { at } = await openTable();
    await shows("SUPERMERCADO UNO", "Supermercado", "Nuevo", "−$8.500");
    await rowOf("CINE");
    await press("Importar 42 en Visa Hogar");
    await title("Importar");
    expect(api.import.commit).toHaveBeenCalledExactlyOnceWith(ID);
    expect(at()).toBe("/import");
    expect(await alone("Se importaron 42 movimientos")).toBeInTheDocument();
    expect(await button("Deshacer")).toBeInTheDocument();
    await focused(() => screen.getByRole("button", { name: `Deshacer la importación de ${FILE}` }));
  });

  it("says one movement in the singular", async () => {
    load([row(9, "CINE")]);
    await openTable();
    await press("Importar 1 en Visa Hogar");
    expect(await alone("Se importó 1 movimiento")).toBeInTheDocument();
  });
});

describe("C2: the header", () => {
  it("names the file, the account, the period and the suggestions", async () => {
    load(waiting, { suggestedCount: 3 });
    await openTable();
    const main = screen.getByRole("main");
    for (const text of [FILE, "Visa Hogar", "dic 2026", "3 categorías sugeridas"]) expect(main).toHaveTextContent(text);
  });

  it.each([
    ["with rows to write", [row(9, "CINE")], "Importar 1 en Visa Hogar"],
    ["with none yet and rows unresolved", [bare(9, "CINE")], "Importar en Visa Hogar"],
    ["with nothing to write", [row(9, "CINE", { decision: "skip" })], "Terminar sin movimientos"],
  ])("%s, the primary follows Rust's count", async (_, rows, name) => {
    load(rows);
    await openTable();
    expect(await button(name)).toBeInTheDocument();
  });

  it("before the review arrives, the primary waits", async () => {
    api.import.get.mockReturnValue(new Promise(() => {}));
    await openReview();
    const el = await button("Importar");
    expect(el).toHaveAttribute("aria-disabled", "true");
    expect(el).toHaveAccessibleDescription(expect.stringContaining("Cargando…") as unknown as string);
  });

  it("finishes with no movements when there is nothing to write", async () => {
    load([row(9, "CINE", { decision: "skip", canRestore: true })]);
    await openTable();
    await press("Terminar sin movimientos");
    expect(await alone("Importación terminada sin movimientos.")).toBeInTheDocument();
  });

  it("keeps a long account's whole name for who can't see it cut", async () => {
    const name = "Cuenta corriente compartida para los gastos comunes de toda la casa";
    api.account.list.mockResolvedValue([{ account: { id: "a-home", name, kind: "checking", currency: "CLP", scope: "household", ownerMemberId: null, visibility: "shared_full", institution: null, numberMask: null, isArchived: false, sortOrder: 0, creditLimit: null, statementDay: null, dueDay: null, linkedAccountId: null, systemRole: null }, balance: clp("$1") }]);
    load([row(9, "CINE")], { transactionCount: 1234 });
    await openTable();
    expect(await button(`Importar 1.234 en ${name}`)).toBeInTheDocument();
  });
});

describe("C3: Commit waits for every row", () => {
  it("says how many are left, sends nothing and goes to the first one", async () => {
    load(waiting);
    await openTable("?filter=all");
    const el = await primary();
    expect(await alone("Faltan 2 por resolver.")).toBeInTheDocument();
    expect(el).toHaveAttribute("aria-disabled", "true");
    expect(el).not.toBeDisabled();
    expect(el).toHaveAccessibleDescription(expect.stringContaining("Faltan 2 por resolver.") as unknown as string);
    fireEvent.click(el);
    const first = await rowOf("KIOSCO");
    await focused(() => first);
    expect(api.import.commit).not.toHaveBeenCalled();
  });

  it("shows «Todas» when the filter hides that row", async () => {
    load([...waiting, row(13, "TRASPASO", { decision: "transfer", transferAccountId: "a-save" })]);
    await openTable("?filter=transfers");
    fireEvent.click(await primary());
    await waitFor(async () => expect(await filter("Todas")).toBeChecked());
    const first = await rowOf("KIOSCO");
    await focused(() => first);
  });

  it("uses the singular for the last one", async () => {
    load([bare(9, "KIOSCO")]);
    await openTable();
    expect(await alone("Falta 1 por resolver.")).toBeInTheDocument();
  });
});

describe("C4: what each row says", () => {
  const known = candidate({ description: "Farmacia", date: "2026-12-08" });
  const cuota = { number: 3, total: 12 };
  it.each<[string, Parameters<typeof row>[2], (string | RegExp)[]]>([
    ["new, from the file", {}, ["Supermercado", "Archivo", "Nuevo"]],
    ["new, by a rule", { categorySource: "rule", ruleId: "r-1" }, ["Regla"]],
    ["new, suggested", { categorySource: "suggested" }, ["Sugerida"]],
    ["new, chosen by the user", { categorySource: "user" }, ["Elegida por ti"]],
    ["a refund", { amount: clp("+$12.000"), isRefund: true }, ["Nuevo · Devolución", "+$12.000"]],
    ["paying a recurring item", { recurringRuleId: "rec-1", candidates: [candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1", description: "Arriendo", score: null })] }, ["Paga Arriendo"]],
    ["a merge", { decision: "merge", matchedEntryId: "e-1", candidates: [known] }, ["Unir", /Farmacia · 8 dic/]],
    ["a transfer", { decision: "transfer", transferAccountId: "a-save", categoryId: null, categorySource: null }, ["Transferencia", "Ahorro casa", "—"]],
    ["a transfer whose other side is in another file", { decision: "transfer", transferAccountId: "a-save", pairedRowId: "x-1", candidates: [candidate({ kind: "staged_row", entryId: null, rowId: "x-1", accountId: "a-save", fileName: "ahorro.csv" })] }, ["Ahorro casa · ahorro.csv"]],
    ["a conversion", { decision: "convert", matchedEntryId: "e-1", candidates: [candidate({ kind: "convertible" })] }, ["Convertir en transferencia", "Farmacia"]],
    ["a known cuota", { decision: "installment_known", installmentId: "i-3", installment: cuota }, ["Ya registrada", "Cuota 3 de 12"]],
    ["a purchase in cuotas", { decision: "installment_purchase", installment: { number: 1, total: 12 } }, ["Compra en cuotas", "12 cuotas"]],
    ["the cuotas left", { decision: "installment_rest", installment: cuota, restCount: 10 }, ["Cuotas que faltan", "10 cuotas"]],
    ["in the opening balance", { decision: "in_opening_balance", installment: cuota }, ["Ya está en el saldo inicial"]],
    ["omitted by the user", { decision: "skip", canRestore: true }, ["Omitir"]],
    ["imported before", { decision: "skip", canRestore: true, seenBefore: "imported" }, ["Omitir", "Ya importada"]],
    ["omitted before", { decision: "skip", canRestore: true, seenBefore: "skipped" }, ["Omitida antes"]],
    ["a closing line", { decision: "skip", canRestore: true, isNotMovement: true, amount: null, date: null }, ["Omitir", "No parece un movimiento."]],
    ["no category", { decision: "pending", pendingReason: "category_missing", categoryId: null, categorySource: null }, ["Sin categoría", "Elige qué hacer", "Falta la categoría"]],
    ["several alike", { decision: "pending", pendingReason: "choose_match", candidates: [known, candidate({ entryId: "e-2" })] }, ["Elige qué hacer", "2 parecidos"]],
    ["no other account", { decision: "pending", pendingReason: "account_missing" }, ["Falta la cuenta"]],
    ["no first month", { decision: "pending", pendingReason: "first_due_missing", installment: { number: 1, total: 12 } }, ["Falta la primera cuota"]],
    ["no month for a later cuota", { decision: "pending", pendingReason: "first_due_missing", installment: cuota }, ["Falta el mes de la cuota 3"]],
    ["purchase or payment", { decision: "pending", pendingReason: "maybe_payment" }, ["¿Compra o pago?"]],
    ["a cuota to decide", { decision: "pending", pendingReason: "choose_installment", installment: cuota }, ["Elige qué hacer", "Cuota 3 de 12"]],
    ["a cell that failed", { decision: "pending", date: null, options: ["skip"], issues: unread(1, "x").issues }, ["Con error", "la fecha no se entiende"]],
    ["shared, with a note", { split: { mode: "equal", parts: [] }, memo: "para el asado" }, ["Compartido", "Con nota"]],
  ])("%s", async (_, over, parts) => {
    load([row(9, "LINEA", over)]);
    await openTable("?filter=all");
    await shows("LINEA", ...parts);
  });

  it.each<[string, Parameters<typeof row>[2], boolean]>([
    ["with an income category", { categoryId: "c-salary" }, true],
    ["with no category yet", { categoryId: null, categorySource: null, decision: "pending", pendingReason: "category_missing" }, false],
    ["as a refund", { isRefund: true }, false],
    ["in a row that is omitted", { categoryId: "c-salary", decision: "skip", canRestore: true }, false],
  ])("colours money in as income only when it is: %s", async (_, over, isGreen) => {
    load([row(9, "LINEA", { amount: clp("+$12.000"), ...over })]);
    await openTable("?filter=all");
    await shows("LINEA", "+$12.000");
    const amount = screen.getByText("+$12.000");
    if (isGreen) expect(amount).toHaveClass("text-success");
    else expect(amount).not.toHaveClass("text-success");
  });

  it("doesn't call a line the user omitted «no movimiento», nor an unknown reason anything", async () => {
    load([row(9, "LINEA", { decision: "skip", canRestore: true }), row(10, "OTRA", { decision: "pending", pendingReason: null })]);
    await openTable("?filter=all");
    expect(await shows("LINEA", "Omitir")).not.toHaveTextContent("No parece un movimiento.");
    expect(await shows("OTRA", "Elige qué hacer")).not.toHaveTextContent(/Falta|parecido|Cuota/);
  });

  it("links a rule by the row's name, and reads in English", async () => {
    load([row(9, "LINEA", { categorySource: "rule", ruleId: "r-1" })]);
    await openTable();
    await act(async () => void (await i18n.changeLanguage("en")));
    await title("Review import");
    expect(await screen.findByRole("link", { name: "Rule of LINEA" })).toHaveAttribute("href", expect.stringContaining("/rules?rule=r-1"));
    expect(await button("Import 1 into Visa Hogar")).toBeInTheDocument();
  });
});

describe("C5: the notices", () => {
  const closing = (agrees: boolean) => ({ date: "2026-12-31", file: clp("$1.200.000"), app: clp("$1.187.500"), agrees });
  const DIFFERS = "El saldo final no coincide: el archivo dice $1.200.000 y en Mr Krabs quedaría $1.187.500.";
  const NOT_FOUND = "No encontramos los totales del archivo, así que no pudimos comprobar los movimientos.";

  it("says whether the closing balance agrees, and nothing without one", async () => {
    load([row(9, "CINE")], { closing: closing(true) });
    const first = await openTable();
    expect(await alone("El saldo final coincide: $1.200.000.")).toBeInTheDocument();
    first.unmount();
    load([row(9, "CINE")], { closing: closing(false) });
    const second = await openTable();
    expect(await alone(DIFFERS)).toBeInTheDocument();
    second.unmount();
    load([row(9, "CINE")]);
    await openTable();
    absent(/El saldo final/);
  });

  it("asks for it again after a change, keeping the old one meanwhile", async () => {
    load([row(9, "CINE"), row(10, "FERIA")], { closing: closing(false) });
    await openTable();
    const line = await alone(DIFFERS);
    let finish!: (v: unknown) => void;
    api.import.updateRows.mockReturnValueOnce(new Promise((r) => (finish = r)));
    await check("CINE");
    await press("Omitir");
    await waitFor(() => expect(line.closest('[aria-busy="true"]')).not.toBeNull());
    review.batch = { closing: closing(true) };
    load(review.rows, review.batch);
    await act(async () => finish({ batch: db.batches[0], changed: 1, skipped: 0, askedAgain: [] }));
    expect(await alone("El saldo final coincide: $1.200.000.")).toBeInTheDocument();
  });

  it("names each sum of a PDF that doesn't match, and of the days only the first", async () => {
    const sum = (kind: "billed" | "charges" | "credits" | "closing" | "day_balance", matches: boolean, date: string | null = null) => ({ kind, matches, date, file: clp("$500"), read: clp("$400") });
    load([row(9, "CINE")], {
      checks: [sum("billed", false), sum("charges", true), sum("credits", false), sum("day_balance", true, "2026-12-01"), sum("day_balance", false, "2026-12-03"), sum("day_balance", false, "2026-12-09")],
    });
    await openTable();
    const says = (what: string | RegExp) => screen.queryAllByText(what instanceof RegExp ? what : `El archivo no cuadra en ${what}: dice $500 y leímos $400. Revisa si falta o sobra algún movimiento.`);
    await waitFor(() => expect(says("el total facturado")).toHaveLength(1));
    expect(says("los abonos")).toHaveLength(1);
    expect(says("los cargos")).toHaveLength(0);
    expect(says(/El archivo no cuadra en el saldo del/)).toHaveLength(1);
    expect(says(/El archivo no cuadra en el saldo del 3 dic/)).toHaveLength(1);
    absent(NOT_FOUND);
  });

  it("says when a PDF's sums weren't found, and never for another file", async () => {
    load([row(9, "CINE")], { checks: null });
    const pdf = await openTable();
    expect(await alone(NOT_FOUND)).toBeInTheDocument();
    pdf.unmount();
    load([row(9, "CINE")], { checks: [] });
    await openTable();
    absent(NOT_FOUND);
    absent(/El archivo no cuadra/);
  });

  it("says of a card's PDF, whatever its sums, that payments aren't in them, and only when Rust does", async () => {
    const text = "Los totales del archivo no incluyen los pagos. Revisa que estén todos.";
    const icon = (line: HTMLElement) => line.closest("p, div:has(> svg)")?.querySelector("svg") ?? null;
    load([row(9, "CINE")], { totalsExcludePayments: true, checks: null });
    const card = await openTable();
    const line = await alone(text);
    expect(icon(line)).toHaveClass("lucide-info");
    expect(line.closest(".text-warning")).toBeNull();
    // Beside it, a check that didn't happen does warn.
    expect(icon(await alone(NOT_FOUND))).toHaveClass("lucide-triangle-alert");
    expect(await primary()).not.toHaveAttribute("aria-disabled", "true");
    card.unmount();
    load([row(9, "CINE")], { totalsExcludePayments: false, checks: null });
    await openTable();
    await alone(NOT_FOUND);
    absent(text);
  });

  it("warns of one or several months that came from the workbook", async () => {
    load([row(9, "CINE")], { warnings: [warning("workbook_months", { months: ["2026-11"] })] });
    const one = await openTable();
    expect(await alone(/^noviembre.* ya vino de la planilla\. Si la importas en otra cuenta, sus movimientos se contarán dos veces\.$/i)).toBeInTheDocument();
    one.unmount();
    load([row(9, "CINE")], { warnings: [warning("workbook_months", { months: ["2026-11", "2026-12"] })] });
    await openTable();
    expect(await alone(/^noviembre.*diciembre.* ya vinieron de la planilla\. Si los importas en otra cuenta, sus movimientos se contarán dos veces\.$/i)).toBeInTheDocument();
  });

  it("shows all that apply, and none of them stops Commit", async () => {
    load([row(9, "CINE")], {
      closing: closing(false),
      checks: null,
      warnings: [warning("workbook_months", { months: ["2026-11"] }), warning("before_opening_balance", { rowCount: 1, rowIds: ["r-9"], accountIds: ["a-home"], date: "2026-12-05" })],
    });
    await openTable();
    for (const text of [DIFFERS, NOT_FOUND, /ya vino de la planilla/, /^1 movimiento es anterior al saldo inicial de Visa Hogar \(5 dic.*\)\. Si ese saldo ya lo incluía, omítelo\.$/]) expect(await alone(text)).toBeInTheDocument();
    expect(await primary()).not.toHaveAttribute("aria-disabled", "true");
  });
});

describe("C6: the notices with a way out", () => {
  it("«Ver» selects the rows from before the opening balance, ready to omit", async () => {
    load([row(9, "CINE"), row(10, "FERIA"), row(11, "BAZAR"), bare(12, "KIOSCO")], {
      warnings: [warning("before_opening_balance", { rowCount: 2, rowIds: ["r-10", "r-11"], accountIds: ["a-home"], date: "2026-12-05" })],
    });
    await openTable();
    expect(await alone(/^2 movimientos son anteriores al saldo inicial de Visa Hogar/)).toBeInTheDocument();
    await press("Ver");
    expect(await alone("2 seleccionadas")).toBeInTheDocument();
    const first = await rowOf("FERIA");
    await focused(() => first);
    await rowOf("CINE");
    await press("Omitir");
    await waitFor(() => expect(api.import.updateRows).toHaveBeenCalledWith({ batchId: ID, rows: { type: "ids", ids: ["r-10", "r-11"] }, patch: { choice: { type: "skip" } } }));
  });

  it("an archived account stops Commit and points to «Cambiar»", async () => {
    load([row(9, "CINE")], { accountId: "a-old", warnings: [warning("account_archived", { accountIds: ["a-old"] })] });
    await openTable();
    const text = "La cuenta Cuenta antigua está archivada. Reactívala o elige otra con «Cambiar».";
    await waitFor(() => expect(screen.getAllByRole("alert").some((a) => a.textContent?.includes(text))).toBe(true));
    const el = await primary();
    expect(el).toHaveAttribute("aria-disabled", "true");
    expect(el).toHaveAccessibleDescription(expect.stringContaining(text) as unknown as string);
    fireEvent.click(el);
    await focused(() => screen.getByRole("button", { name: "Cambiar" }));
    expect(api.import.commit).not.toHaveBeenCalled();
    fireEvent.click(await filter("Por resolver"));
    expect(await alone("Todo resuelto.")).toBeInTheDocument();
  });
});

describe("C6: an archived account that transfers go to (DEC-571)", () => {
  const moves = (n: number, text: string) => row(n, text, { decision: "transfer", transferAccountId: "a-old" });
  const archived = (accountId: string, rowIds: string[] = []) => warning("account_archived", { accountIds: [accountId], rowCount: rowIds.length, rowIds });
  const TEXT = "Hay transferencias a Cuenta antigua, que está archivada. Reactívala o elige otra cuenta en esas filas.";

  it("is named as such, and «Ver» selects those rows", async () => {
    load([row(9, "CINE"), moves(10, "TRASPASO"), moves(11, "AHORRO")], { warnings: [archived("a-old", ["r-10", "r-11"])] });
    await openTable();
    expect((await alone(TEXT)).closest('[role="alert"]')).not.toBeNull();
    absent(/«Cambiar»/);
    const el = await primary();
    expect(el).toHaveAttribute("aria-disabled", "true");
    expect(el).toHaveAccessibleDescription(expect.stringContaining(TEXT) as unknown as string);
    fireEvent.click(el);
    const see = await button("Ver");
    await focused(() => see);
    expect(api.import.commit).not.toHaveBeenCalled();
    fireEvent.click(see);
    expect(await alone("2 seleccionadas")).toBeInTheDocument();
    const first = await rowOf("TRASPASO");
    await focused(() => first);
  });

  it("each one in use is named, the review's own with «Cambiar» and first in the press", async () => {
    load([moves(10, "TRASPASO")], { accountId: "a-usd", warnings: [archived("a-old", ["r-10"]), archived("a-usd")] });
    await openTable();
    await alone(TEXT);
    const own = await alone(/está archivada\. Reactívala o elige otra con «Cambiar»\.$/);
    const el = await primary();
    for (const text of [TEXT, own.textContent!]) expect(el).toHaveAccessibleDescription(expect.stringContaining(text) as unknown as string);
    fireEvent.click(el);
    await focused(() => screen.getByRole("button", { name: "Cambiar" }));
  });

  it("reads in English", async () => {
    load([moves(10, "TRASPASO")], { warnings: [archived("a-old", ["r-10"])] });
    await openTable();
    await act(async () => void (await i18n.changeLanguage("en")));
    expect(await alone("There are transfers to Cuenta antigua, which is archived. Reactivate it or choose another account on those rows.")).toBeInTheDocument();
  });
});

describe("C7: the filters", () => {
  const mixed = [
    row(9, "CINE"),
    bare(10, "KIOSCO"),
    row(11, "FARMACIA", { decision: "merge", matchedEntryId: "e-1", candidates: [candidate()] }),
    row(12, "TRASPASO", { decision: "transfer", transferAccountId: "a-save" }),
    unread(13, "AYER"),
  ];
  it("show Rust's counts, open on what is left, and live in the address", async () => {
    load(mixed);
    const { href } = await openTable();
    for (const [name, n] of [["Por resolver", 2], ["Duplicadas", 1], ["Transferencias", 1], ["Con error", 1], ["Todas", 5]] as const) expect(await filter(name)).toHaveTextContent(new RegExp(`${n}$`));
    expect(await filter("Por resolver")).toBeChecked();
    await rowOf("KIOSCO");
    absent("CINE");
    const duplicates = await filter("Duplicadas");
    act(() => duplicates.focus());
    fireEvent.click(duplicates);
    await rowOf("FARMACIA");
    absent("KIOSCO");
    expect(href()).toContain("filter=duplicates");
    expect(await filter("Duplicadas")).toHaveFocus();
  });

  it("opens on «Todas» with nothing left, on the address's one, and ignores one that doesn't exist", async () => {
    load([row(9, "CINE")]);
    const first = await openTable();
    expect(await filter("Todas")).toBeChecked();
    first.unmount();
    load(mixed);
    const second = await openTable("?filter=transfers");
    expect(await filter("Transferencias")).toBeChecked();
    second.unmount();
    await openTable("?filter=nada");
    expect(await filter("Por resolver")).toBeChecked();
  });

  it("says when one is empty", async () => {
    load([row(9, "CINE")]);
    await openTable();
    fireEvent.click(await filter("Por resolver"));
    expect(await alone("Todo resuelto. Míralo en «Todas» o importa.")).toBeInTheDocument();
    fireEvent.click(await filter("Duplicadas"));
    expect(await alone("No hay filas con este filtro.")).toBeInTheDocument();
  });

  it("shows only the last one pressed, however late the first answers", async () => {
    load(mixed);
    await openTable("?filter=all");
    let late!: (v: unknown) => void;
    api.import.rows.mockReturnValueOnce(new Promise((r) => (late = r)));
    fireEvent.click(await filter("Duplicadas"));
    fireEvent.click(await filter("Transferencias"));
    await rowOf("TRASPASO");
    await act(async () => late({ items: [mixed[2]], nextCursor: null }));
    absent("FARMACIA");
    await rowOf("TRASPASO");
  });
});

describe("C8: a long review", () => {
  const many = (n: number) => Array.from({ length: n }, (_, i) => row(i + 1, `COMPRA ${i + 1}`));
  let undo: () => void;
  afterEach(() => undo());

  it("renders fifty whole, and of more only those near the view", async () => {
    undo = layOut(50);
    load(many(50));
    const view = await openTable();
    await rowOf("COMPRA 50");
    view.unmount();
    load(many(80));
    await openTable();
    await rowOf("COMPRA 1");
    expect(screen.queryByText("COMPRA 80")).not.toBeInTheDocument();
    expect((await grid()).getAttribute("aria-rowcount")).toMatch(/^8[01]$/);
  });

  it("asks for few of 20,000 to open, and keeps the focused row while scrolling", async () => {
    undo = layOut(20_000);
    load(many(20_000));
    await openTable();
    const first = await rowOf("COMPRA 1");
    expect((await grid()).getAttribute("aria-rowcount")).toMatch(/^2000[01]$/);
    expect(api.import.rows.mock.calls.length).toBeLessThanOrEqual(2);
    act(() => first.focus());
    act(() => scroller().scrollTo({ top: 3000 }));
    await rowOf("COMPRA 60");
    expect(first).toHaveFocus();
  });

  it("holds the place of rows still on their way, and ⌘↓ reaches the last", async () => {
    undo = layOut(1200);
    load(many(1200));
    await openTable();
    const first = await rowOf("COMPRA 1");
    act(() => first.focus());
    const real = api.import.rows.getMockImplementation()!;
    let go!: () => void;
    const gate = new Promise<void>((r) => (go = r));
    api.import.rows.mockImplementation((q: unknown) => gate.then(() => real(q) as unknown));
    fireEvent.keyDown(first, { key: "ArrowDown", metaKey: true });
    await waitFor(async () => expect((await grid()).closest('[aria-busy="true"]') ?? (await grid()).querySelector('[aria-busy="true"]')).not.toBeNull());
    expect(first).toHaveFocus();
    act(() => scroller().scrollTo({ top: 1100 * 52 }));
    await waitFor(async () => expect(within(await grid()).getAllByText("Cargando…").length).toBeGreaterThan(0));
    await act(async () => go());
    await waitFor(() => expect(document.activeElement).toHaveTextContent("COMPRA 1200"));
  });
});

describe("C9: when there is no review to show", () => {
  it("says that it is loading, with the header already there", async () => {
    load([row(9, "CINE")]);
    api.import.rows.mockReturnValue(new Promise(() => {}));
    await openReview();
    expect(await button("Importar 1 en Visa Hogar")).toBeInTheDocument();
    expect((await alone("Cargando…")).closest('[aria-busy="true"]')).not.toBeNull();
  });

  it("offers to try again when its rows can't be read", async () => {
    load([row(9, "CINE")]);
    api.import.rows.mockRejectedValueOnce(new ApiError("INTERNAL", "developer message"));
    await openReview();
    await press("Reintentar");
    await rowOf("CINE");
    absent("developer message");
  });

  it("says so when the rows aren't available yet", async () => {
    load([row(9, "CINE")]);
    api.import.rows.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "x"));
    await openReview();
    expect(await alone("Aún no disponible")).toBeInTheDocument();
    expect(await primary()).toHaveAttribute("aria-disabled", "true");
  });

  it("goes to Importar when it no longer exists, also in the middle of a change", async () => {
    load([row(9, "CINE")]);
    const { at } = await openTable();
    db.batches = [];
    api.import.updateRows.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x"));
    await check("CINE");
    await press("Omitir");
    await title("Importar");
    expect(at()).toBe("/import");
    expect(await alone("Esa revisión ya no existe.")).toBeInTheDocument();
    await focused(() => screen.getByRole("heading", { level: 2, name: "Importar" }));
  });

  it("never offers to import a workbook's review", async () => {
    load([row(9, "CINE")], { kind: "workbook", accountId: null, year: 2026 });
    const book = await openReview();
    expect(await alone("Aún no disponible")).toBeInTheDocument();
    absent("CINE");
    expect(screen.queryByRole("button", { name: /^Importar 1/ })).not.toBeInTheDocument();
    book.unmount();
    // The same one of a statement does offer it.
    load([row(9, "CINE")]);
    await openTable();
    expect(await button("Importar 1 en Visa Hogar")).toBeInTheDocument();
  });
});

describe("C2–C9: what the first tests left out", () => {
  it("the summary line is whole: file, account and full period", async () => {
    load(waiting, { periodStart: "2026-12-01", periodEnd: "2026-12-31" });
    await openTable();
    expect(screen.getByRole("main")).toHaveTextContent(/cartola-dic\.csv·Visa HogarCambiar· 1 – 31 dic 2026/);
  });

  it("never asks for more than 500 rows, which Rust refuses", async () => {
    load([row(9, "CINE")]);
    await openTable();
    for (const [query] of api.import.rows.mock.calls as [{ limit?: number }][]) expect(query.limit).toBeLessThanOrEqual(500);
    await expect(api.import.rows({ batchId: ID, filter: "all", limit: 501 })).rejects.toMatchObject({ code: "VALIDATION" });
  });

  it.each<[Parameters<typeof row>[2], boolean]>([
    [{ decision: "skip", canRestore: true }, true],
    [{ decision: "installment_known", installmentId: "i-3", installment: { number: 3, total: 12 } }, true],
    [{ decision: "in_opening_balance", installment: { number: 3, total: 12 } }, true],
    [{}, false],
    [{ decision: "merge", matchedEntryId: "e-1", candidates: [candidate()] }, false],
    [{ decision: "transfer", transferAccountId: "a-save" }, false],
    [{ decision: "pending", pendingReason: "category_missing", categoryId: null, categorySource: null }, false],
  ])("mutes only what will write nothing: %o", async (over, isMuted) => {
    load([row(9, "LINEA", over)]);
    await openTable("?filter=all");
    const el = await rowOf("LINEA");
    if (isMuted) expect(el).toHaveClass("text-muted-foreground");
    else expect(el).not.toHaveClass("text-muted-foreground");
  });

  it("counts as alike only the recorded ones it can still be joined with", async () => {
    const recurring = candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1" });
    const taken = candidate({ entryId: "e-9", takenByDate: "2026-12-02" });
    const blocked = candidate({ kind: "not_convertible", entryId: "e-8", notConvertibleReason: "shared" });
    load([bare(9, "LINEA", { pendingReason: "choose_match", options: ["create", "merge", "skip"], candidates: [candidate(), recurring, taken, blocked] })]);
    await openTable();
    expect(await shows("LINEA", "1 parecido")).not.toHaveTextContent("parecidos");
  });

  it("can't be committed until its account is known, and asks for it again", async () => {
    const real = api.account.list.getMockImplementation()!;
    api.account.list.mockRejectedValue(new ApiError("INTERNAL", "developer message"));
    load([row(9, "CINE")]);
    await openTable();
    const main = within(screen.getByRole("main")); // the sidebar asks for them too
    const again = await main.findByRole("button", { name: "Reintentar" });
    const el = await primary();
    expect(el).toHaveAttribute("aria-disabled", "true");
    expect(el).toHaveAccessibleDescription();
    fireEvent.click(el);
    expect(api.import.commit).not.toHaveBeenCalled();
    absent("developer message");
    api.account.list.mockImplementation(real);
    fireEvent.click(again);
    expect(await button("Importar 1 en Visa Hogar")).not.toHaveAttribute("aria-disabled", "true");
    expect(main.queryByRole("button", { name: "Reintentar" })).not.toBeInTheDocument();
  });

  it("a review whose first read fails can be asked for again", async () => {
    api.import.get.mockRejectedValue(new ApiError("INTERNAL", "developer message"));
    await openReview();
    const again = await button("Reintentar");
    absent("developer message");
    load([row(9, "CINE")]);
    api.import.get.mockImplementation(() => Promise.resolve(db.batches[0]));
    fireEvent.click(again);
    await rowOf("CINE");
  });

  it("or says that it isn't available", async () => {
    api.import.get.mockRejectedValue(new ApiError("NOT_IMPLEMENTED", "developer message"));
    await openReview();
    expect(await alone("Aún no disponible")).toBeInTheDocument();
    absent("developer message");
  });

  it("cuts a long account in the primary, with its tooltip", async () => {
    const name = "Cuenta corriente compartida para los gastos comunes de toda la casa";
    const accounts = (await api.account.list({})) as { account: { id: string; name: string } }[];
    api.account.list.mockResolvedValue(accounts.map((a) => (a.account.id === "a-home" ? { ...a, account: { ...a.account, name } } : a)));
    load([row(9, "CINE")]);
    await openTable();
    const el = await button(`Importar 1 en ${name}`);
    const cut = within(el).getByText(name);
    Object.defineProperty(cut, "scrollWidth", { value: 500, configurable: true });
    fireEvent.mouseEnter(el);
    expect(await screen.findByRole("tooltip")).toHaveTextContent(name);
    expect(cut).toHaveClass("truncate");
  });
});

it("C4: Enter on «Regla» is the link's own", async () => {
  load([row(9, "CINE", { categorySource: "rule", ruleId: "r-1" })]);
  await openTable();
  const link = within(await rowOf("CINE")).getByRole("link");
  act(() => link.focus());
  // Not cancelled, the browser follows the link.
  expect(fireEvent.keyDown(link, { key: "Enter" })).toBe(true);
  expect(fireEvent.keyDown(link, { key: "Enter", metaKey: true })).toBe(false);
});

it("C5, C4: no account name turns the line it is in", async () => {
  const real = api.account.list.getMockImplementation()!;
  api.account.list.mockImplementation(async (q: unknown) => ((await real(q)) as { account: { id: string; name: string } }[]).map((a) => (["a-old", "a-save"].includes(a.account.id) ? { ...a, account: { ...a.account, name: `${a.account.name}\u202e` } } : a)));
  load([row(9, "CINE", { decision: "transfer", transferAccountId: "a-save" })], { accountId: "a-old", warnings: [warning("account_archived", { accountIds: ["a-old"] })] });
  await openTable();
  expect(await alone(/^La cuenta Cuenta antigua está archivada/)).toBeInTheDocument();
  await waitFor(async () => expect((await rowOf("CINE")).textContent).toContain("Ahorro casa"));
  expect((await rowOf("CINE")).textContent).not.toContain("\u202e");
});

it.each(["PageUp", "End"])("C12: from a menu, %s to a line of zero goes to the line", async (key) => {
  const undo = layOut(600);
  const nothing = { decision: "skip", isNotMovement: true, options: ["skip"] as Row["options"] } as const;
  load(Array.from({ length: 600 }, (_, i) => row(i + 1, `FILA ${i + 1}`, [0, 1, 599].includes(i) ? nothing : {})));
  await openTable();
  const menu = within(await rowOf("FILA 3")).getByRole("button");
  act(() => menu.focus());
  fireEvent.keyDown(menu, key === "End" ? { key: "ArrowDown", metaKey: true } : { key });
  await waitFor(() => expect(document.activeElement).toHaveTextContent(key === "End" ? /FILA 600/ : /FILA [12]\D/));
  expect(document.querySelectorAll('[role="treegrid"] [tabindex="0"]')).toHaveLength(1);
  undo();
});

describe("C8: a jump to the end that was left", () => {
  let undo: () => void;
  afterEach(() => undo());
  const jump = async () => {
    undo = layOut(3_000);
    load([...Array.from({ length: 3_000 }, (_, i) => row(i + 1, `FILA ${i + 1}`)), row(3_001, "AHORRO", { decision: "transfer", transferAccountId: "a-save" })]);
    await openTable();
    const first = await rowOf("FILA 1");
    act(() => first.focus());
    api.import.rows.mockClear();
    fireEvent.keyDown(first, { key: "ArrowDown", metaKey: true });
  };
  const settle = () => act(() => new Promise<void>((r) => setTimeout(r, 500)));

  it("a jump that was left with another key stops asking", async () => {
    await jump();
    fireEvent.keyDown(document.activeElement!, { key: "ArrowUp" });
    await settle();
    expect([1, 2]).toContain(api.import.rows.mock.calls.length);
  });

  it("a jump that was left for another filter isn't taken up again on coming back", async () => {
    await jump();
    fireEvent.click(await filter("Transferencias"));
    await rowOf("AHORRO");
    fireEvent.click(await filter("Todas"));
    await rowOf("FILA 1");
    api.import.rows.mockClear();
    await settle();
    expect(api.import.rows).not.toHaveBeenCalled();
  });
});

it("C4: a row joined with a recorded transfer is drawn as a transfer", async () => {
  const recorded = candidate({ kind: "recorded_transfer", entryId: "e-1", categoryId: null, amount: clp("+$5.000") });
  load([row(9, "ABONO", { decision: "merge", matchedEntryId: "e-1", options: ["create", "merge", "skip"], candidates: [recorded], amount: clp("+$5.000"), categoryId: "c-salary" }), row(10, "SUELDO", { amount: clp("+$9.000"), categoryId: "c-salary" })]);
  await openTable();
  const amountOf = async (text: string) => (await rowOf(text)).querySelector<HTMLElement>("[data-amount-content]")!;
  const joined = await amountOf("ABONO");
  expect(joined).toHaveTextContent(/^\$5\.000$/);
  expect(joined).toHaveClass("text-muted-foreground");
  expect(joined.querySelector("svg.lucide-arrow-left-right")).toBeInTheDocument();
  const income = await amountOf("SUELDO");
  expect(income).toHaveClass("text-success");
  expect(income.querySelector("svg")).not.toBeInTheDocument();
});

it("C4: a payment between people has no sign either, and Transacciones' own icon (X-580)", async () => {
  const paid = candidate({ entryId: "e-1", categoryId: null, amount: clp("$10.000") });
  load([row(9, "ABONO", { decision: "merge", transfer: "between_people", matchedEntryId: "e-1", options: ["create", "merge", "skip"], candidates: [paid], amount: clp("+$10.000") })]);
  await openTable();
  const amount = (await rowOf("ABONO")).querySelector<HTMLElement>("[data-amount-content]")!;
  expect(amount).toHaveTextContent(/^\$10\.000$/);
  expect(amount).toHaveClass("text-muted-foreground");
  expect(amount.querySelector("svg.lucide-hand-coins")).toBeInTheDocument();
});

it("C4: a longer amount scrolled into view widens its column", async () => {
  const undo = layOut(80);
  const measured = (el: HTMLElement) => (!el.hasAttribute("data-amount-content") ? 0 : el.textContent!.includes("999") ? 180 : 60);
  vi.spyOn(HTMLElement.prototype, "getBoundingClientRect").mockImplementation(function (this: HTMLElement) {
    return new DOMRect(0, 0, measured(this), 0);
  });
  load(Array.from({ length: 80 }, (_, i) => row(i + 1, `FILA ${i + 1}`, i === 60 ? { amount: clp("−$999.999.999") } : {})));
  await openTable();
  await rowOf("FILA 1");
  const width = () => document.querySelectorAll<HTMLElement>("col")[5]!.style.width;
  expect(width()).toBe("104px");
  await act(async () => scroller().scrollTo({ top: 55 * 52 }));
  await rowOf("FILA 61");
  expect(width()).toBe("196px");
  undo();
});

it("C12: Page Down from a menu to a line of $0 goes to the line", async () => {
  const undo = layOut(30);
  const nothing = { decision: "skip", canRestore: false, isNotMovement: true, options: ["skip"] } as const;
  load(Array.from({ length: 30 }, (_, i) => row(i + 1, `FILA ${i + 1}`, i === 6 || i === 7 ? { ...nothing, options: ["skip"] } : {})));
  await openTable();
  const menu = within(await rowOf("FILA 1")).getByRole("button");
  act(() => menu.focus());
  fireEvent.keyDown(menu, { key: "PageDown" });
  await waitFor(() => expect(document.activeElement).toHaveTextContent(/FILA [78]/));
  expect(document.querySelectorAll('[role="treegrid"] [tabindex="0"]')).toHaveLength(1);
  undo();
});
