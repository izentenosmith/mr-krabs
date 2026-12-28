// REQ-516, criteria 14–22 of `.workflow/brief.md` (U2): deciding one row (pages/importar.md "Reviewing one row").
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, bare, candidate, clp, doubtful, ID, load, resetReview, row, unread, type Row } from "./m5-review-fixtures";
import { choose, dialogGone, focused, openRow, openTable, option, patch, pickCategory, pickNative, rowOf, save, saved, type, type Dialog } from "./m5-review-screen";
import { menuItem } from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-review-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetReview((code) => new ApiError(code as "NOT_FOUND", "x"));
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(async () => {
  toast.dismiss();
  await i18n.changeLanguage("es-CL");
});

const CREATE = "Crear un movimiento nuevo";
const MERGE = "Unir con uno que ya existe";
const SKIP = "Omitir esta fila";
const TRANSFER = "Es una transferencia";
const PAYMENT = "Es el pago de la tarjeta";

/** One row on «Todas», open. */
async function opened(over: Partial<Row>, text = "LINEA") {
  load([row(9, text, over)]);
  await openTable("?filter=all");
  return openRow(text);
}
/** Qué hacer's answers, as read. */
const answers = (d: Dialog) => within(d.getByRole("radiogroup", { name: "Qué hacer" })).getAllByRole("radio");
const nothingMarked = (d: Dialog) => answers(d).forEach((r) => expect(r).not.toBeChecked());
const reads = (d: Dialog, ...parts: (string | RegExp)[]) => {
  const box = screen.getByRole("dialog");
  expect(d.getByRole("radiogroup", { name: "Qué hacer" })).toBeInTheDocument();
  for (const part of parts) expect(box).toHaveTextContent(part);
};

describe("C14: opening a row", () => {
  it("shows Rust's options in its order with its choice, and sends only what changed", async () => {
    const d = await opened({ options: ["create", "transfer", "skip"] });
    reads(d, "2 dic 2026", "−$8.500", "Visa Hogar");
    expect(answers(d)).toHaveLength(3);
    expect(option(d, CREATE)).toBeChecked();
    await focused(() => option(d, CREATE));
    expect(d.getByLabelText("Descripción")).toHaveValue("LINEA");
    type(d, "Nota", "para el asado");
    save(d);
    await dialogGone();
    expect(patch()).toEqual({ batchId: ID, rows: { type: "ids", ids: ["r-9"] }, patch: { memo: "para el asado" } });
  });

  it("marks nothing on a doubtful row, and the fields follow the option", async () => {
    load([doubtful(9, "FARMACIA SUR")]);
    await openTable();
    const d = await openRow("FARMACIA SUR");
    nothingMarked(d);
    expect(d.queryByLabelText("Nota")).not.toBeInTheDocument();
    choose(d, CREATE);
    for (const label of ["Descripción", "Nota", "Estado"]) expect(d.getByLabelText(label)).toBeInTheDocument();
    choose(d, MERGE);
    expect(d.queryByLabelText("Nota")).not.toBeInTheDocument();
    expect(d.getByText("Se conserva el movimiento que ya tienes; solo pasa a Liquidado.")).toBeInTheDocument();
  });

  it("opens with a click too, and cancelled returns to the row with nothing sent", async () => {
    load([row(9, "CINE")]);
    await openTable();
    const el = await rowOf("CINE");
    fireEvent.click(screen.getByText("CINE"));
    const d = within(await screen.findByRole("dialog", { name: "CINE" }));
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => el);
    expect(api.import.updateRows).not.toHaveBeenCalled();
  });

  it("titles with the file's text, whatever the user wrote", async () => {
    load([row(9, "COMPRA 1234", { description: "Regalo" })]);
    await openTable();
    const d = await openRow("COMPRA 1234");
    expect(d.getByLabelText("Descripción")).toHaveValue("Regalo");
  });
});

describe("C15: something missing", () => {
  it("asks for an option, for which one, for an account and for a category", async () => {
    load([doubtful(9, "FARMACIA SUR", { categoryId: null, categorySource: null })]);
    await openTable();
    const d = await openRow("FARMACIA SUR");
    save(d);
    expect(await d.findByText("Elige qué hacer.")).toBeInTheDocument();
    await focused(() => answers(d)[0]!);
    choose(d, MERGE);
    save(d);
    expect(await d.findByText("Elige con cuál unir.")).toBeInTheDocument();
    choose(d, TRANSFER);
    save(d);
    expect(await d.findByText("Elige una cuenta.")).toBeInTheDocument();
    await focused(() => d.getByLabelText("Otra cuenta"));
    choose(d, CREATE);
    save(d);
    expect(await d.findByText("Elige una categoría.")).toBeInTheDocument();
    await focused(() => d.getByRole("combobox", { name: "Categoría" }));
    expect(api.import.updateRows).not.toHaveBeenCalled();
  });

  it("shows Rust's refusal under the field it names, and keeps what was typed", async () => {
    const d = await opened({});
    api.import.updateRows.mockRejectedValueOnce(new ApiError("VALIDATION", "developer message", { memo: "errors.field.tooLong" }));
    type(d, "Nota", "larga");
    save(d);
    await waitFor(() => expect(d.getByLabelText("Nota")).toHaveAttribute("aria-invalid", "true"));
    expect(d.getByLabelText("Nota")).toHaveValue("larga");
    await focused(() => d.getByLabelText("Nota"));
    expect(screen.queryByText("developer message")).not.toBeInTheDocument();
  });
});

describe("C16: one after another", () => {
  const NEXT = "Guardar y ver la siguiente";
  it("goes to the next unresolved row, back to the start, and ends with none", async () => {
    load([bare(9, "UNO"), row(10, "LISTA"), bare(11, "DOS")]);
    await openTable();
    let d = await openRow("DOS");
    await pickCategory(d, "Ropa");
    fireEvent.click(d.getByRole("button", { name: NEXT }));
    await screen.findByRole("dialog", { name: "UNO" });
    d = within(screen.getByRole("dialog", { name: "UNO" }));
    await focused(() => d.getByRole("heading", { name: "UNO" }));
    expect(d.queryByRole("button", { name: NEXT })).not.toBeInTheDocument();
    await pickCategory(d, "Salud");
    save(d);
    await dialogGone();
    await saved(2);
    expect(patch()).toMatchObject({ rows: { ids: ["r-9"] }, patch: { categoryId: "c-health" } });
    await focused(() => screen.getByRole("button", { name: "Importar 3 en Visa Hogar" }));
  });

  it("«Guardar» returns to the row, or to its neighbour when the filter lets it go", async () => {
    load([bare(9, "UNO"), bare(10, "DOS"), bare(11, "TRES")]);
    await openTable();
    const d = await openRow("DOS");
    await pickCategory(d, "Ropa");
    save(d);
    await dialogGone();
    await waitFor(() => expect(within(screen.getByRole("treegrid")).queryByText("DOS")).not.toBeInTheDocument());
    await focused(() => screen.getByText("TRES").closest<HTMLElement>('[role="row"]')!);
  });
});

describe("C17: duplicates", () => {
  it("lists them best first with their score, and joins the one chosen", async () => {
    load([doubtful(9, "FARMACIA SUR")]);
    await openTable();
    const d = await openRow("FARMACIA SUR");
    choose(d, MERGE);
    const [best, other] = [d.getByRole("radio", { name: /Farmacia/ }), d.getByRole("radio", { name: /Remedios/ })];
    expect(best.compareDocumentPosition(other) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    reads(d, "78 de 100", "70 de 100", "Salud", "8 dic", "7 dic");
    fireEvent.click(other);
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ choice: { type: "merge", entryId: "e-2" } });
  });

  it.each([
    [{ takenByDate: "2026-12-03" }, /Ya lo usa la fila del 3 dic.*\./],
    [{ isUsedByAnotherReview: true }, "Ya lo usa otra revisión abierta."],
    [{ isUsedByEarlierImport: true }, "Ya lo usa una importación anterior."],
  ])("one already used can't be chosen: %o", async (over, reason) => {
    load([doubtful(9, "FARMACIA SUR", { candidates: [candidate({ entryId: "e-1", description: "Usada", ...over }), candidate({ entryId: "e-2", description: "Libre" })] })]);
    await openTable();
    const d = await openRow("FARMACIA SUR");
    choose(d, MERGE);
    const used = d.getByRole("radio", { name: /Usada/ });
    expect(used).toHaveAttribute("aria-disabled", "true");
    expect(d.getByText(reason)).toBeInTheDocument();
    fireEvent.click(used);
    expect(used).not.toBeChecked();
    fireEvent.click(d.getByRole("radio", { name: /Libre/ }));
    expect(d.getByRole("radio", { name: /Libre/ })).toBeChecked();
  });
});

describe("C17: every match is taken, so Rust doesn't offer to join it", () => {
  const taken = { takenByDate: "2026-12-03" };
  const [again, reason] = [{ decision: "pending", pendingReason: "choose_match" } as const, /^Ya lo usa la fila del 3 dic/];
  it.each<[string, Partial<Row>, RegExp[]]>([
    ["duplicates", { options: ["create", "transfer", "skip"], candidates: [candidate({ description: "Usada", ...taken }), candidate({ entryId: "e-2", description: "Otra", ...taken })] }, [/Usada/, /Otra/]],
    ["one to convert", { options: ["create", "transfer", "skip"], candidates: [candidate({ kind: "convertible", description: "Usada", ...taken })] }, [/Usada/]],
    ["a cuota", { installment: { number: 3, total: 12 }, options: ["installment_rest", "skip"], candidates: [candidate({ kind: "installment", entryId: null, installmentId: "i-3", installment: { number: 3, total: 12 }, description: "Usada", ...taken })] }, [/Usada/]],
  ])("%s are still listed, with the reason", async (_, over, names) => {
    const d = await opened({ ...again, ...over });
    for (const name of names) {
      const el = option(d, name);
      expect(el).toHaveAttribute("aria-disabled", "true");
      expect(el).toHaveAccessibleDescription(reason);
      fireEvent.click(el);
      expect(el).not.toBeChecked();
    }
    nothingMarked(d);
  });

  it("one still free is listed once, under its option", async () => {
    const d = await opened({ ...again, options: ["create", "merge", "transfer", "skip"], candidates: [candidate({ description: "Usada", ...taken }), candidate({ entryId: "e-2", description: "Libre" })] });
    expect(d.queryByRole("radio", { name: /Usada/ })).not.toBeInTheDocument();
    choose(d, MERGE);
    expect(d.getAllByRole("radio", { name: /Usada/ })).toHaveLength(1);
  });
});

describe("C18: transfers", () => {
  it("offers live accounts of the same currency, never this one", async () => {
    const d = await opened({ decision: "pending", pendingReason: "account_missing", categoryId: null, categorySource: null });
    choose(d, TRANSFER);
    const list = within(d.getByLabelText("Otra cuenta"));
    expect(list.getByRole("option", { name: "Ahorro casa" })).toBeInTheDocument();
    for (const name of ["Dólares", "Cuenta antigua", "Por cobrar", "Visa Hogar"]) expect(list.queryByRole("option", { name })).not.toBeInTheDocument();
    pickNative(d, "Otra cuenta", "Ahorro casa");
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ choice: { type: "transfer", accountId: "a-save" } });
  });

  it("names the other side it found, and sends its row", async () => {
    const other = candidate({ kind: "staged_row", entryId: null, rowId: "x-1", accountId: "a-save", fileName: "ahorro.csv", date: "2026-12-05" });
    const d = await opened({ decision: "pending", pendingReason: "choose_match", options: ["create", "transfer", "skip"], candidates: [other] });
    choose(d, TRANSFER);
    const side = d.queryByRole("radio", { name: /Con Ahorro casa, 5 dic/ });
    reads(d, /Con Ahorro casa, 5 dic/, "ahorro.csv");
    if (side) fireEvent.click(side);
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ choice: { type: "transfer", accountId: "a-save", rowId: "x-1" } });
  });

  it("warns before converting a recorded expense", async () => {
    const d = await opened({ decision: "pending", pendingReason: "choose_match", options: ["create", "convert", "transfer", "skip"], candidates: [candidate({ kind: "convertible", description: "Ahorro dic", accountId: "a-save", amount: clp("−$8.500") })] });
    nothingMarked(d);
    choose(d, "Convertir en transferencia");
    reads(d, /«Ahorro dic» del 8 dic.* deja de ser un gasto\. Si deshaces la importación, vuelve a como estaba\./);
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ choice: { type: "convert", entryId: "e-1" } });
  });

  it.each([
    ["shared", "es un gasto compartido."],
    ["refund", "es una devolución."],
    ["installment_purchase", "es una compra en cuotas."],
    ["reconciled", "está conciliado."],
    ["pays_recurring", "paga un recurrente."],
  ] as const)("says why one can't be converted: %s", async (reason, text) => {
    const d = await opened({ decision: "pending", pendingReason: "choose_match", candidates: [candidate({ kind: "not_convertible", notConvertibleReason: reason })] });
    reads(d, `No se puede convertir en transferencia: ${text}`);
    expect(d.queryByRole("radio", { name: "Convertir en transferencia" })).not.toBeInTheDocument();
  });

  it("says that a transfer to the partner doesn't settle anything, and only then", async () => {
    const boot = (await api.app.bootstrap()) as { members: unknown[] };
    api.app.bootstrap.mockResolvedValue({ ...boot, members: [...boot.members, { id: "m-2", displayName: "Pareja Prueba", color: null }] });
    const all = (await api.account.list({ includeArchived: true })) as { account: { id: string; name: string } }[];
    const partner = { ...all[2]!, account: { ...all[2]!.account, id: "a-partner", name: "Cuenta pareja", ownerMemberId: "m-2" } };
    api.account.list.mockResolvedValue([...all.slice(0, 7), partner]);
    const d = await opened({});
    const text = "No salda cuentas entre ustedes; para eso está Liquidar cuentas.";
    choose(d, TRANSFER);
    pickNative(d, "Otra cuenta", "Ahorro casa");
    expect(d.queryByText(text)).not.toBeInTheDocument();
    pickNative(d, "Otra cuenta", "Cuenta pareja");
    expect(await d.findByText(text)).toBeInTheDocument();
  });
});

describe("C19: a card's lines", () => {
  const purchase = candidate({ kind: "installment", installmentId: "i-3", installment: { number: 3, total: 12 }, description: "Televisor" });
  const whole = candidate({ kind: "whole_purchase", description: "Refrigerador", amount: clp("$600.000"), date: "2026-11-30" });
  const first = { installment: { number: 1, total: 12 }, cashPrice: clp("$102.000") };
  const later = { restCount: 10, installment: { number: 3, total: 12 }, cashPrice: clp("$85.000") };

  it("a cuota already recorded writes nothing", async () => {
    const d = await opened({ ...later, decision: "installment_known", installmentId: "i-3", options: ["installment_known", "installment_rest", "in_opening_balance", "skip"], candidates: [purchase] });
    expect(option(d, /^Ya registrada: Televisor, cuota 3 de 12\. No se escribe nada\.$/)).toBeChecked();
    expect(d.queryByLabelText("Precio al contado")).not.toBeInTheDocument();
  });

  it("a first cuota creates the purchase, with its price and its month only when needed", async () => {
    const known = await opened({ ...first, decision: "installment_purchase", options: ["installment_purchase", "skip"] });
    expect(option(known, "Crear la compra en 12 cuotas")).toBeChecked();
    expect((known.getByLabelText("Precio al contado") as HTMLInputElement).value).toMatch(/102\.000/);
    expect(known.queryByLabelText("Primera cuota")).not.toBeInTheDocument();
    expect(known.queryByRole("combobox", { name: "Categoría de intereses" })).not.toBeInTheDocument();
  });

  it("asks for the month and for the interest's category when Rust does", async () => {
    const d = await opened({ ...first, decision: "pending", pendingReason: "first_due_missing", needsFirstDueMonth: true, hasInterest: true, options: ["installment_purchase", "skip"] });
    if (!option(d, "Crear la compra en 12 cuotas").checked) choose(d, "Crear la compra en 12 cuotas");
    save(d);
    expect(await d.findByText("Elige el mes de la primera cuota.")).toBeInTheDocument();
    type(d, "Primera cuota", "2027-01");
    await pickCategory(d, "Salud", "Categoría de intereses");
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ firstDueMonth: "2027-01", interestCategoryId: "c-health" });
  });

  it.each([
    ["cleared, with no category", "", null],
    ["raised, with one saved", "$102.000", "c-health"],
  ])("a price %s, asks for no interest until Rust has seen it", async (_, price, interestCategoryId) => {
    const pending = interestCategoryId ? {} : ({ decision: "pending", pendingReason: "category_missing" } as const);
    const d = await opened({ ...first, cashPrice: clp("$60.000"), hasInterest: true, decision: "installment_purchase", options: ["installment_purchase", "skip"], interestCategoryId, ...pending });
    expect(d.getByRole("combobox", { name: "Categoría de intereses" })).toBeInTheDocument();
    if (!interestCategoryId) await pickCategory(d, "Salud", "Categoría de intereses");
    type(d, "Precio al contado", price);
    expect(d.queryByRole("combobox", { name: "Categoría de intereses" })).not.toBeInTheDocument();
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ cashPrice: price });
  });

  it("a later cuota of an unknown purchase marks nothing", async () => {
    const d = await opened({ ...later, decision: "pending", pendingReason: "choose_installment", options: ["installment_rest", "in_opening_balance", "skip"] });
    nothingMarked(d);
    choose(d, "Crear las 10 cuotas que faltan");
    reads(d, "En Mr Krabs se cuentan desde la 1: «1 de 10».");
    choose(d, /^Ya está en el saldo inicial/);
    reads(d, "No se escribe nada.");
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ choice: { type: "in_opening_balance" } });
  });

  it.each([
    [first, ["installment_purchase", "skip"], /Parece la primera cuota de «Refrigerador» \(\$600\.000, 30 nov.*\), que ya registraste como un solo gasto\. Si creas la compra, se contará dos veces\./],
    [later, ["installment_rest", "in_opening_balance", "skip"], /Parece la cuota 3 de «Refrigerador» \(\$600\.000, 30 nov.*\), que ya registraste como un solo gasto\. Si creas las cuotas que faltan, se contarán dos veces\./],
  ] as const)("warns when the purchase was recorded as one expense", async (over, options, text) => {
    const d = await opened({ ...over, decision: "pending", pendingReason: "choose_match", options: [...options], candidates: [whole] });
    nothingMarked(d);
    reads(d, text);
  });

  it("the card's payment asks for the account that paid", async () => {
    const d = await opened({ amount: clp("$250.000"), categoryId: null, categorySource: null, decision: "pending", pendingReason: "account_missing" });
    choose(d, PAYMENT);
    save(d);
    expect(await d.findByText("Elige una cuenta.")).toBeInTheDocument();
    pickNative(d, "Cuenta que pagó", "Ahorro casa");
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ choice: { type: "transfer", accountId: "a-save" } });
  });

  it("a charge that reads like the payment asks which it is", async () => {
    const d = await opened({ decision: "pending", pendingReason: "maybe_payment" });
    nothingMarked(d);
    reads(d, "Puede ser el pago de la tarjeta: el archivo lo trae como un cargo.");
    expect(option(d, PAYMENT)).toBeInTheDocument();
    choose(d, "Es una compra");
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ choice: { type: "create" } });
  });
});

describe("C20: recurring items and refunds", () => {
  it("offers to mark the item as paid, or not", async () => {
    const item = candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1", description: "Arriendo", date: "2026-12-05", score: null });
    const d = await opened({ recurringRuleId: "rec-1", candidates: [item] });
    expect(option(d, /^Registrar y marcar como pagado: Arriendo, 5 dic/)).toBeChecked();
    choose(d, CREATE);
    save(d);
    await dialogGone();
    const { choice } = patch().patch as { choice: { type: string; recurringRuleId?: string | null } };
    expect([choice.type, choice.recurringRuleId ?? null]).toEqual(["create", null]);
  });

  describe("the category on screen is the one recorded", () => {
    // Rust gives the row the item's category, unless the user chose the row's.
    const item = candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1", description: "Arriendo", categoryId: "c-pharma", score: null });
    const pays = { recurringRuleId: "rec-1", categoryId: "c-pharma", categorySource: null, candidates: [item] };
    const PAY = /^Registrar y marcar como pagado: Arriendo/;
    const sends = async (d: Dialog, shown: string, categoryId?: string) => {
      expect(d.getByRole("combobox", { name: "Categoría" })).toHaveTextContent(shown);
      save(d);
      await dialogGone();
      expect((patch().patch as { categoryId?: string }).categoryId).toBe(categoryId);
    };

    it("leaving the item sends it: Rust would go back to the row's own", async () => {
      const d = await opened(pays);
      choose(d, CREATE);
      await sends(d, "Farmacia", "c-pharma");
    });
    it("taking the item shows the item's, which Rust gives", async () => {
      const d = await opened({ candidates: [item] });
      choose(d, PAY);
      await sends(d, "Farmacia");
    });
    it("taking it and thinking better shows the row's own again", async () => {
      const d = await opened({ candidates: [item] });
      choose(d, PAY);
      choose(d, CREATE);
      type(d, "Nota", "regalo");
      await sends(d, "Supermercado");
    });
    it("one the user chose stays with either answer", async () => {
      const d = await opened({ candidates: [item] });
      await pickCategory(d, "Ropa");
      choose(d, PAY);
      await sends(d, "Ropa", "c-clothes");
    });
    it("the one taken from the item stays Rust's, though the item has another by now", async () => {
      const d = await opened({ ...pays, categoryId: "c-clothes" });
      type(d, "Nota", "regalo");
      await sends(d, "Ropa");
    });
    it("one chosen before stays too, and isn't sent again", async () => {
      const d = await opened({ candidates: [item], categoryId: "c-clothes", categorySource: "user" });
      choose(d, PAY);
      await sends(d, "Ropa");
    });
  });

  it("money coming in with an expense category is a refund, and says so", async () => {
    const d = await opened({ amount: clp("$12.000"), categoryId: null, categorySource: null, decision: "pending", pendingReason: "category_missing" });
    if (!option(d, CREATE).checked) choose(d, CREATE);
    expect(d.queryByText("Se registra como devolución.")).not.toBeInTheDocument();
    fireEvent.click(d.getByRole("combobox", { name: "Categoría" }));
    const list = within(await screen.findByRole("listbox"));
    const [income, expense] = [list.getByRole("option", { name: "Sueldo" }), list.getByRole("option", { name: "Ropa" })];
    expect(income.compareDocumentPosition(expense) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(list.getByText("Devolución de un gasto")).toBeInTheDocument();
    fireEvent.click(expense);
    expect(await d.findByText("Se registra como devolución.")).toBeInTheDocument();
  });

  it("money going out lists expense categories only", async () => {
    const d = await opened({});
    fireEvent.click(d.getByRole("combobox", { name: "Categoría" }));
    const list = within(await screen.findByRole("listbox"));
    expect(list.getByRole("option", { name: "Ropa" })).toBeInTheDocument();
    expect(list.queryByRole("option", { name: "Sueldo" })).not.toBeInTheDocument();
  });
});

describe("C21: a cell that failed, and what a file can say", () => {
  it("gives the reason and the cell, and only Rust's options", async () => {
    load([unread(11, "FARMACIA SUR")]);
    await openTable();
    const d = await openRow("FARMACIA SUR");
    reads(d, "Fila 11 del archivo: la fecha no se entiende");
    expect(d.getByText("ayer")).toHaveClass("font-mono");
    expect(answers(d)).toHaveLength(1);
    choose(d, SKIP);
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ choice: { type: "skip" } });
  });

  it("never reads the file's text as markup or a link, nor logs it", async () => {
    const said = (["log", "info", "warn", "error", "debug"] as const).map((m) => vi.spyOn(console, m).mockImplementation(() => {}));
    const text = '<img src=x onerror="alert(1)"> https://malo.test/{{t}}';
    load([unread(11, text, { issues: [{ code: "date_unreadable", field: "date", cell: "<b>=HYPERLINK(1)</b>", isCharge: null, isCorrected: false }] })]);
    await openTable();
    const d = await openRow(text);
    expect(d.getByText("<b>=HYPERLINK(1)</b>")).toBeInTheDocument();
    expect(document.querySelector('img[src="x"], a[href*="malo.test"]')).toBeNull();
    api.import.updateRows.mockRejectedValueOnce(new ApiError("INTERNAL", text));
    choose(d, SKIP);
    save(d);
    await saved();
    await act(() => new Promise((r) => setTimeout(r, 0)));
    const logged = JSON.stringify(said.flatMap((s) => s.mock.calls), (_, v: unknown) => (v instanceof Error ? v.message : v));
    said.forEach((s) => s.mockRestore());
    expect(logged).not.toMatch(/malo\.test|HYPERLINK/);
  });
});

describe("C22: the row's menu", () => {
  it("omits a row and brings it back", async () => {
    load([row(9, "CINE")]);
    await openTable();
    fireEvent.click(await menuItem("CINE", "Omitir"));
    await saved();
    expect(patch().patch).toEqual({ choice: { type: "skip" } });
    await waitFor(async () => expect(await rowOf("CINE")).toHaveTextContent("Omitir"));
    await focused(() => screen.getByText("CINE").closest<HTMLElement>('[role="row"]')!);
    fireEvent.click(await menuItem("CINE", "No omitir"));
    await saved(2);
    expect(patch().patch).toEqual({ choice: { type: "restore" } });
  });

  it("brings back a closing line, and never one of $0", async () => {
    load([
      row(9, "TOTAL", { decision: "skip", isNotMovement: true, canRestore: true, amount: null, date: null, options: ["skip"] }),
      row(10, "COMISION", { decision: "skip", isNotMovement: true, canRestore: false, amount: clp("$0"), options: ["skip"] }),
    ]);
    await openTable("?filter=all");
    expect(await menuItem("TOTAL", "No omitir")).toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    for (const text of ["TOTAL", "COMISION"]) expect(await rowOf(text)).toHaveTextContent("No parece un movimiento.");
    const trigger = screen.queryByRole("button", { name: "Más acciones para COMISION" });
    if (trigger) {
      trigger.focus();
      fireEvent.keyDown(trigger, { key: "Enter" });
    }
    expect(screen.queryByRole("menuitem", { name: "No omitir" })).not.toBeInTheDocument();
  });
});
