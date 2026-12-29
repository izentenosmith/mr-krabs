// REQ-516, criteria 30 to 33 of `.workflow/brief.md` (U2): sharing the rows of a review.
import { act, fireEvent, screen, waitFor } from "@testing-library/react";
import { toast } from "sonner";
import { ApiError, type ImportRowsShareInput, type SplitInput } from "@mr-krabs/api-client";

import i18n from "@/i18n";

import { answer, api, change, clp, couple, deferred, load, resetReview, row, warning, type Row } from "./m5-review-fixtures";
import { button, check, checkAll, dialog, dialogGone, filter, focused, openTable, press, rowOf, save, shows, type Dialog } from "./m5-review-screen";
import { menuItem } from "./m5-import-screen";

vi.mock("@mr-krabs/api-client", async (importOriginal) => ({
  ...(await importOriginal<typeof import("@mr-krabs/api-client")>()),
  api: (await import("./m5-review-fixtures")).api,
  transport: "http",
}));

beforeEach(() => {
  resetReview((code, fields) => new ApiError(code as "NOT_FOUND", "x", fields));
  couple();
  localStorage.clear();
  sessionStorage.clear();
});
afterEach(() => void toast.dismiss());

const ONLY = "Solo se comparten gastos nuevos de una cuenta personal.";
const both: SplitInput = { mode: "equal", parts: [{ memberId: "m-1" }, { memberId: "m-2" }] };
const mine = (n: number, text: string, over: Partial<Row> = {}) => row(n, text, { accountId: "a-mine", canShare: true, ...over });
const review = (rows: Row[], over: Parameters<typeof load>[1] = {}) => load(rows, { accountId: "a-mine", ...over });
const sent = () => api.import.shareRows.mock.lastCall![0] as ImportRowsShareInput;
const shared = (times = 1) => waitFor(() => expect(api.import.shareRows).toHaveBeenCalledTimes(times));
const USUAL = "Usar siempre para Cuenta propia";
const usual = (d: Dialog) => d.getByRole<HTMLInputElement>("checkbox", { name: USUAL });
const mode = (d: Dialog, name: string) => d.getByRole("radio", { name });
const rowEl = (text: string) => screen.getByText(text).closest<HTMLElement>('[role="row"]')!;

async function shareOne(text = "CINE") {
  await openTable("?filter=all");
  await rowOf(text);
  fireEvent.click(await menuItem(text, "Compartir…"));
  return dialog("Compartir fila");
}
async function shareAll(...texts: string[]) {
  await openTable("?filter=all");
  for (const text of texts) await check(text);
  await press("Compartir…");
  return dialog(`Compartir ${texts.length} filas`);
}

describe("C30: sharing one row", () => {
  it("opens the split editor with its account and amount, and saves it", async () => {
    review([mine(9, "CINE")]);
    const d = await shareOne();
    await waitFor(() => expect(api.split.preview).toHaveBeenCalled());
    expect(api.split.preview.mock.lastCall![0]).toEqual({ accountId: "a-mine", amount: { amount: "$8.500", currency: "CLP" }, split: both });
    expect(await d.findByText("Cuadra")).toBeInTheDocument();
    expect(d.getByText("Pagó Persona Prueba")).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Agregar a alguien" })).toBeInTheDocument();
    expect(d.queryByRole("button", { name: "Dejar de compartir" })).not.toBeInTheDocument();
    save(d);
    await dialogGone();
    expect(sent()).toEqual({ batchId: "b-1", rows: { type: "ids", ids: ["r-9"] }, split: both });
    await shows("CINE", "Compartido");
    expect(await screen.findByText("Compartido 1.")).toBeInTheDocument();
    await focused(() => rowEl("CINE"));
  });

  it("a shared row opens with its split, and Dejar de compartir removes it", async () => {
    api.participant.list.mockResolvedValue([{ id: "f-1", name: "Amiga Prueba", inUse: true }]);
    review([mine(9, "CINE", { split: { mode: "percent", parts: [{ memberId: "m-1", value: "60" }, { participantId: "f-1", value: "40" }] } })]);
    const d = await shareOne();
    expect(mode(d, "Porcentaje")).toBeChecked();
    expect(d.getByLabelText("Porcentaje de Persona Prueba")).toHaveValue("60");
    await waitFor(() => expect(d.getByLabelText("Porcentaje de Amiga Prueba")).toHaveValue("40"));
    fireEvent.click(d.getByRole("button", { name: "Dejar de compartir" }));
    await dialogGone();
    expect(sent()).toEqual({ batchId: "b-1", rows: { type: "ids", ids: ["r-9"] }, split: null });
    await waitFor(async () => expect(await rowOf("CINE")).not.toHaveTextContent("Compartido"));
    await focused(() => rowEl("CINE"));
  });

  it("Cancelar sends nothing: the row takes focus, or the bar's button when it opened it", async () => {
    review([mine(9, "CINE")]);
    let d = await shareOne();
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => rowEl("CINE"));
    await check("CINE");
    const opener = await press("Compartir…");
    d = await dialog("Compartir fila"); // a selection of one
    fireEvent.click(d.getByRole("button", { name: "Cancelar" }));
    await dialogGone();
    await focused(() => opener);
    expect(api.import.shareRows).not.toHaveBeenCalled();
  });

  it("a purchase in cuotas is split whole, between the two members only", async () => {
    api.installment.preview.mockResolvedValue({ schedule: [], total: clp("$51.000"), interest: clp("$0"), defaultInterestCategoryId: null });
    review([mine(9, "TELE", { decision: "installment_purchase", options: ["installment_purchase", "skip"], installment: { number: 1, total: 6 }, cashPrice: clp("$51.000") })]);
    const d = await shareOne("TELE");
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledWith(expect.objectContaining({ amount: { amount: "$51.000", currency: "CLP" } })));
    expect(d.queryByRole("button", { name: "Agregar a alguien" })).not.toBeInTheDocument();
  });

  const cuotas = (over: Partial<Row> = {}) =>
    mine(9, "TELE", { decision: "installment_purchase", options: ["installment_purchase", "skip"], installment: { number: 1, total: 6 }, cashPrice: clp("$45.000"), ...over });
  it.each<[string, Partial<Row>, number, string | null]>([
    ["the whole purchase", {}, 6, null],
    ["the ones left", { decision: "installment_rest", options: ["installment_rest", "skip"], installment: { number: 3, total: 6 }, restCount: 4 }, 4, null],
    ["one that still lacks its category", { decision: "pending", pendingReason: "category_missing", categoryId: null, categorySource: null }, 6, null],
    ["one whose first month the user chose", { needsFirstDueMonth: true, firstDueMonth: "2027-01" }, 6, "2027-01"],
  ])("asks Rust what a purchase in cuotas adds up to: %s", async (_, over, installments, firstDueMonth) => {
    api.installment.preview.mockResolvedValue({ schedule: [], total: clp("$51.000"), interest: clp("$0"), defaultInterestCategoryId: null });
    review([cuotas(over)]);
    const d = await shareOne("TELE");
    await waitFor(() => expect(api.split.preview).toHaveBeenCalledWith(expect.objectContaining({ amount: { amount: "$51.000", currency: "CLP" } })));
    expect(api.split.preview).toHaveBeenCalledTimes(1);
    expect(api.installment.preview).toHaveBeenCalledWith({
      accountId: "a-mine",
      price: { amount: "$45.000", currency: "CLP" },
      installments,
      installmentAmount: { amount: "$8.500", currency: "CLP" },
      ...(firstDueMonth ? { firstDueMonth } : { date: "2026-12-02" }),
    });
    expect(d.queryByRole("button", { name: "Agregar a alguien" })).not.toBeInTheDocument();
  });

  it("the only row of a filter, picked with all of it, is one: fixed amounts too", async () => {
    review([mine(9, "CINE")]);
    await openTable("?filter=all");
    await rowOf("CINE");
    await checkAll();
    await press("Compartir…");
    const d = await dialog("Compartir fila");
    fireEvent.click(mode(d, "Montos fijos"));
    fireEvent.change(d.getByLabelText("Monto de Persona Prueba"), { target: { value: "8.000" } });
    fireEvent.change(d.getByLabelText("Monto de Pareja Prueba"), { target: { value: "500" } });
    save(d);
    await dialogGone();
    expect(sent().rows).toEqual({ type: "ids", ids: ["r-9"] });
    await shows("CINE", "Compartido");
  });

  it("a member without a part has 0, so the split can be saved again as it was", async () => {
    api.participant.list.mockResolvedValue([{ id: "f-1", name: "Amiga Prueba", inUse: true }]);
    review([mine(9, "CINE", { split: { mode: "percent", parts: [{ memberId: "m-1", value: "60" }, { participantId: "f-1", value: "40" }] } })]);
    const d = await shareOne();
    expect(d.getByLabelText("Porcentaje de Pareja Prueba")).toHaveValue("0");
    save(d);
    await shared();
    expect(sent().split).toEqual({ mode: "percent", parts: [{ memberId: "m-1", value: "60" }, { memberId: "m-2", value: "0" }, { participantId: "f-1", value: "40" }] });
  });

  it("the same with fixed amounts", async () => {
    review([mine(9, "CINE", { split: { mode: "fixed", parts: [{ memberId: "m-1", value: "$8.500" }] } })]);
    const d = await shareOne();
    expect(d.getByLabelText("Monto de Pareja Prueba")).toHaveValue("0");
  });

  it("opens without waiting for the friends' names when the split has none", async () => {
    api.participant.list.mockReturnValue(new Promise(() => {}));
    review([mine(9, "CINE", { split: both })]);
    expect((await shareOne()).getByRole("button", { name: "Guardar" })).toBeInTheDocument();
  });

  it("says so when a friend's name can't be read, instead of leaving it blank", async () => {
    api.participant.list.mockRejectedValue(new ApiError("INTERNAL", "x"));
    review([mine(9, "CINE", { split: { mode: "equal", parts: [{ memberId: "m-1" }, { participantId: "f-1" }] } })]);
    await openTable("?filter=all");
    await rowOf("CINE");
    fireEvent.click(await menuItem("CINE", "Compartir…"));
    expect(await screen.findByText("Algo salió mal. Intenta de nuevo.")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it.each([
    ["notAnExpense", ONLY],
    ["householdAccount", ONLY],
    ["notWithInstallments", i18n.t("errors.field.notWithInstallments")],
    ["percentNotHundred", "Los porcentajes deben sumar 100 %."],
    ["noSecondPerson", "Agrega a alguien para compartir o cancela."],
    ["empty", "Agrega a alguien para compartir o cancela."],
    ["noMember", "Agrega a alguien para compartir o cancela."],
    ["noHouseholdPart", "El hogar debe quedarse con una parte; agrega a alguien del hogar o cambia los montos."],
  ])("each reason has its text: %s", async (reason, text) => {
    review([mine(9, "CINE")]);
    const d = await shareOne();
    api.import.shareRows.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { split: `errors.field.${reason}` }));
    save(d);
    expect(await d.findByText(text)).toBeInTheDocument();
  });

  it("what Rust refuses shows in the dialog, which stays open", async () => {
    review([mine(9, "CINE")]);
    const d = await shareOne();
    api.import.shareRows.mockRejectedValueOnce(new ApiError("VALIDATION", "x", { split: "errors.field.noSecondPerson" }));
    save(d);
    expect(await d.findByText("Agrega a alguien para compartir o cancela.")).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Guardar" })).toBeInTheDocument();
  });
});

describe("C31: sharing several rows", () => {
  it("equal parts or a percentage: no fixed amounts, no amounts and no preview", async () => {
    review([mine(9, "CINE"), mine(10, "LUZ")]);
    const d = await shareAll("CINE", "LUZ");
    const fixed = mode(d, "Montos fijos");
    expect(fixed).toHaveAttribute("aria-disabled", "true");
    expect(fixed).toHaveAccessibleDescription("Para varias filas usa partes iguales o porcentaje.");
    fireEvent.click(fixed);
    expect(mode(d, "Partes iguales")).toBeChecked();
    expect(d.getAllByText("—")).toHaveLength(2);
    expect(d.getByText("Cada movimiento se reparte por separado.")).toBeInTheDocument();
    expect(d.getByRole("button", { name: "Agregar a alguien" })).toBeInTheDocument();
    await act(() => new Promise((r) => setTimeout(r, 400))); // past the preview's own wait
    expect(api.split.preview).not.toHaveBeenCalled();
    save(d);
    await dialogGone();
    expect(sent()).toEqual({ batchId: "b-1", rows: { type: "ids", ids: ["r-9", "r-10"] }, split: both });
    expect(await screen.findByText("Compartidos 2.")).toBeInTheDocument();
  });

  it("rows of both members' accounts: each one's owner paid it", async () => {
    review([mine(9, "CINE"), mine(10, "LUZ", { accountId: "a-partner", split: { mode: "percent", parts: [{ memberId: "m-1", value: "10" }, { memberId: "m-2", value: "90" }] } })]);
    const d = await shareAll("CINE", "LUZ");
    expect(d.getByText("Según la cuenta de cada fila")).toBeInTheDocument();
    expect(d.queryByText("Pagó Persona Prueba")).not.toBeInTheDocument();
    // Whatever the rows had.
    expect(mode(d, "Partes iguales")).toBeChecked();
    expect(d.getAllByRole("checkbox", { name: /^Participa: / }).map((el) => (el as HTMLInputElement).checked)).toEqual([true, true]);
    expect(d.getByRole("button", { name: "Dejar de compartir" })).toBeInTheDocument();
  });

  it("with a purchase in cuotas among them nobody else can be added", async () => {
    review([mine(9, "CINE"), mine(10, "TELE", { decision: "installment_rest", options: ["installment_rest", "skip"], installment: { number: 3, total: 6 }, restCount: 4 })]);
    const d = await shareAll("CINE", "TELE");
    expect(d.queryByRole("button", { name: "Agregar a alguien" })).not.toBeInTheDocument();
  });

  it("waits for all the rows picked: the last ones say who can take part and what can be stopped", async () => {
    const rows = Array.from({ length: 1201 }, (_, n) => mine(n + 1, `COMPRA ${n + 1}`));
    rows[1200] = mine(1201, "TELE", { options: ["installment_purchase", "skip"], decision: "installment_purchase", installment: { number: 1, total: 6 }, cashPrice: clp("$51.000"), split: both });
    review(rows);
    await openTable("?filter=all");
    await rowOf("COMPRA 1");
    await checkAll();
    await press("Compartir…");
    const d = await dialog("Compartir 1.201 filas");
    expect(d.getByRole("button", { name: "Dejar de compartir" })).toBeInTheDocument();
    expect(d.queryByRole("button", { name: "Agregar a alguien" })).not.toBeInTheDocument();
  });

  /** 501 rows picked with "Compartir…" pressed, and its second page on the way. */
  const reading = async () => {
    review(Array.from({ length: 501 }, (_, n) => mine(n + 1, `COMPRA ${n + 1}`)));
    await openTable("?filter=all");
    await rowOf("COMPRA 1");
    const answer = api.import.rows.getMockImplementation()!;
    const wait = deferred<void>();
    api.import.rows.mockImplementation(async (...args) => {
      await wait.promise;
      return answer(...args);
    });
    await checkAll();
    await press("Compartir…");
    return async () => {
      await act(async () => {
        wait.resolve();
        await new Promise((done) => setTimeout(done, 50));
      });
    };
  };
  it("while it reads them the button says so, and pressing again does nothing", async () => {
    const answer = await reading();
    expect(await button("Compartir…")).toHaveAttribute("aria-busy", "true");
    const asked = api.import.rows.mock.calls.length;
    await press("Compartir…");
    expect(api.import.rows).toHaveBeenCalledTimes(asked);
    await answer();
    expect(await dialog("Compartir 501 filas")).toBeDefined();
  });
  it.each<[string, () => Promise<unknown>]>([
    ["a row was unticked", () => check("COMPRA 1")],
    ["the selection was cleared", () => press("Quitar selección")],
    ["another filter is shown", async () => {
      await press("Quitar selección");
      fireEvent.click(await filter("Por resolver"));
    }],
    ["another dialog was opened", async () => {
      fireEvent.keyDown(await button("Más acciones"), { key: "Enter" });
      fireEvent.click(await screen.findByRole("menuitem", { name: "Descartar…" }));
      await screen.findByRole("alertdialog").catch(() => screen.findByRole("dialog"));
    }],
  ])("opens nothing if meanwhile %s", async (_, meanwhile) => {
    const answer = await reading();
    await meanwhile();
    await answer();
    expect(screen.queryByRole("dialog", { name: /^Compartir/ })).not.toBeInTheDocument();
  });

  it("the rows a notice picked are all shared, also those not loaded yet", async () => {
    const rows = Array.from({ length: 1100 }, (_, n) => mine(n + 1, `COMPRA ${n + 1}`));
    rows[1099] = mine(1100, "TELE", { split: both });
    review(rows, { warnings: [warning("before_opening_balance", { rowCount: 2, rowIds: ["r-10", "r-1100"], accountIds: ["a-mine"], date: "2026-12-05" })] });
    await openTable("?filter=all");
    await press("Ver");
    await press("Compartir…");
    const d = await dialog("Compartir 2 filas");
    expect(d.getByRole("button", { name: "Dejar de compartir" })).toBeInTheDocument();
    save(d);
    await shared();
    expect(sent().rows).toEqual({ type: "ids", ids: ["r-10", "r-1100"] });
  });

  it("opened with rows that change underneath, it follows them", async () => {
    review([mine(9, "CINE"), mine(10, "LUZ")]);
    const d = await shareAll("CINE", "LUZ");
    const rows = api.import.rows.getMockImplementation()!;
    const wait = deferred<void>();
    api.import.rows.mockImplementation(async (...args) => {
      await wait.promise;
      return rows(...args);
    });
    save(d);
    await dialogGone();
    await check("CINE");
    await check("LUZ");
    await press("Compartir…");
    const again = await dialog("Compartir 2 filas");
    expect(again.queryByRole("button", { name: "Dejar de compartir" })).not.toBeInTheDocument();
    wait.resolve();
    expect(await again.findByRole("button", { name: "Dejar de compartir" })).toBeInTheDocument();
  });

  it("a purchase in cuotas that can't be shared doesn't keep friends out", async () => {
    review([mine(9, "CINE"), mine(10, "TELE", { canShare: false, decision: "installment_purchase", options: ["installment_purchase", "skip"], installment: { number: 1, total: 6 }, cashPrice: clp("$51.000") })]);
    const d = await shareAll("CINE", "TELE");
    expect(d.getByRole("button", { name: "Agregar a alguien" })).toBeInTheDocument();
  });

  it("when some of the rows can't be read it says so and opens nothing", async () => {
    review(Array.from({ length: 501 }, (_, n) => mine(n + 1, `COMPRA ${n + 1}`)));
    await openTable("?filter=all");
    await rowOf("COMPRA 1");
    await checkAll();
    api.import.rows.mockRejectedValue(new ApiError("INTERNAL", "x"));
    await press("Compartir…");
    expect((await screen.findAllByText("Algo salió mal. Intenta de nuevo.")).length).toBeGreaterThan(0);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
  });

  it("Dejar de compartir stops it for all of them, without a toast", async () => {
    review([mine(9, "CINE", { split: both }), mine(10, "LUZ")]);
    const d = await shareAll("CINE", "LUZ");
    fireEvent.click(d.getByRole("button", { name: "Dejar de compartir" }));
    await dialogGone();
    expect(sent()).toEqual({ batchId: "b-1", rows: { type: "ids", ids: ["r-9", "r-10"] }, split: null });
    await waitFor(async () => expect(await rowOf("CINE")).not.toHaveTextContent("Compartido"));
    expect(screen.queryByText(/^Compartidos? \d/)).not.toBeInTheDocument();
  });

  it.each([
    [[mine(9, "CINE"), mine(10, "LUZ"), mine(11, "PAGO", { canShare: false })], "Compartidos 2. 1 quedó igual: solo se comparten gastos nuevos de una cuenta personal."],
    [[mine(9, "CINE"), mine(10, "LUZ", { canShare: false }), mine(11, "PAGO", { canShare: false })], "Compartido 1. 2 quedaron igual: solo se comparten gastos nuevos de una cuenta personal."],
    [[mine(9, "CINE", { canShare: false }), mine(10, "LUZ", { canShare: false })], "No se compartió ninguna: solo se comparten gastos nuevos de una cuenta personal."],
  ])("the toast counts the ones left as they were (%#)", async (rows, text) => {
    review(rows);
    const d = await shareAll(...rows.map((r) => r.fileDescription));
    save(d);
    await dialogGone();
    expect(await screen.findByText(text)).toBeInTheDocument();
    // The bar gives its place back to the filters.
    expect(await screen.findByRole("radio", { name: /^Todas/ })).toBeInTheDocument();
  });
});

describe("C32: the usual split of an account", () => {
  it("says that the rows arrived shared, only when they did", async () => {
    const text = "Las compras de Cuenta propia llegan compartidas. Revisa las que no lo son.";
    review([mine(9, "CINE", { split: both })], { arrivedSplit: both, hasUsualSplit: true });
    const first = await openTable("?filter=all");
    expect(await screen.findByText(text)).toBeInTheDocument();
    first.unmount();
    review([mine(9, "CINE", { split: both })], { hasUsualSplit: true });
    await openTable("?filter=all");
    await rowOf("CINE");
    expect(screen.queryByText(text)).not.toBeInTheDocument();
  });

  it.each<[string, boolean, (d: Dialog) => unknown, boolean | undefined]>([
    ["left off", false, () => {}, undefined],
    ["turned on", false, (d) => fireEvent.click(usual(d)), true],
    ["left on, the same split", true, () => {}, undefined],
    ["left on, another split", true, (d) => fireEvent.click(d.getByRole("checkbox", { name: "Participa: Pareja Prueba" })), true],
    ["turned off", true, (d) => fireEvent.click(usual(d)), false],
  ])("is sent only when it changed: %s", async (_, hasUsualSplit, touch, isUsual) => {
    review([mine(9, "CINE", { split: both })], { hasUsualSplit });
    const d = await shareOne();
    expect(usual(d).checked).toBe(hasUsualSplit);
    touch(d);
    save(d);
    await shared();
    expect(sent().isUsual).toBe(isUsual);
    expect("isUsual" in sent()).toBe(isUsual !== undefined);
  });

  it("never with fixed amounts, a name just typed, or on stopping to share", async () => {
    review([mine(9, "CINE", { split: both })], { hasUsualSplit: true });
    let d = await shareOne();
    fireEvent.click(mode(d, "Montos fijos"));
    expect(usual(d)).toHaveAttribute("aria-disabled", "true");
    expect(usual(d)).not.toBeChecked();
    save(d);
    await shared();
    expect(sent().split?.mode).toBe("fixed");
    expect("isUsual" in sent()).toBe(false);
    await dialogGone();

    fireEvent.click(await menuItem("CINE", "Compartir…"));
    d = await dialog("Compartir fila");
    fireEvent.click(mode(d, "Partes iguales"));
    expect(usual(d)).toBeChecked();
    fireEvent.click(d.getByRole("button", { name: "Agregar a alguien" }));
    fireEvent.change(d.getByRole("combobox", { name: "Nombre" }), { target: { value: "Vecino Prueba" } });
    expect(usual(d)).not.toBeChecked();
    fireEvent.click(d.getByRole("button", { name: "Dejar de compartir" }));
    await shared(2);
    expect("isUsual" in sent()).toBe(false);
  });
});

describe("C32: the tick, changed, with what it can't repeat", () => {
  it.each<[string, (d: Dialog) => void]>([
    ["fixed amounts", (d) => {
      fireEvent.click(mode(d, "Montos fijos"));
      save(d);
    }],
    ["a name just typed", (d) => {
      fireEvent.click(d.getByRole("button", { name: "Agregar a alguien" }));
      fireEvent.change(d.getByRole("combobox", { name: "Nombre" }), { target: { value: "Vecino Prueba" } });
      save(d);
    }],
    ["stopping to share", (d) => fireEvent.click(d.getByRole("button", { name: "Dejar de compartir" }))],
  ])("turned off is sent with %s", async (_, act) => {
    review([mine(9, "CINE", { split: both })], { hasUsualSplit: true });
    const d = await shareOne();
    fireEvent.click(usual(d));
    act(d);
    await shared();
    expect(sent().isUsual).toBe(false);
  });

  it.each([true, false])("turned on isn't sent on stopping to share (it was %s)", async (hasUsualSplit) => {
    review([mine(9, "CINE", { split: both })], { hasUsualSplit });
    const d = await shareOne();
    if (!hasUsualSplit) fireEvent.click(usual(d));
    expect(usual(d)).toBeChecked();
    fireEvent.click(d.getByRole("button", { name: "Dejar de compartir" }));
    await shared();
    expect("isUsual" in sent()).toBe(false);
  });
});

describe("C33: rows that can't be shared", () => {
  it("the menu item gives its reason and does nothing", async () => {
    review([mine(9, "CINE"), mine(10, "SUELDO", { canShare: false, amount: clp("+$900.000"), categoryId: "c-salary" })]);
    await openTable("?filter=all");
    await rowOf("SUELDO");
    const item = await menuItem("SUELDO", "Compartir…");
    expect(item).toHaveAttribute("aria-disabled", "true");
    expect(item).toHaveAccessibleDescription(ONLY);
    fireEvent.click(item);
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    fireEvent.keyDown(screen.getByRole("menu"), { key: "Escape" });
    await waitFor(() => expect(screen.queryByRole("menu")).not.toBeInTheDocument());
    expect(await menuItem("CINE", "Compartir…")).not.toHaveAttribute("aria-disabled");
  });

  it("a split that Rust set aside doesn't show", async () => {
    review([mine(9, "CINE", { split: both })]);
    await openTable("?filter=all");
    await shows("CINE", "Compartido");
    api.import.updateRows.mockImplementationOnce(() => {
      change("r-9", { decision: "skip", canRestore: true, canShare: false, split: null });
      return Promise.resolve(answer(1));
    });
    fireEvent.click(await menuItem("CINE", "Omitir"));
    await waitFor(async () => expect(await rowOf("CINE")).not.toHaveTextContent("Compartido"));
    const item = await menuItem("CINE", "Compartir…");
    expect(item).toHaveAttribute("aria-disabled", "true");
  });
});
