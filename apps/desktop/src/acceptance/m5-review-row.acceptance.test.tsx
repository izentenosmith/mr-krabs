// REQ-516, criteria 14–22 of `.workflow/brief.md` (U2): deciding one row (pages/importar.md "Reviewing one row").
import { act, fireEvent, screen, waitFor, within } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, bare, candidate, clp, doubtful, ID, load, resetReview, row, unread, type Row } from "./m5-review-fixtures";
import { choose, dialog, dialogGone, focused, openRow, openTable, option, patch, pickCategory, pickNative, rowOf, save, saved, type, type Dialog } from "./m5-review-screen";
import { menuItem } from "./m5-import-screen";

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

it("C17: a text that turns the reading direction turns nothing beside it", async () => {
  const turned = candidate({ description: "Farmacia\u202e \u2069\u202eInventada" });
  const d = await opened({ decision: "merge", matchedEntryId: "e-1", options: ["create", "merge", "skip"], candidates: [turned] });
  expect(option(d, /Farmacia Inventada · Salud · −\$8\.500/)).toBeChecked();
  expect(document.body.textContent).not.toMatch(/[\u202a-\u202e\u2066-\u2069]/);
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
    ["owner_only", "está en una cuenta que no se comparte completa contigo."],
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
    const d = await opened({ ...first, cashPrice: clp("$60.000"), decision: "pending", pendingReason: "first_due_missing", needsFirstDueMonth: true, hasInterest: true, options: ["installment_purchase", "skip"] });
    if (!option(d, "Crear la compra en 12 cuotas").checked) choose(d, "Crear la compra en 12 cuotas");
    save(d);
    expect(await d.findByText("Elige el mes de la primera cuota.")).toBeInTheDocument();
    // Not a month field: the Mac's web view draws one as plain text.
    const months = within(d.getByRole("combobox", { name: "Primera cuota" })).getAllByRole("option");
    expect(months.map((o) => o.textContent)).toEqual(expect.arrayContaining(["Elige…", "Diciembre 2026", "Enero 2027", "Diciembre 2027"]));
    expect(months).toHaveLength(14);
    pickNative(d, "Primera cuota", "Enero 2027");
    await pickCategory(d, "Salud", "Categoría de intereses");
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ firstDueMonth: "2027-01", interestCategoryId: "c-health" });
  });

  it("asks for the month of the line's own cuota when it is a later one, in both languages", async () => {
    const d = await opened({ ...later, decision: "pending", pendingReason: "first_due_missing", needsFirstDueMonth: true, options: ["installment_rest", "skip"] });
    expect(option(d, "Crear las 10 cuotas que faltan")).toBeChecked();
    save(d);
    expect(await d.findByText("Elige el mes de la cuota 3.")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Mes de la cuota 3" })).toBeInvalid();
    expect(d.queryByText(/primera cuota/i)).not.toBeInTheDocument();
    await act(async () => void (await i18n.changeLanguage("en")));
    fireEvent.click(d.getByRole("button", { name: "Save" }));
    expect(await d.findByText("Choose the month of installment 3.")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Month of installment 3" })).toBeInTheDocument();
    expect(document.body).toHaveTextContent("Month of installment 3 missing");
  });

  it.each([
    [1, "installment_purchase", "Diciembre 2027", 13],
    [3, "installment_rest", "Febrero 2028", 15],
    [20, "installment_rest", "Julio 2029", 32],
  ] as const)("offers twelve months and one more for each cuota up to number %i", async (number, decision, last, count) => {
    const d = await opened({ installment: { number, total: 24 }, restCount: 25 - number, decision, needsFirstDueMonth: true, options: [decision, "skip"] });
    const months = within(d.getByRole("combobox", { name: number === 1 ? "Primera cuota" : `Mes de la cuota ${number}` })).getAllByRole("option").slice(1);
    expect([months[0]?.textContent, months.at(-1)?.textContent, months.length]).toEqual(["Diciembre 2026", last, count]);
  });

  it("keeps a month already chosen, however late", async () => {
    const d = await opened({ ...first, decision: "installment_purchase", needsFirstDueMonth: true, firstDueMonth: "2029-03", options: ["installment_purchase", "skip"] });
    expect(d.getByRole("combobox", { name: "Primera cuota" })).toHaveDisplayValue("Marzo 2029");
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
    const d = await opened({ amount: clp("+$250.000"), categoryId: null, categorySource: null, decision: "pending", pendingReason: "account_missing" });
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

  it("and keeps its two answers once it is saved", async () => {
    const d = await opened({ mayBePayment: true, decision: "transfer", transferAccountId: "a-save" });
    expect(option(d, PAYMENT)).toBeChecked();
    expect(option(d, "Es una compra")).toBeInTheDocument();
    expect(d.getByRole("combobox", { name: "Cuenta que pagó" })).toHaveDisplayValue("Ahorro casa");
    expect(d.queryByText(/^Puede ser el pago de la tarjeta/)).toBeNull();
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
    const d = await opened({ amount: clp("+$12.000"), categoryId: null, categorySource: null, decision: "pending", pendingReason: "category_missing" });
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

describe("C14, C15: what was archived or taken meanwhile, and what each answer sends", () => {
  const refuse = (path: string, key: string, code = "VALIDATION") => new ApiError(code as "VALIDATION", "developer message", { [path]: `errors.field.${key}` });
  const salary = candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1", description: "Sueldo", categoryId: "c-salary", score: null });
  const cuotas = { installment: { number: 1, total: 12 }, cashPrice: clp("$60.000"), decision: "installment_purchase", options: ["installment_purchase", "skip"] } as const;

  it("an archived category or interest category is asked for again", async () => {
    const d = await opened({ ...cuotas, options: ["installment_purchase", "skip"], decision: "pending", pendingReason: "category_missing", hasInterest: true, categoryId: "c-old", interestCategoryId: "c-old" });
    save(d);
    await waitFor(() => expect(d.getAllByText("Elige una categoría.")).toHaveLength(2));
    expect(d.getByRole("combobox", { name: "Categoría de intereses" })).toHaveAttribute("aria-invalid", "true");
    await pickCategory(d, "Ropa");
    await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
    await pickCategory(d, "Salud", "Categoría de intereses");
    save(d);
    await dialogGone();
    expect(patch().patch).toMatchObject({ interestCategoryId: "c-health" });
  });

  it("so is a transfer's archived account", async () => {
    const d = await opened({ decision: "pending", pendingReason: "account_missing", transferAccountId: "a-old" });
    save(d);
    expect(await d.findByText("Elige una cuenta.")).toBeInTheDocument();
    await focused(() => d.getByLabelText("Otra cuenta"));
    expect(api.import.updateRows).not.toHaveBeenCalled();
  });

  it("a refund pays no item: under it only income is offered, and one already there is refused", async () => {
    const d = await opened({ amount: clp("+$9.000"), categoryId: "c-food", categorySource: "user", candidates: [salary] });
    choose(d, /^Registrar y marcar como pagado: Sueldo/);
    save(d);
    expect(await d.findByText("Elige una categoría.")).toBeInTheDocument();
    fireEvent.click(d.getByRole("combobox", { name: "Categoría" }));
    const list = within(await screen.findByRole("listbox"));
    expect(list.getByRole("option", { name: "Sueldo" })).toBeInTheDocument();
    expect(list.queryByRole("option", { name: "Ropa" })).not.toBeInTheDocument();
    fireEvent.click(list.getByRole("option", { name: "Sueldo" }));
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ choice: { type: "create", recurringRuleId: "rec-1" }, categoryId: "c-salary" });
  });

  it("a refused group is invalid, and focus goes to the first that can be chosen", async () => {
    const d = await opened(doubtful(9, "LINEA", { candidates: [candidate({ takenByDate: "2026-12-02" }), candidate({ entryId: "e-2", description: "Remedios" }), candidate({ entryId: "e-3", description: "Vitaminas" })] }));
    save(d);
    await waitFor(() => expect(d.getByRole("radiogroup", { name: "Qué hacer" })).toHaveAttribute("aria-invalid", "true"));
    choose(d, MERGE);
    expect(d.getByRole("radiogroup", { name: "Qué hacer" })).not.toHaveAttribute("aria-invalid");
    save(d);
    await d.findByText("Elige con cuál unir.");
    expect(d.getByRole("radiogroup", { name: MERGE })).toHaveAttribute("aria-invalid", "true");
    await focused(() => option(d, /Remedios/));
  });

  it("lists both failed cells of a line with charge and credit", async () => {
    const errors = vi.spyOn(console, "error").mockImplementation(() => {});
    const issue = (cell: string) => ({ code: "both_amounts" as const, field: "amount" as const, cell, isCharge: null, isCorrected: false });
    const d = await opened({ amount: null, decision: "pending", options: ["skip"], issues: [issue("1.500"), issue("2.700")] });
    for (const cell of ["1.500", "2.700"]) expect(d.getByText(cell)).toBeInTheDocument();
    const said = errors.mock.calls.length;
    errors.mockRestore();
    expect(said).toBe(0);
  });

  it.each<[string, Partial<Row>, string, string]>([
    ["a match", doubtful(9, "LINEA"), "choice.entryId", MERGE],
    ["the other side", { options: ["create", "transfer", "skip"], candidates: [candidate({ kind: "staged_row", entryId: null, rowId: "x-1", accountId: "a-save", fileName: "ahorro.csv" })] }, "choice.rowId", TRANSFER],
    ["a cuota", { installment: { number: 3, total: 12 }, decision: "pending", pendingReason: "choose_installment", options: ["installment_known", "skip"], candidates: [candidate({ kind: "installment", entryId: null, installmentId: "i-3", description: "Televisor" })] }, "choice.installmentId", "Qué hacer"],
    ["an item", { candidates: [salary] }, "choice.recurringRuleId", "Qué hacer"],
  ])("%s taken meanwhile says so in its own group, with the review still open", async (_, over, path, group) => {
    const d = await opened(over);
    if (path === "choice.entryId") {
      choose(d, MERGE);
      choose(d, /Remedios/);
    } else if (path === "choice.rowId") {
      choose(d, TRANSFER);
      choose(d, /ahorro\.csv/);
    } else choose(d, path === "choice.installmentId" ? /^Ya registrada/ : /^Registrar y marcar como pagado/);
    api.import.updateRows.mockRejectedValueOnce(refuse(path, "notFound", "NOT_FOUND"));
    save(d);
    await waitFor(() => expect(d.getByRole("radiogroup", { name: group })).toHaveAccessibleDescription("Ya no existe; elige otra opción"));
  });

  it("a refused account and a refused option say so too", async () => {
    const d = await opened({});
    choose(d, TRANSFER);
    pickNative(d, "Otra cuenta", "Ahorro casa");
    api.import.updateRows.mockRejectedValueOnce(refuse("choice.accountId", "currencyMismatch"));
    save(d);
    await waitFor(() => expect(d.getByLabelText("Otra cuenta")).toHaveAccessibleDescription("No coincide con la moneda de la cuenta"));
    api.import.updateRows.mockRejectedValueOnce(refuse("choice", "notAllowed"));
    save(d);
    await waitFor(() => expect(d.getByRole("radiogroup", { name: "Qué hacer" })).toHaveAccessibleDescription("Esta opción no está permitida aquí; elige otra"));
  });

  it("sends the description and the state as the user left them", async () => {
    const d = await opened({});
    type(d, "Descripción", "Regalo");
    pickNative(d, "Estado", "Pendiente");
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ description: "Regalo", status: "pending" });
  });

  it("sends the price, the item and the cuota chosen", async () => {
    const price = await opened({ ...cuotas, options: ["installment_purchase", "skip"] });
    type(price, "Precio al contado", "$55.000");
    save(price);
    await dialogGone();
    expect(patch().patch).toEqual({ cashPrice: "$55.000" });
  });
  it("sends the item chosen", async () => {
    const d = await opened({ categorySource: "user", candidates: [{ ...salary, description: "Arriendo", categoryId: null }] });
    choose(d, /^Registrar y marcar como pagado: Arriendo/);
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ choice: { type: "create", recurringRuleId: "rec-1" } });
  });
  it("sends the cuota chosen", async () => {
    const known = (id: string, description: string) => candidate({ kind: "installment", entryId: null, installmentId: id, description, installment: { number: 3, total: 12 } });
    const d = await opened({ installment: { number: 3, total: 12 }, decision: "pending", pendingReason: "choose_installment", options: ["installment_known", "skip"], candidates: [known("i-3", "Televisor"), known("i-8", "Lavadora")] });
    choose(d, /^Ya registrada: Lavadora/);
    save(d);
    await dialogGone();
    expect(patch().patch).toEqual({ choice: { type: "installment_known", installmentId: "i-8" } });
  });

  it("lists the options in Rust's order, whatever it is", async () => {
    const names = (d: Dialog) => answers(d).map((r) => (r as HTMLInputElement).labels![0]!.textContent);
    expect(names(await opened({ options: ["create", "transfer", "skip"] }))).toEqual([CREATE, TRANSFER, SKIP]);
  });
  it("and in another one", async () => {
    const d = await opened({ options: ["skip", "transfer", "create"] });
    expect(answers(d).map((r) => (r as HTMLInputElement).labels![0]!.textContent)).toEqual([SKIP, TRANSFER, CREATE]);
  });

  it.each<[string, Partial<Row>, string]>([
    ["an account", { decision: "pending", pendingReason: "account_missing" }, TRANSFER],
    ["a category", bare(9, "LINEA"), CREATE],
    ["a first month", { ...cuotas, options: ["installment_purchase", "skip"], decision: "pending", pendingReason: "first_due_missing", needsFirstDueMonth: true }, "Crear la compra en 12 cuotas"],
  ])("a row that only lacks %s opens with its option marked", async (_, over, name) => {
    expect(option(await opened(over), name)).toBeChecked();
  });

  it("«Guardar y ver la siguiente» finds one beyond the first 500", async () => {
    // The first page is all before this row.
    load([...Array.from({ length: 500 }, (_, i) => bare(i + 1, `FILA ${i + 1}`)), bare(501, "LEJOS"), bare(502, "MAS LEJOS")]);
    api.import.rows.mockClear();
    await openTable();
    const d = await openRow("FILA 1");
    // Rows 2 to 500 are resolved elsewhere: what is left is a page away.
    const real = api.import.rows.getMockImplementation()!;
    api.import.rows.mockImplementation((q: { filter: string; cursor?: string }) => (q.cursor ? real(q) : Promise.resolve({ items: [bare(1, "FILA 1")], nextCursor: "500" })) as unknown);
    fireEvent.click(d.getByRole("button", { name: "Guardar y ver la siguiente" }));
    expect(await d.findByText("Elige una categoría.")).toBeInTheDocument();
    await pickCategory(d, "Ropa");
    fireEvent.click(d.getByRole("button", { name: "Guardar y ver la siguiente" }));
    expect(await screen.findByRole("dialog", { name: "LEJOS" })).toBeInTheDocument();
  });

  it("«Guardar» returns to the same row when it stays", async () => {
    load([row(9, "UNO"), row(10, "DOS"), row(11, "TRES")]);
    await openTable();
    const d = await openRow("DOS");
    type(d, "Nota", "para el asado");
    save(d);
    await dialogGone();
    await focused(() => screen.getByText("DOS").closest<HTMLElement>('[role="row"]')!);
  });
});

it("C14: the category on screen goes with the choice of a row that had none to record", async () => {
  // Rust works it out again for such a row, and a rule may have changed since.
  load([doubtful(9, "FARMACIA", { decision: "merge", pendingReason: null, matchedEntryId: "e-1", categoryId: "c-food", categorySource: "rule", ruleId: "r-1" })]);
  await openTable();
  const d = await openRow("FARMACIA");
  choose(d, "Crear un movimiento nuevo");
  save(d);
  await saved();
  expect(patch().patch).toEqual({ choice: { type: "create" }, categoryId: "c-food" });
});

it("C16: a next one opened from another filter gives focus back to the row it came from", async () => {
  const transfer = { decision: "transfer", transferAccountId: "a-save" } as const;
  load([row(9, "PRIMERA", transfer), row(10, "SEGUNDA", transfer), row(11, "AHORRO", transfer), bare(12, "KIOSCO")]);
  await openTable("?filter=transfers");
  let d = await openRow("AHORRO");
  fireEvent.click(d.getByRole("button", { name: "Guardar y ver la siguiente" }));
  d = await dialog("KIOSCO");
  fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
  await dialogGone();
  const el = await rowOf("AHORRO");
  await waitFor(() => expect(el).toHaveFocus());
});

it("C15: a match taken since the dialog opened reads the rows again", async () => {
  load([doubtful(9, "FARMACIA")]);
  await openTable();
  const d = await openRow("FARMACIA");
  choose(d, MERGE);
  choose(d, /Farmacia/);
  const taken = [candidate({ entryId: "e-1", isUsedByAnotherReview: true }), candidate({ entryId: "e-2", description: "Remedios" })];
  load([doubtful(9, "FARMACIA", { candidates: taken })]);
  api.import.updateRows.mockRejectedValueOnce(new ApiError("NOT_FOUND", "x", { "choice.entryId": "errors.field.notFound" }));
  save(d);
  await waitFor(() => expect(screen.getByRole("dialog").querySelector('[aria-invalid="true"]')).toBeInTheDocument());
  fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
  await dialogGone();
  const again = await openRow("FARMACIA");
  choose(again, MERGE);
  expect(option(again, /Farmacia/)).toHaveAttribute("aria-disabled", "true");
});

it("C17, C18: no name turns the line it is in", async () => {
  const marked = (name: string) => `${name}\u202e`;
  const nodes = await api.category.tree({});
  api.category.tree.mockResolvedValue(nodes.map((n: { id: string; name: string }) => (n.id === "c-health" ? { ...n, name: marked("Salud") } : n)));
  const d = await opened({ decision: "merge", matchedEntryId: "e-1", options: ["create", "merge", "skip"], candidates: [candidate()] });
  await waitFor(() => expect(option(d, /Farmacia · Salud · −\$8\.500/)).toBeChecked());
});

it("C20: a row that pays an item says so once saved, with the item's category", async () => {
  const rent = candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1", description: "Arriendo", categoryId: "c-health", score: null });
  const d = await opened({ candidates: [rent] });
  choose(d, /^Registrar y marcar como pagado: Arriendo/);
  save(d);
  await dialogGone();
  const el = await rowOf("LINEA");
  await waitFor(() => expect(el).toHaveTextContent("Paga Arriendo"));
  expect(el).toHaveTextContent("Salud");
});

it("C16: giving focus back looks at each loaded row a few times at most", async () => {
  let looks = 0;
  const items = Array.from({ length: 500 }, (_, i) => Object.defineProperty(row(i + 1, `FILA ${i + 1}`), "id", { enumerable: true, get: () => (looks++, `r-${i + 1}`) }));
  load([row(1, "FILA 1")]);
  api.import.rows.mockResolvedValue({ items, nextCursor: null });
  await openTable("?filter=all");
  const d = await openRow("FILA 1");
  looks = 0;
  fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
  await dialogGone();
  await waitFor(() => expect(screen.getByText("FILA 1").closest('[role="row"]')).toHaveFocus());
  expect(looks).toBeLessThan(500 * 100);
});
