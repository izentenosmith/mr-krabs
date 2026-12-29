// REQ-516, criterion 26 of `.workflow/brief.md` (U2): axe on every state of the review PR 1 has (M9/DEC-903 Q8).
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { expectNoAxeViolations } from "@/test/axe";

import { api, bare, candidate, clp, corrects, couple, db, doubtful, load, report, resetReview, row, step, unknown, unread, warning, type Row } from "./m5-review-fixtures";
import { menuItem } from "./m5-import-screen";
import { button, checkAll, choose, dialog, dialogGone, filter, openRow, openTable, press, rowOf, save, type } from "./m5-review-screen";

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

const mixed = [
  row(9, "CINE", { categorySource: "rule", ruleId: "r-1" }),
  bare(10, "KIOSCO"),
  row(11, "FARMACIA", { decision: "merge", matchedEntryId: "e-1", candidates: [candidate()] }),
  row(12, "TRASPASO", { decision: "transfer", transferAccountId: "a-save" }),
  unread(13, "AYER"),
  row(14, "TOTAL", { decision: "skip", isNotMovement: true, canRestore: true }),
];

describe("C26: axe finds nothing on the review", () => {
  it.each(["Por resolver", "Duplicadas", "Transferencias", "Con error", "Todas"])("in the filter %s", async (name) => {
    load(mixed);
    await openTable();
    fireEvent.click(await filter(name));
    await waitFor(async () => expect(await filter(name)).toBeChecked());
    await screen.findByRole("treegrid");
    await expectNoAxeViolations();
  });

  it("with a selection", async () => {
    load(mixed);
    await openTable();
    fireEvent.click(await filter("Todas"));
    await waitFor(async () => expect(await filter("Todas")).toBeChecked());
    await screen.findByRole("treegrid");
    await checkAll();
    await screen.findByText("6 seleccionadas");
    await expectNoAxeViolations();
    await press("Poner categoría…");
    await dialog("Poner categoría a 6 filas");
    await expectNoAxeViolations();
  });

  it("in an empty filter", async () => {
    load([row(9, "CINE")]);
    await openTable();
    for (const [name, text] of [["Por resolver", /^Todo resuelto/], ["Duplicadas", "No hay filas con este filtro."]] as const) {
      fireEvent.click(await filter(name));
      await screen.findByText(text);
      await expectNoAxeViolations();
    }
  });

  it("with the unknown names and every notice", async () => {
    load(mixed, {
      totalsExcludePayments: true,
      closing: { date: "2026-12-31", file: clp("$2"), app: clp("$1"), agrees: false },
      checks: [{ kind: "billed", date: null, file: clp("$2"), read: clp("$1"), matches: false }],
      warnings: [
        warning("workbook_months", { months: ["2026-11"] }),
        warning("before_opening_balance", { rowCount: 1, rowIds: ["r-9"], accountIds: ["a-home"], date: "2026-12-05" }),
        warning("account_archived", { accountIds: ["a-old"] }),
      ],
    }, [unknown("Super", 14), unknown("Varios", 1, 2, { isRemembered: false })]);
    await openTable();
    await button(/que no reconocemos/);
    await screen.findByText(/está archivada/);
    await expectNoAxeViolations();
    await press("Crear categoría para Super");
    await dialog("Nueva categoría");
    await expectNoAxeViolations();
  });

  it("with a balance that agrees and sums that weren't found", async () => {
    load(mixed, { closing: { date: "2026-12-31", file: clp("$2"), app: clp("$2"), agrees: true }, checks: null });
    await openTable();
    await screen.findByText("El saldo final coincide: $2.");
    await screen.findByText(/^No encontramos los totales del archivo/);
    await expectNoAxeViolations();
  });

  it("after the data changed, while another import runs, and on changing the account", async () => {
    load([row(9, "CINE")]);
    await openTable();
    api.import.commit.mockResolvedValueOnce({ type: "needs_review", rowIds: [], budgetsChanged: false });
    await press("Importar 1 en Visa Hogar");
    await screen.findByText(/^No se importó nada\./);
    await expectNoAxeViolations();
    await press("Cambiar");
    const d = await dialog("Cambiar cuenta");
    await expectNoAxeViolations();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    db.progress = step({ step: "matching" });
    await act(async () => report(db.progress));
    await screen.findByText(/^Hay otra importación en curso\./);
    await expectNoAxeViolations();
  });

  const cuota = { installment: { number: 3, total: 12 }, cashPrice: clp("$85.000") };
  it.each<[string, Partial<Row>, string | RegExp | null, string[]]>([
    ["new", {}, "Crear un movimiento nuevo", ["Elige una categoría."]],
    ["join", { ...doubtful(9, "LINEA") }, "Unir con uno que ya existe", ["Elige con cuál unir."]],
    ["transfer", {}, "Es una transferencia", ["Elige una cuenta."]],
    ["convert", { decision: "pending", options: ["create", "convert", "transfer", "skip"], candidates: [candidate({ kind: "convertible" }), candidate({ kind: "convertible", entryId: "e-2" })] }, "Convertir en transferencia", ["Elige con cuál unir."]],
    ["first cuota", { ...cuota, cashPrice: clp("$60.000"), installment: { number: 1, total: 12 }, needsFirstDueMonth: true, hasInterest: true, decision: "pending", options: ["installment_purchase", "skip"] }, "Crear la compra en 12 cuotas", ["Elige una categoría.", "Elige una categoría.", "Elige el mes de la primera cuota."]],
    ["later cuota", { ...cuota, restCount: 10, decision: "pending", options: ["installment_rest", "in_opening_balance", "skip"] }, "Crear las 10 cuotas que faltan", ["Elige una categoría."]],
    ["already recorded", { ...cuota, decision: "pending", options: ["installment_known", "installment_rest", "skip"], restCount: 10, candidates: [candidate({ kind: "installment", entryId: null, installmentId: "i-3", description: "Televisor" })] }, /^Ya registrada: Televisor/, []],
    ["a recurring item", { candidates: [candidate({ kind: "recurring", entryId: null, recurringRuleId: "rec-1", description: "Arriendo", categoryId: null, score: null })] }, /^Registrar y marcar como pagado: Arriendo/, ["Elige una categoría."]],
    ["the card's payment", { decision: "pending", pendingReason: "maybe_payment" }, "Es el pago de la tarjeta", ["Elige una cuenta."]],
    ["a cell that failed", { ...unread(9, "LINEA") }, null, ["Escribe una fecha."]],
  ])("in a row's dialog: %s, also with what it is missing, if anything", async (name, over, answer, missing) => {
    load([row(9, "LINEA", { ...over, categoryId: null, categorySource: null })]);
    await openTable("?filter=all");
    await rowOf("LINEA");
    const d = await openRow("LINEA");
    await expectNoAxeViolations();
    if (answer) choose(d, answer);
    await expectNoAxeViolations();
    fireEvent.click(d.getByRole("button", { name: "Guardar" }));
    if (name === "already recorded") await dialogGone(); // nothing to ask
    else await waitFor(() => expect(d.queryAllByText(/^(Elige|Escribe) .*\.$/).map((el) => el.textContent)).toEqual(missing));
    await expectNoAxeViolations();
  });
});

describe("C38: axe finds nothing on correcting, sharing and reading the file again", () => {
  const amountIssue = { code: "amount_unreadable", field: "amount", cell: "??", isCharge: null, isCorrected: false } as const;

  it("a bad row being corrected, refused and asked again", async () => {
    load([unread(9, "KIOSCO", { date: "2026-12-02", amount: null, issues: [amountIssue] })]);
    await openTable();
    const d = await openRow("KIOSCO");
    d.getByLabelText("Monto");
    await expectNoAxeViolations();
    save(d);
    await d.findByText("Escribe un monto.");
    await expectNoAxeViolations();
    corrects(
      "r-9",
      { amount: clp("−$8.500"), installment: { number: 1, total: 6 }, cashPrice: clp("$60.000"), decision: "installment_purchase", options: ["installment_purchase", "skip"], issues: [{ ...amountIssue, isCorrected: true }] },
      { dropped: ["choice", "split"], checkCashPrice: true },
    );
    type(d, "Monto", "8.500");
    choose(d, "Cargo");
    save(d);
    await d.findByText(/^Con este cambio se perdió/);
    await expectNoAxeViolations();
  });

  it("sharing one row", async () => {
    couple();
    load([row(9, "CINE", { accountId: "a-mine", canShare: true })], { accountId: "a-mine" });
    await openTable("?filter=all");
    fireEvent.click(await menuItem("CINE", "Compartir…"));
    const d = await dialog("Compartir fila");
    await d.findByText("Cuadra");
    await expectNoAxeViolations();
  });

  it("sharing several", async () => {
    couple();
    load([row(9, "CINE", { accountId: "a-mine", canShare: true }), row(10, "LUZ", { accountId: "a-partner", canShare: true })], { accountId: "a-mine", arrivedSplit: { mode: "equal", parts: [{ memberId: "m-1" }, { memberId: "m-2" }] } });
    await openTable("?filter=all");
    await rowOf("LUZ");
    await screen.findByText(/llegan compartidas/);
    await expectNoAxeViolations();
    await checkAll();
    await press("Compartir…");
    await dialog("Compartir 2 filas");
    await expectNoAxeViolations();
  });

  it("Volver a leer el archivo, and its refusal", async () => {
    load([row(9, "CINE")]);
    await openTable();
    const trigger = await button("Más acciones");
    act(() => trigger.focus());
    fireEvent.keyDown(trigger, { key: "Enter" });
    fireEvent.click(await screen.findByRole("menuitem", { name: "Usar otras columnas…" }));
    const d = await dialog("Volver a leer el archivo");
    await expectNoAxeViolations();
    fireEvent.click(d.getByRole("button", { name: "Elegir archivo" })); // the fake says it is no review's
    await d.findByText("No es el mismo archivo.");
    await expectNoAxeViolations();
  });
});
