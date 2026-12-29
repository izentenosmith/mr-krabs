// REQ-516, criteria 27 to 29 of `.workflow/brief.md` (U2): correcting a row whose cell failed.
import { screen, fireEvent, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportDroppedField } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { api, candidate, clp, corrects, doubtful, load, resetReview, row, unread, type Row } from "./m5-review-fixtures";
import { choose, dialogGone, focused, openRow, openTable, option, patch, pickCategory, rowOf, save, saved, type, type Dialog } from "./m5-review-screen";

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

const issue = (field: "date" | "amount" | "installment", over: Partial<Row["issues"][number]> = {}): Row["issues"][number] => ({
  code: field === "date" ? "date_unreadable" : field === "amount" ? "amount_unreadable" : "installment_unreadable",
  field,
  cell: "??",
  isCharge: null,
  isCorrected: false,
  ...over,
});
const noAmount = (...issues: Row["issues"]) => unread(9, "KIOSCO", { date: "2026-12-02", amount: null, categoryId: null, categorySource: null, issues });
async function opened(...rows: Row[]) {
  load(rows);
  await openTable("?filter=all");
  await rowOf(rows[0]!.fileDescription);
  return openRow(rows[0]!.fileDescription);
}
const AGAIN = "Con este cambio hay que decidir de nuevo. Revisa qué hacer.";
const CHECK_PRICE = "Cambió el monto o el número de cuotas. Revisa el precio al contado.";
const status = (d: Dialog, text: string) => waitFor(() => expect(d.getByText(text).closest('[role="status"]')).not.toBeNull());

describe("C27: a bad row's dialog shows the field to fix", () => {
  it("a date: focus on it, asked for when empty, and sent alone", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    const field = d.getByLabelText("Fecha");
    await focused(() => field);
    expect(d.getByText("Fila 9 del archivo: la fecha no se entiende").compareDocumentPosition(field) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    expect(field.compareDocumentPosition(option(d, "Omitir esta fila")) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    save(d);
    expect(await d.findByText("Escribe una fecha.")).toBeInTheDocument();
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(api.import.updateRows).not.toHaveBeenCalled();
    corrects("r-9", { date: "2026-12-03", decision: "create", options: ["create", "skip"], issues: [issue("date", { isCorrected: true })] });
    type(d, "Fecha", "2026-12-03");
    save(d);
    await saved();
    expect(patch()).toMatchObject({ rows: { type: "ids", ids: ["r-9"] }, patch: { date: "2026-12-03" } });
    expect(Object.keys(patch().patch)).toEqual(["date"]);
  });

  it("omitting it asks for nothing", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    expect(d.getByLabelText("Fecha")).toBeInTheDocument();
    choose(d, "Omitir esta fila");
    save(d);
    await saved();
    expect(patch().patch).toEqual({ choice: { type: "skip" } });
  });

  it("an amount: without a sign, beside Cargo or Abono, which the user has to choose", async () => {
    const d = await opened(noAmount(issue("amount")));
    await focused(() => d.getByLabelText("Monto"));
    expect(option(d, "Cargo")).not.toBeChecked();
    expect(option(d, "Abono")).not.toBeChecked();
    save(d);
    expect(await d.findByText("Escribe un monto.")).toBeInTheDocument();
    expect(d.getByText("Elige si es cargo o abono.")).toBeInTheDocument();
    for (const signed of ["-500", "−500", "+500"]) {
      type(d, "Monto", signed);
      save(d);
      expect(await d.findByText("Escribe el monto sin signo.")).toBeInTheDocument();
    }
    expect(api.import.updateRows).not.toHaveBeenCalled();
    type(d, "Monto", "500");
    choose(d, "Cargo");
    save(d);
    await saved();
    expect(patch().patch).toEqual({ amount: "-500" });
  });

  it("an abono goes as typed", async () => {
    const d = await opened(noAmount(issue("amount")));
    type(d, "Monto", "1.500");
    choose(d, "Abono");
    save(d);
    await saved();
    expect(patch().patch).toEqual({ amount: "1.500" });
  });

  it.each([
    [true, "Cargo", "-500"],
    [false, "Abono", "500"],
  ])("Rust says which column it was in (isCharge %s): %s arrives chosen", async (isCharge, name, sent) => {
    const d = await opened(noAmount(issue("amount", { isCharge })));
    expect(option(d, name)).toBeChecked();
    type(d, "Monto", "500");
    save(d);
    await saved();
    expect(patch().patch).toEqual({ amount: sent });
  });

  it("with both columns filled neither is chosen, and there is one field", async () => {
    const d = await opened(noAmount(issue("amount", { code: "both_amounts", cell: "100", isCharge: true }), issue("amount", { code: "both_amounts", cell: "200", isCharge: false })));
    expect(d.getAllByLabelText("Monto")).toHaveLength(1);
    expect(option(d, "Cargo")).not.toBeChecked();
    expect(option(d, "Abono")).not.toBeChecked();
  });

  it("the categories follow what was chosen, and show once it is", async () => {
    const d = await opened(noAmount(issue("amount")));
    expect(d.getByLabelText("Monto")).toBeInTheDocument();
    expect(d.queryByRole("combobox", { name: "Categoría" })).not.toBeInTheDocument();
    type(d, "Monto", "500");
    choose(d, "Cargo");
    fireEvent.click(d.getByRole("combobox", { name: "Categoría" }));
    expect(await screen.findByRole("option", { name: "Supermercado" })).toBeInTheDocument();
    expect(screen.queryByRole("option", { name: "Sueldo" })).not.toBeInTheDocument();
    fireEvent.click(d.getByRole("combobox", { name: "Categoría" }));
    await waitFor(() => expect(screen.queryByRole("listbox")).not.toBeInTheDocument());
    choose(d, "Abono");
    await pickCategory(d, "Sueldo");
    save(d);
    await saved();
    expect(patch().patch).toEqual({ amount: "500", categoryId: "c-salary" });
  });

  it("a cuota: as in 3/12, and left empty it is a purchase like any other", async () => {
    const d = await opened(unread(9, "KIOSCO", { date: "2026-12-02", issues: [issue("installment")] }));
    await focused(() => d.getByLabelText("Cuota"));
    save(d);
    await saved();
    expect(patch().patch).toEqual({ installment: "" });
  });

  it("Rust's refusal shows under the field and takes focus", async () => {
    const d = await opened(unread(9, "KIOSCO", { date: "2026-12-02", issues: [issue("installment")] }));
    type(d, "Cuota", "13/12");
    api.import.updateRows.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { installment: "errors.field.invalid" }));
    save(d);
    await waitFor(() => expect(d.getByLabelText("Cuota")).toHaveAttribute("aria-invalid", "true"));
    expect(patch().patch).toEqual({ installment: "13/12" });
    await focused(() => d.getByLabelText("Cuota"));
  });
});

describe("C28: after a correction", () => {
  const fixed = { date: "2026-12-03", issues: [issue("date", { isCorrected: true })] };
  const fix = async (d: Dialog) => {
    type(d, "Fecha", "2026-12-03");
    save(d);
    await saved();
  };

  it("a row that needs a decision keeps the dialog open, with focus on the first option", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    const { decision, pendingReason, options, candidates } = doubtful(9, "KIOSCO");
    corrects("r-9", { ...fixed, decision, pendingReason, options, candidates }, {});
    await fix(d);
    await status(d, AGAIN);
    await focused(() => option(d, "Crear un movimiento nuevo"));
    expect(option(d, "Unir con uno que ya existe")).toBeInTheDocument();
    expect(d.queryByText(/^Con este cambio se perdió/)).not.toBeInTheDocument();
  });

  it.each<[string, ImportDroppedField[], Partial<Row>, string[]]>([
    ["everything, in Rust's order", ["choice", "split", "account", "category", "cash_price", "interest_category", "first_due_month"], {}, [AGAIN, "Con este cambio se perdió: cómo se compartía, la cuenta, la categoría, el precio al contado, la categoría de intereses y la primera cuota."]],
    ["two things", ["split", "category"], {}, ["Con este cambio se perdió: cómo se compartía y la categoría."]],
    ["one thing", ["split"], {}, ["Con este cambio se perdió: cómo se compartía."]],
    ["a later cuota's month", ["first_due_month"], { installment: { number: 3, total: 12 } }, ["Con este cambio se perdió: el mes de la cuota."]],
  ])("says what was lost: %s", async (_, dropped, over, texts) => {
    const d = await opened(unread(9, "KIOSCO"));
    corrects("r-9", { ...fixed, decision: "create", options: ["create", "skip"], ...over }, { dropped });
    await fix(d);
    for (const text of texts) await status(d, text);
    if (!texts.includes(AGAIN)) expect(d.queryByText(AGAIN)).not.toBeInTheDocument();
    await focused(() => option(d, "Crear un movimiento nuevo")); // the one chosen
  });

  it("says it in English", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    corrects("r-9", { ...fixed, decision: "create", options: ["create", "skip"] }, { dropped: ["choice", "split", "category"] });
    await fix(d);
    await status(d, AGAIN);
    await i18n.changeLanguage("en");
    expect(await d.findByText("With this change you need to decide again. Check what to do.")).toBeInTheDocument();
    expect(d.getByText("With this change you lost: how it was shared and the category.")).toBeInTheDocument();
  });

  const purchase = { installment: { number: 1, total: 6 }, cashPrice: clp("$60.000"), options: ["installment_purchase", "skip"] as Row["options"] };
  it("only the cash price to check: it takes focus and the text describes it", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    corrects("r-9", { ...fixed, ...purchase, decision: "installment_purchase" }, { checkCashPrice: true });
    await fix(d);
    await status(d, CHECK_PRICE);
    const price = d.getByLabelText("Precio al contado");
    await focused(() => price);
    expect(price).toHaveAccessibleDescription(CHECK_PRICE);
    expect(d.queryByText(AGAIN)).not.toBeInTheDocument();
  });

  it("until an option with the price is chosen, that text goes above Qué hacer", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    corrects("r-9", { ...fixed, ...purchase, decision: "pending", pendingReason: "choose_match", options: ["installment_purchase", "installment_known", "skip"], candidates: [candidate({ kind: "installment", entryId: null, installmentId: "i-1", description: "Televisor" })] }, { checkCashPrice: true });
    await fix(d);
    await status(d, CHECK_PRICE);
    const first = option(d, "Crear la compra en 6 cuotas");
    expect(d.getByText(CHECK_PRICE).compareDocumentPosition(first) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await focused(() => first);
    choose(d, "Crear la compra en 6 cuotas");
    expect(d.getAllByText(CHECK_PRICE)).toHaveLength(1);
    expect(d.getByLabelText("Precio al contado")).toHaveAccessibleDescription(CHECK_PRICE);
  });

  it("Guardar y ver la siguiente stays on it too", async () => {
    const d = await opened(unread(9, "KIOSCO"), unread(10, "CINE"));
    corrects("r-9", { ...fixed, decision: "create", options: ["create", "skip"] }, { dropped: ["split"] });
    type(d, "Fecha", "2026-12-03");
    fireEvent.click(d.getByRole("button", { name: "Guardar y ver la siguiente" }));
    await status(d, "Con este cambio se perdió: cómo se compartía.");
    expect(screen.getByRole("dialog", { name: "KIOSCO" })).toBeInTheDocument();
  });

  it("with nothing asked it closes, and the row says what it is now", async () => {
    const d = await opened(unread(9, "KIOSCO"));
    corrects("r-9", { ...fixed, decision: "create", options: ["create", "skip"] });
    await fix(d);
    await dialogGone();
    expect(patch().patch).toEqual({ date: "2026-12-03" });
    await waitFor(async () => expect(await rowOf("KIOSCO")).toHaveTextContent("Nuevo"));
  });
});

describe("C29: after a correction was saved", () => {
  const purchase = { decision: "installment_purchase", options: ["installment_purchase", "skip"], installment: { number: 1, total: 6 }, cashPrice: clp("$60.000") } as const;
  const start = async () => {
    const d = await opened(unread(9, "KIOSCO"));
    corrects("r-9", { ...purchase, options: [...purchase.options], date: "2026-12-03", issues: [issue("date", { isCorrected: true })] }, { checkCashPrice: true });
    type(d, "Fecha", "2026-12-03");
    save(d);
    await status(d, CHECK_PRICE);
    return d;
  };

  it("Cancelar leaves the row as Rust saved it", async () => {
    const d = await start();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    expect(api.import.updateRows).toHaveBeenCalledTimes(1);
    expect(await rowOf("KIOSCO")).toHaveTextContent("Compra en cuotas");
    await focused(() => screen.getByText("KIOSCO").closest<HTMLElement>('[role="row"]')!);
  });

  it("the next save closes and sends no price that the user didn't touch, nor the date again", async () => {
    const d = await start();
    save(d);
    await dialogGone();
    // Nothing changed since: there is nothing to send.
    expect(api.import.updateRows).toHaveBeenCalledTimes(1);
  });

  it("sends the price once the user edits it", async () => {
    const d = await start();
    type(d, "Precio al contado", "55.000");
    save(d);
    await saved(2);
    expect(patch().patch).toEqual({ cashPrice: "55.000" });
  });

  it("a cell already corrected stays editable, with its value", async () => {
    const d = await opened(row(9, "KIOSCO", { date: "2026-12-03", issues: [issue("date", { isCorrected: true })] }));
    expect(d.getByLabelText("Fecha")).toHaveValue("2026-12-03");
    type(d, "Fecha", "2026-12-04");
    save(d);
    await saved();
    expect(patch().patch).toEqual({ date: "2026-12-04" });
  });
});
